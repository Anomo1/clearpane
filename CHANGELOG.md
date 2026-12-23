# Changelog

## 0.7.1 (2026-12-23)
- Songs and videos share one window, like in Media Player: the next one you open takes the place of the one that plays. Photos still open in windows of their own, and a window that is being edited or compared is left alone. Settings can change both.
- A file that is opened right after Clearpane closed or crashed opens at once. It could take ten seconds or get lost.

## 0.7.0 (2026-12-22)
**Windows**
- Every file opens in a window of its own. Settings can turn that off. Ctrl+N makes a new window, Ctrl+W closes one, Ctrl+T keeps one on top.
- Compare (C) puts two photos side by side and zooms and moves them together. L keeps zoom and place for the next photo.

**All files at once**
- Overview (G): the whole folder as pictures, a thousand files at once. Choose several with Ctrl, Shift, Ctrl+A or the round marks.
- Rename (F2), move (F7), copy (F8), delete, convert and drag out, for one file or many. The last folder is remembered. Nothing is ever written over, and Ctrl+Z takes it back, across drives too.
- Convert or resize many photos to JPG, PNG or WebP, with or without place, date and camera.
- Folders, ZIP files and comic books (CBZ) open like a folder of photos. Subfolders can be included, and files can be ordered like in Explorer, by name, date or size, or mixed.

**More for one photo**
- Copy the text in a picture (Windows reads it, nothing is sent). See where a photo was taken on a map. Paste a picture or files with Ctrl+V.
- The slideshow has a speed and a mixed order.
- Look for updates in Settings. Nothing is looked up unless you ask.

**Languages**
- Spanish, French, German, Dutch, Portuguese, Simplified Chinese, Japanese and Russian, chosen like Windows or in Settings. The panel of What is this? stays in English.

**Fixed**
- One setting that cannot be read no longer resets all the others.
- Another account on the same PC can no longer keep Clearpane from opening.

## 0.6.0 Clearpane Redshift (2026-12-09)
- What is this? Right click a spot on an astronomy picture (or point at it and press W) and a panel says what sits there: its name, what kind of thing it is in plain words, how far away (from its redshift or parallax), how bright, how sure the match is, what else is near, and links to NED and SIMBAD.
- Pictures with sky directions (AVM tags) say "Sky coordinates" in the title line and the info panel.
- Cut-outs that lost their reference pixel are placed by matching them against a full-size copy in the same folder, once; the result is remembered.
- The catalogues are NED, SIMBAD and VizieR (Hipparcos, Gaia DR3, HyperLEDA), each with a mirror where one exists. Answers are kept for 30 days, so asking again is instant. If none can be reached the panel says so and offers Try again.
- Click an object under Nearby and the picture glides to it, zooms in when it would be too small to see, and rings it for a moment; the panel shows that object, Back returns. Resting the pointer on a row rings it without moving. Objects outside a cut-out are grey and say so.
- Stars are called by their own names: "Iota Orionis", not the cloud around it (NGC 1980) and not SIMBAD's "* iot Ori". All 88 constellations and the Greek alphabet.
- Distances from a parallax are given plainly when it is measured within 10%, as "roughly" up to 30%, and not at all beyond that. Hipparcos 2 parallaxes are asked for, they are better than Gaia's for bright stars.
- The first answer no longer waits for SIMBAD, whose mirror can take half a minute: it improves the answer when it comes.
- This is the only part of Clearpane that uses the internet, and only after you choose What is this?. It sends the sky position, nothing else.

