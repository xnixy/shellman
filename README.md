# shellman

I wanted Windows 11 to look and feel the way I want, so I'm replacing the shell. shellman takes
the place of `explorer.exe`: its own top bar, dock, desktop, launcher, Alt+Tab, Task View,
control centre, file manager, terminal, photo viewer, settings and task manager, written in Rust.

Everything is drawn with [GPUI](https://www.gpui.rs/), the UI framework from the Zed editor, and
follows one accent colour and light or dark mode. The bits of the shell that sit on the desktop
(the bar, the dock, the launcher and so on) are frosted glass; the apps are proper windows made
of the same glass, so they look like they belong together. shellman's own apps have their own
icons in your accent colour, and the other apps on your dock get matching ones from the built-in
Neon icon pack. You can swap that for an icon theme you like, or a folder of your own icons.

I use it every day as my real shell. It's still a personal project and a lot is unfinished, so
expect rough edges. What's done, what's not and why things work the way they do is in
[docs/PLAN.md](docs/PLAN.md) (my working notes, long and detailed).

## Screenshots

### Files

Tabs, a Places sidebar you can fold away, grid and list views with thumbnails, tags, and drag and
drop to and from other apps. It can also stand in for other apps' Open and Save dialogs.

![Files home view](docs/screenshots/files.png)

### Terminal

Tabs and split panes, profiles, find in the scrollback, and mouse support for the programs that
want it. It runs on its own copy of ConPTY, so it doesn't depend on the one your Windows has.

![Terminal split in two with the find bar open](docs/screenshots/terminal.png)

### Task Manager

Processes grouped by app (with their icons), live graphs, services and startup apps.

![Task Manager, Performance page](docs/screenshots/task-manager.png)

### Photos

A picture viewer (zoom, pan, rotate, full screen, animated GIFs and WebPs, HEIC and AVIF when
Windows has their codecs) and a library of your Pictures folder, and any others you add, sorted
by the month each photo was taken. The installer puts it in pictures' "Open with"; making it the
app pictures open in is up to you, in Settings > Default apps.

### Settings

Theme, accent, how see-through the glass is, icon packs, display, sound, default apps, Windows
Update, startup apps, accessibility and privacy, and everything about the dock, top bar,
launcher and terminal.

![Settings, Appearance page](docs/screenshots/settings.png)

### Installer

One file. Pick a folder and what you want it to change, and that's it.

![shellman Installer](docs/screenshots/installer.png)

### Control centre

Wi-Fi, Bluetooth, sound in and out, brightness for each screen, what's playing, and lock, sleep,
restart, shut down and sign out. It opens from the right end of the top bar.

![Control centre](docs/screenshots/control-centre.png)

### Dock

Hover an app to see its windows. Drag icons around, drop files on them, and watch badges and
progress bars. The Recycle Bin lives at the end. Every app gets a tile from the Neon pack.

![The dock](docs/screenshots/dock.png)

![Dock with window previews](docs/screenshots/dock-previews.png)

### Top bar

The "now" pill shows your next event or what's playing. The calendar is under the clock and
notifications are under the bell.

![The now pill beside the clock](docs/screenshots/now-pill.png)

| Calendar | Notifications |
|---|---|
| ![Calendar panel](docs/screenshots/calendar.png) | ![Notifications panel](docs/screenshots/notifications.png) |

### Desktop widgets

Today (calendar and weather) and Now playing, under the tray.

![The Today widget under the tray](docs/screenshots/widgets.png)

## Before you try it

shellman really replaces your shell if you let it. Installing it doesn't do that on its own:
making it the shell is a separate switch, off unless you turn it on. If you do turn it on and
something goes wrong, here's how to get Explorer back:

- Hold **Shift** while you sign in. shellman steps aside and starts Explorer.
- Or press Ctrl+Alt+Del, open Task Manager, Run new task, `explorer.exe`. Then uninstall
  shellman from Settings > Apps, or run `shellman-session.exe --uninstall` from its folder.
- Or from Run new task, `cmd`, then
  `reg delete "HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon" /v Shell /f`
  and sign out and back in.

It only changes things for your own Windows account. Other accounts on the PC keep Explorer.

## Install

Download `shellman-<version>-setup.exe` from the
[latest release](https://github.com/xnixy/shellman/releases/latest), or build it yourself (see
below). Run it:

- Pick a folder. The default is `%LOCALAPPDATA%\Programs\shellman`, no admin rights needed.
- Optional switches, all off by default: make shellman your shell from the next sign-in,
  make shellman Terminal the default terminal, and use shellman Files for other apps' Open and
  Save dialogs.
- "Also install Blurman" (on unless it is already there) gets Blurman from the Microsoft Store
  without opening the Store. It is an app of its own: uninstalling shellman keeps it unless you
  tick "Also remove Blurman".
- Click Install.

Running a newer setup over an existing install updates it and keeps your settings.

### Updates

An installed shellman updates itself. About 5 minutes after you sign in, and then once a day,
it asks GitHub whether there's a newer release. If there is, it downloads the setup file and
checks it before running anything: every release is signed with my release key, and shellman
has the public half of that key built in, so a file I didn't sign, one that was changed on the
way, or an older release is refused. Then it installs quietly. It waits while something is
fullscreen (a game, a video, a presentation) or while files are being copied. The apps restart
by themselves; the shell process itself switches over the next time you sign in. It never signs
you out.

You can turn this off in Settings > About > Update automatically. The same page has Check now,
the version you're running and a link to the release notes. What it did each time is in
`%LOCALAPPDATA%\shellman\session.log`.

A copy you built and ran from `target\release` never updates itself; only an installed one does.

## Uninstall

Settings > Apps > Installed apps > shellman > Uninstall.

It puts back everything it changed (the shell, the default terminal, the Open and Save dialogs),
closes shellman's apps and removes its files and shortcuts. You can also tell it to remove your
settings. If shellman is the shell running right then, it keeps running until you sign out and
the files go when you sign back in.

## Building

You need Windows 11 and a current Rust toolchain.

```
cargo build --release --workspace
target\release\shellman-installer.exe --pack target\release
```

The setup file ends up in `target\dist`.

While working on it I skip the setup file and use the command-line tool instead:

```
target\release\shellman-setup.exe install --from target\release
target\release\shellman-setup.exe update --from target\release --restart
target\release\shellman-setup.exe uninstall --revert
```

`shellman-setup --help` lists everything it can do.

Releases are made with `cargo xtask release --version X.Y.Z`: it builds, packs, signs the setup
file and writes release notes from the commits since the last release, and only publishes it on
GitHub with `--publish`. The signing key is in my password manager, not in the repo; see
"Install and update" in `docs/PLAN.md`.

The Neon icon pack is generated: edit `tools/neon/make.py` and run `python tools/neon/make.py`.

## What's in here

| Folder | What it is |
|---|---|
| `apps/session` | The shell process Windows starts at sign-in. It starts everything else and keeps an eye on it |
| `apps/bar` | Top bar, tray, dock, notifications and the calendar |
| `apps/desktop`, `apps/shelf` | Wallpaper, the file shelf and the desktop widgets |
| `apps/launcher`, `apps/switcher`, `apps/taskview` | The launcher, Alt+Tab and Task View (Win+Tab) |
| `apps/control` | The control centre |
| `apps/files`, `apps/pickhook` | Files, and the hook that gives other apps its Open and Save dialogs |
| `apps/terminal` | Terminal, with its bundled ConPTY |
| `apps/settings`, `apps/tasks` | Settings and Task Manager |
| `apps/photos` | Photos: the picture viewer and the library of your photos |
| `apps/elevate` | The administrator helper: anything that needs admin rights, behind a UAC prompt |
| `apps/setup`, `apps/installer` | The command-line setup tool (`shellman-setup`) and the one-file installer |
| `apps/update`, `crates/update` | Automatic updates: finding, checking and installing a new release |
| `xtask` | The release command (`cargo xtask release`) |
| `crates/gpui-ui` | What every window shares: the palette, the controls, glass surfaces, menus |
| `crates/core`, `crates/ui` | Windows plumbing, the theme and the glass itself |
| `crates/icons`, `assets/icon-packs/neon` | shellman's own app icons, and the Neon icon pack |

## Known problems

- shellman's own apps and panels sometimes opened slowly after a few idle minutes. I couldn't
  make it happen again in testing (5 to 15 minutes idle). The one big cost I found, Windows
  Defender scanning each app the first time it runs after an install or update, is now paid in
  advance. If you still see it, please open an issue.

## Licence

Copyright (C) 2026 xnixy. shellman is free software under the GNU General Public License,
version 3 or any later version: see [LICENSE](LICENSE). You can use it, change it and share
it, and if you share a changed version, you share its source under the same licence.

The bundled ConPTY is Microsoft's, under the MIT licence: see
[third_party/conpty](third_party/conpty).
