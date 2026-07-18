# Double Double

Keep your GNOME session awake — red cup energy for your computer.

| State | Icon | Behaviour |
|-------|------|-----------|
| **On** | Full-colour red cup with white lid | Idle lock/blank and automatic suspend inhibited |
| **Off** | Clear cup outline | Normal power and lock settings |

## Features

- Top-panel tray icon (StatusNotifierItem / AppIndicator)
- Click the icon or use **Super+Ctrl+I** to toggle
- CLI: `toggle`, `on`, `off`, `status`, `quit`
- Autostart on login
- Pinable `.desktop` launcher for the app menu / dash
- No root required

## Requirements

- GNOME (tested on Zorin with GNOME Shell 46, Wayland)
- AppIndicator / KStatusNotifierItem support (Zorin includes this by default)

## Install

```bash
./scripts/install.sh
```

This builds a release binary into `~/.local/bin`, installs icons and desktop files, enables autostart, and registers the **Super+Ctrl+I** hotkey.

Ensure `~/.local/bin` is on your `PATH`, then:

```bash
double-double
```

## Usage

```bash
double-double              # start tray daemon
double-double toggle       # flip keep-awake (hotkey runs this)
double-double on | off
double-double status       # prints on/off
double-double quit
double-double install-hotkey
double-double uninstall-hotkey
```

Tray menu: **Keep awake** (checkmark) · **Quit**

## How it works

When enabled, Double Double calls GNOME’s session manager:

```
org.gnome.SessionManager.Inhibit
  flags = suspend (4) | idle (8)
```

The inhibitor is held for as long as the daemon runs and is released on quit or disable. Manual lock (**Super+L**) still works.

The global hotkey is a GNOME **custom keybinding** (required on Wayland).

## Development

```bash
cargo run
cargo run -- toggle
cargo build --release
```

## License

MIT
