# Clearpane

**A fast, free photo, video and music viewer for Windows 11, with editors built in.** Open source (MIT). In English, Español, Français, Deutsch, Nederlands, Português, 简体中文, 日本語 and Русский.

Double click a photo and it is there. Double click another and it gets its own window. Arrow keys for the next one, scroll to zoom, drag to move. One Edit button to crop and fix photos, cut videos and trim songs. No account, no cloud, no ads.

**[Download ClearpaneSetup.exe](https://github.com/Anomo1/clearpane/releases/latest)** (Windows 11, 64-bit, 77 MB)

![Pressing the arrow key through a folder of eight photos, a dog, a lake, coffee, a cat, a beach, mountains and two streets, each one fully sharp at once, then zooming into the last photo down to the stones of the wall](docs/hero.webp)

*The arrow key through a folder of ordinary photos (4,500 to 7,000 pixels wide), then zooming in. Recorded in real time.*

## Faster than Windows Photos

| Time until the photo is recognisable, app not running | Clearpane 0.6 | Windows Photos |
|---|---|---|
| 12 MP JPG (4.6 MB) | **0.31 s** (0.23 to 0.39) | 2.33 s (1.99 to 3.55) |
| 81 MP JPG (108 MB) | **1.65 s** (1.09 to 2.47) | 3.50 s (2.39 to 6.59) |
| 3.2 gigapixel JPG (188 MB) | **0.31 s** (0.22 to 0.73) | 2.77 s (1.90 to 3.36) |

Median of 6 rounds after one warm-up round, with the fastest and slowest in brackets. Measured 2026-12-09 on Windows 11 with an i9-11900F and RTX 4060 Ti, Windows Photos 2608.1401.21.0, while the PC was 60 to 80 % busy with other work. Each round starts the app cold with the file (Photos the way Windows opens a file in it), photographs its window every few milliseconds, and searches every frame for the real picture; the time counts from the start until the picture stays in the window. Photos was closed before each of its rounds, and the two apps took turns. Script: [`tools/race_fair.py`](tools/race_fair.py), raw results: [`docs/benchmark-2026-12-09.txt`](docs/benchmark-2026-12-09.txt).

With Clearpane already running in the background, opening a 12 MP photo takes 30 ms (median of 20, measured 2026-12-08).

Also: about 300 kinds of photo, raw, video and music files in one app, video and music editing in the same window (Photos sends videos to Clipchamp, a separate app), and turned photos saved into the file without losing quality.

## What it does

![A photo of a turquoise lake in a forest, seen from above, filling the window, with small controls at the bottom: turn, delete, info, zoom out, 22 percent, zoom in, Edit, full screen and more](docs/viewer.jpg)

**Photos, any kind, any size.** JPG, PNG, HEIC, AVIF, WebP, JPEG XL, camera raw, Photoshop, TIFF and more, recognised by what is in the file, not by its name. The controls fade away when you stop moving the mouse.

**Every photo in its own window, one player for music and films.** The next song or video you open takes the place of the one that plays. Press C to put two photos side by side: they zoom and move together, so you can pick the sharper one. Want it another way? Both are switches in Settings.

![The overview: a folder of photos as large pictures in rows, three of them chosen, with buttons at the bottom to move, copy, rename, convert and delete them](docs/overview.jpg)

**The whole folder at once** (press G). Choose a few or all, then rename, move, copy, convert, resize or delete them together. Ctrl+Z takes it back. ZIP files and comic books open the same way, without unpacking them first.

![The right click menu on a photo of a cat: the pixel position and its colour at the top, then Copy position, Copy colour, Copy image and Show in folder](docs/right-click.jpg)

**Right click** copies the image, the text in it, the exact pixel position or its colour, or shows the file in its folder.

![The photo editor on a busy beach photo: the photo on the left, the Light panel on the right with sliders for exposure, contrast, highlights, shadows, whites, blacks, warmth, tint, saturation, vibrance and clarity](docs/photo-editor.jpg)

**Photo editor:** crop and straighten, light and colour, curves, filters, markup, removing spots, and resizing to a largest file size. Save a copy or replace the original.

![The video editor on a surfing clip: the video above, a strip of its frames as the timeline below with Start here, End here and Split buttons, and a panel for speed, volume and fades](docs/film-editor.jpg)

**Video editor:** cut, split, crop, speed, volume and fades. Fast saving without re-encoding where the cut allows it, exact saving where it does not.

![A song playing: its cover photo of a coffee cup in the middle, the title Carefree by Kevin MacLeod, its waveform as the timeline below, and play controls at the bottom](docs/sound.png)

**Music:** the waveform is the timeline. Click anywhere in it to jump there, and the same Edit button trims the song.

![The info panel next to a photo of a small white dog: size 5,755 by 3,836 pixels, 22 megapixels, 4.5 MB JPEG, camera Nikon D600, shutter 1/250 s, aperture f/1.8, ISO 1000, taken 2014-08-24, focal length 28 mm](docs/info.jpg)

**Info** (press I): size, file, camera, shutter, aperture, ISO, date taken, folder, and the place on a map.

### Keys worth knowing

| Key | What it does | Key | What it does |
|---|---|---|---|
| G | All files of the folder | F2 | Rename |
| C | Compare side by side | F7, F8 | Move, copy to a folder |
| L | Keep zoom for the next photo | F5 | Slideshow |
| E | Edit | F | Full screen |
| R | Turn | Ctrl+T | Always on top |
| Ctrl+V | Open what you copied | Ctrl+Z | Take back |

### Huge pictures

![A 3.2 gigapixel photo of the Orion Nebula, zooming from the whole picture down to single stars and back without waiting](docs/gigapixel.webp)

A 3.2 gigapixel JPG (55,320 x 57,844 pixels, 188 MB) shows in about a second and stays smooth while you zoom and move. Big pictures load in tiles in the background, so the window never waits. Panoramas, scans and maps work the same way.

### Extra for space pictures: What is this?

![What is this? on a NASA picture of the galaxy Fornax A: a panel names NGC 1316A, a galaxy with an active black hole about 570 million light years away](docs/what-is-this-fornax.jpg)

Pictures from NASA, ESA and many observatories carry sky coordinates. Right click a spot in one and choose **What is this?**: Clearpane names the galaxy or star there, with its type, distance and brightness. The menu item only appears on such pictures.

## Installing

1. Download [ClearpaneSetup.exe](https://github.com/Anomo1/clearpane/releases/latest).
2. Open it. The installer is not signed yet, so Windows may show "Windows protected your PC": choose **More info**, then **Run anyway**.
3. To open every photo with Clearpane: right click a photo, **Open with**, **Choose another app**, Clearpane, **Always**.

It installs for your user only, without administrator rights. `ClearpaneSetup.exe --quiet` installs without questions.

**Private:** Clearpane never goes online by itself. Three things do when you click them:
- **What is this?** on space pictures sends the sky position you clicked to astronomy catalogues.
- **Show the place on a map** opens OpenStreetMap in your browser at the photo's position.
- **Look for updates** asks GitHub for the newest version number.

## Building from source

Windows 11, Rust (MSVC), the Visual Studio C++ tools, the Windows SDK, and Python 3.10 for the tools. [`CLAUDE.md`](CLAUDE.md) lists what goes into `third_party/` (libjpeg-turbo, the LGPL builds of libmpv and ffmpeg).

```
cargo build --release
python tools/release.py
```

The second command makes `dist/ClearpaneSetup.exe`.

Tests run the real app on an invisible desktop and never touch your mouse, keyboard or screen:

```
cargo test --release
python tools/all.py
```

| Folder | What is in it |
|---|---|
| `crates/core` | Decoders, tile pyramid, movement, editing. No window |
| `crates/app` | Window, drawing, player, editors |
| `crates/launcher` | Small program that hands a file to the running app |
| `tools` | Tests, benchmarks, release, README screenshots |

## Contributing

Found a file that will not open, or a photo that looks wrong? [Open an issue](https://github.com/Anomo1/clearpane/issues) with the file type and, if you can share it, the file. Pull requests are welcome: run `cargo test --release` and `python tools/test_viewer.py` first. Changes are listed in [`CHANGELOG.md`](CHANGELOG.md).

## Licence

MIT, see [`LICENSE`](LICENSE). The player (libmpv) and the video writer (ffmpeg) are separate programs under the LGPL and can be replaced with your own builds. The photos, video and music in the screenshots are free to use; their makers are listed in [`docs/CREDITS.md`](docs/CREDITS.md).
