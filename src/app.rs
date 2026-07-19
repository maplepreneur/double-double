//! Daemon: tray + inhibit + schedule/timer + D-Bus control interface.

use std::path::PathBuf;
use std::process::Command as StdCommand;
use std::time::Duration;

use anyhow::{Context, Result};
use ksni::TrayMethods;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};

use crate::config::{schedule_active_now, Config};
use crate::focus::{self, apps as focus_apps, FocusState};
use crate::hotkey;
use crate::inhibit::Inhibitor;
use crate::ipc::{self, AwakeMode, Command, Status};
use crate::tray::CupTray;

/// Runtime keep-awake source of truth.
#[derive(Debug, Clone)]
enum Mode {
    Off,
    Manual,
    Timer { until: Instant },
    Schedule,
}

impl Mode {
    fn as_awake_mode(&self) -> AwakeMode {
        match self {
            Self::Off => AwakeMode::Off,
            Self::Manual => AwakeMode::Manual,
            Self::Timer { .. } => AwakeMode::Timer,
            Self::Schedule => AwakeMode::Schedule,
        }
    }

    fn is_on(&self) -> bool {
        !matches!(self, Self::Off)
    }

    fn remaining_secs(&self) -> Option<u64> {
        match self {
            Self::Timer { until } => {
                let now = Instant::now();
                if *until > now {
                    Some(until.duration_since(now).as_secs())
                } else {
                    Some(0)
                }
            }
            _ => None,
        }
    }
}

struct DaemonState {
    mode: Mode,
    config: Config,
    /// Last observed schedule-window membership (edge-trigger auto-on).
    in_schedule_window: bool,
}

impl DaemonState {
    fn status(&self) -> Status {
        let focus = self.focus_state();
        Status {
            enabled: self.mode.is_on(),
            mode: self.mode.as_awake_mode(),
            remaining_secs: self.mode.remaining_secs(),
            schedule_summary: self.config.schedule.summary(),
            focus_enabled: focus.focus_enabled,
            focus_active: focus.focus_active,
        }
    }

    fn focus_state(&self) -> FocusState {
        FocusState::from_config(&self.config.focus, self.mode.is_on())
    }

    fn focus_enforcing(&self) -> bool {
        focus::is_enforcing(&self.config.focus, self.mode.is_on())
    }
}

