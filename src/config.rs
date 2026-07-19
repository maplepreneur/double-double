//! Persistent settings under `~/.config/double-double/config.toml`.

use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::{Datelike, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY_BINDING: &str = "<Super><Control>i";
/// Super+Shift+Ctrl+I — open the quick caffeinate menu.
pub const DEFAULT_QUICK_HOTKEY_BINDING: &str = "<Super><Shift><Control>i";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkey: HotkeyConfig,
    pub schedule: ScheduleConfig,
    pub focus: FocusConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: HotkeyConfig::default(),
            schedule: ScheduleConfig::default(),
            focus: FocusConfig::default(),
        }
    }
}

/// Distraction blocking while caffeinated.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FocusConfig {
    /// When true, enforce selected app/website blocks while keep-awake is on.
    pub enabled: bool,
    /// Process / desktop-id match keys (case-insensitive), e.g. `discord`, `steam`.
    pub apps: Vec<String>,
    /// Hostnames to block (no scheme), e.g. `reddit.com`. Subdomains match.
    pub websites: Vec<String>,
}

impl Default for FocusConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            apps: Vec::new(),
            websites: Vec::new(),
        }
    }
}

impl FocusConfig {
    /// Trim lists, normalize website hosts, drop empties.
    pub fn normalize(&mut self) {
        self.apps = self
            .apps
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        // Dedup apps case-insensitively while keeping first casing.
        let mut seen_apps = std::collections::HashSet::new();
        self.apps.retain(|a| seen_apps.insert(a.to_ascii_lowercase()));

        self.websites = self
            .websites
            .iter()
            .filter_map(|s| normalize_website(s))
            .collect();
        let mut seen_sites = std::collections::HashSet::new();
        self.websites
            .retain(|s| seen_sites.insert(s.to_ascii_lowercase()));
    }

    /// True when Focus is configured to do something useful.
    pub fn has_blocks(&self) -> bool {
        !self.apps.is_empty() || !self.websites.is_empty()
    }
}

/// Parse a user-entered website into a bare hostname (lowercase).
pub fn normalize_website(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let mut s = s.to_string();
    // Strip scheme
    if let Some(rest) = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .or_else(|| s.strip_prefix("HTTPS://"))
        .or_else(|| s.strip_prefix("HTTP://"))
    {
        s = rest.to_string();
    }
    // Strip path / query / fragment
    if let Some(idx) = s.find(|c| c == '/' || c == '?' || c == '#') {
        s.truncate(idx);
    }
    // Strip credentials and port for matching host only
    if let Some(at) = s.rfind('@') {
        s = s[at + 1..].to_string();
    }
    if let Some(colon) = s.find(':') {
        // IPv6 in brackets not expected; treat as host:port
        if !s.starts_with('[') {
            s.truncate(colon);
        }
    }
    s = s.trim().trim_end_matches('.').to_ascii_lowercase();
    if s.is_empty() || s == "localhost" {
        return None;
    }
    // Basic sanity: must contain a letter or be multi-label
    if !s.chars().any(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(s)
}

/// Hostname suffix match with label boundary (`reddit.com` matches `www.reddit.com`, not `notreddit.com`).
/// Mirrored in the browser extension; kept here for config tests and future shared use.
#[allow(dead_code)]
pub fn host_matches_blocklist(host: &str, blocked: &[String]) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    for b in blocked {
        let b = b.trim().trim_end_matches('.').to_ascii_lowercase();
        if b.is_empty() {
            continue;
        }
        if host == b || host.ends_with(&format!(".{b}")) {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// When true, install/keep the toggle GNOME custom keybinding on save.
    pub enabled: bool,
    /// GNOME accelerator string, e.g. `<Super><Control>i`.
    pub binding: String,
    /// When true, install the quick-menu keybinding.
    pub quick_enabled: bool,
    /// GNOME accelerator for the quick action popup, e.g. `<Super><Shift><Control>i`.
    pub quick_binding: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            binding: DEFAULT_HOTKEY_BINDING.into(),
            quick_enabled: true,
            quick_binding: DEFAULT_QUICK_HOTKEY_BINDING.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    /// Auto-enable keep-awake during the window below.
    pub enabled: bool,
    /// Local start time `HH:MM` (24h).
    pub start: String,
    /// Local end time `HH:MM` (24h). End may be earlier than start (overnight).
    pub end: String,
    /// Weekdays that the schedule applies to (`mon` … `sun`).
    pub days: Vec<String>,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            start: "09:00".into(),
            end: "17:00".into(),
            days: vec![
                "mon".into(),
                "tue".into(),
                "wed".into(),
                "thu".into(),
                "fri".into(),
            ],
        }
    }
}

