//! Chat through the official Codex app server, signed in with the user's
//! ChatGPT account.
//!
//! Each call spawns `codex app-server` and speaks its newline-delimited
//! JSON-RPC over stdio: `initialize`, `account/read`, then `model/list` or
//! `thread/start`/`thread/resume` + `turn/start`, reading notifications
//! until `turn/completed`. Threads run in a read-only sandbox outside the
//! workspace, and every approval request is declined, so a turn can't run
//! commands or change files.

use std::collections::VecDeque;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::{spawn_error, working_dir, AccountError, AccountRequest};
use crate::features::chat::ChatReply;

const BINARY: &str = "codex";

/// Upper bound on `model/list` pages, in case a cursor never runs out.
const MAX_MODEL_PAGES: usize = 10;

const CHAT_INSTRUCTIONS: &str = "You are answering in the chat panel of the Pinel code editor. \
You cannot see the user's project. Reply in text; do not run commands or edit files.";

const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(600);

/// One running `codex app-server` and its JSON-RPC stream.
struct AppServer {
    // Held so `kill_on_drop` ends the process when the server is dropped.
    _child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    next_id: u64,
    /// Notifications read while waiting for a response, replayed by
    /// [`AppServer::next_notification`].
    pending: VecDeque<Value>,
}

impl AppServer {
    async fn start() -> Result<Self, AccountError> {
        let mut child = Command::new(BINARY)
            .arg("app-server")
            .current_dir(working_dir()?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| spawn_error(BINARY, e))?;
        let stdin = child.stdin.take().ok_or_else(|| closed("stdin"))?;
        let stdout = child.stdout.take().ok_or_else(|| closed("stdout"))?;

        let mut server = Self {
            _child: child,
            stdin,
            lines: BufReader::new(stdout).lines(),
            next_id: 0,
            pending: VecDeque::new(),
        };
        server
            .request(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": "pinel",
                        "title": "Pinel",
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                }),
            )
            .await?;
        server.write(&json!({ "method": "initialized" })).await?;
        Ok(server)
    }

    async fn write(&mut self, message: &Value) -> Result<(), AccountError> {
        let mut line = message.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await.map_err(io_error)?;
        self.stdin.flush().await.map_err(io_error)
    }

    /// Reads the next response or notification, answering any server
    /// request (approvals and the like) along the way.
    async fn read(&mut self) -> Result<Value, AccountError> {
        loop {
            let line = self.lines.next_line().await.map_err(io_error)?.ok_or_else(|| {
                AccountError::Process("`codex app-server` exited unexpectedly".to_string())
            })?;
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if message.get("method").is_some() && message.get("id").is_some() {
                self.write(&decline_response(&message)).await?;
                continue;
            }
            return Ok(message);
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, AccountError> {
        self.next_id += 1;
        let id = self.next_id;
        self.write(&json!({ "id": id, "method": method, "params": params })).await?;
        loop {
            let message = self.read().await?;
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                self.pending.push_back(message);
                continue;
            }
            if let Some(error) = message.get("error") {
                let text = error.get("message").and_then(Value::as_str).unwrap_or("request failed");
                return Err(AccountError::Provider(format!("{method}: {text}")));
            }
            return Ok(message.get("result").cloned().unwrap_or(Value::Null));
        }
    }

    async fn next_notification(&mut self) -> Result<Value, AccountError> {
        match self.pending.pop_front() {
            Some(message) => Ok(message),
            None => self.read().await,
        }
    }

    async fn require_chatgpt_account(&mut self) -> Result<(), AccountError> {
        let result = self.request("account/read", json!({})).await?;
        let account: AccountRead = serde_json::from_value(result).map_err(parse_error)?;
        check_account(&account)
    }

    fn thread_settings(model: &str) -> Result<Value, AccountError> {
        Ok(json!({
            "model": model,
            "cwd": working_dir()?,
            "sandbox": "read-only",
            "approvalPolicy": "untrusted",
            "developerInstructions": CHAT_INSTRUCTIONS,
        }))
    }

    async fn start_thread(&mut self, model: &str) -> Result<String, AccountError> {
        let result = self.request("thread/start", Self::thread_settings(model)?).await?;
        result["thread"]["id"].as_str().map(str::to_string).ok_or_else(|| {
            AccountError::Process("`thread/start` returned no thread id".to_string())
        })
    }

    /// Reopens a saved thread. `false` means Codex no longer has it.
    async fn resume_thread(&mut self, thread_id: &str, model: &str) -> Result<bool, AccountError> {
        let mut params = Self::thread_settings(model)?;
        params["threadId"] = json!(thread_id);
        params["excludeTurns"] = json!(true);
        match self.request("thread/resume", params).await {
            Ok(_) => Ok(true),
            Err(AccountError::Provider(_)) => Ok(false),
            Err(other) => Err(other),
        }
    }
}

