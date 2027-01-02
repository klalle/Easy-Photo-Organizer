# Easy Photo Organizer (epo)

**🇸🇪 [Läs på svenska](README_SE.md)**

An extremely fast photo sorter.

Go through large photo folders with one key press per image. Images are moved
into the `save/` and `delete/` subfolders (plus optional category folders 1–9)
of the working folder. Written in Rust (egui), it runs on Windows, Linux and macOS.

Nothing is ever really deleted: `delete/` is an ordinary folder that you empty yourself.

This project is a ground-up rewrite of my existing Windows Store app with the
same name, which you can get from the
[Microsoft Store](https://apps.microsoft.com/detail/9nsmb0r66pbb).
The new version is cross-platform (Windows, Linux, macOS) and built for speed.

![Single view](docs/screenshots/single-en.jpg)

## Features

- **Instant.** Images are decoded at screen resolution on all CPU cores and
  preloaded ahead of you, so the next image is already on screen when you press
  the key. Full resolution is loaded only when you zoom in.
- **One key per image.** `→` saves, `←` deletes, `1`–`9` sends to your own
  category folders. Files are moved right away, and every step can be undone
  with `Ctrl+Z`, even after a restart.
- **Always see what you just did.** The last deleted image is shown bottom left
  and the last saved one bottom right, with the number of files in each folder.
- **EXIF at a glance:** date, camera, lens, focal length, aperture, shutter
  speed and ISO. Zoom and pan to check sharpness (`Z` = 100 %).
- **Fullscreen** (`F11`) hides everything except the image and the buttons.
- **Cloud folders:** online-only Dropbox, Google Drive and iCloud files are
  downloaded ahead of you.
- **Album mode** (`K`) for after the sorting: copy the keepers into up to ten
  albums or projects without moving the originals.
- **Film mode** (`V`) for the phone videos: go through every video in the
  folder with a player and a filmstrip, and send each one to `done/` or
  `delete/`, or keep it.
- Remembers where you were. English or Swedish, following the system language.

### Three views

**Single** (above) is the default view: one image at a time, sorted with the
arrow keys or the buttons under the image.

**Compare** (`C`) shows the last saved image next to the current one. Click the
one you want to keep; the other goes to `delete/`. `B` keeps both. Useful for
picking the best of several similar shots.

![Compare view](docs/screenshots/compare-en.jpg)

**Grid** (`G`) shows thumbnails that you can make as large as you like
(`+`/`−`, `Ctrl`+scroll or the slider). Select with click, `Shift`+click or
`Ctrl+A` and save or delete the whole selection at once.

![Grid view](docs/screenshots/grid-en.jpg)

### Album mode

When the sorting is done you often want to pick images from `save/` for a
photo book or a project. Open `save/` and press `K` (or **📚 Album** in the top
bar):

- `→` copies the current image into the chosen album, which is a subfolder of
  the working folder. The original stays where it is, and `←` does nothing.
- `0`–`9` switch between up to ten albums. Pressing the number of an unused
  slot asks for a name. If you only work on one project, just keep using the
  default album `0`.
- Browse with `↑`/`↓` or the buttons. The list on the left shows every album
  with its number of images, and a ✔ marks the albums the current image is
  already in. In the grid, `S` copies the whole selection.
- `Ctrl+Z` removes the copy again. Albums are remembered per folder, and
  renaming an album renames its folder too.

![Album mode](docs/screenshots/album-en.jpg)

### Film mode

Phones fill up with short video clips. Press `V` (or **🎬 Film** in the top bar)
to go through the videos in the folder. Images are not shown in this mode,
and videos are not shown in the image modes.

- The videos come one at a time in **recording order**, so clips from several
  phones end up in the right order. iPhone Live Photo clips (a short `.MOV`
  next to an image with the same name) are hidden (this can be changed in ⚙).
- Under the player is a **filmstrip**: click or drag in it to jump anywhere in
  the video. `Space` plays and pauses, `←`/`→` skip one second (`Shift`: one
  frame), `J` goes back 5 s, `L` plays faster (1×, 1.5×, 2×) and `M` mutes.
- `↓` goes to the next video and first asks where the current one should go:
  **`F` Done** (to `done/`), **`D` Delete** (to `delete/`) or **`B` Keep**
  (it stays in the folder). Tick "Don't ask again" to always do the same. `F`
  and `D` also work directly, without the question. `Ctrl+Z` moves it back.
- `G` shows all videos in a grid. Move the mouse across a video to skim through it.

**Storyboards** are the films you are making, stacked under the filmstrip:

- `I` and `O` mark the start and end of a piece (shown in gold in the
  filmstrip). Without a mark the whole video is used.
- `1`–`9` put the piece into storyboard 1–9. A new storyboard asks for a name,
  which becomes the file name of the film. Press several numbers to put the
  same piece into several films, and `Enter` to use the latest one again.
- Pieces already taken from a video show as coloured lines in its filmstrip,
  and the question when you move on then suggests **Done**.
- `T` gives the chosen piece a title. Drag pieces to reorder them (also into
  another storyboard), `Delete` removes one, and a double-click shows it in
  its video. Right-click for more.
- Storyboards are saved per folder, follow the videos when they move to
  `done/`, and `Ctrl+Z` undoes every change.
- iPhone HDR videos are shown with correct colours, and portrait videos stay
  upright.

Film mode needs the free program [ffmpeg](https://ffmpeg.org). If it is not
installed, epo offers to download it (~70–100 MB) into its own data folder the
first time you open film mode. Nothing else on the computer is changed.

![Film mode](docs/screenshots/film-en.jpg)

*Coming next:* export the storyboards in the background as finished MP4 films
with soft transitions, dates and titles.

## Installation

Ready-made builds are on the **[Releases](https://github.com/klalle/Easy-Photo-Organizer/releases/latest)** page.

### Windows

1. Download `epo-<version>-windows-x86_64.zip` from the [latest release](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Extract it and run `Easy Photo Organizer.exe`. No installation is needed.

The program is not code-signed yet, so Windows SmartScreen may warn the first
time. Click **More info → Run anyway**.

### macOS (Apple Silicon and Intel)

1. Download `epo-<version>-macos-universal.zip` from the [latest release](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Extract it and move **Easy Photo Organizer.app** to *Applications*.
3. The app is not notarized by Apple, so the first time you **right-click → Open**
   and confirm. If macOS says the app is "damaged", run:
   ```sh
   xattr -dr com.apple.quarantine "/Applications/Easy Photo Organizer.app"
   ```

### Linux (x86_64)

1. Download `epo-<version>-linux-x86_64.tar.gz` from the [latest release](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Extract and run:
   ```sh
   tar -xzf epo-*-linux-x86_64.tar.gz
   ./epo-*-linux-x86_64/epo
   ```
3. Optional, to get it in the application menu with an icon:
   ```sh
   cd epo-*-linux-x86_64
   install -Dm755 epo ~/.local/bin/epo
   install -Dm644 epo.png ~/.local/share/icons/hicolor/256x256/apps/epo.png
   install -Dm644 epo.desktop ~/.local/share/applications/epo.desktop
   ```

Requires glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 or later).

## Building from source

```sh
cargo run --release -- /path/to/photos     # or start without arguments and choose a folder
```

On Linux the sound output needs the ALSA headers: `sudo apt install libasound2-dev`.

Test images and benchmark:

```sh
cargo run --release -- --gen-test-images /tmp/testimages 500
cargo run --release -- --bench /tmp/testimages
```

## Keys

| Key | Action |
|---|---|
| `→` / `S` | Save (move to `save/`) |
| `←` / `D` | Delete (move to `delete/`) |
| `1`–`9` | Move to a category folder (⚙ Settings) |
| `↑` / `↓` | Browse without sorting (`PgUp`/`PgDn`, `Home`/`End`) |
| `Ctrl+Z` / `Backspace` | Undo, multiple steps, survives restarts |
| Scroll, `+`/`-`, drag | Zoom and pan (full resolution is loaded on demand) |
| `Z` / double-click | 100 % ↔ fit · `0`/`Esc` fit |
| `C` | Compare the current image with the last saved one: click/`←` `→` picks, `B` saves both |
| `G` | Grid: click toggles selection, Shift-click selects a range, `Space`, `Ctrl+A`, then `S`/`D`/`1–9` or the buttons; `+`/`-` or Ctrl+scroll changes the size |
| `I` / `T` | Show/hide EXIF info / corner thumbnails |
| `K` | Album mode on/off: `→` copies into the chosen album, `0`–`9` switch album, `←` does nothing |
| `V` | Film mode on/off: `Space`/`K` play/pause, `←` `→` seek (`Shift`: one frame), `J`/`L` back 5 s/faster, `↓` `↑` next/previous video, `F`/`D` to `done/`/`delete/`, `M` mute, `G` grid; `I`/`O` mark, `1`–`9` put into a storyboard, `Enter` latest, `T` title, `Delete` remove piece |
| `F11` / ⛶ | Fullscreen without the top bar (`Esc` leaves) |
| `F12` / `H` | Performance overlay / help |

Single-image mode also has buttons at the bottom (Delete, Previous, Next,
Save). The corner thumbnails and the info box show how many images are in
`save/` and `delete/`. The 🗁 button opens the working folder in your file manager.

## Language

The interface is in Swedish if your system language is Swedish, otherwise in
English. You can also pick the language under ⚙ Settings. To add a language,
translate the `tr!` calls (see `src/i18n.rs`). There is no automatic translation.

## Speed

* JPEGs are decoded straight to screen size: 1/2–1/8 IDCT scaling
  (`jpeg-decoder`), then exact SIMD resizing (`fast_image_resize`). Full
  resolution is decoded only when you zoom in.
* A thread pool preloads 8 images ahead and 2 behind (configurable). Priority
  follows your browsing direction, and stale jobs are dropped when you jump.
* Pixels are converted in the worker threads. The GUI thread only uploads
  finished textures, within a per-frame time budget.
* The grid uses the embedded EXIF thumbnail when its aspect ratio matches.

## Cloud folders (Dropbox, Google Drive, iCloud)

Point the app at the locally synced folder. Moving files to `save/` and
`delete/` is just a rename, which the cloud client syncs as a move. Online-only
files are detected (via file attributes on Windows, `SF_DATALESS` on macOS)
and fetched in the background 40 images ahead of you. The **Download all now**
button fetches the whole folder. To keep the folder local permanently, mark it
"Available offline" in the cloud client.

## Data

Settings and sessions (undo log and position) are stored in the OS config and
data directories (`~/.config/epo_rust`, `~/.local/share/epo_rust` on Linux).
Nothing is written to the photo folder except the subfolders. Downloaded ffmpeg
goes into the data directory, and filmstrips are cached in the OS cache
directory (`~/.cache/epo_rust` on Linux).
