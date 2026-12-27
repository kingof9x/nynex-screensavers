# Rusty Media

Part of [nynex screensavers](../README.md).

A **screensaver** and **live wallpaper** made from your own pictures, GIFs and videos, for
**Windows 10/11** and **Omarchy** (Arch Linux + Hyprland). These are the six "Your media"
backgrounds from Toast, the music visualizer, as a program of their own.

| | | |
|---|---|---|
| ![The photo itself](docs/screenshots/plain.jpg) **As it is** | ![The photo as thick wet paint](docs/screenshots/wet.jpg) **Wet paint** | ![The photo as dabs of oil paint](docs/screenshots/oil.jpg) **Oil paint** |
| ![The photo as glowing lines](docs/screenshots/ridge.jpg) **Ridge lines** | ![The photo as square pins](docs/screenshots/pins.jpg) **Pin screen** | ![The photo as broken glass](docs/screenshots/shards.jpg) **Shards** |

Your pictures take turns, each in another look, with a crossfade between them. Videos and GIFs keep
playing inside the look. Until you add something, twelve old paintings and prints stand in.

![The settings window](docs/screenshots/settings-window.png)

## Install

Get the files from the [releases page](https://github.com/kingof9x/nynex-screensavers/releases).
Every pull request also gets test builds, linked at the top of the PR.

### Windows

1. Download `rusty-media.exe` and open it. Windows may warn that the file isn't signed: click
   **More info**, then **Run anyway**.
2. Click **Add files…**, or drop pictures and videos on the window.
3. Set **Start after** and click **Use as my screensaver**.

For the live wallpaper, click **Start as wallpaper**, and tick **Start the wallpaper when I sign in**
to keep it. The program keeps a copy of itself in `%APPDATA%\rusty-media` for Windows to run, so you
can move the download. After downloading a new version, click **Update my screensaver**.

Windows has one screensaver at a time, so this replaces any other. **Turn off** switches it off.

### Omarchy

```bash
tar xzf Rusty-Media-linux.tar.gz
```

```bash
cd rusty-media-linux && ./install.sh
```

This makes it the screensaver in place of the one that's set now. It may ask for your password (the
script says why at the top). Add `--wallpaper` to also play it as the wallpaper from login.
`./uninstall.sh` puts back what was there before. Then open **Rusty Media** from the app launcher
to add your pictures.

## Settings

| | |
|---|---|
| **Looks** | Tick the ones to show. Click a name to hold it in the preview and see its own four sliders, such as brush size, number of lines or shard size. 100% is how it looks in Toast. |
| **Your pictures and videos** | PNG, JPEG, WebP, GIF, and H.264 video (MP4, M4V, MOV). **Add files** copies them into the media folder; **Add a folder** uses them where they are. If Toast is installed, **Use Toast's media** adds its folder. Untick a file to skip it. |
| **Timing and movement** | How long each stays, the crossfade, speed, shuffle, and something different on each monitor. **Liveliness** is how far the looks go: low is calm, high runs the paint and breaks up the glass. |
| **Move to sound** | Off by default, when the looks move by themselves. **What's playing** or **Microphone** makes them answer the bass, the beat and the loudness. The sound is only measured, never kept or sent. |

Settings and added files are in `%APPDATA%\rusty-media` on Windows and `~/.config/rusty-media` on
Linux. A running wallpaper picks up changes in about two seconds. Problems are written to
`crash.log`, `media.log` and `wallpaper.log` there.

Good to know:

- Many phones record HEVC video, which this can't play. Convert it to H.264 first.
- A video is held in memory while it plays, up to 1 GB. Its sound is not played.
- Pictures fill the screen, so the edges of a different shape are cut off.

## Commands

```text
rusty-media                    settings window
rusty-media --screensaver      screensaver on every monitor
rusty-media --window           in a normal window (Right arrow: next, Esc: close)
rusty-media --wallpaper        live wallpaper
rusty-media --stop-wallpaper   stop it
rusty-media --still out.png --look pins --picture photo.jpg --size 3840x2160 --time 5
```

## Build from source

Install Rust from <https://rustup.rs>. On Linux you also need a C++ compiler and the PipeWire /
PulseAudio and Wayland development files (Arch: `sudo pacman -S base-devel libpulse wayland libxkbcommon`;
Ubuntu: `sudo apt install build-essential libpulse-dev libwayland-dev libxkbcommon-dev`).

```bash
cd media
cargo run --release
```

## How the code is organised

```text
assets/looks/        the looks: small programs (GLSL) the graphics card runs for every pixel
assets/pictures/     the starter paintings, and CREDITS.txt
src/looks.rs         the looks' names and sliders
src/show.rs          which picture and look are up, and the crossfade
src/media.rs         finding and reading pictures and GIFs
src/video.rs         reading and looping H.264 video
src/music.rs         finding beats in sound, and moving without any
src/gpu.rs           drawing with the graphics card (wgpu)
src/settings_ui.rs   the settings window (egui)
src/windowed.rs      screensaver windows, Windows preview box and wallpaper
src/hyprland.rs      Omarchy: a window per monitor, wallpaper layer
src/win32.rs, install.rs   Windows: wallpaper behind the icons, setting the screensaver
packaging/omarchy/   install and uninstall scripts
```

## Credits

The starter pictures are public domain or CC0: see [CREDITS.txt](assets/pictures/CREDITS.txt).
Video decoding uses Cisco's [OpenH264](https://www.openh264.org/) (BSD licence).
