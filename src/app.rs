//! Daemon: tray + inhibit + D-Bus control interface.

use anyhow::{Context, Result};
use ksni::TrayMethods;
use tokio::sync::mpsc;

use crate::inhibit::Inhibitor;
use crate::ipc::{self, Command};
use crate::tray::CupTray;

pub async fn run_daemon(start_enabled: Option<bool>) -> Result<()> {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Command>();

    let conn = ipc::connect_as_daemon(cmd_tx.clone())
        .await
        .context("start double-double daemon (already running?)")?;

    let mut inhibitor = Inhibitor::new(conn);

    let tray = CupTray {
        enabled: false,
        cmd_tx: cmd_tx.clone(),
    };
    let tray_handle = tray.spawn().await.context("spawn tray icon")?;

    if let Some(enabled) = start_enabled {
        apply_state(&mut inhibitor, &tray_handle, enabled).await?;
    }

    eprintln!("double-double: running (tray + Super+Ctrl+I toggle if hotkey installed)");

    loop {
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(Command::Toggle { reply }) => {
                        let enabled = match inhibitor.toggle().await {
                            Ok(e) => e,
                            Err(e) => {
                                eprintln!("double-double: toggle failed: {e:#}");
                                inhibitor.is_enabled()
                            }
                        };
                        sync_tray(&tray_handle, enabled).await;
                        let _ = reply.send(enabled);
                    }
                    Some(Command::Set { enabled, reply }) => {
                        let enabled = match inhibitor.set_enabled(enabled).await {
                            Ok(e) => e,
                            Err(e) => {
                                eprintln!("double-double: set failed: {e:#}");
                                inhibitor.is_enabled()
                            }
                        };
                        sync_tray(&tray_handle, enabled).await;
                        let _ = reply.send(enabled);
                    }
                    Some(Command::Get { reply }) => {
                        let _ = reply.send(inhibitor.is_enabled());
                    }
                    Some(Command::Quit { reply }) => {
                        let _ = inhibitor.set_enabled(false).await;
                        let _ = reply.send(());
                        break;
                    }
                    None => break,
                }
            }
            _ = tokio::signal::ctrl_c() => {
                eprintln!("double-double: shutting down");
                let _ = inhibitor.set_enabled(false).await;
                break;
            }
        }
    }

    Ok(())
}

async fn apply_state(
    inhibitor: &mut Inhibitor,
    tray_handle: &ksni::Handle<CupTray>,
    enabled: bool,
) -> Result<()> {
    inhibitor.set_enabled(enabled).await?;
    sync_tray(tray_handle, enabled).await;
    Ok(())
}

async fn sync_tray(tray_handle: &ksni::Handle<CupTray>, enabled: bool) {
    let _ = tray_handle
        .update(|tray: &mut CupTray| {
            tray.enabled = enabled;
        })
        .await;
}
