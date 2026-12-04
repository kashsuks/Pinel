//! Chat through the official Claude Code CLI, signed in with the user's own
//! Claude subscription.
//!
//! Each turn runs `claude -p --output-format json`, with the prompt on
//! stdin and `--resume <session>` after the first turn. Built-in tools and
//! MCP servers are switched off, so a turn can only produce text. Sign-in
//! stays in the CLI (`claude auth login`).

use std::process::Stdio;

use serde::Deserialize;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use super::{spawn_error, working_dir, AccountError, AccountRequest};
use crate::features::chat::ChatReply;

const BINARY: &str = "claude";

/// Aliases the CLI resolves to the newest model in each family, so the list
/// stays current without an API key to query `/v1/models` with.
const MODELS: &[&str] = &["opus", "sonnet", "haiku"];

/// Variables that would make `claude` bill an API key or a cloud account
/// instead of the signed-in subscription.
const BILLING_OVERRIDES: &[&str] = &[
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
];

fn command() -> Result<Command, AccountError> {
    let mut command = Command::new(BINARY);
    for var in BILLING_OVERRIDES {
        command.env_remove(var);
    }
    command.current_dir(working_dir()?).kill_on_drop(true);
    Ok(command)
}

/// The fields Pinel reads from `claude auth status --json`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AuthStatus {
    #[serde(default)]
    logged_in: bool,
    #[serde(default)]
    auth_method: String,
    #[serde(default)]
    api_provider: String,
}

fn check_auth_status(status: &AuthStatus) -> Result<(), AccountError> {
    if !status.logged_in {
        return Err(AccountError::SignedOut(
            "Claude Code is signed out. Run `claude auth login` in a terminal, then press Check Again."
                .to_string(),
        ));
    }
    if status.auth_method != "claude.ai" || status.api_provider != "firstParty" {
        return Err(AccountError::NotSubscription(format!(
            "Claude Code is signed in with {} ({}), which bills per request. Run `claude auth login --claudeai` to use your Claude subscription.",
            status.auth_method, status.api_provider
        )));
    }
    Ok(())
}

async fn check_auth() -> Result<(), AccountError> {
    let output = command()?
        .args(["auth", "status", "--json"])
        .output()
        .await
        .map_err(|e| spawn_error(BINARY, e))?;
    let status: AuthStatus = serde_json::from_slice(&output.stdout).map_err(|_| {
        AccountError::Process(first_line(
            &String::from_utf8_lossy(&output.stderr),
            "`claude auth status` printed something unexpected",
        ))
    })?;
    check_auth_status(&status)
}

/// Confirms `claude` is installed and signed in with a Claude subscription,
/// then returns the model aliases it accepts.
pub async fn list_models() -> Result<Vec<String>, AccountError> {
    check_auth().await?;
    Ok(MODELS.iter().map(|m| m.to_string()).collect())
}

/// Sends one turn, resuming the saved session when there is one. A session
/// Claude Code no longer has is replaced by a fresh one seeded with the
/// transcript.
pub async fn send(request: &AccountRequest) -> Result<ChatReply, AccountError> {
    check_auth().await?;
    if let Some(session) = request.session.as_deref() {
        match run_turn(&request.model, Some(session), &request.latest_prompt()).await {
            Err(AccountError::SessionLost) => {},
            other => return other,
        }
    }
    run_turn(&request.model, None, &request.transcript_prompt()).await
}

async fn run_turn(
    model: &str,
    session: Option<&str>,
    prompt: &str,
) -> Result<ChatReply, AccountError> {
    let mut command = command()?;
    command.args([
        "-p",
        "--output-format",
        "json",
        "--model",
        model,
        "--tools",
        "",
        "--strict-mcp-config",
    ]);
    if let Some(session) = session {
        command.args(["--resume", session]);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_error(BINARY, e))?;

    // The prompt goes over stdin to dodge argv length limits; dropping the
    // handle closes it, which starts the turn.
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(prompt.as_bytes())
            .await
            .map_err(|e| AccountError::Process(format!("could not write to `claude`: {e}")))?;
    }

    let output = child
        .wait_with_output()
        .await
        .map_err(|e| AccountError::Process(format!("`claude` did not finish: {e}")))?;
    parse_result(&output.stdout, &String::from_utf8_lossy(&output.stderr))
}

