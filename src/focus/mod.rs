//! Focus mode: block apps and websites while caffeinated.

pub mod apps;
pub mod install;
pub mod nm;

use crate::config::FocusConfig;

/// Whether the daemon should enforce Focus blocks right now.
pub fn is_enforcing(focus: &FocusConfig, caffeinated: bool) -> bool {
    focus.enabled && caffeinated && focus.has_blocks()
}

/// Snapshot returned to the browser extension / IPC clients.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusState {
    /// Master switch from config.
    pub focus_enabled: bool,
    /// Currently enforcing (enabled + caffeinated + has blocks).
    pub focus_active: bool,
    pub apps: Vec<String>,
    pub websites: Vec<String>,
}

impl FocusState {
    pub fn from_config(focus: &FocusConfig, caffeinated: bool) -> Self {
        Self {
            focus_enabled: focus.enabled,
            focus_active: is_enforcing(focus, caffeinated),
            apps: focus.apps.clone(),
            websites: focus.websites.clone(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| {
            r#"{"focusEnabled":false,"focusActive":false,"apps":[],"websites":[]}"#.into()
        })
    }
}
