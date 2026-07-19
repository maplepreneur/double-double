//! Session-bus control interface for CLI ↔ daemon communication.

use anyhow::{bail, Context, Result};
use tokio::sync::{mpsc, oneshot};
use zbus::{connection::Builder, interface, Connection, proxy};

use crate::config::Config;
use crate::focus::FocusState;

pub const BUS_NAME: &str = "org.voxelnorth.DoubleDouble";
pub const OBJECT_PATH: &str = "/org/voxelnorth/DoubleDouble";

/// How keep-awake is currently held (for UI / status).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AwakeMode {
    Off,
    Manual,
    Timer,
    Schedule,
}

impl AwakeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Manual => "manual",
            Self::Timer => "timer",
            Self::Schedule => "schedule",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "manual" => Self::Manual,
            "timer" => Self::Timer,
            "schedule" => Self::Schedule,
            _ => Self::Off,
        }
    }
}

/// Snapshot returned to clients.
#[derive(Debug, Clone)]
pub struct Status {
    pub enabled: bool,
    pub mode: AwakeMode,
    /// Seconds remaining for a timer; `None` if not in timer mode.
    pub remaining_secs: Option<u64>,
    pub schedule_summary: String,
    /// Focus master switch from config.
    pub focus_enabled: bool,
    /// Focus currently enforcing (caffeinated + enabled + has blocks).
    pub focus_active: bool,
}

/// Commands the daemon main loop processes.
pub enum Command {
    Toggle {
        reply: oneshot::Sender<bool>,
    },
    Set {
        enabled: bool,
        reply: oneshot::Sender<bool>,
    },
    Get {
        reply: oneshot::Sender<bool>,
    },
    /// `minutes == 0` → off; `minutes < 0` → indefinite (manual); else timed.
    SetTimer {
        minutes: i64,
        reply: oneshot::Sender<Status>,
    },
    GetStatus {
        reply: oneshot::Sender<Status>,
    },
    GetFocusState {
        reply: oneshot::Sender<FocusState>,
    },
    GetConfig {
        reply: oneshot::Sender<String>,
    },
    SetConfig {
        toml: String,
        reply: oneshot::Sender<Result<(), String>>,
    },
    OpenPreferences {
        reply: oneshot::Sender<()>,
    },
    Quit {
        reply: oneshot::Sender<()>,
    },
}

struct DoubleDoubleService {
    tx: mpsc::UnboundedSender<Command>,
}

#[interface(name = "org.voxelnorth.DoubleDouble1")]
impl DoubleDoubleService {
    async fn toggle(&self) -> zbus::fdo::Result<bool> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Toggle { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        rx.await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))
    }

    async fn set_enabled(&self, enabled: bool) -> zbus::fdo::Result<bool> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Set { enabled, reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        rx.await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))
    }

    async fn get_enabled(&self) -> zbus::fdo::Result<bool> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Get { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        rx.await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))
    }

    /// minutes: 0=off, negative=indefinite, positive=timer minutes.
    async fn set_timer(&self, minutes: i64) -> zbus::fdo::Result<(bool, String, i64, String)> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::SetTimer { minutes, reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        let status = rx
            .await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))?;
        Ok(status_to_tuple(status))
    }

    async fn get_status(&self) -> zbus::fdo::Result<(bool, String, i64, String)> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::GetStatus { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        let status = rx
            .await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))?;
        Ok(status_to_tuple(status))
    }

    /// JSON FocusState for the browser extension native messaging host.
    async fn get_focus_state(&self) -> zbus::fdo::Result<String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::GetFocusState { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        let state = rx
            .await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))?;
        Ok(state.to_json())
    }

    async fn get_config(&self) -> zbus::fdo::Result<String> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::GetConfig { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        rx.await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))
    }

    async fn set_config(&self, toml: &str) -> zbus::fdo::Result<()> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::SetConfig {
                toml: toml.to_string(),
                reply,
            })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        rx.await
            .map_err(|_| zbus::fdo::Error::Failed("daemon dropped reply".into()))?
            .map_err(zbus::fdo::Error::Failed)
    }

    async fn open_preferences(&self) -> zbus::fdo::Result<()> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::OpenPreferences { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        let _ = rx.await;
        Ok(())
    }

    async fn quit(&self) -> zbus::fdo::Result<()> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Quit { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        let _ = rx.await;
        Ok(())
    }
}

fn status_to_tuple(s: Status) -> (bool, String, i64, String) {
    let remaining = s.remaining_secs.map(|v| v as i64).unwrap_or(-1);
    (
        s.enabled,
        s.mode.as_str().to_string(),
        remaining,
        s.schedule_summary,
    )
}