impl Config {
    pub fn config_dir() -> Result<PathBuf> {
        let base = dirs::config_dir().context("no config directory")?;
        Ok(base.join("double-double"))
    }

    pub fn config_path() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(&path)
            .with_context(|| format!("read config {}", path.display()))?;
        let cfg: Self = toml::from_str(&raw).context("parse config.toml")?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let mut cfg = self.clone();
        cfg.focus.normalize();
        let dir = Self::config_dir()?;
        fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
        let path = dir.join("config.toml");
        let raw = toml::to_string_pretty(&cfg).context("serialize config")?;
        fs::write(&path, raw).with_context(|| format!("write {}", path.display()))?;
        Ok(())
    }

    pub fn to_toml_string(&self) -> Result<String> {
        let mut cfg = self.clone();
        cfg.focus.normalize();
        toml::to_string_pretty(&cfg).context("serialize config")
    }

    pub fn from_toml_string(raw: &str) -> Result<Self> {
        let mut cfg: Self = toml::from_str(raw).context("parse config toml")?;
        cfg.focus.normalize();
        Ok(cfg)
    }
}

impl ScheduleConfig {
    pub fn parse_time(s: &str) -> Option<NaiveTime> {
        NaiveTime::parse_from_str(s.trim(), "%H:%M")
            .or_else(|_| NaiveTime::parse_from_str(s.trim(), "%H:%M:%S"))
            .ok()
    }

    pub fn start_time(&self) -> Option<NaiveTime> {
        Self::parse_time(&self.start)
    }

    pub fn end_time(&self) -> Option<NaiveTime> {
        Self::parse_time(&self.end)
    }

    pub fn weekday_set(&self) -> Vec<Weekday> {
        self.days
            .iter()
            .filter_map(|d| parse_weekday(d))
            .collect()
    }

    /// Human-readable summary for tray / UI.
    pub fn summary(&self) -> String {
        if !self.enabled {
            return "Schedule: off".into();
        }
        let days = if self.days.is_empty() {
            "no days".into()
        } else if self.days.len() == 7 {
            "every day".into()
        } else if self.days == ["mon", "tue", "wed", "thu", "fri"] {
            "weekdays".into()
        } else if self.days == ["sat", "sun"] {
            "weekends".into()
        } else {
            self.days.join(", ")
        };
        format!("Schedule: {}–{} ({days})", self.start, self.end)
    }
}

pub fn parse_weekday(s: &str) -> Option<Weekday> {
    match s.trim().to_ascii_lowercase().as_str() {
        "mon" | "monday" => Some(Weekday::Mon),
        "tue" | "tues" | "tuesday" => Some(Weekday::Tue),
        "wed" | "wednesday" => Some(Weekday::Wed),
        "thu" | "thur" | "thurs" | "thursday" => Some(Weekday::Thu),
        "fri" | "friday" => Some(Weekday::Fri),
        "sat" | "saturday" => Some(Weekday::Sat),
        "sun" | "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

pub fn weekday_key(d: Weekday) -> &'static str {
    match d {
        Weekday::Mon => "mon",
        Weekday::Tue => "tue",
        Weekday::Wed => "wed",
        Weekday::Thu => "thu",
        Weekday::Fri => "fri",
        Weekday::Sat => "sat",
        Weekday::Sun => "sun",
    }
}

/// True when local now falls inside the configured schedule window.
pub fn schedule_active_now(cfg: &ScheduleConfig) -> bool {
    if !cfg.enabled {
        return false;
    }
    let Some(start) = cfg.start_time() else {
        return false;
    };
    let Some(end) = cfg.end_time() else {
        return false;
    };

    let now = chrono::Local::now();
    let days = cfg.weekday_set();
    if days.is_empty() || !days.contains(&now.weekday()) {
        return false;
    }

    let t = now.time();
    if start <= end {
        // Same-day window: [start, end)
        t >= start && t < end
    } else {
        // Overnight: [start, 24:00) U [00:00, end)
        t >= start || t < end
    }
}

/// Parse durations like `30m`, `1h`, `2h30m`, `90` (minutes).
pub fn parse_duration_minutes(s: &str) -> Result<u64> {
    let s = s.trim().to_ascii_lowercase();
    if s.is_empty() {
        anyhow::bail!("empty duration");
    }

    // Plain number → minutes
    if s.chars().all(|c| c.is_ascii_digit()) {
        let n: u64 = s.parse()?;
        if n == 0 {
            anyhow::bail!("duration must be greater than zero");
        }
        return Ok(n);
    }

    let mut total_mins: u64 = 0;
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else if c == 'h' {
            let hours: u64 = if num.is_empty() {
                0
            } else {
                num.parse().context("hours")?
            };
            total_mins = total_mins.saturating_add(hours.saturating_mul(60));
            num.clear();
        } else if c == 'm' {
            let mins: u64 = if num.is_empty() {
                0
            } else {
                num.parse().context("minutes")?
            };
            total_mins = total_mins.saturating_add(mins);
            num.clear();
        } else if c == ' ' || c == '\t' {
            continue;
        } else {
            anyhow::bail!("invalid duration '{s}' (use e.g. 30m, 1h, 2h)");
        }
    }
    if !num.is_empty() {
        // Trailing digits without unit → minutes
        total_mins = total_mins.saturating_add(num.parse().context("minutes")?);
    }
    if total_mins == 0 {
        anyhow::bail!("duration must be greater than zero");
    }
    Ok(total_mins)
}

