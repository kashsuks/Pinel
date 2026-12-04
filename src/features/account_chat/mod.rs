//! Chat backends that run a provider's official CLI, signed in with the
//! user's own subscription, instead of calling an HTTP API with a key.
//!
//! - [`claude_code`] runs the unmodified `claude` binary in print mode.
//! - [`codex`] talks JSON-RPC to `codex app-server` over stdio.
//!
//! The CLIs own sign-in, token storage and refresh. Pinel never reads their
//! tokens, never writes them to `providers.json`, and never falls back to
//! a paid API when the subscription runs out. Each turn spawns a fresh
//! process with `kill_on_drop`, so aborting the task stops the turn.

pub mod claude_code;
pub mod codex;

use std::fmt;
use std::path::PathBuf;

use super::chat::{ChatMessage, ChatReply, ChatRole};
use super::chat_providers::ProviderApi;

/// Why an account-backed turn, model list or sign-in failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountError {
    /// The CLI binary isn't on `PATH`.
    NotInstalled(&'static str),
    /// The CLI has no usable login.
    SignedOut(String),
    /// The CLI is signed in, but with an API key or cloud account that
    /// would bill per request instead of using the subscription.
    NotSubscription(String),
    /// The subscription's usage or rate limit was hit.
    UsageLimit(String),
    /// The saved session/thread id no longer exists on disk.
    SessionLost,
    /// The backend rejected a request.
    Provider(String),
    /// Spawning, talking to, or parsing output from the CLI failed.
    Process(String),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInstalled(binary) => write!(
                f,
                "`{binary}` was not found on PATH. Install it, sign in, then press Check Again in Settings → Providers."
            ),
            Self::SignedOut(message) | Self::NotSubscription(message) => f.write_str(message),
            Self::UsageLimit(message) => write!(
                f,
                "Subscription limit reached: {message} Pinel does not fall back to paid API requests; wait for the limit to reset or pick another provider."
            ),
            Self::SessionLost => f.write_str("the saved conversation could not be found"),
            Self::Provider(message) | Self::Process(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for AccountError {}

/// One turn to send to an account backend.
#[derive(Debug, Clone)]
pub struct AccountRequest {
    pub model: String,
    /// Backend conversation to resume, from the session's last reply.
    pub session: Option<String>,
    /// The whole conversation, ending with the new user message.
    pub history: Vec<ChatMessage>,
}

impl AccountRequest {
    /// The prompt for a resumed conversation: the backend already has the
    /// earlier turns, so only the newest user message goes out.
    fn latest_prompt(&self) -> String {
        self.history
            .iter()
            .rev()
            .find(|m| m.role == ChatRole::User)
            .map(|m| m.content.clone())
            .unwrap_or_default()
    }

    /// The prompt for a fresh conversation. Earlier messages (from another
    /// model, or a session the backend lost) are inlined as a transcript.
    fn transcript_prompt(&self) -> String {
        transcript_prompt(&self.history)
    }
}

fn transcript_prompt(history: &[ChatMessage]) -> String {
    let Some((latest, earlier)) = history.split_last() else {
        return String::new();
    };
    if earlier.is_empty() {
        return latest.content.clone();
    }

    let mut prompt = String::from("Earlier messages in this conversation:\n\n");
    for message in earlier {
        let speaker = match message.role {
            ChatRole::User => "User",
            ChatRole::Assistant => "Assistant",
        };
        prompt.push_str(speaker);
        prompt.push_str(": ");
        prompt.push_str(&message.content);
        prompt.push_str("\n\n");
    }
    prompt.push_str("Reply to the user's new message:\n\n");
    prompt.push_str(&latest.content);
    prompt
}

/// Directory both CLIs run in. Kept outside any workspace so a turn can't
/// see project files, and stable so saved sessions resume (Claude Code
/// files its sessions by working directory).
fn working_dir() -> Result<PathBuf, AccountError> {
    let dir = crate::config::theme_manager::get_config_dir().join("account-chat");
    std::fs::create_dir_all(&dir)
        .map_err(|e| AccountError::Process(format!("could not create {}: {e}", dir.display())))?;
    Ok(dir)
}

fn spawn_error(binary: &'static str, error: std::io::Error) -> AccountError {
    if error.kind() == std::io::ErrorKind::NotFound {
        AccountError::NotInstalled(binary)
    } else {
        AccountError::Process(format!("could not start `{binary}`: {error}"))
    }
}

/// Checks the account and lists the models an account backend offers.
pub async fn list_models(api: ProviderApi) -> Result<Vec<String>, String> {
    let result = match api {
        ProviderApi::ClaudeCodeAccount => claude_code::list_models().await,
        ProviderApi::CodexAccount => codex::list_models().await,
        ProviderApi::OpenAiCompatible | ProviderApi::Anthropic => {
            return Err("not an account provider".to_string())
        },
    };
    result.map_err(|e| e.to_string())
}

/// Sends one turn to an account backend.
pub async fn send(api: ProviderApi, request: AccountRequest) -> Result<ChatReply, String> {
    let result = match api {
        ProviderApi::ClaudeCodeAccount => claude_code::send(&request).await,
        ProviderApi::CodexAccount => codex::send(&request).await,
        ProviderApi::OpenAiCompatible | ProviderApi::Anthropic => {
            return Err("not an account provider".to_string())
        },
    };
    result.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(history: Vec<ChatMessage>) -> AccountRequest {
        AccountRequest {
            model: "m".to_string(),
            session: None,
            history,
        }
    }

    #[test]
    fn test_transcript_prompt_single_message_is_sent_as_is() {
        let req = request(vec![ChatMessage::user("hello")]);
        assert_eq!(req.transcript_prompt(), "hello");
    }

    #[test]
    fn test_transcript_prompt_inlines_earlier_messages() {
        let req = request(vec![
            ChatMessage::user("my name is Ada"),
            ChatMessage::assistant("hi Ada"),
            ChatMessage::user("what is my name?"),
        ]);
        let prompt = req.transcript_prompt();
        assert!(prompt.contains("User: my name is Ada"));
        assert!(prompt.contains("Assistant: hi Ada"));
        assert!(prompt.ends_with("what is my name?"));
    }

    #[test]
    fn test_transcript_prompt_empty_history() {
        assert_eq!(request(Vec::new()).transcript_prompt(), "");
    }

    #[test]
    fn test_latest_prompt_skips_trailing_assistant_message() {
        let req = request(vec![
            ChatMessage::user("first"),
            ChatMessage::assistant("reply"),
        ]);
        assert_eq!(req.latest_prompt(), "first");
    }

    #[test]
    fn test_spawn_error_not_found_is_not_installed() {
        let error = spawn_error("codex", std::io::Error::from(std::io::ErrorKind::NotFound));
        assert_eq!(error, AccountError::NotInstalled("codex"));
    }

    #[test]
    fn test_display_usage_limit_says_no_api_fallback() {
        let text = AccountError::UsageLimit("try again at 5pm.".to_string()).to_string();
        assert!(text.contains("does not fall back to paid API requests"));
    }
}
