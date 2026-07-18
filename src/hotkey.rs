//! Install / remove the GNOME custom keybinding Super+Ctrl+I.

use std::path::PathBuf;
use std::process::Command;

use anyhow::{bail, Context, Result};

const BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/double-double/";
const LEGACY_BINDING_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/bean-water/";
const SCHEMA_LIST: &str = "org.gnome.settings-daemon.plugins.media-keys";
const KEY_LIST: &str = "custom-keybindings";
const BINDING: &str = "<Super><Control>i";
const NAME: &str = "Double Double Toggle";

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

/// Idempotently register Super+Ctrl+I → `double-double toggle`.
pub fn install() -> Result<()> {
    let bin = resolve_binary();
    let command = format!("{} toggle", bin.display());

    let raw = gsettings(&["get", SCHEMA_LIST, KEY_LIST])?;
    let mut paths = parse_path_list(&raw);

    // Drop legacy bean-water binding if present.
    paths.retain(|p| p != LEGACY_BINDING_PATH);

    if !paths.iter().any(|p| p == BINDING_PATH) {
        paths.push(BINDING_PATH.to_string());
    }
    gsettings(&["set", SCHEMA_LIST, KEY_LIST, &format_path_list(&paths)])?;

    let schema = format!(
        "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{BINDING_PATH}"
    );
    gsettings(&["set", &schema, "name", NAME])?;
    gsettings(&["set", &schema, "command", &command])?;
    gsettings(&["set", &schema, "binding", BINDING])?;

    eprintln!("double-double: hotkey {BINDING} → `{command}`");
    Ok(())
}

/// Remove our custom keybinding entry if present.
pub fn uninstall() -> Result<()> {
    let raw = gsettings(&["get", SCHEMA_LIST, KEY_LIST])?;
    let mut paths = parse_path_list(&raw);
    let before = paths.len();
    paths.retain(|p| p != BINDING_PATH && p != LEGACY_BINDING_PATH);
    if paths.len() != before {
        gsettings(&["set", SCHEMA_LIST, KEY_LIST, &format_path_list(&paths)])?;
        eprintln!("double-double: removed hotkey binding");
    } else {
        eprintln!("double-double: hotkey was not installed");
    }

    for path in [BINDING_PATH, LEGACY_BINDING_PATH] {
        let schema = format!(
            "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:{path}"
        );
        let _ = gsettings(&["reset", &schema, "name"]);
        let _ = gsettings(&["reset", &schema, "command"]);
        let _ = gsettings(&["reset", &schema, "binding"]);
    }
    Ok(())
}