pub fn format_remaining(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {s:02}s")
    } else {
        format!("{s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;

    #[test]
    fn duration_parse() {
        assert_eq!(parse_duration_minutes("30m").unwrap(), 30);
        assert_eq!(parse_duration_minutes("1h").unwrap(), 60);
        assert_eq!(parse_duration_minutes("2h30m").unwrap(), 150);
        assert_eq!(parse_duration_minutes("90").unwrap(), 90);
        assert!(parse_duration_minutes("0").is_err());
        assert!(parse_duration_minutes("xyz").is_err());
    }

    #[test]
    fn schedule_same_day_window() {
        let cfg = ScheduleConfig {
            enabled: true,
            start: "09:00".into(),
            end: "17:00".into(),
            days: vec!["mon".into(), "tue".into(), "wed".into(), "thu".into(), "fri".into()],
        };
        let start = cfg.start_time().unwrap();
        let end = cfg.end_time().unwrap();
        assert_eq!(start, NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        assert_eq!(end, NaiveTime::from_hms_opt(17, 0, 0).unwrap());
        assert!(cfg.weekday_set().contains(&Weekday::Mon));
        assert!(!cfg.weekday_set().contains(&Weekday::Sat));
    }

    #[test]
    fn schedule_summary_weekdays() {
        let cfg = ScheduleConfig::default();
        assert_eq!(cfg.summary(), "Schedule: off");
        let mut on = cfg;
        on.enabled = true;
        assert_eq!(on.summary(), "Schedule: 09:00–17:00 (weekdays)");
    }

    #[test]
    fn website_normalize() {
        assert_eq!(
            normalize_website("https://www.Reddit.com/r/all").as_deref(),
            Some("www.reddit.com")
        );
        assert_eq!(normalize_website("youtube.com").as_deref(), Some("youtube.com"));
        assert_eq!(normalize_website("  ").as_deref(), None);
        assert_eq!(normalize_website("http://x.com:443/foo").as_deref(), Some("x.com"));
    }

    #[test]
    fn website_suffix_match() {
        let list = vec!["reddit.com".into(), "youtube.com".into()];
        assert!(host_matches_blocklist("reddit.com", &list));
        assert!(host_matches_blocklist("www.reddit.com", &list));
        assert!(host_matches_blocklist("old.reddit.com", &list));
        assert!(!host_matches_blocklist("notreddit.com", &list));
        assert!(!host_matches_blocklist("reddit.com.evil.com", &list));
        assert!(host_matches_blocklist("m.youtube.com", &list));
    }

    #[test]
    fn focus_default_in_config_roundtrip() {
        let raw = r#"
[hotkey]
enabled = true
binding = "<Super><Control>i"
"#;
        let cfg = Config::from_toml_string(raw).unwrap();
        assert!(!cfg.focus.enabled);
        assert!(cfg.focus.apps.is_empty());
    }
}
