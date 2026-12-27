#!/usr/bin/env bash
# Install Rusty Media on Omarchy (Arch Linux + Hyprland) as your screensaver.
#
#   ./install.sh               install it and make it the screensaver
#   ./install.sh --wallpaper   ...and also play it as the wallpaper from login
#
# It copies the program to ~/.local/bin and adds it to the app launcher. Then it
# takes the place of the screensaver that's set now:
#   * if ~/.config/hypr/hypridle.conf names one, that line is changed;
#   * otherwise (Omarchy 4) a launcher goes in /usr/local/bin, ahead of Omarchy's
#     own. That is the only step that asks for your password.
# ./uninstall.sh puts back what was there before.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
bin="$HOME/.local/bin"
launcher="$bin/rusty-media-screensaver"
hypr="${XDG_CONFIG_HOME:-$HOME/.config}/hypr"
conf="${XDG_CONFIG_HOME:-$HOME/.config}/rusty-media"
idle="$hypr/hypridle.conf"
hook="${RUSTY_MEDIA_HOOK:-/usr/local/bin/omarchy-launch-screensaver}"

src=""
for f in "$here/rusty-media" "$here/../../target/release/rusty-media"; do
  if [[ -x "$f" ]]; then src="$f"; break; fi
done
if [[ -z "$src" ]]; then
  echo "The rusty-media program isn't next to this script. Download it again, or build it with: cargo build --release" >&2
  exit 1
fi

mkdir -p "$bin" "$conf" "$HOME/.local/share/applications"
install -m 755 "$src" "$bin/rusty-media"
cat > "$launcher" <<'LAUNCHER'
#!/usr/bin/env bash
# rusty-media: starts the screensaver, as Omarchy's own launcher does.
pidof hyprlock >/dev/null && exit 0
pgrep -f org.omarchy.screensaver >/dev/null && exit 0
# Omarchy's menu can switch screensavers off; "force" starts one anyway.
if [[ "${1:-}" != force ]] && command -v omarchy-toggle-enabled >/dev/null && omarchy-toggle-enabled screensaver-off; then
  exit 1
fi
# Omarchy's window rules and lock look for this name.
exec "$HOME/.local/bin/rusty-media" --screensaver --app-id org.omarchy.screensaver
LAUNCHER
chmod 755 "$launcher"
cat > "$HOME/.local/share/applications/rusty-media.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Rusty Media
Comment=Screensaver from your own pictures and videos
Exec=$bin/rusty-media
Icon=preferences-desktop-screensaver
Categories=Settings;
DESKTOP
echo "Installed $bin/rusty-media"

# The screensaver commands hypridle.conf could name: Omarchy's, or Rusty Camo's.
names='[^[:space:]]*(omarchy-launch-screensaver|rusty-camo-screensaver)'
if [[ -f "$idle" ]] && grep -Eq '^[^#]*rusty-media-screensaver' "$idle"; then
  echo "It already is your screensaver."
elif [[ -f "$idle" ]] && grep -Eq "^[^#]*$names" "$idle"; then
  # Remember what was there, for uninstall.sh.
  grep -Eo "^[^#]*$names" "$idle" | head -1 | grep -Eo "$names" > "$conf/previous-screensaver"
  sed -E -i "/^[[:space:]]*#/! s#$names#$launcher#g" "$idle"
  pkill -x hypridle || true
  (setsid hypridle >/dev/null 2>&1 &)
  echo "It is your screensaver now (changed in $idle)."
else
  if [[ -e "$hook" ]] && ! grep -q rusty-media "$hook"; then
    sudo mv "$hook" "$hook.before-rusty-media"
  fi
  printf '#!/usr/bin/env bash\n# Put here by rusty-media; its uninstall.sh takes it away.\nexec "$HOME/.local/bin/rusty-media-screensaver" "$@"\n' \
    | sudo install -m 755 /dev/stdin "$hook"
  echo "It is your screensaver now ($hook)."
fi

if [[ "${1:-}" == "--wallpaper" ]]; then
  # Newer Omarchy starts things from a Lua file, older from a .conf.
  if [[ -f "$hypr/autostart.lua" || ! -f "$hypr/autostart.conf" ]]; then
    file="$hypr/autostart.lua"; line="o.launch_on_start(\"$bin/rusty-media --wallpaper\") -- rusty-media wallpaper"
  else
    file="$hypr/autostart.conf"; line="exec-once = $bin/rusty-media --wallpaper # rusty-media wallpaper"
  fi
  mkdir -p "$hypr"; touch "$file"
  grep -q "rusty-media wallpaper" "$file" || echo "$line" >> "$file"
  (setsid "$bin/rusty-media" --wallpaper >/dev/null 2>&1 &)
  echo "The wallpaper is playing, and will start at login."
fi

echo
echo "Add your pictures and videos:  $bin/rusty-media"
echo "Try the screensaver now:       $launcher force"