/// The reply to a server-initiated request. Approvals are declined; any
/// other request gets a JSON-RPC error.
fn decline_response(request: &Value) -> Value {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    match request.get("method").and_then(Value::as_str) {
        Some("item/commandExecution/requestApproval" | "item/fileChange/requestApproval") => {
            json!({ "id": id, "result": { "decision": "decline" } })
        },
        _ => json!({
            "id": id,
            "error": { "code": -32601, "message": "Pinel's chat does not handle this request" }
        }),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountRead {
    account: Option<AccountInfo>,
}

#[derive(Debug, Deserialize)]
struct AccountInfo {
    #[serde(rename = "type")]
    kind: String,
}

fn check_account(read: &AccountRead) -> Result<(), AccountError> {
    match read.account.as_ref().map(|a| a.kind.as_str()) {
        Some("chatgpt") => Ok(()),
        Some(other) => Err(AccountError::NotSubscription(format!(
            "Codex is signed in with {other}, not a ChatGPT account. Use Sign in with ChatGPT to use your plan's limits."
        ))),
        None => Err(AccountError::SignedOut(
            "Codex is signed out. Use Sign in with ChatGPT in Settings → Providers.".to_string(),
        )),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelPage {
    data: Vec<CodexModel>,
    next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CodexModel {
    id: String,
    #[serde(default)]
    hidden: bool,
}

/// Confirms `codex` is signed in with ChatGPT and lists its models.
pub async fn list_models() -> Result<Vec<String>, AccountError> {
    let mut server = AppServer::start().await?;
    server.require_chatgpt_account().await?;

    let mut models = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_MODEL_PAGES {
        let result = server.request("model/list", json!({ "cursor": cursor })).await?;
        let page: ModelPage = serde_json::from_value(result).map_err(parse_error)?;
        models.extend(page.data.into_iter().filter(|m| !m.hidden).map(|m| m.id));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    Ok(models)
}

/// Runs codexs own "Sign in with ChatGPT" flow
pub async fn sign_in() -> Result<(), AccountError> {
    let mut server = AppServer::start().await?;
    let started = server.request("account/login/start", json!({ "type": "chatgpt" })).await?;
    let login_id = started["loginId"].as_str().unwrap_or_default().to_string();
    let Some(auth_url) = started["authUrl"].as_str() else {
        return Err(AccountError::Process(
            "Codex returned no sign-in URL".to_string(),
        ));
    };
    if !crate::browser::open_https_url(auth_url) {
        return Err(AccountError::Process(format!(
            "could not open a browser; visit {auth_url} to sign in"
        )));
    }

    let wait = async {
        loop {
            let message = server.next_notification().await?;
            let params = &message["params"];
            if message["method"] == "account/login/completed"
                && params["loginId"] == login_id.as_str()
            {
                if params["success"] == true {
                    return Ok(());
                }
                let reason = params["error"].as_str().unwrap_or("sign-in did not complete");
                return Err(AccountError::SignedOut(format!(
                    "ChatGPT sign-in failed: {reason}"
                )));
            }
        }
    };
    tokio::time::timeout(SIGN_IN_TIMEOUT, wait).await.map_err(|_| {
        AccountError::SignedOut("Timed out waiting for ChatGPT sign-in.".to_string())
    })?
}

/// Sends one turn, resuming the saved thread when Codex still has it.
pub async fn send(request: &AccountRequest) -> Result<ChatReply, AccountError> {
    let mut server = AppServer::start().await?;
    server.require_chatgpt_account().await?;

    let resumed = match request.session.as_deref() {
        Some(id) if server.resume_thread(id, &request.model).await? => Some(id.to_string()),
        _ => None,
    };
    let (thread_id, prompt) = match resumed {
        Some(id) => (id, request.latest_prompt()),
        None => (
            server.start_thread(&request.model).await?,
            request.transcript_prompt(),
        ),
    };

    let started = server
        .request(
            "turn/start",
            json!({
                "threadId": thread_id,
                "model": request.model,
                "input": [{ "type": "text", "text": prompt }],
            }),
        )
        .await?;
    let turn_id = started["turn"]["id"].as_str().unwrap_or_default().to_string();

    // Codex can post commentary before its answer; the last agent message
    // of the turn is the reply.
    let mut reply = String::new();
    loop {
        let message = server.next_notification().await?;
        let params = &message["params"];
        match message["method"].as_str() {
            Some("item/completed") if params["item"]["type"] == "agentMessage" => {
                if let Some(text) = params["item"]["text"].as_str() {
                    reply = text.to_string();
                }
            },
            Some("turn/completed") if params["turn"]["id"] == turn_id.as_str() => {
                let turn: CompletedTurn =
                    serde_json::from_value(params["turn"].clone()).map_err(parse_error)?;
                return finish_turn(turn, reply, thread_id);
            },
            _ => {},
        }
    }
}

#[derive(Debug, Deserialize)]
struct CompletedTurn {
    status: String,
    error: Option<TurnError>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TurnError {
    message: String,
    codex_error_info: Option<Value>,
}

fn finish_turn(
    turn: CompletedTurn,
    reply: String,
    thread_id: String,
) -> Result<ChatReply, AccountError> {
    match turn.status.as_str() {
        "completed" if !reply.trim().is_empty() => Ok(ChatReply {
            text: reply,
            backend_session: Some(thread_id),
        }),
        "completed" => Err(AccountError::Process(
            "Codex finished without a reply".to_string(),
        )),
        "interrupted" => Err(AccountError::Provider("Codex stopped the turn".to_string())),
        _ => Err(turn.error.map(classify_turn_error).unwrap_or_else(|| {
            AccountError::Provider("Codex could not finish the turn".to_string())
        })),
    }
}

fn classify_turn_error(error: TurnError) -> AccountError {
    match error.codex_error_info.as_ref().and_then(Value::as_str) {
        Some("usageLimitExceeded" | "rateLimitExceeded") => AccountError::UsageLimit(error.message),
        Some("unauthorized") => AccountError::SignedOut(format!(
            "{} Sign in again in Settings → Providers.",
            error.message
        )),
        _ => AccountError::Provider(error.message),
    }
}

fn closed(stream: &str) -> AccountError {
    AccountError::Process(format!("`codex app-server` has no {stream}"))
}

fn io_error(error: std::io::Error) -> AccountError {
    AccountError::Process(format!("lost contact with `codex app-server`: {error}"))
}

fn parse_error(error: serde_json::Error) -> AccountError {
    AccountError::Process(format!("unexpected reply from `codex app-server`: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_account_chatgpt_ok() -> Result<(), Box<dyn std::error::Error>> {
        let read: AccountRead = serde_json::from_str(
            r#"{"account":{"type":"chatgpt","email":null,"planType":"plus"},"requiresOpenaiAuth":true}"#,
        )?;
        assert_eq!(check_account(&read), Ok(()));
        Ok(())
    }

    #[test]
    fn test_check_account_api_key_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
        let read: AccountRead =
            serde_json::from_str(r#"{"account":{"type":"apiKey"},"requiresOpenaiAuth":true}"#)?;
        assert!(matches!(
            check_account(&read),
            Err(AccountError::NotSubscription(_))
        ));
        Ok(())
    }

    #[test]
    fn test_check_account_signed_out() -> Result<(), Box<dyn std::error::Error>> {
        let read: AccountRead =
            serde_json::from_str(r#"{"account":null,"requiresOpenaiAuth":true}"#)?;
        assert!(matches!(
            check_account(&read),
            Err(AccountError::SignedOut(_))
        ));
        Ok(())
    }

    #[test]
    fn test_model_page_parses_hidden_and_cursor() -> Result<(), Box<dyn std::error::Error>> {
        let page: ModelPage = serde_json::from_str(
            r#"{"data":[{"id":"a","hidden":false},{"id":"b","hidden":true}],"nextCursor":null}"#,
        )?;
        let visible: Vec<&str> =
            page.data.iter().filter(|m| !m.hidden).map(|m| m.id.as_str()).collect();
        assert_eq!(visible, vec!["a"]);
        assert!(page.next_cursor.is_none());
        Ok(())
    }

    #[test]
    fn test_decline_response_declines_command_approval() {
        let request =
            json!({"id": 7, "method": "item/commandExecution/requestApproval", "params": {}});
        assert_eq!(
            decline_response(&request),
            json!({"id": 7, "result": {"decision": "decline"}})
        );
    }

    #[test]
    fn test_decline_response_errors_on_unknown_request() {
        let response = decline_response(&json!({"id": "x", "method": "item/tool/call"}));
        assert_eq!(response["id"], "x");
        assert_eq!(response["error"]["code"], -32601);
    }

    fn turn(json: &str) -> Result<CompletedTurn, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn test_finish_turn_completed_returns_thread_id() -> Result<(), Box<dyn std::error::Error>> {
        let reply = finish_turn(
            turn(r#"{"status":"completed"}"#)?,
            "pong".into(),
            "t1".into(),
        )?;
        assert_eq!(reply.text, "pong");
        assert_eq!(reply.backend_session.as_deref(), Some("t1"));
        Ok(())
    }

    #[test]
    fn test_finish_turn_usage_limit() -> Result<(), Box<dyn std::error::Error>> {
        let failed = turn(
            r#"{"status":"failed","error":{"message":"You've hit your limit.","codexErrorInfo":"usageLimitExceeded"}}"#,
        )?;
        assert!(matches!(
            finish_turn(failed, String::new(), "t1".into()),
            Err(AccountError::UsageLimit(_))
        ));
        Ok(())
    }

    #[test]
    fn test_finish_turn_unauthorized_is_signed_out() -> Result<(), Box<dyn std::error::Error>> {
        let failed = turn(
            r#"{"status":"failed","error":{"message":"Token expired.","codexErrorInfo":"unauthorized"}}"#,
        )?;
        assert!(matches!(
            finish_turn(failed, String::new(), "t1".into()),
            Err(AccountError::SignedOut(_))
        ));
        Ok(())
    }

    #[test]
    fn test_finish_turn_completed_without_text_is_error() -> Result<(), Box<dyn std::error::Error>>
    {
        assert!(finish_turn(turn(r#"{"status":"completed"}"#)?, " ".into(), "t1".into()).is_err());
        Ok(())
    }
}
