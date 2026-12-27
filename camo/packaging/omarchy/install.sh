#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# Install Rusty Camo on Omarchy (Arch Linux + Hyprland).
#
#   ./install.sh                 install the program and use it as the screensaver
#   ./install.sh --wallpaper     ...and also start the motion wallpaper at login
#
# What it does, step by step:
#   1. copies the `rusty-camo` program to ~/.local/bin/
#   2. adds a tiny `rusty-camo-screensaver` launcher next to it
#   3. in ~/.config/hypr/hypridle.conf, swaps Omarchy's screensaver command
#      (omarchy-launch-screensaver) for our launcher - a backup of the file is
#      kept as hypridle.conf.before-rusty-camo
#   4. restarts hypridle so the change takes effect
#   5. (with --wallpaper) adds a line to ~/.config/hypr/autostart.conf
#
# Undo everything with ./uninstall.sh
# ---------------------------------------------------------------------------
set -euo pipefail   # stop on the first error, on unset variables, and in pipes

here="$(cd "$(dirname "$0")" && pwd)"
bin="$HOME/.local/bin"
idle="$HOME/.config/hypr/hypridle.conf"
autostart="$HOME/.config/hypr/autostart.conf"

# The program sits next to this script in a release download, or in target/ when
# built from source.
src=""
for candidate in "$here/rusty-camo" "$here/../../target/release/rusty-camo"; do
  if [[ -x "$candidate" ]]; then src="$candidate"; break; fi
done
if [[ -z "$src" ]]; then
  echo "Could not find the rusty-camo program. Build it with 'cargo build --release' first." >&2
  exit 1
fi

mkdir -p "$bin"
install -m 755 "$src" "$bin/rusty-camo"
cat > "$bin/rusty-camo-screensaver" <<'LAUNCHER'
#!/usr/bin/env bash
# Started by hypridle when the computer has been idle. Does nothing if the
# screensaver is already showing or the screen is locked.
pgrep -x hyprlock >/dev/null && exit 0
pgrep -f "rusty-camo --screensaver" >/dev/null && exit 0
exec "$HOME/.local/bin/rusty-camo" --screensaver
LAUNCHER
chmod 755 "$bin/rusty-camo-screensaver"
echo "Installed $bin/rusty-camo"

if [[ -f "$idle" ]]; then
  if grep -q "rusty-camo-screensaver" "$idle"; then
    echo "hypridle already uses Rusty Camo."
  elif grep -q "omarchy-launch-screensaver" "$idle"; then
    cp "$idle" "$idle.before-rusty-camo"
    sed -i "s#omarchy-launch-screensaver#$bin/rusty-camo-screensaver#g" "$idle"
    echo "hypridle now starts Rusty Camo (backup: $idle.before-rusty-camo)."
  else
    echo "Note: $idle has no omarchy-launch-screensaver line; add an on-timeout listener that runs $bin/rusty-camo-screensaver."
  fi
  # Restart hypridle so it reads the new config.
  pkill -x hypridle || true
  (setsid hypridle >/dev/null 2>&1 &)
else
  echo "Note: $idle not found; is this Omarchy?"
fi

if [[ "${1:-}" == "--wallpaper" ]]; then
  line="exec-once = $bin/rusty-camo --wallpaper"
  touch "$autostart"
  grep -qF "$line" "$autostart" || echo "$line" >> "$autostart"
  echo "The motion wallpaper will start at login. Starting it now..."
  (setsid "$bin/rusty-camo" --wallpaper >/dev/null 2>&1 &)
fi

echo
echo "Done. Open the settings with:  rusty-camo"
echo "Try the screensaver now with:  rusty-camo --screensaver"
