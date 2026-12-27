#!/usr/bin/env bash
# Undo install.sh: put the screensaver that was set before back, and remove Rusty
# Media. Your settings and pictures (~/.config/rusty-media) are left alone.
set -euo pipefail
bin="$HOME/.local/bin"
hypr="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
conf="${XDG_CONFIG_HOME:-$HOME/.config}/rusty-media"
idle="$hypr/hypridle.conf"
hook="${RUSTY_MEDIA_HOOK:-/usr/local/bin/omarchy-launch-screensaver}"

"$bin/rusty-media" --stop-wallpaper 2>/dev/null || true
if [[ -f "$idle" ]] && grep -q rusty-media-screensaver "$idle"; then
  before="$(cat "$conf/previous-screensaver" 2>/dev/null || true)"
  sed -E -i "s#[^[:space:]]*rusty-media-screensaver#${before:-omarchy-launch-screensaver}#g" "$idle"
  pkill -x hypridle || true
  (setsid hypridle >/dev/null 2>&1 &)
fi
if [[ -f "$hook" ]] && grep -q rusty-media "$hook"; then
  sudo rm "$hook"
  if [[ -e "$hook.before-rusty-media" ]]; then sudo mv "$hook.before-rusty-media" "$hook"; fi
fi
for f in "$hypr/autostart.lua" "$hypr/autostart.conf"; do
  if [[ -f "$f" ]]; then sed -i '/rusty-media wallpaper/d' "$f"; fi
done
rm -f "$bin/rusty-media" "$bin/rusty-media-screensaver" "$conf/previous-screensaver" "$HOME/.local/share/applications/rusty-media.desktop"
echo "Rusty Media removed."