fn status_from_tuple(t: (bool, String, i64, String)) -> Status {
    Status {
        enabled: t.0,
        mode: AwakeMode::from_str(&t.1),
        remaining_secs: if t.2 < 0 { None } else { Some(t.2 as u64) },
        schedule_summary: t.3,
        focus_enabled: false,
        focus_active: false,
    }
}

/// Build a new session connection that owns the well-known name (daemon).
pub async fn connect_as_daemon(tx: mpsc::UnboundedSender<Command>) -> Result<Connection> {
    let conn = Builder::session()?
        .name(BUS_NAME)?
        .serve_at(OBJECT_PATH, DoubleDoubleService { tx })?
        .build()
        .await
        .context("claim session bus name for double-double daemon")?;
    Ok(conn)
}

#[proxy(
    default_service = "org.voxelnorth.DoubleDouble",
    default_path = "/org/voxelnorth/DoubleDouble",
    interface = "org.voxelnorth.DoubleDouble1"
)]
trait DoubleDouble {
    async fn toggle(&self) -> zbus::Result<bool>;
    async fn set_enabled(&self, enabled: bool) -> zbus::Result<bool>;
    async fn get_enabled(&self) -> zbus::Result<bool>;
    async fn set_timer(&self, minutes: i64) -> zbus::Result<(bool, String, i64, String)>;
    async fn get_status(&self) -> zbus::Result<(bool, String, i64, String)>;
    async fn get_focus_state(&self) -> zbus::Result<String>;
    async fn get_config(&self) -> zbus::Result<String>;
    async fn set_config(&self, toml: &str) -> zbus::Result<()>;
    async fn open_preferences(&self) -> zbus::Result<()>;
    async fn quit(&self) -> zbus::Result<()>;
}

/// Client that keeps the session connection alive for the duration of calls.
pub struct Client {
    proxy: DoubleDoubleProxy<'static>,
    _conn: Connection,
}

impl Client {
    pub async fn connect() -> Result<Self> {
        let conn = Connection::session()
            .await
            .context("connect to session bus")?;

        let dbus = zbus::fdo::DBusProxy::new(&conn).await?;
        let has_owner = dbus
            .name_has_owner(
                zbus::names::BusName::try_from(BUS_NAME)
                    .map_err(|e| anyhow::anyhow!("bus name: {e}"))?
                    .into(),
            )
            .await
            .unwrap_or(false);
        if !has_owner {
            bail!("double-double daemon is not running (start with `double-double daemon`)");
        }

        let proxy = DoubleDoubleProxy::new(&conn).await?;
        let proxy: DoubleDoubleProxy<'static> = unsafe {
            // SAFETY: `_conn` is stored in the same struct and outlives all proxy use.
            std::mem::transmute(proxy)
        };

        Ok(Self {
            proxy,
            _conn: conn,
        })
    }

    pub async fn try_connect() -> Option<Self> {
        Self::connect().await.ok()
    }

    pub async fn toggle(&self) -> Result<bool> {
        self.proxy.toggle().await.context("Toggle")
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<bool> {
        self.proxy.set_enabled(enabled).await.context("SetEnabled")
    }

    pub async fn set_timer(&self, minutes: i64) -> Result<Status> {
        let t = self.proxy.set_timer(minutes).await.context("SetTimer")?;
        Ok(status_from_tuple(t))
    }

    pub async fn get_status(&self) -> Result<Status> {
        let t = self.proxy.get_status().await.context("GetStatus")?;
        let mut status = status_from_tuple(t);
        // Enrich with focus fields (separate method keeps legacy status tuple stable).
        if let Ok(raw) = self.proxy.get_focus_state().await {
            if let Ok(fs) = serde_json::from_str::<FocusState>(&raw) {
                status.focus_enabled = fs.focus_enabled;
                status.focus_active = fs.focus_active;
            }
        }
        Ok(status)
    }

    pub async fn get_focus_state(&self) -> Result<FocusState> {
        let raw = self
            .proxy
            .get_focus_state()
            .await
            .context("GetFocusState")?;
        serde_json::from_str(&raw).context("parse FocusState JSON")
    }

    pub async fn get_config(&self) -> Result<Config> {
        let raw = self.proxy.get_config().await.context("GetConfig")?;
        Config::from_toml_string(&raw)
    }

    pub async fn set_config(&self, cfg: &Config) -> Result<()> {
        let raw = cfg.to_toml_string()?;
        self.proxy.set_config(&raw).await.context("SetConfig")
    }

    pub async fn quit(&self) -> Result<()> {
        self.proxy.quit().await.context("Quit")
    }
}
