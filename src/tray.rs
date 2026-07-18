//! StatusNotifierItem tray (red coffee cup).

use ksni::menu::*;
use ksni::{ToolTip, Tray};
use tokio::sync::mpsc;

use crate::icons;
use crate::ipc::Command;

pub struct CupTray {
    pub enabled: bool,
    pub cmd_tx: mpsc::UnboundedSender<Command>,
}

impl CupTray {
    fn send_toggle(&self) {
        let (reply, _rx) = tokio::sync::oneshot::channel();
        let _ = self.cmd_tx.send(Command::Toggle { reply });
    }

    fn send_quit(&self) {
        let (reply, _rx) = tokio::sync::oneshot::channel();
        let _ = self.cmd_tx.send(Command::Quit { reply });
    }
}

impl Tray for CupTray {
    fn id(&self) -> String {
        "double-double".into()
    }

    fn title(&self) -> String {
        if self.enabled {
            "Double Double: keeping awake".into()
        } else {
            "Double Double: off".into()
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        icons::icons_for(self.enabled)
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Double Double".into(),
            description: if self.enabled {
                "Idle lock and sleep are inhibited. Click to turn off.".into()
            } else {
                "Click to prevent idle lock and sleep.".into()
            },
            icon_pixmap: icons::icons_for(self.enabled),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.send_toggle();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let enabled = self.enabled;
        vec![
            CheckmarkItem {
                label: "Keep awake".into(),
                checked: enabled,
                activate: Box::new(|this: &mut Self| this.send_toggle()),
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