/// The fields Pinel reads from `claude -p --output-format json`.
#[derive(Debug, Deserialize)]
struct PrintResult {
    #[serde(default)]
    is_error: bool,
    #[serde(default)]
    result: String,
    session_id: Option<String>,
    api_error_status: Option<u16>,
}

fn parse_result(stdout: &[u8], stderr: &str) -> Result<ChatReply, AccountError> {
    let Ok(parsed) = serde_json::from_slice::<PrintResult>(stdout) else {
        if stderr.contains("No conversation found") {
            return Err(AccountError::SessionLost);
        }
        return Err(AccountError::Process(first_line(
            stderr,
            "Claude Code exited without a reply",
        )));
    };

    if parsed.is_error {
        return Err(match parsed.api_error_status {
            Some(429) => AccountError::UsageLimit(parsed.result),
            Some(401 | 403) => AccountError::SignedOut(format!(
                "{} Run `claude auth login` in a terminal, then press Check Again.",
                parsed.result
            )),
            _ => AccountError::Provider(parsed.result),
        });
    }
    if parsed.result.trim().is_empty() {
        return Err(AccountError::Process(
            "Claude Code returned an empty reply".to_string(),
        ));
    }
    Ok(ChatReply {
        text: parsed.result,
        backend_session: parsed.session_id,
    })
}

fn first_line(text: &str, fallback: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(json: &str) -> Result<AuthStatus, serde_json::Error> {
        serde_json::from_str(json)
    }

    #[test]
    fn test_check_auth_status_subscription_ok() -> Result<(), Box<dyn std::error::Error>> {
        let s = status(r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}"#)?;
        assert_eq!(check_auth_status(&s), Ok(()));
        Ok(())
    }

    #[test]
    fn test_check_auth_status_signed_out() -> Result<(), Box<dyn std::error::Error>> {
        let s = status(r#"{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}"#)?;
        assert!(matches!(
            check_auth_status(&s),
            Err(AccountError::SignedOut(_))
        ));
        Ok(())
    }

    #[test]
    fn test_check_auth_status_console_login_is_rejected() -> Result<(), Box<dyn std::error::Error>>
    {
        let s = status(r#"{"loggedIn":true,"authMethod":"console","apiProvider":"firstParty"}"#)?;
        assert!(matches!(
            check_auth_status(&s),
            Err(AccountError::NotSubscription(_))
        ));
        Ok(())
    }

    #[test]
    fn test_check_auth_status_bedrock_is_rejected() -> Result<(), Box<dyn std::error::Error>> {
        let s = status(r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"bedrock"}"#)?;
        assert!(matches!(
            check_auth_status(&s),
            Err(AccountError::NotSubscription(_))
        ));
        Ok(())
    }

    #[test]
    fn test_parse_result_success_keeps_session_id() -> Result<(), Box<dyn std::error::Error>> {
        let out = br#"{"type":"result","subtype":"success","is_error":false,"result":"pong","session_id":"abc"}"#;
        let reply = parse_result(out, "")?;
        assert_eq!(reply.text, "pong");
        assert_eq!(reply.backend_session.as_deref(), Some("abc"));
        Ok(())
    }

    #[test]
    fn test_parse_result_429_is_usage_limit() {
        let out = br#"{"is_error":true,"result":"limit reached","api_error_status":429}"#;
        assert!(matches!(
            parse_result(out, ""),
            Err(AccountError::UsageLimit(_))
        ));
    }

    #[test]
    fn test_parse_result_unknown_model_is_provider_error() {
        let out = br#"{"is_error":true,"result":"There's an issue with the selected model","api_error_status":404}"#;
        assert!(matches!(
            parse_result(out, ""),
            Err(AccountError::Provider(_))
        ));
    }

    #[test]
    fn test_parse_result_missing_session_is_session_lost() {
        let stderr = "No conversation found with session ID: 0000";
        assert_eq!(parse_result(b"", stderr), Err(AccountError::SessionLost));
    }

    #[test]
    fn test_parse_result_garbage_reports_stderr() {
        assert_eq!(
            parse_result(b"", "\n  boom\n"),
            Err(AccountError::Process("boom".to_string()))
        );
    }

    #[test]
    fn test_parse_result_empty_reply_is_error() {
        let out = br#"{"is_error":false,"result":"  ","session_id":"abc"}"#;
        assert!(matches!(
            parse_result(out, ""),
            Err(AccountError::Process(_))
        ));
    }
}
