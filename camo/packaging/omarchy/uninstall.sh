#!/usr/bin/env bash
# Undo install.sh: put Omarchy's own screensaver back and remove Rusty Camo.
# Your settings (~/.config/rusty-camo) and saved images are left alone.
set -euo pipefail
bin="$HOME/.local/bin"
idle="$HOME/.config/hypr/hypridle.conf"
autostart="$HOME/.config/hypr/autostart.conf"

"$bin/rusty-camo" --stop-wallpaper 2>/dev/null || true
if [[ -f "$idle.before-rusty-camo" ]]; then
  mv "$idle.before-rusty-camo" "$idle"
  echo "Restored $idle"
elif [[ -f "$idle" ]]; then
  sed -i "s#$bin/rusty-camo-screensaver#omarchy-launch-screensaver#g" "$idle"
fi
[[ -f "$autostart" ]] && sed -i "\#rusty-camo --wallpaper#d" "$autostart"
rm -f "$bin/rusty-camo" "$bin/rusty-camo-screensaver"
pkill -x hypridle || true
(setsid hypridle >/dev/null 2>&1 &)
echo "Rusty Camo removed."
