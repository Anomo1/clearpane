# Clearpane

A fast, free viewer and editor for photos, films and sound on Windows 11. Open source (MIT).

Double click a file and it is there. Scroll to zoom, drag to move, arrow keys for the next file. One Edit button for cropping, colour, markup, retouching, cutting films and cutting sound.

**[Download the installer](https://github.com/Anomo1/clearpane/releases/latest)** (Windows 11, x64). Windows may warn that the installer is not signed yet: choose "More info", then "Run anyway".

![What is this? on NASA's Roman Space Telescope picture of Fornax A](docs/what-is-this-fornax.png)

## Why use it instead of Windows Photos

| | Clearpane 0.6 | Windows Photos |
|---|---|---|
| 12 MP JPG, app closed, to a recognisable picture | 0.35 to 0.45 s | 0.92 to 1.60 s |
| 81 MP, 108 MB JPG | 0.73 s | 0.85 to 1.10 s |
| 3.2 gigapixel JPG (55,320 x 57,844) | 0.9 to 1.2 s, then smooth zooming | not timed yet |
| 12 MP JPG, app already running in the background | 30 ms (median of 20) | |
| File endings | about 300 pictures, films and sound | |
| Rotations | saved into the file without recompressing | |
| Editors | photo, film and sound | photo, video in Clipchamp |

First measurements, 2026-12-08, on an i9-11900F with an RTX 4060 Ti: time from starting the program to a recognisable picture in its window, checked by photographing the window on an invisible desktop. A fresh run with 7 rounds per app and the script to repeat it is coming; see `tools/race.py`.

## What it does

- **Photos of any size.** A 3.2 gigapixel JPG shows its first picture in a fraction of a second and stays smooth while you move through it. Tiles load in the background, the window never waits.
- **About 300 file endings.** Photos, camera raw files, Photoshop, JPEG XL, HEIC, AVIF, films and sound. Files are recognised by what is in them, not by their name.
- **What is this?** Right click a spot on an astronomy picture with sky coordinates (AVM tags, as in NASA and ESA releases) and Clearpane names the galaxy or star there, with its type, distance and brightness, from NED, SIMBAD and VizieR. Click a nearby object and the picture glides to it.
- **Rotations save themselves** into the file, without losing quality.
- **Right click copies the exact pixel position** or the colour.
- **Photo editor:** crop, straighten, light and colour, curves, filters, markup, retouching, resizing to a largest file size.
- **Film and sound editor:** cut, split, crop, speed, volume, fades. Fast saving without loss, or exact saving.
- **Private.** The only network use is What is this?, and only after you choose it: it sends the sky position, nothing else.

![Clicking a nearby star in the Orion Nebula](docs/what-is-this-iota-orionis.png)

## Building

Windows 11, Rust (MSVC), Visual Studio C++ tools, the Windows SDK and Python 3.10 for the tools. `CLAUDE.md` lists what belongs into `third_party/`.

```
cargo build --release
python tools/release.py
```

The second command makes `dist/ClearpaneSetup.exe`. It installs silently with `--quiet`.

## Testing

```
cargo test --release
python tools/all.py
```

The tests use the real app on an invisible desktop. They never touch the mouse, the keyboard or the screen.

## Parts

| Folder | What is in it |
|---|---|
| `crates/core` | Decoders, tile pyramid, movement, editing, sky maths. No window |
| `crates/app` | Window, drawing, player, editors |
| `crates/launcher` | Small program that hands a file to the running app |
| `tools` | Tests, benchmarks, release |

The player (libmpv) and the film writer (ffmpeg) are separate files under the LGPL and can be replaced with your own builds. Pictures in `docs/`: NASA Nancy Grace Roman Space Telescope.

## Licence

MIT, see `LICENSE`.
