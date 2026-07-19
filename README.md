# Double Double

Keep your GNOME session awake — red cup energy for your computer.

| State | Icon | Behaviour |
|-------|------|-----------|
| **On** | Full-colour red cup with white lid | Idle lock/blank and automatic suspend inhibited |
| **Off** | Clear cup outline | Normal power and lock settings |

## Features

- Top-panel tray icon (StatusNotifierItem / AppIndicator)
- **Preferences window** — launch from the app menu or tray → Preferences
- **Timers** — stay awake 15m / 30m / 1h / 2h / 4h (or indefinitely)
- **Schedule** — auto-enable on chosen days between start/end times
- **Hotkeys**
  - **Super+Ctrl+I** — toggle keep-awake
  - **Super+Shift+Ctrl+I** — quick menu (logo, status, countdown, timers; Esc / click away to close)
- **Focus** — optional distraction blocking while caffeinated
  - Block selected desktop apps (terminated if opened)
  - Block selected websites via browser extension → inspirational quote page
- Click the tray icon to toggle keep-awake
- CLI for scripts and keybindings
- Autostart on login (daemon only)
- No root required

## Requirements

- GNOME (tested on Zorin with GNOME Shell 46, Wayland)
- AppIndicator / KStatusNotifierItem support (Zorin includes this by default)
- GTK 4 + libadwaita (for the preferences window)

## Install

```bash
./scripts/install.sh
```

This builds a release binary into `~/.local/bin`, installs icons and desktop files, enables autostart, and registers the hotkey.

Ensure `~/.local/bin` is on your `PATH`, then:

```bash
double-double              # open preferences (starts tray daemon if needed)
double-double daemon       # tray only (also used by autostart)
```

## Usage

```bash
double-double                  # preferences window
double-double preferences      # same
double-double quick            # quick caffeinate popup
double-double daemon           # tray daemon
double-double daemon --on      # daemon, start already awake
double-double toggle           # flip keep-awake (Super+Ctrl+I)
double-double on | off         # indefinite on / off
double-double timer 30m        # stay awake 30 minutes
double-double timer 1h
double-double timer forever
double-double timer off
double-double status           # on/off, mode, remaining time
double-double quit
double-double install-hotkey
double-double uninstall-hotkey
double-double install-focus              # Focus extension + native messaging
double-double install-focus --chrome-id=ID
```

### Quick menu (Super+Shift+Ctrl+I)

Floating popup with:

- Red cup logo (full when caffeinated, outline when decaf)
- Current status (caffeinated / decaf / schedule)
- Live **Decaf in …** countdown when a timer is running
- Timer buttons: 15m · 30m · 1h · 2h · 4h · ∞ Forever · Decaf
- Closes on **Escape** or click away


### Tray menu

- **Keep awake** — toggle indefinite on/off  
- **Stay awake for** — 15m / 30m / 1h / 2h / 4h / indefinitely / turn off  
- Schedule summary (read-only)  
- **Preferences…**  
- **Quit**

### Settings file

`~/.config/double-double/config.toml`

```toml
[hotkey]
enabled = true
binding = "<Super><Control>i"
quick_enabled = true
quick_binding = "<Super><Shift><Control>i"

[schedule]
enabled = false
start = "09:00"
end = "17:00"
days = ["mon", "tue", "wed", "thu", "fri"]

[focus]
enabled = false
apps = ["discord", "steam"]
websites = ["reddit.com", "youtube.com", "twitter.com"]
```

Schedule windows may span midnight (e.g. start `22:00`, end `06:00`). While a **manual** or **timer** mode is active, the schedule will not override it; when a timer ends (or you turn off), schedule can take over again if you are still inside the window.

### Focus mode

When **Focus** is enabled in Preferences **and** keep-awake is on:

| Target | Behaviour |
|--------|-----------|
| **Apps** | Matching processes are sent SIGTERM (then SIGKILL if needed) about once per second |
| **Websites** | The browser extension redirects to a local inspirational page (~100 rotating quotes) |

Focus is **fail-open**: if the daemon or extension is unavailable, browsing works normally. This is not a hard parental lock.

#### Install the browser extension

```bash
double-double install-focus
```

Then:

1. **Firefox** — `about:debugging` → This Firefox → Load Temporary Add-on → select  
   `~/.local/share/double-double/focus/extension/manifest.json`
2. **Chrome / Chromium / Brave** — `chrome://extensions` → Developer mode → Load unpacked → same folder  
   Copy the extension ID, then run:  
   `double-double install-focus --chrome-id=YOUR_ID`

Native messaging host name: `org.voxelnorth.double_double` (wrapper: `~/.local/bin/double-double-nm`).

## How it works

When enabled, Double Double calls GNOME’s session manager:

```
org.gnome.SessionManager.Inhibit
  flags = suspend (4) | idle (8)
```

The inhibitor is held for as long as the chosen mode lasts and is released on quit, timer expiry, schedule end, or disable. Manual lock (**Super+L**) still works.

Global hotkeys are GNOME **custom keybindings** (required on Wayland).

## Development

```bash
cargo run -- preferences
cargo run -- daemon
cargo run -- timer 30m
cargo build --release
```

## License

MIT
