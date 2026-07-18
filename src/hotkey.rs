//! Install / remove GNOME custom keybindings for Double Double.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{bail, Context, Result};

use crate::config::{
    Config, DEFAULT_HOTKEY_BINDING, DEFAULT_QUICK_HOTKEY_BINDING,
};

const TOGGLE_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/double-double/";
const QUICK_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/double-double-quick/";
const LEGACY_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/bean-water/";
const SCHEMA_LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const KEY_LIST: &str = "custom-keybindings";
const TOGGLE_NAME: &str = "Double Double Toggle";
const QUICK_NAME: &str = "Double Double Quick Menu";

fn gsettings(args: &[&str]) -> Result<String> {
    let output = Command::new("gsettings")
        .args(args)
        .output()
        .context("run gsettings")?;
    if !output.status.success() {
        bail!(
            "gsettings {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn parse_path_list(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed == "@as []" || trimmed == "[]" {
        return Vec::new();
    }
    trimmed
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .filter_map(|s| {
            let s = s.trim().trim_matches('\'').trim_matches('"');
            if s.is_empty() {
                None
            } else {
                Some(s.to_string())
            }
        })
        .collect()
}

fn format_path_list(paths: &[String]) -> String {
    if paths.is_empty() {
        return "[]".into();
    }
    let inner = paths
        .iter()
        .map(|p| format!("'{p}'"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("[{inner}]")
}

fn resolve_binary() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        return exe;
    }
    PathBuf::from("double-double")
}

fn ensure_path_listed(path: &str) -> Result<()> {
    let raw = gsettings(&["get", SCHEMA_LIST, KEY_LIST])?;
    let mut paths = parse_path_list(&raw);
    paths.retain(|p| p != LEGACY_BINDING_PATH);
    if !paths.iter().any(|p| p == path) {
        paths.push(path.to_string());
    }
    gsettings(&["set", SCHEMA_LIST, KEY_LIST, &format_path_list(&paths)])?;
    Ok(())
}

fn remove_paths(remove: &[&str]) -> Result<()> {
    let raw = gsettings(&["get", SCHEMA_LIST, KEY_LIST])?;
    let mut paths = parse_path_list(&raw);
    let before = paths.len();
    paths.retain(|p| !remove.iter().any(|r| r == p) && p != LEGACY_BINDING_PATH);
    if paths.len() != before || paths.iter().any(|p| p == LEGACY_BINDING_PATH) {
        // also drop legacy if still present
        paths.retain(|p| p != LEGACY_BINDING_PATH);
        gsettings(&["set", SCHEMA_LIST, KEY_LIST, &format_path_list(&paths)])?;
    }
    for path in remove.iter().chain(std::iter::once(&LEGACY_BINDING_PATH)) {
        let schema =
            format!("org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{path}");
        let _ = gsettings(&["reset", &schema, "name"]);
        let _ = gsettings(&["reset", &schema, "command"]);
        let _ = gsettings(&["reset", &schema, "binding"]);
    }
    Ok(())
}

fn set_binding(path: &str, name: &str, command: &str, binding: &str) -> Result<()> {
    ensure_path_listed(path)?;
    let schema =
        format!("org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{path}");
    gsettings(&["set", &schema, "name", name])?;
    gsettings(&["set", &schema, "command", command])?;
    gsettings(&["set", &schema, "binding", binding])?;
    eprintln!("double-double: hotkey {binding} → `{command}`");
    Ok(())
}

/// Install both hotkeys from config (or defaults).
pub fn install() -> Result<()> {
    let cfg = Config::load().unwrap_or_default();
    apply_from_config(&cfg)
}

/// Apply hotkey settings from config (install or remove each binding).
pub fn apply_from_config(cfg: &Config) -> Result<()> {
    let bin = resolve_binary();
    let toggle_cmd = format!("{} toggle", bin.display());
    let quick_cmd = format!("{} quick", bin.display());

    if cfg.hotkey.enabled {
        let binding = if cfg.hotkey.binding.trim().is_empty() {
            DEFAULT_HOTKEY_BINDING
        } else {
            cfg.hotkey.binding.trim()
        };
        set_binding(TOGGLE_BINDING_PATH, TOGGLE_NAME, &toggle_cmd, binding)?;
    } else {
        remove_paths(&[TOGGLE_BINDING_PATH])?;
        eprintln!("double-double: toggle hotkey disabled");
    }

    if cfg.hotkey.quick_enabled {
        let binding = if cfg.hotkey.quick_binding.trim().is_empty() {
            DEFAULT_QUICK_HOTKEY_BINDING
        } else {
            cfg.hotkey.quick_binding.trim()
        };
        set_binding(QUICK_BINDING_PATH, QUICK_NAME, &quick_cmd, binding)?;
    } else {
        remove_paths(&[QUICK_BINDING_PATH])?;
        eprintln!("double-double: quick-menu hotkey disabled");
    }

    Ok(())
}

/// Remove all Double Double custom keybinding entries.
pub fn uninstall() -> Result<()> {
    remove_paths(&[TOGGLE_BINDING_PATH, QUICK_BINDING_PATH])?;
    eprintln!("double-double: removed hotkey bindings");
    Ok(())
}
