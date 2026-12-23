# Kept - a file explorer for Windows

<img src="docs/banner.png" alt="Kept: a light and a dark window with tabs, a file list and a large preview">

**Kept is File Explorer, rebuilt for speed.** The window is there in a tenth of a second, a folder with thousands of files is ready in about
half a second, and the whole PC is searched while you type. It keeps the layout and the shortcuts you already know, then adds what was
missing: previews, tags, two windows side by side, ZIP and RAR files that open like folders, and a look you choose yourself. One 4.5 MB file. No installer, no account.

[Get it](#get-it) · [Highlights](#highlights) · [Everything it does](#everything-it-does) · [How fast](#how-fast-it-is) · [In place of File Explorer](#in-place-of-file-explorer) · [Good to know](#good-to-know) · [Build it](#build-it) · [More tools](#more-tools)

## Get it

1. Download **Kept.exe** from the [latest release](https://github.com/zBashar/Kept/releases/latest) and put it in a folder you will keep.
2. Open it. Windows may ask first, because the file is not signed: choose **More info**, then **Run anyway**.
3. That is all. Kept updates itself, and you can turn that off.

For Windows 10 and 11, 64-bit. Nothing on your PC changes until you flip one of Kept's own switches, and each switch takes everything back when you turn it off.

## Highlights

| | |
| --- | --- |
| <img src="docs/preview.png" alt="A dark window with a picture shown large beside the file list"><br>**See it before you open it.** Press Space for pictures, whole PDFs, text files, sound and video, right beside the list. | <img src="docs/search.png" alt="Search results for poster, with buttons for this folder and the whole PC"><br>**Search that answers while you type.** This folder or the whole PC, without waiting for Windows to index anything. |
| <img src="docs/side-by-side.png" alt="Two Kept windows side by side, one light and one dark"><br>**Two windows side by side** with one shortcut, plus tabs, details, icons and column view. | <img src="docs/tags.png" alt="Files with coloured tag dots, and the tags listed at the side"><br>**Tags.** Give files and folders a colour, then find them all with one click, wherever they are. |
| <img src="docs/zip.png" alt="The inside of a ZIP file, shown like any other folder"><br>**A ZIP or RAR opens like a folder.** Pack into ZIP and 7z, and unpack ZIP, 7z, RAR and tar. | <img src="docs/phone.png" alt="A QR code to scan with a phone"><br>**Send to a phone.** Scan the code and the file is on the phone, over your own Wi-Fi. The phone can send back, too. |
| <img src="docs/settings.png" alt="The settings panel with eight looks, colours and accent colours"><br>**Settings you can see.** Every change shows at once, and every line says in plain words what it does. | <img src="docs/arabic.png" alt="Kept in Arabic, laid out from right to left, in the Mac look"><br>**English and Arabic,** laid out from right to left where it should be. |

<img src="docs/looks.png" alt="Six of Kept's looks: Windows, Mac, Aero, Vista, Sand and Kashkool">

## Everything it does

**Find your way**
- Tabs, two windows side by side, and details, icons and column view
- Search of the whole PC while you type, from a list of names Kept keeps on your PC
- Tags in colours, folder sizes, finding duplicates and comparing two folders
- An FTP server opens like a folder

**Work with files**
- Its own fast copying. Ctrl+Z takes every step back
- Deleted files go to the Recycle Bin, and Windows asks before anything is replaced
- Rename many files at once, with numbers
- Pack into ZIP and 7z. Unpack ZIP, 7z, RAR and tar. A ZIP or RAR opens like a folder
- Convert pictures to PNG, JPG, WebP or PDF, and save the sound of a video. The original is never written over
- Send files to a phone and back over the Wi-Fi, and download a link straight into a folder

**See before you open**
- Space shows pictures, whole PDFs, text files, sound and video
- Only what you are looking at is shown. The small **i** adds the details

**Make it yours**
- Eight whole looks: Windows, Mac, Liquid, Aero, Vista, Sand, Midnight and Kashkool
- Light or dark, your own colours and fonts, Mica and glass
- Folder designs, and a colour for any single folder
- Shortcuts of your own
- English and Arabic

**Take over from Windows, if you want**

Each of these is one switch, off at first, and turning it off puts everything back.

- Kept in place of File Explorer, with Windows + E
- Kept for the Open and Save windows of other programs
- A Start menu: press the Windows key, type a name, press Enter
- A clipboard history on Windows + V, with pictures, files, pins and emoji

<img src="docs/clipboard.png" width="49%" alt="The clipboard history, light and dark"> <img src="docs/start.png" width="49%" alt="Kept's Start menu, with a list of programs and a search for Notepad">

**Works with your other tools**
- [Snipt](https://github.com/zBashar/Snipt), [Typt](https://github.com/zBashar/Typt) and [Kashkool](https://astonishing-rugelach-2c60c1.netlify.app) each get a button with their actions for the selected file
- Add any tool of your own with one small text file, see [docs/tools.md](docs/tools.md)

## How fast it is

Measured on a Windows machine at GitHub, against File Explorer on the same machine:

| | Kept | File Explorer |
| --- | --- | --- |
| The window is there | 0.1 s | 0.85 s |
| A big folder is ready | 0.6 s | 2.7 s |
| Copying 10,000 small files | 6 to 10 s | 20 to 23 s |
| Reading and sorting 100,000 files | 0.13 s | |
| A search of the whole PC | 0.07 s | |
| Memory with a window open | 72 MB | |
| Memory while waiting in the background | 13 MB | |

The first list of a whole disk takes a few minutes, once. After that it keeps itself up to date. Push the branch `speed` to time it again.

## In place of File Explorer

More (`···`) > "Use Kept in place of File Explorer". Folders opened anywhere, Windows + E and the folder button on the taskbar then open Kept. It changes only settings of the signed-in person, and the same line takes all of them back. So does "Kept in place of File Explorer" in Settings > Apps. Turn it off before deleting Kept. If Kept is missing or does not answer, the folder opens in File Explorer.

These stay with Windows: the taskbar, the desktop, the Recycle Bin, Control Panel and other places that are not real folders. Start and the Open and Save windows of programs have switches of their own, in Settings > Windows.

## Good to know

Every change is built and checked on a real Windows machine at GitHub (Windows Server 2025). Some parts were only tried there and not yet in daily use:

- The Open and Save windows of programs were tried with Notepad only. If a program does not take a file from Kept, **Back to the window of Windows** is always there.
- FTP is plain FTP (no FTPS or SFTP), for looking in and copying out, and was tried against a small test server only.
- Sending to a phone was tried with a pretend phone, not a real one.
- Video in the preview could not be tried on the test machine, which has no screen or sound card of its own.
- Not tried: Windows 10, screens zoomed above 100%, a second monitor.
- RAR files locked with a password, or made in the newest RAR 7 way, are left to Windows.
- Network, phone and zip folders inside "This PC" open only by their address or in File Explorer.
- Folder colours show only in Kept.
- Screen readers can't read the window yet.
- The exe is not code-signed, so SmartScreen may ask before the first run.

Turn **Kept in place of File Explorer** off before deleting Kept.

## Build it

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

### Publishing one

- **To try it first:** push to the branch `test`. GitHub builds it, tests it on Windows and replaces the test version. Only copies with **Test versions** on get it.
- **For everyone:** raise the version in `Cargo.toml` and push to `main`. The text of the release page is `docs/releases/v<version>.md`, and changing that file later changes the page.

## More tools

- **[Snipt](https://github.com/zBashar/Snipt)**: screenshots and screen video for Windows, in one small file.
- **[Typt](https://github.com/zBashar/Typt)**: a launcher for Windows. One shortcut for apps, files, icons, logos and sums.
- **[Kashkool](https://astonishing-rugelach-2c60c1.netlify.app)**: free tools for pictures, video, PDFs, text and more, in your browser. In Arabic and English.

## License

MIT, see [LICENSE](LICENSE). Kept uses the `windows` crates (MIT or Apache 2.0), `memchr` (MIT or Unlicense), `flate2` (MIT or Apache 2.0) with `zlib-rs` (Zlib), `qrcodegen` (MIT), `emojis` (MIT or Apache 2.0, with Unicode data under Unicode-3.0), `sevenz-rust2` with `lzma-rust2` (Apache 2.0), `rar-reader` (BSD 2-Clause; a port of libarchive's RAR readers, Copyright 2003-2007 Tim Kientzle, 2011 Andres Mejia, 2018 Grzegorz Antoniak) and libwebp through the `webp` crate (BSD 3-Clause, Copyright 2010 Google Inc.).
