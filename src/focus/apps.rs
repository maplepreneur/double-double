//! Desktop app discovery and process-level Focus enforcement.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::config::FocusConfig;

/// Hard denylist of process names we never kill.
const PROTECTED: &[&str] = &[
    "double-double",
    "double-double-nm",
    "systemd",
    "init",
    "gnome-shell",
    "gnome-session",
    "gnome-session-b",
    "gdm",
    "gdm-x-session",
    "gdm-wayland-ses",
    "Xorg",
    "Xwayland",
    "pipewire",
    "pipewire-pulse",
    "wireplumber",
    "dbus-daemon",
    "dbus-broker",
    "pulseaudio",
    "ssh-agent",
    "gpg-agent",
    "ibus-daemon",
    "fcitx",
    "fcitx5",
    "kwin_wayland",
    "kwin_x11",
    "plasmashell",
    "Hyprland",
    "sway",
    "weston",
];

#[derive(Debug, Clone)]
#[allow(dead_code)] // Reserved for preferences app-picker UI
pub struct DesktopApp {
    pub id: String,
    pub name: String,
    pub exec_name: String,
}

/// Scan XDG application directories for `.desktop` launchers.
#[allow(dead_code)] // Reserved for preferences app-picker UI
pub fn list_desktop_apps() -> Vec<DesktopApp> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(data) = dirs::data_local_dir() {
        dirs.push(data.join("applications"));
    }
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/share/applications"));
        dirs.push(home.join(".local/share/flatpak/exports/share/applications"));
    }
    dirs.push(PathBuf::from("/usr/share/applications"));
    dirs.push(PathBuf::from("/usr/local/share/applications"));
    dirs.push(PathBuf::from(
        "/var/lib/flatpak/exports/share/applications",
    ));
    if let Ok(xdg) = std::env::var("XDG_DATA_DIRS") {
        for part in xdg.split(':') {
            if !part.is_empty() {
                dirs.push(PathBuf::from(part).join("applications"));
            }
        }
    }

    let mut apps = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(app) = parse_desktop_file(&path) {
                let key = app.id.to_ascii_lowercase();
                if seen.insert(key) {
                    apps.push(app);
                }
            }
        }
    }

    apps.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    apps
}

fn parse_desktop_file(path: &Path) -> Option<DesktopApp> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_desktop_entry = false;
    let mut name: Option<String> = None;
    let mut exec: Option<String> = None;
    let mut no_display = false;
    let mut hidden = false;
    let mut app_type: Option<String> = None;

    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_desktop_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k {
                "Name" if name.is_none() => name = Some(v.to_string()),
                "Exec" if exec.is_none() => exec = Some(v.to_string()),
                "NoDisplay" => no_display = v.eq_ignore_ascii_case("true"),
                "Hidden" => hidden = v.eq_ignore_ascii_case("true"),
                "Type" => app_type = Some(v.to_string()),
                _ => {}
            }
        }
    }

    if no_display || hidden {
        return None;
    }
    if let Some(t) = &app_type {
        if !t.eq_ignore_ascii_case("Application") {
            return None;
        }
    }

    let name = name?;
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let exec_name = exec
        .as_deref()
        .map(exec_basename)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| id.clone());

    Some(DesktopApp {
        id,
        name,
        exec_name,
    })
}

fn exec_basename(exec: &str) -> String {
    // Strip field codes and take first token
    let token = exec
        .split_whitespace()
        .find(|t| !t.starts_with('%'))
        .unwrap_or(exec);
    let token = token.trim_matches('"').trim_matches('\'');
    Path::new(token)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(token)
        .to_string()
}

/// Whether a process name token matches a blocked app key.
pub fn name_matches_block(name: &str, blocked: &[String]) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let name_l = name.to_ascii_lowercase();
    // Strip common suffixes from comm (15 char limit often truncates)
    for key in blocked {
        let k = key.trim().to_ascii_lowercase();
        if k.is_empty() {
            continue;
        }
        if name_l == k {
            return true;
        }
        // Flatpak id style: com.discordapp.Discord
        if k.contains('.') && (name_l == k || name_l.ends_with(&format!(".{k}"))) {
            return true;
        }
        // comm may be truncated to 15 bytes
        if k.starts_with(&name_l) && name_l.len() >= 10 && name.len() == 15 {
            return true;
        }
    }
    false
}

