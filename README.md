# Kept

A file explorer for Windows. It follows the theme of Windows and keeps the layout and the shortcuts people know, and adds what is missing.

This is the base, not finished yet.

## Build

`./build.sh` on Linux or WSL, with `g++-mingw-w64-x86-64-posix`. The result is one small program, `build/Kept.exe`, that needs nothing else. `./build.sh test` also builds `build/tests.exe`, to run on Windows.

## Where things are

| File | What it does |
| --- | --- |
| `src/version.h` | The name and the version |
| `src/look.*` | Colours, fonts and icons, from the theme of Windows |
| `src/paint.cpp` | What the window looks like |
| `src/window.cpp` | What the window does: tabs, keys, mouse, menus, dragging |
| `src/field.*` | Editing one line of text |
| `src/files.cpp` | Reading, searching and watching folders |
| `src/jobs.cpp` | Everything that changes files, and undoing it |
| `src/pictures.cpp` | Icons and thumbnails |
| `src/shell.cpp` | Clipboard, right-click menu, opening files |
| `src/settings.cpp` | Settings, kept in `%LOCALAPPDATA%\Kept` |

## Known limits

- Network, phone and zip folders inside "This PC" open only by their address or in Windows' own explorer.
- Screen readers can't read the window yet.
- English only.
