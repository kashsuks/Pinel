use std::path::PathBuf;

/// This file is responsible for starting up the process
/// and defining as well as starting up the cli tool
/// for ssh connection
use clap::Parser;
use iced::window;

mod app;
mod autocomplete;
mod autostart;
mod browser;
mod cli;
mod config;
mod discord_rpc;
mod features;
mod fs_util;
mod lsp_setup;
mod message;
mod scripting;
mod ssh;
mod subscriptions;
mod theme;
mod ui;
mod vfs;
mod wakatime;

const FIRA_CODE_BOLD: &[u8] = include_bytes!("assets/fonts/FiraCode-Bold.ttf");
const FIRA_CODE_REGULAR: &[u8] = include_bytes!("assets/fonts/FiraCode-Regular.ttf");
const FIRA_CODE_MEDIUM: &[u8] = include_bytes!("assets/fonts/FiraCode-Medium.ttf");
const SF_PRO: &[u8] = include_bytes!("assets/fonts/SF-Pro.ttf");

fn main() -> iced::Result {
    // ssh starts this same executable to show password prompts
    if let Some(code) = ssh::askpass::run_if_requested() {
        std::process::exit(code);
    }

    let cli = cli::Cli::parse();

    match cli.command {
        Some(cli::Commands::Connect { target, path }) => {
            let remote = app::StartupRemote {
                target,
                folder: path.map(PathBuf::from),
            };
            run_gui(None, false, Some(remote))
        },
        None => run_gui(cli.path, !cli.no_session, None),
    }
}

fn run_gui(
    startup_path: Option<PathBuf>,
    persist_session: bool,
    startup_remote: Option<app::StartupRemote>,
) -> iced::Result {
    // `pinel .` passes a relative path, and language servers only attach to
    // absolute ones. If the working directory is unreadable, keep it as given.
    let startup_path = startup_path.map(|path| match std::env::current_dir() {
        Ok(cwd) => fs_util::absolute_path(&path, &cwd),
        Err(_) => path,
    });

    lsp_setup::ensure_lsp_paths();
    iced_code_editor::ensure_rust_analyzer_config();

    let icon_data = include_bytes!("assets/icon.png"); // when an icon is created, set it to src/assets/icon.png
    let icon = window::icon::from_file_data(icon_data, None).expect("Failed to load icon.");
    let prefs = config::preferences::load_preferences();
    let window_width = prefs.window_width.max(640.0);
    let window_height = prefs.window_height.max(480.0);

    iced::application(
        move || {
            app::App::new_with_path(
                startup_path.clone(),
                persist_session,
                startup_remote.clone(),
            )
        },
        app::App::update,
        app::App::view,
    )
    .title(app::App::title)
    .scale_factor(app::App::ui_scale)
    .theme(app::App::iced_theme)
    .subscription(|app| app.subscription())
    .font(FIRA_CODE_BOLD)
    .font(FIRA_CODE_REGULAR)
    .font(FIRA_CODE_MEDIUM)
    .font(SF_PRO)
    .font(ui::codicon::FONT_BYTES)
    .default_font(iced::Font {
        family: iced::font::Family::Name("SF Pro"),
        weight: iced::font::Weight::Medium,
        ..iced::Font::DEFAULT
    })
    .window_size((window_width, window_height))
    .window(window::Settings {
        size: [window_width, window_height].into(),
        icon: Some(icon),
        exit_on_close_request: false,
        platform_specific: platform_window_settings(),
        ..Default::default()
    })
    .run()
}

/// Matches the window to the `pinel.desktop` entry that install.sh creates,
/// so launchers and docks group it under Pinel's icon.
#[cfg(target_os = "linux")]
fn platform_window_settings() -> window::settings::PlatformSpecific {
    window::settings::PlatformSpecific {
        application_id: "pinel".to_owned(),
        ..Default::default()
    }
}

#[cfg(not(target_os = "linux"))]
fn platform_window_settings() -> window::settings::PlatformSpecific {
    window::settings::PlatformSpecific::default()
}
