# Clearpane

**A fast, free photo, film and sound viewer for Windows 11, with editors built in.** Open source (MIT).

Double click a file and it is there, even a picture of 3 billion pixels. Scroll to zoom, drag to move, arrow keys for the next file, one Edit button for photos, films and sound.

**[Download ClearpaneSetup.exe](https://github.com/Anomo1/clearpane/releases/latest)** (Windows 11, 64-bit, 77 MB)

![A 3.2 gigapixel picture of the Orion Nebula zooming from the whole nebula down to single stars and back, without waiting](docs/zoom.gif)

*A 3.2 gigapixel JPG (55,320 x 57,844 pixels, 188 MB), from the whole nebula to single stars. Recorded in real time.*

## Faster than Windows Photos

| Time until the picture is recognisable | Clearpane 0.6 | Windows Photos |
|---|---|---|
| 12 MP JPG, app not running | 0.35 to 0.45 s | 0.92 to 1.60 s |
| 81 MP JPG (108 MB) | 0.73 s | 0.85 to 1.10 s |
| 3.2 gigapixel JPG (188 MB) | 0.9 to 1.2 s | not timed yet |
| 12 MP JPG, Clearpane already running | 30 ms (median of 20) | |

How it was measured (2026-12-08, i9-11900F, RTX 4060 Ti): each app is started with the file on an invisible desktop, its window is photographed every few milliseconds, and the time counts until the window stays close to its final picture. First runs, both apps measured the same way. A fresh run with 7 rounds per app follows; the script is [`tools/race.py`](tools/race.py), so you can repeat it on your own PC.

More than speed: about 300 photo, raw, film and sound endings, film and sound editing in the same window (Photos hands films to Clipchamp, a separate app), turns saved into the file without losing quality, and a mode that names the galaxy or star you point at.

## What it does

![Clearpane showing an 81 megapixel picture of the Carina Nebula, with small controls at the bottom: turn, delete, info, zoom out, 12 percent, zoom in, Edit, full screen and more](docs/viewer.jpg)

**Every picture, any size.** Photos, camera raw, Photoshop, JPEG XL, HEIC, AVIF, PNG, TIFF and more, recognised by what is in the file, not by its name. Big pictures load in tiles in the background, so the window never waits.

![The right click menu on the Carina Nebula: the pixel position 4,794 by 2,824 and its colour, then What is this?, Copy position, Copy colour, Copy image and Show in folder](docs/right-click.jpg)

**Right click copies the exact pixel and its colour**, the image itself, or shows the file in its folder.

![The photo editor: the picture on the left, the Light panel on the right with sliders for exposure, contrast, highlights, shadows, whites, blacks, warmth, tint, saturation, vibrance and clarity](docs/photo-editor.jpg)

**Photo editor:** crop and straighten, light and colour, curves, filters, markup, retouching, and resizing to a largest file size. Save a copy or replace the original.

![The film editor: the film above, a strip of its pictures as the timeline below with Start here, End here and Split buttons, and a panel for speed, volume, fades and removing the sound](docs/film-editor.jpg)

**Film editor:** cut, split, crop, speed, volume and fades. Fast saving without re-encoding where the cut allows it, exact saving where it does not.

![A song playing: its cover in the middle, its waveform as the timeline below, and play controls at the bottom](docs/sound.png)

**Sound:** the waveform is the timeline. Click anywhere in it to jump there.

![The info panel of the Orion Nebula picture: 55,320 by 57,844 pixels, 3.2 gigapixels, 188 MB JPEG, and a note that it has sky coordinates](docs/info-gigapixel.jpg)

**Info** with I: size, file, date and folder, and for astronomy pictures whether they carry sky coordinates.

### What is this? for astronomy pictures

![What is this? on NASA's Roman Space Telescope picture of Fornax A: the panel names NGC 1316A, a galaxy with an active black hole (Seyfert 2) about 570 million light years away, magnitude 15.9, with six nearby objects listed below](docs/what-is-this-fornax.jpg)

Pictures from NASA, ESA and many observatories carry sky coordinates (AVM tags). Right click a spot in one and choose **What is this?**: Clearpane names the galaxy or star there, with its type, distance and brightness, from the NED, SIMBAD and VizieR catalogues. Click a nearby object and the picture glides to it.

![What is this? in the Orion Nebula: the star Iota Orionis is named, and clicking Iota Orionis B in the Nearby list moved the picture to it](docs/what-is-this-iota-orionis.jpg)

## Installing

1. Download [ClearpaneSetup.exe](https://github.com/Anomo1/clearpane/releases/latest).
2. Open it. The installer is not signed yet, so Windows may show "Windows protected your PC": choose **More info**, then **Run anyway**.
3. To open every photo with Clearpane: right click a photo, **Open with**, **Choose another app**, Clearpane, **Always**.

It installs for your user only, without administrator rights. `ClearpaneSetup.exe --quiet` installs without questions. Remove it in Settings, Apps.

**Private:** Clearpane sends nothing anywhere. The only network use is What is this?, and only when you choose it: it sends the sky position you clicked, nothing else.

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
| `crates/core` | Decoders, tile pyramid, movement, editing, sky maths. No window |
| `crates/app` | Window, drawing, player, editors |
| `crates/launcher` | Small program that hands a file to the running app |
| `tools` | Tests, benchmarks, release |

## Contributing

Found a file that will not open, or a picture that looks wrong? [Open an issue](https://github.com/Anomo1/clearpane/issues) with the file type and, if you can share it, the file. Pull requests are welcome: run `cargo test --release` and `python tools/test_viewer.py` first. Changes are listed in [`CHANGELOG.md`](CHANGELOG.md).

## Licence

MIT, see [`LICENSE`](LICENSE). The player (libmpv) and the film writer (ffmpeg) are separate programs under the LGPL and can be replaced with your own builds. Pictures in `docs/`: NASA, Nancy Grace Roman Space Telescope.
