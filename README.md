# Easy Photo Organizer (epo)

**🇸🇪 [Läs på svenska](README_SE.md)**

An extremely fast photo sorter.

Go through large photo folders with one key press per image. Images are moved
into the `save/` and `delete/` subfolders (plus optional category folders 1–9)
of the working folder. Written in Rust (egui), it runs on Windows, Linux and macOS.

Nothing is ever really deleted: `delete/` is an ordinary folder that you empty yourself.

## Installation

Ready-made builds are on the **[Releases](https://github.com/klalle/Easy-Photo-Organizer/releases/latest)** page.

### Linux (x86_64)

1. Download `epo-<version>-linux-x86_64.tar.gz` from the [latest release](https://github.com/klalle/Easy-Photo-Organizer/releases/latest).
2. Extract and run:
   ```sh
   tar -xzf epo-*-linux-x86_64.tar.gz
   ./epo-*-linux-x86_64/epo
   ```
   Put `epo` in `~/.local/bin` if you want to start it from anywhere.

Requires glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 or later).

### Windows and macOS

Ready-made Windows and macOS binaries are coming soon. Until then you can
build it yourself with [Rust](https://rustup.rs):

```sh
git clone https://github.com/klalle/Easy-Photo-Organizer.git
cd Easy-Photo-Organizer
cargo run --release
```

## Building from source

```sh
cargo run --release -- /path/to/photos     # or start without arguments and choose a folder
```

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
| `F11` / `F12` / `H` | Fullscreen / performance overlay / help |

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
Nothing is written to the photo folder except the subfolders.
