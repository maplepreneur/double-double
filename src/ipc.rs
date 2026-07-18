//! Session-bus control interface for CLI ↔ daemon communication.

use anyhow::{bail, Context, Result};
use tokio::sync::{mpsc, oneshot};
use zbus::{connection::Builder, interface, Connection, proxy};

pub const BUS_NAME: &str = "org.voxelnorth.DoubleDouble";
pub const OBJECT_PATH: &str = "/org/voxelnorth/DoubleDouble";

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

    async fn quit(&self) -> zbus::fdo::Result<()> {
        let (reply, rx) = oneshot::channel();
        self.tx
            .send(Command::Quit { reply })
            .map_err(|_| zbus::fdo::Error::Failed("daemon not accepting commands".into()))?;
        let _ = rx.await;
        Ok(())
    }
}

/// Build a new session connection that owns the well-known name (daemon).
pub async fn connect_as_daemon(
    tx: mpsc::UnboundedSender<Command>,
) -> Result<Connection> {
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
            bail!("double-double daemon is not running (start with `double-double`)");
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

    pub async fn toggle(&self) -> Result<bool> {
        self.proxy.toggle().await.context("Toggle")
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<bool> {
        self.proxy.set_enabled(enabled).await.context("SetEnabled")
    }

    pub async fn get_enabled(&self) -> Result<bool> {
        self.proxy.get_enabled().await.context("GetEnabled")
    }

    pub async fn quit(&self) -> Result<()> {
        self.proxy.quit().await.context("Quit")
    }
}