pub async fn run_daemon(start_enabled: Option<bool>) -> Result<()> {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Command>();

    let conn = ipc::connect_as_daemon(cmd_tx.clone())
        .await
        .context("start double-double daemon (already running?)")?;

    let mut inhibitor = Inhibitor::new(conn);
    let mut state = DaemonState {
        mode: Mode::Off,
        config: Config::load().unwrap_or_else(|e| {
            eprintln!("double-double: config load failed ({e:#}); using defaults");
            Config::default()
        }),
        in_schedule_window: false,
    };

    // Keep GNOME hotkey in sync with config on startup.
    if let Err(e) = hotkey::apply_from_config(&state.config) {
        eprintln!("double-double: hotkey apply failed: {e:#}");
    }

    let tray = CupTray {
        enabled: false,
        mode: AwakeMode::Off,
        remaining_secs: None,
        schedule_summary: state.config.schedule.summary(),
        cmd_tx: cmd_tx.clone(),
    };
    let tray_handle = tray.spawn().await.context("spawn tray icon")?;

    if let Some(enabled) = start_enabled {
        if enabled {
            set_mode(
                &mut state,
                &mut inhibitor,
                &tray_handle,
                Mode::Manual,
            )
            .await?;
        }
    } else {
        // Honour schedule immediately on launch.
        tick_schedule(&mut state, &mut inhibitor, &tray_handle).await?;
    }

    eprintln!(
        "double-double: running (tray + schedule/timer; hotkey if installed)"
    );

    let mut tick = tokio::time::interval(Duration::from_secs(15));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // Consume the immediate first tick so we don't double-fire with startup logic.
    tick.tick().await;

    let mut focus_tick = tokio::time::interval(Duration::from_secs(1));
    focus_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    focus_tick.tick().await;

    loop {
        let timer_deadline = match &state.mode {
            Mode::Timer { until } => Some(*until),
            _ => None,
        };

        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(Command::Toggle { reply }) => {
                        let next = if state.mode.is_on() {
                            Mode::Off
                        } else {
                            Mode::Manual
                        };
                        if let Err(e) = set_mode(
                            &mut state,
                            &mut inhibitor,
                            &tray_handle,
                            next,
                        )
                        .await
                        {
                            eprintln!("double-double: toggle failed: {e:#}");
                        }
                        let _ = reply.send(state.mode.is_on());
                    }
                    Some(Command::Set { enabled, reply }) => {
                        let next = if enabled { Mode::Manual } else { Mode::Off };
                        if let Err(e) = set_mode(
                            &mut state,
                            &mut inhibitor,
                            &tray_handle,
                            next,
                        )
                        .await
                        {
                            eprintln!("double-double: set failed: {e:#}");
                        }
                        let _ = reply.send(state.mode.is_on());
                    }
                    Some(Command::Get { reply }) => {
                        let _ = reply.send(state.mode.is_on());
                    }
                    Some(Command::SetTimer { minutes, reply }) => {
                        let next = if minutes == 0 {
                            Mode::Off
                        } else if minutes < 0 {
                            Mode::Manual
                        } else {
                            Mode::Timer {
                                until: Instant::now()
                                    + Duration::from_secs((minutes as u64).saturating_mul(60)),
                            }
                        };
                        if let Err(e) = set_mode(
                            &mut state,
                            &mut inhibitor,
                            &tray_handle,
                            next,
                        )
                        .await
                        {
                            eprintln!("double-double: set timer failed: {e:#}");
                        }
                        // If turning off while still inside schedule window, re-apply schedule.
                        if minutes == 0 {
                            if let Err(e) =
                                tick_schedule(&mut state, &mut inhibitor, &tray_handle).await
                            {
                                eprintln!("double-double: schedule tick failed: {e:#}");
                            }
                        }
                        let _ = reply.send(state.status());
                    }
                    Some(Command::GetStatus { reply }) => {
                        let _ = reply.send(state.status());
                    }
                    Some(Command::GetFocusState { reply }) => {
                        let _ = reply.send(state.focus_state());
                    }
                    Some(Command::GetConfig { reply }) => {
                        let raw = state
                            .config
                            .to_toml_string()
                            .unwrap_or_else(|_| String::new());
                        let _ = reply.send(raw);
                    }
                    Some(Command::SetConfig { toml, reply }) => {
                        match apply_config_toml(&mut state, &toml) {
                            Ok(()) => {
                                sync_tray(&tray_handle, &state.status()).await;
                                // Treat config save as a new edge so enabling a
                                // schedule mid-window can activate immediately.
                                state.in_schedule_window = false;
                                if let Err(e) =
                                    tick_schedule(&mut state, &mut inhibitor, &tray_handle).await
                                {
                                    eprintln!("double-double: schedule tick failed: {e:#}");
                                }
                                let _ = reply.send(Ok(()));
                            }
                            Err(e) => {
                                let _ = reply.send(Err(e.to_string()));
                            }
                        }
                    }
                    Some(Command::OpenPreferences { reply }) => {
                        if let Err(e) = spawn_preferences() {
                            eprintln!("double-double: open preferences failed: {e:#}");
                        }
                        let _ = reply.send(());
                    }
                    Some(Command::Quit { reply }) => {
                        let _ = inhibitor.set_enabled(false).await;
                        state.mode = Mode::Off;
                        let _ = reply.send(());
                        // Let the D-Bus reply flush before tearing down the connection.
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        break;
                    }
                    None => break,
                }
            }
            _ = async {
                if let Some(until) = timer_deadline {
                    tokio::time::sleep_until(until).await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                eprintln!("double-double: timer expired");
                if let Err(e) = set_mode(
                    &mut state,
                    &mut inhibitor,
                    &tray_handle,
                    Mode::Off,
                )
                .await
                {
                    eprintln!("double-double: timer off failed: {e:#}");
                }
                // Fall back to schedule if the window is still active.
                if let Err(e) = tick_schedule(&mut state, &mut inhibitor, &tray_handle).await {
                    eprintln!("double-double: schedule tick failed: {e:#}");
                }
            }
            _ = tick.tick() => {
                // Refresh timer countdown in the tray tooltip / title.
                if matches!(state.mode, Mode::Timer { .. }) {
                    if state.mode.remaining_secs() == Some(0) {
                        // Safety net if sleep_until raced.
                        let _ = set_mode(
                            &mut state,
                            &mut inhibitor,
                            &tray_handle,
                            Mode::Off,
                        )
                        .await;
                    } else {
                        sync_tray(&tray_handle, &state.status()).await;
                    }
                }
                if let Err(e) = tick_schedule(&mut state, &mut inhibitor, &tray_handle).await {
                    eprintln!("double-double: schedule tick failed: {e:#}");
                }
            }
            _ = focus_tick.tick() => {
                if state.focus_enforcing() {
                    let focus = state.config.focus.clone();
                    // /proc scan + kill is blocking; keep the async loop snappy.
                    let _ = tokio::task::spawn_blocking(move || {
                        focus_apps::enforce_once(&focus);
                    })
                    .await;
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

fn apply_config_toml(state: &mut DaemonState, raw: &str) -> Result<()> {
    let cfg = Config::from_toml_string(raw)?;
    // Validate schedule times if enabled.
    if cfg.schedule.enabled {
        if cfg.schedule.start_time().is_none() {
            anyhow::bail!("invalid schedule start time (use HH:MM)");
        }
        if cfg.schedule.end_time().is_none() {
            anyhow::bail!("invalid schedule end time (use HH:MM)");
        }
    }
    cfg.save()?;
    if let Err(e) = hotkey::apply_from_config(&cfg) {
        eprintln!("double-double: hotkey apply failed: {e:#}");
    }
    state.config = cfg;
    Ok(())
}

async fn set_mode(
    state: &mut DaemonState,
    inhibitor: &mut Inhibitor,
    tray_handle: &ksni::Handle<CupTray>,
    mode: Mode,
) -> Result<()> {
    let want_on = mode.is_on();
    inhibitor.set_enabled(want_on).await?;
    state.mode = mode;
    sync_tray(tray_handle, &state.status()).await;
    Ok(())
}

/// Auto-enable when *entering* a schedule window; auto-disable when leaving
/// Schedule mode. Manual off mid-window stays off until the next entry edge
/// (so the user is not fighting the scheduler every 15s).
async fn tick_schedule(
    state: &mut DaemonState,
    inhibitor: &mut Inhibitor,
    tray_handle: &ksni::Handle<CupTray>,
) -> Result<()> {
    let active = schedule_active_now(&state.config.schedule);
    let entered = active && !state.in_schedule_window;
    state.in_schedule_window = active;

    match &state.mode {
        Mode::Off if entered => {
            set_mode(state, inhibitor, tray_handle, Mode::Schedule).await?;
        }
        Mode::Schedule if !active => {
            set_mode(state, inhibitor, tray_handle, Mode::Off).await?;
        }
        Mode::Schedule if active => {
            sync_tray(tray_handle, &state.status()).await;
        }
        _ => {
            // Manual / Timer: leave alone.
        }
    }
    Ok(())
}

async fn sync_tray(tray_handle: &ksni::Handle<CupTray>, status: &Status) {
    let status = status.clone();
    let _ = tray_handle
        .update(move |tray: &mut CupTray| {
            tray.apply_status(&status);
        })
        .await;
}

/// Resolve the on-disk double-double binary for spawning helper UIs.
///
/// Prefer a path that still exists. After `install` overwrites the binary while the
/// daemon is still running, `/proc/self/exe` often points at a deleted inode and
/// spawning that path fails or re-runs the old build.
fn resolve_binary() -> PathBuf {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        let cleaned = PathBuf::from(
            exe.to_string_lossy()
                .trim_end_matches(" (deleted)")
                .to_string(),
        );
        candidates.push(cleaned);
        candidates.push(exe);
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local/bin/double-double"));
    }
    candidates.push(PathBuf::from("/usr/local/bin/double-double"));
    candidates.push(PathBuf::from("/usr/bin/double-double"));
    candidates.push(PathBuf::from("double-double"));

    for path in candidates {
        if path.as_os_str().is_empty() {
            continue;
        }
        // Relative name → hope PATH works at spawn time.
        if path.components().count() == 1 {
            return path;
        }
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from("double-double")
}

fn spawn_preferences() -> Result<()> {
    let bin = resolve_binary();
    let child = StdCommand::new(&bin)
        .arg("preferences")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        // Leave stderr attached so spawn/UI failures show up in journal/daemon logs.
        .spawn()
        .with_context(|| format!("spawn {} preferences", bin.display()))?;
    eprintln!(
        "double-double: opened preferences via {} (pid {})",
        bin.display(),
        child.id()
    );
    Ok(())
}

/// Ensure a daemon is running (for preferences / client helpers).
pub async fn ensure_daemon() -> Result<()> {
    if ipc::Client::try_connect().await.is_some() {
        return Ok(());
    }
    let bin = resolve_binary();
    StdCommand::new(&bin)
        .arg("daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .with_context(|| format!("spawn {} daemon", bin.display()))?;

    // Wait for the bus name to appear.
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if ipc::Client::try_connect().await.is_some() {
            return Ok(());
        }
    }
    anyhow::bail!("timed out waiting for double-double daemon to start");
}
