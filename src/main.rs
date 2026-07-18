//! Double Double — keep GNOME from idle-locking / sleeping.

mod app;
mod hotkey;
mod icons;
mod inhibit;
mod ipc;
mod tray;

use anyhow::Result;
use clap::{Parser, Subcommand};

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
    /// Toggle keep-awake mode (default action of the hotkey)
    Toggle,
    /// Enable keep-awake mode
    On,
    /// Disable keep-awake mode
    Off,
    /// Print "on" or "off"
    Status,
    /// Ask the running daemon to quit
    Quit,
    /// Install Super+Ctrl+I custom keybinding
    InstallHotkey,
    /// Remove the Super+Ctrl+I custom keybinding
    UninstallHotkey,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        None => app::run_daemon(None).await,
        Some(Commands::Toggle) => client_toggle().await,
        Some(Commands::On) => client_set(true).await,
        Some(Commands::Off) => client_set(false).await,
        Some(Commands::Status) => client_status().await,
        Some(Commands::Quit) => client_quit().await,
        Some(Commands::InstallHotkey) => {
            hotkey::install()?;
            Ok(())
        }
        Some(Commands::UninstallHotkey) => {
            hotkey::uninstall()?;
            Ok(())
        }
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

async fn client_status() -> Result<()> {
    let client = ipc::Client::connect().await?;
    let on = client.get_enabled().await?;
    println!("{}", if on { "on" } else { "off" });
    Ok(())
}

async fn client_quit() -> Result<()> {
    let client = ipc::Client::connect().await?;
    client.quit().await?;
    println!("quit");
    Ok(())
}
