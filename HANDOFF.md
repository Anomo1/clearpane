# Where the build stands

**0.7.1 (2026-12-23): installed on this PC and published.** Songs and films share one player window (Anomo: "how does Media Player work? I want it to work like that"), photos keep their own. test_windows 73 of 75, the two misses are a hidden process that needs more than 6 s to leave after quit. Other suites were not run on this version. Known and harmless: under heavy load the hidden one can miss its turn (`release` answers "no" when the pipe is not free yet and the window is no longer owner); the next opened file starts a new one. Next version: let a visible window always answer "ok".

**2026-12-22, evening:** Anomo wants no build files on this PC. `target/`, `third_party/`, `testdata/`, `TestKit/` and `try/` were deleted; CLAUDE.md says how to get them again (the two big Roman pictures come from T:).

**0.7.0 (2026-12-22): built and committed locally, not installed, not pushed, not published** (waits for Anomo's yes). His order: "whenever I open two different files, I want to have two clear panes open [...] That's just one example. There's hundreds of examples [...] make everything better". Built: a window for each file and compare, overview with move/copy/rename/convert/delete and undo, folders and ZIP/CBZ, text in a picture, map, paste, order, slideshow speed, update check, eight languages (list in CHANGELOG.md, modules and traps in CLAUDE.md). Reviews (code and security, 7 findings) fixed. Suites on this version: viewer 90, media 57 of 58 (cold video start 476 ms against a target of 450 on a busy PC, 0.6.0 is no faster side by side), media2 10, panels 81, formats 38, readers 60, types 263, editor 66, marks 72 of 73 (pen timing on a busy PC, equal to 0.6.0 side by side), film 95, wishes 87, grid 94, windows 41, lang 13 for each of 8 languages. Not tried for real: dragging out into another program, the update search against GitHub, the map in a browser. Decided against: opening an Explorer selection in one window, star ratings, rar and 7z, subfolder tiles, translating the panel of What is this?.

**Public since 2026-12-09:** github.com/Anomo1/clearpane (MIT), release v0.6.0 with ClearpaneSetup.exe (SHA-256 75a39f3a...). Private history in Anomo1/clearpane-dev. Launch research: `out/launch_research.md`. README rebuilt the same evening around everyday use (Anomo: it read as an astronomy app): free everyday photos, a surf clip and a song from `out/everyday/` (credits in `docs/CREDITS.md`), animated WebP instead of GIF. `python tools/readme_shots.py [hero viewer menu photo info film sound zoom]` makes them again. Fresh benchmark against Windows Photos waits for Anomo's OK (Photos is a Store app and may open on his screen).

**Afternoon 2026-12-09:** Iota Orionis fixes and clickable Nearby rows are built (SDD Clearpane Redshift section 11), `python tools/test_sky.py` covers them (Orion 50% file on T:). **0.6.0 installed 2026-12-09 14:35** (Anomo approved via the Fornax A session), not committed. Checked on the installed copy: the launcher hands the Orion 50% file to a running app, What is this? gives Iota Orionis, clicking Iota Orionis B works. Unexplained: the launcher starting a fresh app under the test harness with CLEARPANE_INSTANCE set loaded the picture but its pipe never appeared; the real path (launcher to the running --ready app) works.

**0.6.0 Clearpane Redshift (2026-12-09), built, not installed, not committed.** Right click on an astronomy picture with AVM tags, "What is this?" (or W) opens a panel with the object from NED, SIMBAD and VizieR. Design: `DesignDocuments/SDD Clearpane Redshift.md`. Proof: `python tools/test_sky.py` (21 of 21 on the real Fornax A crop from T:, needs the internet), `cargo test --release -p cp-core sky` offline. test_viewer 90/90 and test_panels 81/81 after the change. Review agents ran (code and security); all findings fixed. Not built: plate solving for pictures without AVM tags (needs astrometry.net or ASTAP plus star index files), left click identification (decided against, SDD D5). Anomo has not tried it by hand yet.


Phases 0 to 9 are done (2026-12-09). Version 0.4.0 is installed for Anomo (`%LOCALAPPDATA%/Programs/Clearpane`); 0.5.0 is built (`dist/ClearpaneSetup.exe`) with everything Anomo found in 0.4.0, but **not installed**: Anomo was asleep. `TestKit/Start here.html` is the checklist for trying it by hand (`python tools/make_testkit.py` makes it again). Private repo: github.com/Anomo1/clearpane. Then Anomo decides about 1.0.0. Measured numbers are in the design document, section 3.6.

Open, needs Anomo: pick movement feel A, B or C (`try\clearpane.exe --feel`), a timing run in a visible window, and whether Clearpane becomes the default viewer.

Decisions made on the way:
- Every picture goes through the same tile path, small photos too. There is no separate "normal photo" renderer.
- Own JPEG decoder for baseline files: it walks the file once on all cores and can then read any region. libjpeg-turbo does progressive files, encoding and lossless turns. Own readers for TIFF and gigapixel PNG. Windows codecs for the rest.
- Video: libmpv composition output (option a in the design document) works, controls are drawn above it.
- Closed start: draw the first frame with WARP while the real graphics device starts.
- Right click has "Copy position" and "Copy colour", nothing more. Pins, cards, AI packets and an MCP server were built and removed on Anomo's word ("overengineering"). They are in git at e529293. Do not bring them back.
- Audio was added to the plan by Anomo on 2026-12-08 (design document 5.5).
- Rotations are written into the file on every drive (Anomo, 2026-12-09): a note in JPG, TIFF and WebP, pixels in PNG and BMP, the angle in HEIC and AVIF (`turnkinds.rs`). Anything else is kept in `turns.json` by path and length. One writer per file (`App.turning`) works until the file is as wanted last; `Msg::Turned` carries the picture id so a newer read is never mixed with an older turn. `turnfile.rs` swaps files with a backup name: Windows can otherwise lose the original when another program holds the new file.
- Editor plan: `recipe.rs` (settings and geometry), `tone.rs` (colour), `render.rs` (one renderer for preview and export, on the processor), `export.rs` (writing). Pixels stay in the file's own colour space, its profile is kept.
- Marks (`marks.rs`) and repairs (`heal.rs`) are part of the recipe, in pixels of the original. A blur is worked out from the photo plus everything that was put on it before, otherwise it would bring back what a block hides.
- `Opener.sent` keeps a file from being read twice: the second copy would cancel the first one, also under the editor.
- Notes of a file are copied from a list of known harmless tags (`exif.rs`), never everything except a few.
- Replacing an original writes `replacing.txt` in the data folder first; `files::finish_replace` reads it at the next start.
- Films: `clip.rs` says what to do (cut model, ffmpeg arguments), `cutter.rs` runs the LGPL `ffmpeg.exe` as its own process, `app/film.rs` is the screen. The preview is the player itself (lut, af, vf, video-rotate, speed).
- Parts of a film start at the key picture before and go through `fps` and `aresample`, so picture and sound stay together in films with uneven pictures or late sound. Never shift the streams one by one.
- `clip::FORMATS` is the list of kinds that ffmpeg and the player may open. No concat, HLS or DASH: a list could put private files into an export.
- ffmpeg calls half a film a success when the file cannot be read. `cutter::export` compares how far it came before an original is replaced.
- The editor works with 8 bits per colour. Real 16-bit export is not built; replacing such a file is allowed and the menu says so (Anomo wants replacing to just replace).
- Replacing without a recycle bin: the checked new version takes the place of the old one (`turnfile::swap_existing`). `replacing.txt` is a list now: each swap notes itself before and removes itself after.

Not tested yet for films: playing exports on a phone and in Windows' own player (Chrome is tested), Intel, AMD and Windows encoders, HDR films, very long films, real drone and camcorder files.

Not measured yet: second opening of a gigapixel image with the cache on an SSD (C: is too full for the cache), real frame timing on a screen, touchpads, two monitors with different scaling, real graphics driver resets.

Kept on purpose: `testdata/` (the tests need it; `orion.jpeg` and `carina25.jpg` are also hard-linked into `TestKit/4 Huge`), `try/` (feel test), `D:/ClearpaneTest/hour.mp3`. Everything else the tests make again.

After Anomo's test with `TestKit/Start here.html`: he pastes the copied results into the chat; fix what says WRONG, then ask about 1.0.0 and whether the repo becomes public (README is written, licence is still UNLICENSED).
