//! StatusNotifierItem tray (red coffee cup).

use ksni::menu::*;
use ksni::{ToolTip, Tray};
use tokio::sync::mpsc;

use crate::config::format_remaining;
use crate::icons;
use crate::ipc::{AwakeMode, Command, Status};

pub struct CupTray {
    pub enabled: bool,
    pub mode: AwakeMode,
    pub remaining_secs: Option<u64>,
    pub schedule_summary: String,
    pub cmd_tx: mpsc::UnboundedSender<Command>,
}

impl CupTray {
    pub fn apply_status(&mut self, status: &Status) {
        self.enabled = status.enabled;
        self.mode = status.mode;
        self.remaining_secs = status.remaining_secs;
        self.schedule_summary = status.schedule_summary.clone();
    }

    fn send_toggle(&self) {
        let (reply, _rx) = tokio::sync::oneshot::channel();
        let _ = self.cmd_tx.send(Command::Toggle { reply });
    }

    fn send_timer(&self, minutes: i64) {
        let (reply, _rx) = tokio::sync::oneshot::channel();
        let _ = self.cmd_tx.send(Command::SetTimer { minutes, reply });
    }

    fn send_preferences(&self) {
        let (reply, _rx) = tokio::sync::oneshot::channel();
        let _ = self.cmd_tx.send(Command::OpenPreferences { reply });
    }

    fn send_quit(&self) {
        let (reply, _rx) = tokio::sync::oneshot::channel();
        let _ = self.cmd_tx.send(Command::Quit { reply });
    }

    fn status_description(&self) -> String {
        match self.mode {
            AwakeMode::Off => "Off — click to keep awake".into(),
            AwakeMode::Manual => "Keeping awake indefinitely".into(),
            AwakeMode::Timer => {
                if let Some(secs) = self.remaining_secs {
                    format!("Keeping awake — {} left", format_remaining(secs))
                } else {
                    "Keeping awake (timer)".into()
                }
            }
            AwakeMode::Schedule => "Keeping awake (schedule)".into(),
        }
    }
}

impl Tray for CupTray {
    fn id(&self) -> String {
        "double-double".into()
    }

    fn title(&self) -> String {
        match self.mode {
            AwakeMode::Off => "Double Double: off".into(),
            AwakeMode::Manual => "Double Double: on".into(),
            AwakeMode::Timer => {
                if let Some(secs) = self.remaining_secs {
                    format!("Double Double: {} left", format_remaining(secs))
                } else {
                    "Double Double: timer".into()
                }
            }
            AwakeMode::Schedule => "Double Double: scheduled".into(),
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        icons::icons_for(self.enabled)
    }

    fn tool_tip(&self) -> ToolTip {
        let description = format!("{}\n{}", self.status_description(), self.schedule_summary);
        ToolTip {
            title: "Double Double".into(),
            description,
            icon_pixmap: icons::icons_for(self.enabled),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send_toggle();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let enabled = self.enabled;

        let timer_items = [
            ("15 minutes", 15_i64),
            ("30 minutes", 30),
            ("1 hour", 60),
            ("2 hours", 120),
            ("4 hours", 240),
        ]
        .into_iter()
        .map(|(label, mins)| {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |this: &mut Self| this.send_timer(mins)),
                ..Default::default()
            }
            .into()
        })
        .chain(std::iter::once(
            StandardItem {
                label: "Indefinitely".into(),
                activate: Box::new(|this: &mut Self| this.send_timer(-1)),
                ..Default::default()
            }
            .into(),
        ))
        .chain(std::iter::once(
            StandardItem {
                label: "Turn off".into(),
                activate: Box::new(|this: &mut Self| this.send_timer(0)),
                ..Default::default()
            }
            .into(),
        ))
        .collect();

        vec![
            CheckmarkItem {
                label: "Keep awake".into(),
                checked: enabled,
                activate: Box::new(|this: &mut Self| this.send_toggle()),
                ..Default::default()
            }
            .into(),
            SubMenu {
                label: "Stay awake for".into(),
                submenu: timer_items,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: self.schedule_summary.clone(),
                enabled: false,
                activate: Box::new(|_this: &mut Self| {}),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Preferences…".into(),
                icon_name: "preferences-system".into(),
                activate: Box::new(|this: &mut Self| this.send_preferences()),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|this: &mut Self| this.send_quit()),
                ..Default::default()
            }
            .into(),
        ]
    }
}
