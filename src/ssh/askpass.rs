//! Answers `ssh` password, passphrase and host-key prompts with a native
//! dialog, so they never fall through to a hidden terminal.
//!
//! `ssh` runs the program named in `SSH_ASKPASS` with the prompt as its only
//! argument and reads the reply from its standard output. [`configure`] points
//! that at Pinel's own executable, and [`run_if_requested`] notices it was
//! started that way before anything else in `main` runs.

use std::io::ErrorKind;
use std::process::{Command, Output, Stdio};

use anyhow::{bail, Context, Result};

/// Set on `ssh` so the Pinel process it starts knows to act as the askpass
/// helper instead of opening the editor.
pub const ASKPASS_ENV: &str = "PINEL_ASKPASS";

/// Title shown on every prompt dialog.
const DIALOG_TITLE: &str = "Pinel SSH";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PromptKind {
    /// A password or passphrase: typed text is hidden.
    Secret,
    /// A question answered in plain text, such as accepting a host key.
    Visible,
    /// A yes/no confirmation with nothing to type.
    Confirm,
    /// Information only; nothing to answer.
    Notice,
}

/// Makes `cmd` (an `ssh` invocation) ask for passwords and confirmations
/// through Pinel instead of the terminal.
pub fn configure(cmd: &mut Command) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    cmd.env("SSH_ASKPASS", exe)
        .env("SSH_ASKPASS_REQUIRE", "force")
        .env(ASKPASS_ENV, "1");
}

/// Runs the askpass helper when this process was started by `ssh` for it.
///
/// Returns the exit code to end the process with, or `None` for a normal
/// start of the editor.
pub fn run_if_requested() -> Option<i32> {
    std::env::var_os(ASKPASS_ENV)?;

    let prompt = std::env::args().nth(1).unwrap_or_default();
    let hint = std::env::var("SSH_ASKPASS_PROMPT").ok();
    match answer(&prompt, prompt_kind(&prompt, hint.as_deref())) {
        Ok(Some(reply)) => {
            println!("{reply}");
            Some(0)
        },
        Ok(None) => Some(0),
        Err(error) => {
            eprintln!("pinel: {error:#}");
            Some(1)
        },
    }
}

fn prompt_kind(prompt: &str, hint: Option<&str>) -> PromptKind {
    match hint {
        Some("confirm") => PromptKind::Confirm,
        Some("none") => PromptKind::Notice,
        // OpenSSH asks "(yes/no/[fingerprint])?" for unknown host keys, and
        // older versions "(yes/no)?". Either way the answer is typed text.
        _ if prompt.contains("(yes/no") => PromptKind::Visible,
        _ => PromptKind::Secret,
    }
}

/// Shows the dialog for `prompt` and returns the text to hand back to `ssh`
fn answer(prompt: &str, kind: PromptKind) -> Result<Option<String>> {
    let dialogs = match kind {
        PromptKind::Notice => return Ok(None),
        PromptKind::Confirm => confirm_dialogs(prompt),
        PromptKind::Secret => text_dialogs(prompt, true),
        PromptKind::Visible => text_dialogs(prompt, false),
    };

    let output = run_first_installed(dialogs)?;
    if !output.status.success() {
        bail!("the ssh prompt was cancelled");
    }
    if kind == PromptKind::Confirm {
        return Ok(None);
    }

    let reply = String::from_utf8(output.stdout).context("the dialog's reply was not UTF-8")?;
    Ok(Some(reply.trim_end_matches(['\r', '\n']).to_string()))
}

/// Runs the first dialog program in `dialogs` that is installed and returns
/// its output. Programs that are missing are skipped.
fn run_first_installed(dialogs: Vec<Command>) -> Result<Output> {
    for mut dialog in dialogs {
        let program = dialog.get_program().to_string_lossy().into_owned();
        // ssh owns our stdin; the dialog must not read the reply from it.
        let result = dialog.stdin(Stdio::null()).stderr(Stdio::inherit()).output();
        match result {
            Ok(output) => return Ok(output),
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("could not run {program}")),
        }
    }
    bail!("no dialog program found to show the ssh prompt (install zenity or kdialog)")
}

