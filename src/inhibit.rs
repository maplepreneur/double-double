//! GNOME SessionManager idle/suspend inhibit via D-Bus.

use anyhow::{Context, Result};
use zbus::Connection;

/// Inhibit automatic suspend (bit 4) and idle/screensaver/lock (bit 8).
const INHIBIT_SUSPEND: u32 = 4;
const INHIBIT_IDLE: u32 = 8;
const INHIBIT_FLAGS: u32 = INHIBIT_SUSPEND | INHIBIT_IDLE;

const APP_ID: &str = "double-double";
const REASON: &str = "Preventing idle lock and sleep";

/// Holds a GNOME session inhibitor cookie for the lifetime of the connection.
pub struct Inhibitor {
    conn: Connection,
    cookie: Option<u32>,
}

impl Inhibitor {
    pub fn new(conn: Connection) -> Self {
        Self {
            conn,
            cookie: None,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.cookie.is_some()
    }

    pub async fn set_enabled(&mut self, enabled: bool) -> Result<bool> {
        if enabled {
            self.inhibit().await?;
        } else {
            self.uninhibit().await?;
        }
        Ok(self.is_enabled())
    }

    pub async fn toggle(&mut self) -> Result<bool> {
        self.set_enabled(!self.is_enabled()).await
    }

    async fn inhibit(&mut self) -> Result<()> {
        if self.cookie.is_some() {
            return Ok(());
        }

        let cookie = self
            .conn
            .call_method(
                Some("org.gnome.SessionManager"),
                "/org/gnome/SessionManager",
                Some("org.gnome.SessionManager"),
                "Inhibit",
                &(APP_ID, 0u32, REASON, INHIBIT_FLAGS),
            )
            .await
            .context("SessionManager.Inhibit failed")?
            .body()
            .deserialize::<u32>()
            .context("decode Inhibit cookie")?;

        self.cookie = Some(cookie);
        tracing_log(true, cookie);
        Ok(())
    }

    async fn uninhibit(&mut self) -> Result<()> {
        let Some(cookie) = self.cookie.take() else {
            return Ok(());
        };

        self.conn
            .call_method(
                Some("org.gnome.SessionManager"),
                "/org/gnome/SessionManager",
                Some("org.gnome.SessionManager"),
                "Uninhibit",
                &(cookie,),
            )
            .await
            .context("SessionManager.Uninhibit failed")?;

        tracing_log(false, cookie);
        Ok(())
    }
}

impl Drop for Inhibitor {
    fn drop(&mut self) {
        // Best-effort: inhibitor is also released when the D-Bus connection closes.
        if let Some(cookie) = self.cookie.take() {
            let conn = self.conn.clone();
            // Drop runs outside async context; spawn a detached uninhibit if possible.
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = conn
                        .call_method(
                            Some("org.gnome.SessionManager"),
                            "/org/gnome/SessionManager",
                            Some("org.gnome.SessionManager"),
                            "Uninhibit",
                            &(cookie,),
                        )
                        .await;
                });
            }
        }
    }
}

fn tracing_log(enabled: bool, cookie: u32) {
    eprintln!(
        "double-double: {} (cookie={cookie})",
        if enabled {
            "keeping awake"
        } else {
            "idle allowed"
        }
    );
}
