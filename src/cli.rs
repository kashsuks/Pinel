use std::path::PathBuf;

/// This file is responsible for providing structures
/// for the command line, including `pinel connect`
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "pinel", version, about = "Pinel Editor")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    pub path: Option<PathBuf>,

    /// Opens the editor without restoring or saving the session, so a
    /// throwaway window does not replace the user's saved tabs.
    #[arg(long, hide = true)]
    pub no_session: bool,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    Connect {
        target: String,
        path: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_parse_no_session_flag() {
        let cli = Cli::parse_from(["pinel", "--no-session", "/tmp/file.rs"]);
        assert!(cli.no_session);
        assert_eq!(cli.path, Some(PathBuf::from("/tmp/file.rs")));
    }

    #[test]
    fn test_cli_parse_connect_with_and_without_a_folder() {
        let cli = Cli::parse_from(["pinel", "connect", "me@box", "~/src"]);
        assert!(matches!(
            cli.command,
            Some(Commands::Connect { ref target, path: Some(ref path) })
                if target == "me@box" && path == "~/src"
        ));

        let cli = Cli::parse_from(["pinel", "connect", "devbox"]);
        assert!(matches!(
            cli.command,
            Some(Commands::Connect { path: None, .. })
        ));
    }

    #[test]
    fn test_cli_parse_defaults_to_session() {
        let cli = Cli::parse_from(["pinel", "/tmp/file.rs"]);
        assert!(!cli.no_session);
    }
}
