# nynex screensavers

Screensavers and live wallpapers for Windows and Linux (made for [Omarchy](https://omarchy.org)),
written in Rust. Each one is a separate program in its own folder. One day a single app will run
them all.

| | |
|---|---|
| [![The bonsai camo print in woodland colours](camo/docs/screenshots/woodland.png)](camo/) | **[Camo](camo/)** (Rusty Camo). A bonsai camo print that scrolls slowly up the screen while every cloud, tree and dragon drifts on its own current. 57 colour palettes, recolour any shape, and clouds that swell with your music. |
| [![A Yosemite river scene in cream and clay pixel art](docs/screenshots/demo.gif)](landscape/) | **[Landscape](landscape/)** (nynex). Turns your photos into slowly animated pixel-art and ASCII scenes: clouds drift, lakes ripple, stars twinkle and birds glide past. |
| [![A lake at sunset as a screen of square pins](media/docs/screenshots/pins.jpg)](media/) | **[Media](media/)** (Rusty Media). Your own pictures, GIFs and videos as wet paint, oil paint, ridge lines, a pin screen or shards of glass. They move by themselves or with your music. |

## Camo wallpaper

The same print in three more palettes. It runs as a screensaver, as a live wallpaper behind your
desktop icons, or as a still picture you save at any size.

| Dracula | Tiger Olive | Nord |
|---|---|---|
| ![The camo print in Dracula colours](camo/docs/screenshots/dracula.png) | ![The camo print in Tiger Olive colours](camo/docs/screenshots/tiger-olive.png) | ![The camo print in Nord colours](camo/docs/screenshots/nord.png) |

## Download

Everything is on the [releases page](https://github.com/kingof9x/nynex-screensavers/releases).

| | Windows 10 and 11 | Linux / Omarchy | Guide |
|---|---|---|---|
| **Camo** | `rusty-camo.exe` | `Rusty-Camo-linux.tar.gz` | [camo/README.md](camo/README.md) |
| **Landscape** | `nynex.exe` | `nynex-linux-x86_64` | [landscape/README.md](landscape/README.md) |
| **Media** | `rusty-media.exe` | `Rusty-Media-linux.tar.gz` | [media/README.md](media/README.md) |

On Windows, open the program, set it up, and click **Use as my screensaver** or start the
wallpaper. The programs aren't signed, so Windows may warn you: click **More info**, then
**Run anyway**. Windows uses one screensaver at a time, so the last one you choose wins.

## What's in this repo

```text
camo/        Rusty Camo, the bonsai camo screensaver and wallpaper
landscape/   nynex, the photo landscape screensaver and wallpaper
media/       Rusty Media, your pictures and videos as a screensaver and wallpaper
docs/        the landscape screensaver's website and developer docs
```

Each screensaver builds on its own:

```bash
cd camo        # or: cd landscape, cd media
cargo run --release
```

GitHub Actions builds every screensaver on every pull request. To publish a release with all of
them, open **Actions → Build and release → Run workflow** and type a version.

Landscape's [website](https://kingof9x.github.io/nynex-screensavers/) ·
[how its code works](https://kingof9x.github.io/nynex-screensavers/code.html)
