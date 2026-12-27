# Rusty Camo

Part of [nynex screensavers](../README.md).

A bonsai camo **screensaver**, **motion wallpaper** and **still-image maker** for
**Windows 10/11** and **Omarchy** (Arch Linux + Hyprland), written in Rust.

It is a native rewrite of the *Bonsai camo* web demo: the woodland print scrolls
slowly up the screen, every shape drifts on its own gentle current, and one
cannabis plant, one fan leaf and one pagoda appear in each repeat of the print.
The settings window has every control from the demo.

![The print in its woodland colours](docs/screenshots/woodland.png)

![The settings window](docs/settings-window.png)

## What it does

| Feature | Windows | Omarchy |
|---|---|---|
| Screensaver, one window per monitor, quits on any input | `RustyCamo.scr` (`/s`, `/c`, `/p`) | started by `hypridle` |
| Motion wallpaper (animated, behind the desktop icons) | WorkerW desktop layer | Wayland background layer |
| Still PNG for a static wallpaper or lock screen | yes | yes (for `hyprlock`) |
| Clouds swell with sound: computer audio or microphone | WASAPI | PipeWire / PulseAudio |

### Settings window controls (same as the demo)

* **Colours**: every palette, in its four groups, plus the clickable palette swatches.
* **Speed** and **Drift** sliders. Drift 0 makes everything still, plants included.
* **Leaves** and **Plants** switches.
* **Recolour an element**: click any shape in the preview, then pick any of the
  9 shades of the palette's 4 colours. **Back to its own colour** and **Reset all
  colours** undo. Recolours are saved **per palette**.
* **Beat** (now real sound: Off, Computer audio or Microphone), **Sensitivity**,
  **Reaction**, with a level meter.
* **Pause** and **Full screen** (preview only).
* Extra: test the screensaver, start/stop the motion wallpaper, its frame rate,
  start it at sign-in (Windows), and **Save still image (PNG)** at your monitor's
  size or any size up to 16384 x 16384.

All settings live in one JSON file the screensaver and wallpaper also read:
`%APPDATA%\rusty-camo\settings.json` on Windows, `~/.config/rusty-camo/settings.json`
on Linux. A running wallpaper picks up changes within 2 seconds.

## Install

Get the files from the repo's [releases](https://github.com/kingof9x/nynex-screensavers/releases).
Every pull request also gets test builds, linked at the top of the PR.

### Windows

1. Download `rusty-camo.exe` and open it. Windows may warn that the file isn't signed; click
   **More info**, then **Run anyway**.
2. Pick your colours, then set **Start after** and click **Use as my screensaver**. You don't need
   Windows' own Screen Saver Settings.
3. For the live wallpaper, click **Start motion wallpaper**. Tick **Start motion wallpaper when I
   sign in** to keep it.

**Use as my screensaver** and the sign-in tick box each keep a copy of the program in
`%APPDATA%\rusty-camo` for Windows to run, so you can move or delete the download. After
downloading a new version, click **Update my screensaver** and, if you use it, untick and tick the
sign-in box.

Windows has room for one screensaver at a time: choosing Rusty Camo replaces the landscape
screensaver, and the other way round.

If something goes wrong, `%APPDATA%\rusty-camo` holds `crash.log` and `wallpaper.log`.

To remove it: stop the wallpaper, untick the sign-in box, click **Turn off**, then delete
`%APPDATA%\rusty-camo` and the download.

Static wallpaper or lock screen: **Save still image (PNG)**, then Settings > Personalisation >
Background (or Lock screen) > Browse photos.

### Omarchy

```bash
tar xzf Rusty-Camo-linux.tar.gz
```

```bash
cd rusty-camo-linux && ./install.sh
```

Add `--wallpaper` to `./install.sh` to also start the motion wallpaper at login.
The script copies the program to `~/.local/bin`, swaps Omarchy's screensaver line
in `~/.config/hypr/hypridle.conf` for ours (keeping a backup) and restarts
`hypridle`. Undo with `./uninstall.sh`.

