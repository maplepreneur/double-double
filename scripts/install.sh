#!/usr/bin/env bash
# Install Double Double for the current user on GNOME / Zorin.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"
ICON_DIR="$PREFIX/share/icons/hicolor"
AUTOSTART_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"

echo "==> Stopping any old instances"
"$BIN_DIR/double-double" quit 2>/dev/null || true
"$BIN_DIR/bean-water" quit 2>/dev/null || true
busctl --user call org.voxelnorth.DoubleDouble /org/voxelnorth/DoubleDouble org.voxelnorth.DoubleDouble1 Quit 2>/dev/null || true
busctl --user call org.voxelnorth.BeanWater /org/voxelnorth/BeanWater org.voxelnorth.BeanWater1 Quit 2>/dev/null || true
sleep 0.2

echo "==> Building release binary"
cargo build --release --manifest-path "$ROOT/Cargo.toml"

echo "==> Installing binary to $BIN_DIR"
mkdir -p "$BIN_DIR"
install -m 755 "$ROOT/target/release/double-double" "$BIN_DIR/double-double"
# Remove legacy binary if present
rm -f "$BIN_DIR/bean-water"

echo "==> Installing icons (red cup)"
for size in 16 22 32 64 128; do
  dir="$ICON_DIR/${size}x${size}/apps"
  mkdir -p "$dir"
  install -m 644 "$ROOT/assets/cup-on-${size}.png" "$dir/double-double.png"
  install -m 644 "$ROOT/assets/cup-off-${size}.png" "$dir/double-double-off.png"
  # Clean legacy bean icons
  rm -f "$dir/bean-water.png" "$dir/bean-water-off.png"
done
mkdir -p "$ICON_DIR/scalable/apps"
install -m 644 "$ROOT/assets/cup-on.svg" "$ICON_DIR/scalable/apps/double-double.svg"
install -m 644 "$ROOT/assets/cup-off.svg" "$ICON_DIR/scalable/apps/double-double-off.svg"
rm -f "$ICON_DIR/scalable/apps/bean-water.svg" "$ICON_DIR/scalable/apps/bean-water-off.svg"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$ICON_DIR" 2>/dev/null || true
fi

echo "==> Installing desktop entry"
mkdir -p "$APP_DIR"
sed "s|^Exec=double-double|Exec=$BIN_DIR/double-double|" \
  "$ROOT/resources/double-double.desktop" > "$APP_DIR/double-double.desktop"
chmod 644 "$APP_DIR/double-double.desktop"
rm -f "$APP_DIR/bean-water.desktop"

echo "==> Installing autostart entry"
mkdir -p "$AUTOSTART_DIR"
sed "s|^Exec=double-double|Exec=$BIN_DIR/double-double|" \
  "$ROOT/resources/double-double-autostart.desktop" > "$AUTOSTART_DIR/double-double.desktop"
chmod 644 "$AUTOSTART_DIR/double-double.desktop"
rm -f "$AUTOSTART_DIR/bean-water.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APP_DIR" 2>/dev/null || true
fi

echo "==> Installing hotkeys (toggle + quick menu)"
"$BIN_DIR/double-double" install-hotkey

echo ""
echo "Double Double installed."
echo "  Binary:    $BIN_DIR/double-double"
echo "  App menu:  Double Double (pin to dash if you like)"
echo "  Autostart: $AUTOSTART_DIR/double-double.desktop"
echo "  Hotkeys:   Super+Ctrl+I       toggle keep-awake"
echo "             Super+Shift+Ctrl+I quick menu"
echo "  Icon:      Red cup (full when on, outline when off)"
echo ""
echo "Start tray:     double-double daemon"
echo "Preferences:    double-double"
echo "Quick menu:     double-double quick"
echo "  (ensure $BIN_DIR is on your PATH)"
