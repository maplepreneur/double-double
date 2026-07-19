//! Double Double — keep GNOME from idle-locking / sleeping.

mod app;
mod config;
mod focus;
mod hotkey;
mod icons;
mod inhibit;
mod ipc;
mod prefs;
mod quick;
mod tray;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::config::{format_remaining, parse_duration_minutes};

#[derive(Parser, Debug)]
#[command(
    name = "double-double",
    about = "Double Double: prevent GNOME idle lock and sleep",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the tray daemon only (used by autostart)
    Daemon {
        /// Start with keep-awake already on
        #[arg(long)]
        on: bool,
    },
    /// Open the preferences window (starts daemon if needed)
    Preferences,
    /// Open the quick caffeinate popup (Super+Shift+Ctrl+I)
    Quick,
    /// Toggle keep-awake mode (default action of the hotkey)
    Toggle,
    /// Enable keep-awake mode indefinitely
    On,
    /// Disable keep-awake mode
    Off,
    /// Stay awake for a duration (e.g. 30m, 1h, 2h)
    Timer {
        /// Duration like 15m, 30m, 1h, 2h; or "off" / "forever"
        duration: String,
    },
    /// Print status (on/off, mode, remaining)
    Status,
    /// Ask the running daemon to quit
    Quit,
    /// Install the configured hotkey (default Super+Ctrl+I)
    InstallHotkey,
    /// Remove the Double Double custom keybinding
    UninstallHotkey,
    /// Native messaging host for the Focus browser extension (stdio; browser-invoked)
    NativeMessaging,
    /// Install Focus extension assets and native messaging host manifests
    InstallFocus {
        /// Chrome/Chromium extension ID after loading unpacked (optional)
        #[arg(long = "chrome-id")]
        chrome_id: Option<String>,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        // GTK UIs use their own short-lived Tokio runtimes — no process-wide runtime first.
        None | Some(Commands::Preferences) => prefs::run(),
        Some(Commands::Quick) => quick::run(),
        Some(Commands::InstallHotkey) => {
            hotkey::install()?;
            Ok(())
        }
        Some(Commands::UninstallHotkey) => {
            hotkey::uninstall()?;
            Ok(())
        }
        Some(Commands::InstallFocus { chrome_id }) => {
            let report = focus::install::install_focus(chrome_id.as_deref())?;
            focus::install::print_install_help(&report);
            Ok(())
        }
        Some(Commands::NativeMessaging) => {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            rt.block_on(focus::nm::run())
        }
        Some(cmd) => {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            rt.block_on(async_main(cmd))
        }
    }
}

async fn async_main(cmd: Commands) -> Result<()> {
    match cmd {
        Commands::Daemon { on } => app::run_daemon(if on { Some(true) } else { None }).await,
        Commands::Toggle => client_toggle().await,
        Commands::On => client_set(true).await,
        Commands::Off => client_set(false).await,
        Commands::Timer { duration } => client_timer(&duration).await,
        Commands::Status => client_status().await,
        Commands::Quit => client_quit().await,
        // Handled in main()
        Commands::Preferences
        | Commands::Quick
        | Commands::InstallHotkey
        | Commands::UninstallHotkey
        | Commands::NativeMessaging
        | Commands::InstallFocus { .. } => unreachable!(),
    }
}

async fn client_toggle() -> Result<()> {
    match ipc::Client::connect().await {
        Ok(client) => {
            let on = client.toggle().await?;
            println!("{}", if on { "on" } else { "off" });
            Ok(())
        }
        Err(_) => {
            eprintln!("double-double: starting daemon with keep-awake on");
            app::run_daemon(Some(true)).await
        }
    }
}

async fn client_set(enabled: bool) -> Result<()> {
    match ipc::Client::connect().await {
        Ok(client) => {
            let on = client.set_enabled(enabled).await?;
            println!("{}", if on { "on" } else { "off" });
            Ok(())
        }
        Err(_) if enabled => {
            eprintln!("double-double: starting daemon with keep-awake on");
            app::run_daemon(Some(true)).await
        }
        Err(e) => Err(e),
    }
}

async fn client_timer(duration: &str) -> Result<()> {
    let minutes: i64 = match duration.trim().to_ascii_lowercase().as_str() {
        "off" | "0" | "disable" | "stop" => 0,
        "forever" | "indefinite" | "indefinitely" | "on" | "∞" | "inf" => -1,
        other => parse_duration_minutes(other)? as i64,
    };

    app::ensure_daemon().await?;
    let client = ipc::Client::connect().await?;
    let status = client.set_timer(minutes).await?;
    print_status(&status);
    Ok(())
}

async fn client_status() -> Result<()> {
    let client = ipc::Client::connect().await?;
    let status = client.get_status().await?;
    print_status(&status);
    Ok(())
}

fn print_status(status: &ipc::Status) {
    let mode = status.mode.as_str();
    let on = if status.enabled { "on" } else { "off" };
    match status.remaining_secs {
        Some(secs) => println!(
            "{on} mode={mode} remaining={} ({})",
            format_remaining(secs),
            status.schedule_summary
        ),
        None => println!("{on} mode={mode} ({})", status.schedule_summary),
    }
}

async fn client_quit() -> Result<()> {
    let client = ipc::Client::connect().await?;
    client.quit().await?;
    println!("quit");
    Ok(())
}
