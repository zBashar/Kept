# Kept

<img src="docs/banner.jpg" alt="Kept in dark Liquid Glass: tabs, places at the side, files with their own pictures and a large preview">

**Kept is File Explorer, rebuilt for speed.** The window is there in a tenth of a second, a folder with thousands of files is ready in about
half a second, and the whole PC is searched while you type. It keeps the layout and the shortcuts you already know, then adds what was
missing: previews, tags, two windows side by side, ZIP and RAR files that open like folders, and a look you choose yourself. Written in Rust. One small installer, no account.

[What it is](#what-kept-is-and-why-you-would-want-it) · [Get it](#get-it) · [Highlights](#highlights) · [Everything it does](#everything-it-does) · [How fast](#how-fast-it-is) · [In place of File Explorer](#in-place-of-file-explorer) · [Good to know](#good-to-know) · [Build it](#build-it) · [More tools](#more-tools)

## What Kept is, and why you would want it

Kept is a file explorer for Windows, built to be fast. It can stand in place of File Explorer: with one switch, folders, Windows+E and the folder button on the taskbar open Kept, and turning the switch off puts everything back as it was. It is free and asks for no account.

**Fast, and familiar.** Kept keeps the layout and the shortcuts you already know, so there is nothing to learn. What changes is the waiting. In our measurements the window is there in about a tenth of a second, a folder with thousands of files is ready in about half a second, and the whole PC is searched while you type, without waiting for Windows to index anything.

**What File Explorer lacks.** Press Space to see a picture, a whole PDF, a text file, sound or video without opening it. PDF, Illustrator and Photoshop files show their first page as the icon. Give files a colour tag and find them with one click. Put two windows side by side with one shortcut. ZIP, 7z and RAR files open like folders. Group and sort, undo and redo, rename many files at once, and send a file to your phone by scanning a code.

**Make it yours.** Choose one of eight whole styles, from Windows and Mac to Liquid Glass and Kashkool, light or dark, then pick your colour on a wheel and add your own fonts and folder designs. Kept works in English and Arabic, laid out from right to left where it should be. It can also be the Open and Save window of your other programs.

## Get it

1. Download **Kept-Setup.exe** from the [latest release](https://github.com/zBashar/Kept/releases/latest) and open it.
2. Windows may ask first, because the file is not signed: choose **More info**, then **Run anyway**, and say yes when it asks for permission to install.
3. Kept installs like any other app, with a shortcut in the Start menu. A box lets you make it the default in place of File Explorer. The installer file can be deleted afterwards.

For Windows 10 and 11, 64-bit. Kept updates itself, and you can turn that off. To remove it: Settings > Apps > Installed apps, which also gives File Explorer back.
Prefer no installer? **Kept.exe** from the same release runs from any folder.

## Highlights

| | |
| --- | --- |
| <img src="docs/preview.jpg" alt="A PDF opened large over the window, with its pages in a strip at the side"><br>**See it before you open it.** Press Space for pictures, whole PDFs, text files, sound and video. It grows out of the file and goes back into it. | <img src="docs/search.jpg" alt="Search results for poster, with buttons for this folder and the whole PC"><br>**Search that answers while you type.** This folder or the whole PC, without waiting for Windows to index anything. |
| <img src="docs/icons.jpg" alt="Files shown as large icons with their own pictures, and the preview pane at the side"><br>**Files show what is in them.** PDF, Illustrator and Photoshop files wear their first page as the icon. | <img src="docs/tags.jpg" alt="Files with coloured tag dots, and the tags listed at the side"><br>**Tags.** Give files and folders a colour, then find them all with one click, wherever they are. |
| <img src="docs/gallery.jpg" alt="The gallery: one picture large, and all files of the folder in a strip below it"><br>**A gallery.** One file large, the rest in a strip below. The arrow keys go along it. | <img src="docs/picture.jpg" alt="A picture opened large over the window"><br>**One press of Space,** and the file stands large in front of you. Another, and it is gone. |
| <img src="docs/columns.jpg" alt="Column view: each folder opens in the next column"><br>**Tabs, details, icons, gallery and column view,** and two windows side by side with one shortcut. | <img src="docs/zip.jpg" alt="The inside of a ZIP file, shown like any other folder"><br>**A ZIP, 7z or RAR opens like a folder.** Pack into ZIP and 7z, and unpack ZIP, 7z, RAR and tar. |
| <img src="docs/groups.jpg" alt="A folder grouped by type, with a heading and a count over each group"><br>**Group by** type, date or size, and sort inside each group. | <img src="docs/save.jpg" alt="Kept as the Save window of Notepad, with Notepad's own choice of encoding"><br>**Open and Save in other programs.** When a program asks for a file, Kept can be the window that comes, with the program's own options in it. |
| <img src="docs/settings.jpg" alt="The settings panel with the eight styles, light and dark, and the colour"><br>**Settings you can see.** Every change shows at once, and every line says in plain words what it does. | <img src="docs/arabic.jpg" alt="Kept in Arabic, laid out from right to left"><br>**English and Arabic,** laid out from right to left where it should be. |

| | |
|---|---|
| <img src="docs/style-liquid.jpg" alt="Kept in light Liquid Glass"><br>**Liquid Glass.** | <img src="docs/style-clear.jpg" alt="Kept in the Clear style, the desktop bright between dark strips"><br>**Clear.** |
| <img src="docs/style-aero.jpg" alt="Kept in Aero, with a glossy blue glass frame"><br>**Aero.** | <img src="docs/style-frosted.jpg" alt="Kept in dark frosted glass with a little grain"><br>**Frosted.** |
| <img src="docs/style-linux.jpg" alt="Kept in the Linux style, with letters of one width and thin blue lines"><br>**Linux.** | <img src="docs/style-kashkool.jpg" alt="Kept in the Kashkool style, with hard edges and an orange bar"><br>**Kashkool.** |
| <img src="docs/style-mac.jpg" alt="Kept in the Mac style, dark"><br>**Mac.** | <img src="docs/style-windows.jpg" alt="Kept in the Windows style, light"><br>**Windows.** |

## Everything it does

**Find your way**
- Tabs that you can drag along the row, out into a window of their own and into another window, two windows side by side, and details, list, icons from small to extra large, column view and a gallery with one file large
- Group by type, date or size
- Search of the whole PC while you type, from a list of names Kept keeps on your PC
- Tags in colours, folder sizes, finding duplicates and comparing two folders
- An FTP server opens like a folder: copy both ways, new folders, rename and delete
- Phones and cameras on a cable open in Kept, to copy from them and onto them

**Work with files**
- Its own fast copying. Ctrl+Z takes every step back, and Ctrl+Y does it again
- Deleted files go to the Recycle Bin, and Kept asks before anything is replaced
- Rename many files at once, with numbers
- Pack into ZIP and 7z. Unpack ZIP, 7z, RAR and tar. A ZIP, 7z or RAR opens like a folder, and a locked one asks for its password
- Convert pictures to PNG, JPG, WebP or PDF, and save the sound of a video. The original is never written over
- Send files to a phone and back over the Wi-Fi, and download a link straight into a folder

**See before you open**
- Space shows pictures, whole PDFs, text files, Word, Excel and PowerPoint files, sound and video. With Office on the PC they look as they do on paper, without it you read their words. PDFs turn page by page, with a strip of small pages at the side
- PDF, Illustrator and Photoshop files show their first page as the icon. A locked PDF shows a lock, and opens in the preview with its password
- Only what you are looking at is shown. The small **i** adds the details

**Make it yours**
- Eight whole styles: Windows, Mac, Liquid Glass, Aero, Clear, Linux, Kashkool and Frosted, shared with our other programs, and a colour wheel that keeps every word readable
- Light or dark, your own colours and fonts, Mica and glass. Menus are dark when Kept is dark
- Places you do not use can leave the sidebar, and come back
- Folder designs, and a colour for any single folder
- Shortcuts of your own
- English and Arabic

**Take over from Windows, if you want**

Each of these is one switch, off at first, and turning it off puts everything back.

- Kept in place of File Explorer, with Win+E
- Kept for the Open and Save windows of other programs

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

More (`···`) > "Use Kept in place of File Explorer". Folders opened anywhere, Win+E and the folder button on the taskbar then open Kept. It changes only settings of the signed-in person, and the same line takes all of them back. So does "Kept in place of File Explorer" in Settings > Apps. Turn it off before deleting Kept. If Kept is missing or does not answer, the folder opens in File Explorer.

The Recycle Bin, This PC, the network with its shared computers, and libraries open in Kept too. These stay with Windows, because they are not places with files: the taskbar, the desktop and Start, Control Panel, Printers and the list of installed apps. The Open and Save windows of programs have a switch of their own, in Settings > Windows.

## Good to know

Every change is built and checked on a real Windows machine at GitHub (Windows Server 2025). Some parts were only tried there and not yet in daily use:

- The Open and Save windows of programs were tried with Notepad only. If a program does not take a file from Kept, More (`···`) > **Choose in the window of Windows instead** is always there.
- FTP is plain FTP (no FTPS or SFTP), and was tried against a small test server only.
- Sending to a phone was tried with a pretend phone, not a real one.
- Copying to and from a phone on a cable is done by Windows, and was not yet tried with a real phone.
- Video in the preview could not be tried on the test machine, which has no screen or sound card of its own.
- Not tried: Windows 10, screens zoomed above 100%, a second monitor.
- RAR files locked with a password, or made in the newest RAR 7 way, are left to Windows.
- The network was tried with one shared folder on the test machine itself, not between two computers.
- Folder colours show only in Kept.
- Screen readers can't read the window yet.
- The exe is not code-signed, so SmartScreen may ask before the first run.

If you run **Kept.exe** without installing it, turn **Kept in place of File Explorer** off before deleting it. Removing the installed Kept does that for you.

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
| `src/glass.rs`, `src/lens.rs` | The style Liquid Glass: how the glass bends, and its numbers, shared by all our programs |
| `src/field.rs` | Editing one line of text |
| `src/files.rs` | Reading, sorting, searching and watching folders |
| `src/index.rs` | The list of all names on the PC |
| `src/jobs.rs` | Everything that changes files, and undoing it |
| `src/work.rs` | What is asked before and after files are copied, moved or deleted |
| `src/panel.rs` | The small window with the progress and the questions |
| `src/pictures.rs` | Icons and thumbnails |
| `src/shell.rs` | Clipboard, right-click menu, opening files |
| `src/switch.rs`, `src/explorer.rs`, `opener/` | Taking the place of File Explorer |
| `src/settings.rs`, `src/update.rs` | Settings, kept in `%LOCALAPPDATA%\Kept`, and updates |

### Publishing one

- **To try it first:** push to the branch `test`. GitHub builds it, tests it on Windows and replaces the test version. Only copies set up to follow test versions get it.
- **For everyone:** raise the version in `Cargo.toml` and push to `main`. The text of the release page is `docs/releases/v<version>.md`, and changing that file later changes the page.

## More tools

- **[Snipt](https://github.com/zBashar/Snipt)**: screenshots and screen video for Windows, in one small file.
- **[Typt](https://github.com/zBashar/Typt)**: a launcher for Windows. One shortcut for apps, files, icons, logos and sums.
- **[Kashkool](https://astonishing-rugelach-2c60c1.netlify.app)**: free tools for pictures, video, PDFs, text and more, in your browser. In Arabic and English.

## License

MIT, see [LICENSE](LICENSE). Kept uses the `windows` crates (MIT or Apache 2.0), `memchr` (MIT or Unlicense), `flate2` (MIT or Apache 2.0) with `zlib-rs` (Zlib), `qrcodegen` (MIT), `resvg` (MIT or Apache 2.0), `emojis` (MIT or Apache 2.0, with Unicode data under Unicode-3.0), `sevenz-rust2` with `lzma-rust2` (Apache 2.0), `rar-reader` (BSD 2-Clause; a port of libarchive's RAR readers, Copyright 2003-2007 Tim Kientzle, 2011 Andres Mejia, 2018 Grzegorz Antoniak) and libwebp through the `webp` crate (BSD 3-Clause, Copyright 2010 Google Inc.).