fn is_protected(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    PROTECTED
        .iter()
        .any(|p| n == p.to_ascii_lowercase() || n.starts_with(&format!("{}.", p.to_ascii_lowercase())))
}

struct ProcInfo {
    pid: i32,
    names: Vec<String>,
}

fn collect_procs() -> Vec<ProcInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return out;
    };
    let my_pid = std::process::id() as i32;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let pid: i32 = match name.parse() {
            Ok(p) => p,
            Err(_) => continue,
        };
        if pid == my_pid || pid <= 1 {
            continue;
        }

        let base = entry.path();
        let mut names = Vec::new();

        if let Ok(comm) = fs::read_to_string(base.join("comm")) {
            let c = comm.trim().to_string();
            if !c.is_empty() {
                names.push(c);
            }
        }

        if let Ok(exe) = fs::read_link(base.join("exe")) {
            if let Some(b) = exe.file_name().and_then(|s| s.to_str()) {
                names.push(b.to_string());
            }
        }

        if let Ok(cmdline) = fs::read(base.join("cmdline")) {
            for part in cmdline.split(|b| *b == 0) {
                if part.is_empty() {
                    continue;
                }
                let s = String::from_utf8_lossy(part);
                // Flatpak: .../app/com.foo.Bar/...
                if let Some(idx) = s.find("/app/") {
                    let rest = &s[idx + 5..];
                    let id = rest.split('/').next().unwrap_or("");
                    if !id.is_empty() {
                        names.push(id.to_string());
                    }
                }
                if let Some(b) = Path::new(s.as_ref())
                    .file_name()
                    .and_then(|x| x.to_str())
                {
                    names.push(b.to_string());
                }
            }
        }

        names.sort();
        names.dedup();
        if !names.is_empty() {
            out.push(ProcInfo { pid, names });
        }
    }
    out
}

fn kill_pid(pid: i32, sig: i32) {
    // SAFETY: kill is async-signal-safe; pid comes from /proc scan.
    unsafe {
        libc::kill(pid, sig);
    }
}

fn process_alive(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn notify_blocked(app_label: &str) {
    let _ = Command::new("notify-send")
        .args([
            "--app-name=Double Double",
            "--urgency=normal",
            "Focus is on",
            &format!("{app_label} is blocked while caffeinated"),
        ])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// Scan running processes and terminate those matching the Focus app blocklist.
pub fn enforce_once(focus: &FocusConfig) {
    if focus.apps.is_empty() {
        return;
    }

    for proc in collect_procs() {
        if proc.names.iter().any(|n| is_protected(n)) {
            continue;
        }
        let Some(label) = proc
            .names
            .iter()
            .find(|n| name_matches_block(n, &focus.apps))
            .cloned()
        else {
            continue;
        };

        eprintln!(
            "double-double: focus blocked app '{label}' (pid {})",
            proc.pid
        );
        kill_pid(proc.pid, libc::SIGTERM);
        std::thread::sleep(Duration::from_millis(400));
        if process_alive(proc.pid) {
            kill_pid(proc.pid, libc::SIGKILL);
        }
        notify_blocked(&label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_exact_and_truncation() {
        let blocked = vec!["discord".into(), "com.discordapp.Discord".into()];
        assert!(name_matches_block("discord", &blocked));
        assert!(name_matches_block("Discord", &blocked));
        assert!(name_matches_block("com.discordapp.Discord", &blocked));
        assert!(!name_matches_block("discord-canary-extra", &blocked));
    }

    #[test]
    fn exec_basename_strips_codes() {
        assert_eq!(exec_basename("/usr/bin/foo %U"), "foo");
        assert_eq!(exec_basename("\"/opt/Discord/Discord\""), "Discord");
    }
}
