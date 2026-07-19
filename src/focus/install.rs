//! Install Focus browser extension assets and native messaging host manifests.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub const NM_HOST_NAME: &str = "org.voxelnorth.double_double";
pub const FIREFOX_EXT_ID: &str = "double-double-focus@voxelnorth.org";

/// User-level data dir for extension files.
pub fn focus_data_dir() -> Result<PathBuf> {
    let base = dirs::data_local_dir().context("no local data directory")?;
    Ok(base.join("double-double").join("focus"))
}

pub fn extension_install_dir() -> Result<PathBuf> {
    Ok(focus_data_dir()?.join("extension"))
}

/// Path to the native messaging wrapper script.
pub fn nm_wrapper_path() -> Result<PathBuf> {
    let base = dirs::home_dir().context("no home directory")?;
    Ok(base.join(".local/bin/double-double-nm"))
}

fn double_double_bin() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("double-double"))
}

/// Install wrapper, copy extension, write NM manifests.
/// `chrome_extension_id` optional (32-char chrome id without chrome-extension://).
pub fn install_focus(chrome_extension_id: Option<&str>) -> Result<InstallReport> {
    let mut report = InstallReport::default();

    let bin = double_double_bin();
    let wrapper = nm_wrapper_path()?;
    if let Some(parent) = wrapper.parent() {
        fs::create_dir_all(parent)?;
    }
    let wrapper_body = format!(
        "#!/usr/bin/env bash\nexec \"{}\" native-messaging \"$@\"\n",
        bin.display()
    );
    fs::write(&wrapper, wrapper_body)
        .with_context(|| format!("write {}", wrapper.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&wrapper)?.permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&wrapper, perms)?;
    }
    report.nm_wrapper = Some(wrapper.clone());

    let ext_dst = extension_install_dir()?;
    fs::create_dir_all(&ext_dst)?;
    copy_extension_tree(&ext_dst)?;
    report.extension_dir = Some(ext_dst.clone());

    // Persist chrome id if provided
    let id_path = focus_data_dir()?.join("chrome-extension-id");
    let chrome_id = if let Some(id) = chrome_extension_id {
        let id = id
            .trim()
            .trim_start_matches("chrome-extension://")
            .trim_end_matches('/')
            .to_string();
        fs::write(&id_path, format!("{id}\n"))?;
        Some(id)
    } else if id_path.exists() {
        fs::read_to_string(&id_path)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    report.chrome_extension_id = chrome_id.clone();

    write_firefox_manifest(&wrapper)?;
    report.firefox_manifest = true;

    let chrome_written = write_chromium_manifests(&wrapper, chrome_id.as_deref())?;
    report.chromium_manifests = chrome_written;

    Ok(report)
}

#[derive(Debug, Default)]
pub struct InstallReport {
    pub nm_wrapper: Option<PathBuf>,
    pub extension_dir: Option<PathBuf>,
    pub chrome_extension_id: Option<String>,
    pub firefox_manifest: bool,
    pub chromium_manifests: Vec<PathBuf>,
}

fn write_firefox_manifest(wrapper: &Path) -> Result<()> {
    let home = dirs::home_dir().context("no home")?;
    let dir = home.join(".mozilla/native-messaging-hosts");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{NM_HOST_NAME}.json"));
    let body = serde_json::json!({
        "name": NM_HOST_NAME,
        "description": "Double Double Focus",
        "path": wrapper.to_string_lossy(),
        "type": "stdio",
        "allowed_extensions": [FIREFOX_EXT_ID],
    });
    fs::write(&path, serde_json::to_string_pretty(&body)?)?;
    Ok(())
}

