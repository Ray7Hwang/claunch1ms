# Architecture

claunch1ms waits all day for one key press. Everything here follows from that: it must
be there at once, must not go away, and must cost nothing in between.

## One file, several processes

```mermaid
flowchart LR
    G["guard<br/>claunch1ms.exe"] -- "starts, and starts again" --> D["background program<br/>--daemon"]
    D -- "opens" --> S["settings, properties<br/>--settings, --item"]
    D -- "asks" --> O["opens an item<br/>--open"]
    D -- "asks" --> I["fetches icons<br/>--icons"]
    I -- "writes" --> F[("icons")]
    F --> D
    S <--> C[("config.toml")]
    D <--> C
```

- The **guard** starts the background program and sleeps. Once a minute it asks whether
  the program still answers. If it crashed, was killed or hangs, it is started again,
  more slowly if it keeps failing.
- The **background program** has the launcher's window, the hotkeys and the tray icon.
- **Settings** and **properties** are processes of their own: when the window closes, all
  of its memory is gone.
- **Opening an item** and **fetching icons** go through the Windows shell, which loads
  extensions of other programs into whoever asks. Helpers ask, and end right after, so
  the background program is as small after weeks as on its first day.

## The config

Two processes change it. Each change reads the file, changes it and writes it back while
holding a lock file. It is written to the side, flushed, and moved into place, so a power
cut leaves a whole file. The processes tell each other *that* something changed, never
*what*: they read the file.

## Showing the launcher

The window is made once, then only shown and hidden. It is placed on the screen the
pointer is on, in that screen's scale, and uncovered only when it has been drawn, so it
never flashes what it showed the last time. [Slint](https://slint.dev) draws it with the
CPU: no graphics driver is loaded, which is most of what a window costs in memory.

The names under the icons are drawn once and kept as pictures: laying out a hundred of
them took longer than everything else together.

## The glass and the light

Behind the launcher, which is transparent, there is always a second window. Into it goes
what is behind both, blurred, and over that Windows' compositor draws the tint and the
light around the pointer. That light always covers what a window draws itself, hence two
windows; and it follows the pointer without the launcher being drawn anew.

Windows could blur by itself, but where its "Transparency effects" are off it shows a
plain color instead. So that part of the screen is copied in the moment before the
launcher appears, on a thread of its own while the icons are being drawn, and let go of
when the launcher is hidden. It is never written anywhere. While the launcher is moved,
Windows leaves it out of such copies, so that it can look again.

An icon grows in steps that are computed beforehand, each drawn pixel for pixel. What
counts is what can be seen of it, not the size of its file: so all of them grow to the
same size, and none leaves its cell.

## Threads of the background program

- The **main** thread owns the windows. Everything arrives there as a `Notice`, one at a
  time and never from within a callback of the window toolkit.
- The **input** thread takes the hotkeys and, if the desktop or a corner is wanted, sees
  the mouse events in a low-level hook. It only compares numbers; whether a click was on
  an empty spot of the desktop is asked on another thread, which may wait.
- One more thread waits for changes of the config's folder.

## The crates

| crate | is |
|---|---|
| `claunch1ms-core` | what needs no operating system: config, search, hotkeys, texts, reading CLaunch's settings |
| `claunch1ms-win` | everything asked of Windows, with *all* the unsafe code, behind safe functions |
| `claunch1ms-ui` | the windows, in Slint |
| `claunch1ms` | the program: which processes there are and what they do |

The other crates forbid unsafe code. (Slint generates some of its own inside
`claunch1ms-ui`.)
