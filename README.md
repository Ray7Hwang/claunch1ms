<div align="center">

<img src="assets/icon.svg" alt="" width="96">

# claunch1ms

**A small, steady icon launcher for Windows.**<br>
Press a key, click an icon. A CLaunch alternative that takes your CLaunch pages over.

[![CI](https://github.com/Ray7Hwang/claunch1ms/actions/workflows/ci.yml/badge.svg)](https://github.com/Ray7Hwang/claunch1ms/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Ray7Hwang/claunch1ms)](https://github.com/Ray7Hwang/claunch1ms/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

English | [繁體中文](README.zh-TW.md) | [简体中文](README.zh-CN.md)

</div>

Press <kbd>Alt</kbd>+<kbd>Q</kbd>, or double-click the desktop. Your programs,
folders and links are there, each where you put it. Click one, or type a letter or
two of its name, and the launcher is out of the way again.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/launcher-dark.png">
  <img src="docs/images/launcher-light.png" alt="The launcher: a grid of icons on pages" width="500">
</picture>

## Why claunch1ms

- **It is there at once.** About 20 ms from the key to the window, most of them for
  the picture behind its glass.
- **It does not go away.** Should it ever crash or hang, a tiny guard starts it again.
- **You do not notice it.** It uses no measurable CPU time while nothing happens, well
  under 1% of one core while the mouse moves, and 10 to 16 MB of private memory, guard
  included. The settings are a process of their own,
  gone when you close them.
- **It keeps to itself.** No account, no telemetry, no updates behind your back. It
  goes online only when you press *Check for updates*. What is behind the glass is copied
  from the screen, kept in memory while the launcher is shown, and never saved.
- **One file.** Nothing to install. Written in Rust, with an interface made in
  [Slint](https://slint.dev) and drawn by the CPU alone.

## Getting started

1. Download `claunch1ms.exe` from the
   [latest release](https://github.com/Ray7Hwang/claunch1ms/releases/latest) and put it
   where it can stay, such as `D:\Tools\claunch1ms`.
2. Start it. If you use CLaunch, its pages are taken over; if not, you get a few
   icons to begin with.
3. Drag programs, files, folders or web addresses into the window.
4. Turn on *Start with Windows* in the settings.

The file is not signed, so Windows SmartScreen may warn about it: choose
*More info*, then *Run anyway*. The release page has its SHA-256 checksum.

You need 64-bit Windows 10 or 11. To update, quit claunch1ms from the tray menu and
replace the file. To remove it, turn off *Start with Windows*, quit, and delete the
file and its config folder.

## Coming from CLaunch

The first start reads the settings of CLaunch 4 and takes over pages, items with
their arguments and icons, the grid and the hotkeys. CLaunch's own files are only
read, never changed. You can do it again at any time with
*Settings → General → Take over from CLaunch*.

Quit CLaunch before you start claunch1ms for good: two programs cannot have the same
hotkey.

Left out on purpose: submenus, skins, plugins and CLaunch's own functions, such as
suspending the screen saver. The import tells you which items it could not take over.

## Using it

| Do this | To |
|---|---|
| <kbd>Alt</kbd>+<kbd>Q</kbd>, double-click the desktop, or push the pointer into a corner | Show the launcher (each can be changed or turned off) |
| Click the magnifier, or just type | Search all pages; Chinese names also by pinyin, in full or by initials |
| Arrow keys, <kbd>Enter</kbd> | Choose and open |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> or <kbd>Ctrl</kbd>+click | Open, and keep the launcher there |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | Open as administrator |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd>, <kbd>Ctrl</kbd>+<kbd>1</kbd>…<kbd>9</kbd>, wheel over the tabs | Change the page |
| Drag an edge of the window | Resize it; every icon stays in its place, and what no longer fits is a turn of the wheel away (<kbd>Shift</kbd>+wheel: sideways) |
| Double-click an edge | Fit the window to all icons |
| <kbd>Ctrl</kbd>+wheel | Larger or smaller icons |
| Drag an icon | Move it, also to another page |
| Drop a file on a program | Open the file with it, or add it there |
| <kbd>Alt</kbd>+<kbd>Enter</kbd>, <kbd>Delete</kbd> | Properties, remove |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> | Undo |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> | Settings |
| <kbd>Esc</kbd> | End the search, then hide |

An item can have a hotkey of its own, run as administrator, or go to the program's
window if it is already open.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/settings-dark.png">
  <img src="docs/images/settings-light.png" alt="The settings window" width="783">
</picture>

## The config file

Everything is in `config.toml`: in a folder `config` beside the program, or in
`%APPDATA%\claunch1ms` if the program's folder cannot be written to. You can edit it
while claunch1ms runs; it is read again when you save it. If there is a mistake in it,
claunch1ms keeps working with the last good version and writes the line to
`claunch1ms.log`.

`config.bak.toml` is the version before the last change, and `backup` has one version
for each of the last 15 days on which something changed.

```toml
[general]
language = "en"              # "en", "zh-TW", "zh-CN"; leave out: as Windows
theme = "system"             # "system", "light", "dark"
hide_after_launch = true
hide_on_leave = true         # when it was called with the mouse
hide_delay_ms = 300

[layout]
columns = 8
rows = 5
# width = 640.0              # set by dragging the window's edges; then these count,
# height = 400.0             # not columns and rows
icon_size = 40.0
gap = 6.0                    # between one icon with its name and the next
show_names = true
name_size = 12.0             # grows with Windows' "Text size"
transparency = 60            # of the background, in percent, up to 90
glass = true                 # what is behind is blurred
motion = true                # light follows the pointer, the icon under it grows
font = ""                    # empty: the font of Windows

[triggers]
hotkey = "Alt+Q"             # empty: none
desktop_double_click = true
corner = "none"              # "top-left", "top-right", "bottom-left", "bottom-right"
corner_needs_button = true   # only with a mouse button held

[[page]]
name = "Main"

[[page.item]]
row = 0
col = 0
name = "Notes"
kind = "program"             # "document", "folder", "url", "app", "shell"
target = '%windir%\System32\notepad.exe'
# All of these may be left out:
args = 'D:\notes.txt'
work_dir = 'D:\'
icon = 'C:\icons\notes.ico'  # or 'file.dll,3'
hotkey = "Ctrl+Alt+N"
show = "maximized"           # "normal", "minimized"
admin = false
switch_to = true             # go to its window if it has one open
```

## Building it yourself

With the [Rust toolchain](https://rustup.rs) and the Visual Studio Build Tools:

```sh
git clone https://github.com/Ray7Hwang/claunch1ms
cd claunch1ms
cargo build --release    # target/release/claunch1ms.exe
```

[ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how it works,
[CONTRIBUTING.md](CONTRIBUTING.md) how to take part, and
[SECURITY.md](SECURITY.md) how to report a security problem.

## License

[MIT](LICENSE). The interface uses Slint under its
[Royalty-free License 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md).
The licenses of everything else in the program come with each release, in
`THIRD-PARTY-LICENSES.txt`.

claunch1ms is an independent project. It is not connected with CLaunch or its author,
nor endorsed by them; CLaunch is named only to say what claunch1ms can take over.