Lock screen: save a still, then in `~/.config/hypr/hyprlock.conf` set the
`background` block's `path = /path/to/camo-....png`. (hyprlock can only show
still images, so the lock screen gets a still of the scene, not the animation.)

## Commands

```text
rusty-camo                       settings window
rusty-camo --screensaver         screensaver on every monitor
rusty-camo --window              the animation in a normal window (Esc closes)
rusty-camo --wallpaper           motion wallpaper
rusty-camo --stop-wallpaper      stop it
rusty-camo --still out.png [--size 3840x2160] [--time 120] [--palette Nord]
```

## Build from source

Install Rust from <https://rustup.rs>. On Linux you also need the PipeWire /
PulseAudio and Wayland development files (Arch: `sudo pacman -S libpulse wayland libxkbcommon`;
Ubuntu: `sudo apt install libpulse-dev libwayland-dev libxkbcommon-dev`).

```bash
cd camo
cargo run --release
```

```bash
cargo test --workspace
```

## How the code is organised

```text
assets/                 pictures and numbers cut out of the demo page
crates/camo-core/       the scene engine: no windows, no graphics card
  src/assets.rs         loads the embedded pictures
  src/placement.rs      where each repeat's plant, leaf and pagoda go
  src/scene.rs          scroll, drift, music swell -> a draw list per frame
  src/paint.rs          colours the pictures in the palette
  src/cpu.rs            paints a draw list into a PNG (still images, tests)
crates/camo-gpu/        paints a draw list on the graphics card (wgpu)
src/                    the rusty-camo program
  main.rs               command-line modes, Windows /s /c /p
  settings_ui.rs        the settings window (egui)
  windowed.rs           screensaver windows, Windows preview box and wallpaper
  hyprland.rs           Omarchy: per-monitor screensaver, background-layer wallpaper
  win32.rs              Windows API helpers (desktop layer, sign-in start)
  install.rs            Windows: "Use as my screensaver"
  audio.rs              sound level from computer audio or microphone
  live.rs               the running clock, settings reload, stop requests
  export.rs             still images
packaging/              install scripts for Omarchy
tools/                  scripts that refresh assets/ and the tests from the demo
docs/how-it-works.html  an illustrated walk-through for beginners
```

Every file is commented for someone new to Rust. Start with
`crates/camo-core/src/lib.rs`, then `docs/how-it-works.html`.

### How it is checked

* The engine's choices (1701 plant spots, 515 pagoda spots, and every repeat's
  plant, leaf, pagoda and dragon direction) are compared with numbers read out
  of the demo page in a browser: they match exactly.
* Frames painted by the engine are compared pixel by pixel with frames from the
  demo page (average difference under 1 colour level out of 255).
* The graphics-card painter is compared with the CPU painter.

### Not yet tested on real hardware

The Windows program has been run under Wine (a Windows emulator): the settings window, still
images, **Use as my screensaver**, the screensaver (`/s`), the preview box (`/p`) and the motion
wallpaper, on a stand-in for the Windows 11 24H2 desktop. Still to be tried on a real PC: all of
that on a real desktop with more than one monitor, and sound input. On Linux the settings window,
screensaver, still export and the background-layer wallpaper were run under X11 and a Wayland
compositor (Sway); the Hyprland per-monitor launcher (`hyprctl`) and PipeWire sound need a real
Omarchy machine.

## Updating from the demo

When the demo changes: save its page as `demo.html`, then

```bash
python3 tools/extract_demo_assets.py demo.html assets
```

and refresh the test reference with `tools/capture_demo_reference.js`. Rule
changes in the demo's JavaScript need porting by hand into `placement.rs` or
`scene.rs`; comments there name the matching JavaScript function.

## Licences

The cannabis leaf and plant pictures have no known source, and the print was traced from photos of
printed fabric. Please don't reuse the art.