## 0.5.0 (2026-12-09)
- The controls no longer flicker while a song or a film plays, or while a photo loads.
- After a film ends, one click, the play button or space starts it again and it really plays.
- The title line shows the size in pixels, MB and kind of file, and for films and sound also pictures a second, kHz, channels and bit rate.
- Large pictures from slow drives show a soft picture at once that gets sharper, a card with MB read, MB/s and time left, and a running light. On drives like T: the first picture comes about twice as fast.
- Ctrl and the wheel zoom out further than the whole picture.
- About 100 picture, 110 film and 100 sound endings, as many as VLC knows that can be shown: Photoshop, JPEG XL, EXR, HDR, DDS, TGA, JPEG 2000, camera raw files and many more.
- Rotations save themselves into the file without losing quality: JPG and TIFF get a note, PNG and BMP their pixels in a new order, WebP a note, HEIC and AVIF their angle. Films, GIFs and the rest are remembered by Clearpane. Turning fast, leaving and coming back while it is written all end with the file the way it was turned last.
- Saving over the open file replaces it. 16-bit photos can be replaced too, the menu says that 8 bits per colour remain.
- Drives without a recycle bin (network and cloud drives) can replace files: the new version simply takes the place of the old one, once it is complete and checked.
- A power cut while a rotation or a replacement is swapped in is finished at the next start, also for several files and when a drive was missing.
- Medium-sized TIFFs stored in compressed strips (75 megapixels from Pillow, for example) appear after about 0.3 s. Before they never appeared: the background work waited for the picture to be shown.
- Safety: crafted icons, TIFFs, camera files and tiny pictures that claim gigapixels can no longer end or stall the app.

## 0.4.0 (2026-12-09)
- Film editor: start and end on a strip of pictures, split, take parts out, crop, turn, mirror, light and colour, speed, volume, fades, even loudness.
- Sound editor with the same strip on the waveform. Saves as M4A, MP3, WAV, FLAC or Opus. Covers and titles are kept where the kind of file allows it, WAV keeps 24 and 32 bits.
- Fast saving copies without loss and says where the cut really is. Exact saving compresses again on the graphics card when it can.
- Films can also be saved as GIF or as a single picture, and under a largest file size.
- Saving runs in the background with progress, time left and Cancel. After a failure "Edit again" brings everything back.
- "Remove title, date and place" also removes subtitles and hidden camera notes from copies.
- Videos turn when R is pressed. Before, the player ignored it.
- A list of other files that is disguised as a film is no longer opened.
- Stopping a save no longer leaves an unfinished file in the folder, and unfinished files are no longer counted as photos.

## 0.3.0 (2026-12-08)
- Filters with small live versions of the photo and a strength.
- Markup: pen, highlighter, arrow, line, rectangle, ellipse, text, numbered steps, solid block and blur. Everything stays movable until it is saved. What a block or blur hides is not in the saved file.
- Retouch: remove spots, copy from another place, red eyes.
- Resize by pixels, percent or largest file size. Perspective.
- The middle mouse button moves the picture.
- A photo opened with the app closed is sharp after about 170 ms instead of 240 to 300 ms: the file was read twice.

## 0.2.0 (2026-12-08)
- Photo editor: crop with shapes and exact sizes, straighten (also automatic), turn, mirror, light and colour, curves, compare with the original, unlimited undo.
- Saves as JPG, PNG or TIFF with date, camera, place and colour profile. "Remove date, place and camera" also leaves the colour profile out.
- Replace original: the new file is checked first, the original goes to the recycle bin, and a power cut in between is repaired at the next start. Not offered when 16-bit colours, other pages or an animation would be lost.
- Images with a grey colour profile are shown correctly.

## 0.1.0 (2026-12-08)
- Phase 0: random-access JPEG decoder (bit-exact with libjpeg-turbo), tile pyramid, movement model, resident process, video under our own controls.
- Phase 1: photo viewer with all common formats, next and previous, preloading, delete with undo, three movement feels.
- Phase 2: gigapixel images (TIFF, PNG, JPEG of every kind), overview cache with disk limits, slow drives.
- Phase 3: right click copies the exact position or colour.
- Phase 4: videos and sound. Timeline with pictures, speed, subtitles, single frames, continues long files, waveform down to single samples, cover art, media keys.
- Phase 5: info panel, film strip, settings, slideshow, save a copy, print, wallpaper, rotations kept without touching the pixels, screen readers, contrast themes, larger text, touchpads, setup program.
