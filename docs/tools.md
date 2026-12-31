# Linking a tool with Kept

A tool puts one text file (UTF-8) into `%LOCALAPPDATA%\Kept\tools`, for example `snipt.txt`, and removes it when it is uninstalled. Kept reads the file whenever a menu opens, so nothing has to be restarted. Nothing runs until someone chooses a line.

```
name=My tool
program=C:\Tools\MyTool.exe
place=My tool|%USERPROFILE%\Pictures\My tool
button=Start something|start
file=Open in My tool|.png .jpg|--open "%1"
page=Compress|.png .jpg|https://example.com/compress
```

| Line | What it adds |
| --- | --- |
| `name` | The name in the menus. Needed. |
| `program` | The program the lines below start. If it is not there, the tool is left out. |
| `place` | A folder in the sidebar: name, then path. |
| `button` | A line under Tools: name, then the words the program gets. |
| `file` | A line for files, under Tools and in the right-click menu: name, kinds of files (`*` for all), then the words. `%1` is the file. Several files start it several times. |
| `page` | The same, for a web page: the files are copied, the page opens, and Ctrl+V puts them in. Only `https://`. |

`%NAME%` works in paths. Lines that are not known are ignored. Snipt, Typt, Dockt and Kashkool are built in, until they bring a file with the same name.