/// Dialogs that ask for a line of text, hidden when `secret`, in the order
/// they are tried.
fn text_dialogs(prompt: &str, secret: bool) -> Vec<Command> {
    let mut dialogs = Vec::new();

    if cfg!(target_os = "macos") {
        let hidden = if secret {
            " with hidden answer"
        } else {
            ""
        };
        // The prompt is passed as an argument, never spliced into the
        // script, so nothing in it can be run as AppleScript.
        dialogs.push(osascript(
            &[
                "on run argv",
                &format!(
                    "set reply to display dialog (item 1 of argv) default answer \"\"{hidden} \
                 with title \"{DIALOG_TITLE}\" buttons {{\"Cancel\", \"OK\"}} \
                 default button \"OK\" cancel button \"Cancel\""
                ),
                "return text returned of reply",
                "end run",
            ],
            prompt,
        ));
    } else if cfg!(unix) {
        let mut zenity = Command::new("zenity");
        zenity.args(["--entry", "--title", DIALOG_TITLE, "--text", prompt]);
        if secret {
            zenity.arg("--hide-text");
        }
        dialogs.push(zenity);

        let mut kdialog = Command::new("kdialog");
        kdialog.args(["--title", DIALOG_TITLE]);
        kdialog.arg(if secret {
            "--password"
        } else {
            "--inputbox"
        });
        kdialog.arg(prompt);
        dialogs.push(kdialog);
    }

    dialogs
}

/// Dialogs that ask a yes/no question, in the order they are tried.
fn confirm_dialogs(prompt: &str) -> Vec<Command> {
    let mut dialogs = Vec::new();

    if cfg!(target_os = "macos") {
        dialogs.push(osascript(
            &[
                "on run argv",
                &format!(
                    "display dialog (item 1 of argv) with title \"{DIALOG_TITLE}\" \
                 buttons {{\"Cancel\", \"OK\"}} default button \"OK\" cancel button \"Cancel\""
                ),
                "end run",
            ],
            prompt,
        ));
    } else if cfg!(unix) {
        let mut zenity = Command::new("zenity");
        zenity.args(["--question", "--title", DIALOG_TITLE, "--text", prompt]);
        dialogs.push(zenity);

        let mut kdialog = Command::new("kdialog");
        kdialog.args(["--title", DIALOG_TITLE, "--yesno", prompt]);
        dialogs.push(kdialog);
    }

    dialogs
}

/// An `osascript` call running `lines` with `argument` as `item 1 of argv`.
fn osascript(lines: &[&str], argument: &str) -> Command {
    let mut cmd = Command::new("osascript");
    for line in lines {
        cmd.arg("-e").arg(line);
    }
    cmd.arg("--").arg(argument);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn test_prompt_kind_uses_the_ssh_hint_first() {
        assert_eq!(
            prompt_kind("anything", Some("confirm")),
            PromptKind::Confirm
        );
        assert_eq!(prompt_kind("anything", Some("none")), PromptKind::Notice);
    }

    #[test]
    fn test_prompt_kind_host_key_questions_are_visible() {
        let modern = "Are you sure you want to continue connecting (yes/no/[fingerprint])? ";
        let legacy = "Are you sure you want to continue connecting (yes/no)? ";
        assert_eq!(prompt_kind(modern, None), PromptKind::Visible);
        assert_eq!(prompt_kind(legacy, None), PromptKind::Visible);
    }

    #[test]
    fn test_prompt_kind_passwords_are_secret() {
        assert_eq!(
            prompt_kind("user@host's password: ", None),
            PromptKind::Secret
        );
        assert_eq!(
            prompt_kind("Enter passphrase for key '/k': ", Some("")),
            PromptKind::Secret
        );
    }

    #[test]
    fn test_answer_notice_shows_nothing() -> Result<()> {
        assert_eq!(answer("Touch your key", PromptKind::Notice)?, None);
        Ok(())
    }

    #[test]
    fn test_osascript_passes_the_prompt_as_an_argument() {
        let prompt = "pass\" & (do shell script \"id\") & \"";
        let cmd = osascript(&["on run argv", "end run"], prompt);
        let args = args(&cmd);

        assert_eq!(cmd.get_program(), "osascript");
        assert_eq!(args.last().map(String::as_str), Some(prompt));
        assert!(args.iter().filter(|a| a.contains("do shell script")).count() == 1);
    }

    #[cfg(unix)]
    #[test]
    fn test_text_dialogs_keep_the_prompt_as_one_argument() {
        let prompt = "it's $(id) password:";
        for dialog in text_dialogs(prompt, true) {
            assert!(
                args(&dialog).iter().any(|a| a == prompt),
                "{:?} lost the prompt",
                dialog.get_program()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn test_run_first_installed_skips_missing_programs() -> Result<()> {
        let dialogs = vec![
            Command::new("pinel-no-such-dialog-program"),
            Command::new("true"),
        ];
        let output = run_first_installed(dialogs)?;
        assert!(output.status.success());
        Ok(())
    }

    #[test]
    fn test_run_first_installed_fails_when_nothing_is_installed() {
        let dialogs = vec![Command::new("pinel-no-such-dialog-program")];
        assert!(run_first_installed(dialogs).is_err());
    }
}
