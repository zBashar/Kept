# Kept

A fast file explorer for Windows, written in Rust. It follows the theme of Windows and keeps the layout and the shortcuts people know, and adds what is missing.

- Large folders open at once, and the whole PC is searched while you type.
- Its own look when you want one: colours, fonts, sizes, a Mac style, and colours for single folders.
- It can take the place of File Explorer, and gives it back with one click.
- Deleted files go to the Recycle Bin, Windows asks before anything is replaced, and Ctrl+Z takes every step back.

It is a test version, not finished yet.

## In place of File Explorer

More (`···`) > "Use Kept in place of File Explorer". Folders opened anywhere, Windows + E and the folder button on the taskbar then open Kept. It changes only settings of the signed-in person, and the same line takes all of them back. So does "Kept in place of File Explorer" in Settings > Apps. Turn it off before deleting Kept. If Kept is missing or does not answer, the folder opens in File Explorer.

These stay with Windows: the taskbar, the desktop and Start, the Open and Save windows inside other programs, the Recycle Bin, Control Panel and other places that are not real folders.

## Build

`./build.sh` on Linux or WSL, with Rust (`rustup target add x86_64-pc-windows-gnu`) and `g++-mingw-w64-x86-64-posix`. The result is one small program, `build/Kept.exe`, that needs nothing else. `./build.sh test` also builds `build/tests.exe`, to run on Windows.

## Where things are

| File | What it does |
| --- | --- |
| `Cargo.toml` | The version |
| `src/app.rs` | Starting, and what all windows share |
| `src/window.rs` | One window: its tabs and what happens to its files |
| `src/input.rs`, `src/menus.rs`, `src/drop.rs` | Keys and mouse, menus, dragging |
| `src/describe.rs` | Tells Windows what a window is made of, for screen readers and for tools that capture one panel, such as Snipt |
| `src/paint.rs` | What the window looks like |
| `src/look.rs` | Every colour, font, size and icon, and the themes |
| `src/field.rs` | Editing one line of text |
| `src/files.rs` | Reading, sorting, searching and watching folders |
| `src/index.rs` | The list of all names on the PC |
| `src/jobs.rs` | Everything that changes files, and undoing it |
| `src/pictures.rs` | Icons and thumbnails |
| `src/shell.rs` | Clipboard, right-click menu, opening files |
| `src/switch.rs`, `src/explorer.rs`, `opener/` | Taking the place of File Explorer |
| `src/settings.rs`, `src/update.rs` | Settings, kept in `%LOCALAPPDATA%\Kept`, and updates |

## Known limits

- Network, phone and zip folders inside "This PC" open only by their address or in File Explorer.
- Folder colours show only in Kept.
- Screen readers can't read the window yet.
- English only.

## License

MIT, see [LICENSE](LICENSE). Kept uses the `windows` crates (MIT or Apache 2.0), `memchr` (MIT or Unlicense), `flate2` (MIT or Apache 2.0) with `zlib-rs` (Zlib), `qrcodegen` (MIT), `emojis` (MIT or Apache 2.0, with Unicode data under Unicode-3.0), `sevenz-rust2` with `lzma-rust2` (Apache 2.0), `rar-reader` (BSD 2-Clause; a port of libarchive's RAR readers, Copyright 2003-2007 Tim Kientzle, 2011 Andres Mejia, 2018 Grzegorz Antoniak) and libwebp through the `webp` crate (BSD 3-Clause, Copyright 2010 Google Inc.).