fn write_chromium_manifests(wrapper: &Path, chrome_id: Option<&str>) -> Result<Vec<PathBuf>> {
    let home = dirs::home_dir().context("no home")?;
    let config = dirs::config_dir().unwrap_or_else(|| home.join(".config"));

    let nm_dirs = [
        config.join("google-chrome/NativeMessagingHosts"),
        config.join("chromium/NativeMessagingHosts"),
        config.join("BraveSoftware/Brave-Browser/NativeMessagingHosts"),
        config.join("microsoft-edge/NativeMessagingHosts"),
        // Flatpak Chromium/Chrome sometimes use these
        home.join(".var/app/com.google.Chrome/config/google-chrome/NativeMessagingHosts"),
        home.join(".var/app/org.chromium.Chromium/config/chromium/NativeMessagingHosts"),
        home.join(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
    ];

    let mut origins = Vec::new();
    if let Some(id) = chrome_id {
        origins.push(format!("chrome-extension://{id}/"));
    }

    let mut written = Vec::new();
    for dir in nm_dirs {
        // Always create for common browsers so first-run works after id is set
        if dir
            .parent()
            .map(|p| p.exists())
            .unwrap_or(false)
            || dir.to_string_lossy().contains("google-chrome")
            || dir.to_string_lossy().contains("/chromium/")
        {
            fs::create_dir_all(&dir)?;
            let path = dir.join(format!("{NM_HOST_NAME}.json"));
            let body = serde_json::json!({
                "name": NM_HOST_NAME,
                "description": "Double Double Focus",
                "path": wrapper.to_string_lossy(),
                "type": "stdio",
                "allowed_origins": origins,
            });
            fs::write(&path, serde_json::to_string_pretty(&body)?)?;
            written.push(path);
        }
    }
    Ok(written)
}

/// Copy bundled extension from next to the binary or from source tree.
fn copy_extension_tree(dst: &Path) -> Result<()> {
    // Already populated (e.g. by install.sh) — keep it.
    if dst.join("manifest.json").is_file() && dst.join("background.js").is_file() {
        return Ok(());
    }

    let candidates = extension_source_candidates();
    let src = candidates
        .iter()
        .find(|p| {
            let p = p.as_path();
            p != dst
                && p.join("manifest.json").is_file()
                && p.join("background.js").is_file()
        })
        .cloned()
        .context(
            "could not find extension sources (expected extension/ in the project tree; run from a dev checkout or reinstall)",
        )?;

    copy_dir_recursive(&src, dst)?;
    Ok(())
}

fn extension_source_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    // Dev: workspace
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        v.push(PathBuf::from(manifest_dir).join("extension"));
    }
    // Next to binary / XDG data
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("extension"));
            v.push(dir.join("../share/double-double/focus/extension"));
            v.push(dir.join("../share/double-double/extension"));
        }
    }
    if let Some(data) = dirs::data_local_dir() {
        v.push(data.join("double-double/focus/extension"));
    }
    // Relative to cwd (dev)
    v.push(PathBuf::from("extension"));
    v
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src).with_context(|| format!("read {}", src.display()))? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)
                .with_context(|| format!("copy {} → {}", entry.path().display(), to.display()))?;
        }
    }
    Ok(())
}

pub fn print_install_help(report: &InstallReport) {
    println!("Double Double Focus — browser extension install");
    println!();
    if let Some(dir) = &report.extension_dir {
        println!("Extension files: {}", dir.display());
    }
    if let Some(w) = &report.nm_wrapper {
        println!("Native host:     {}", w.display());
    }
    println!();
    println!("Firefox:");
    println!("  1. about:debugging → This Firefox → Load Temporary Add-on");
    println!("  2. Select manifest.json under the extension folder");
    println!("  (ID: {FIREFOX_EXT_ID})");
    println!();
    println!("Chrome / Chromium / Brave:");
    println!("  1. chrome://extensions → enable Developer mode");
    println!("  2. Load unpacked → select the extension folder");
    println!("  3. Copy the extension ID shown on the card");
    println!("  4. Run:  double-double install-focus --chrome-id=YOUR_ID");
    if report.chrome_extension_id.is_none() {
        println!();
        println!("  (Chrome native messaging is not fully wired until step 4.)");
    } else {
        println!();
        println!(
            "  Chrome extension ID: {}",
            report.chrome_extension_id.as_deref().unwrap_or("")
        );
    }
    println!();
    println!("Then enable Focus in Double Double Preferences and stay caffeinated.");
}
