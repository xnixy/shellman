# shellman

I wanted Windows 11 to look and feel the way I want, so I'm replacing the shell. shellman takes
the place of `explorer.exe`: its own top bar, dock, desktop, launcher, Alt+Tab, Task View,
control centre, file manager, terminal, settings and task manager, written in Rust.

The look pairs two shared layers, all following one accent colour and light/dark mode:

- **Glasshouse shell surfaces** (`bar`, `dock`, `control`, `launcher`, `switcher`, `taskview`,
  `shelf`): frosted-glass pills and popovers sitting directly on the desktop.
- **Guesthouse GPUI apps** (`Files`, `Terminal`, `Settings`, `Task Manager`, `Installer`): native
  GPU-accelerated `gpui` windows built on a shared component library (`crates/gpui-ui`) with
  unified sidebars, rounded cards, header chrome, and crisp custom typography.

I use it every day as my real shell. It's still a personal project and a lot is unfinished, so
expect rough edges. What's done, what's not and why things work the way they do is in
[docs/PLAN.md](docs/PLAN.md) (my working notes, long and detailed).

## Screenshots

### Files

GPUI file manager with tabs, collapsible Places sidebar, grid/list views, thumbnails, metadata
badges, tags, and native drag-and-drop.

![Files home view in GPUI](docs/screenshots/files.png)

### Terminal

GPUI terminal on a bundled ConPTY with split panes, tabs, profile switcher, scrollback find,
selection, and mouse reporting.

![Terminal split in two with the find bar open](docs/screenshots/terminal.png)

### Task Manager

Processes, live performance graphs, services, and startup apps in a unified GPUI sidebar layout.

![Task Manager, Processes page](docs/screenshots/task-manager.png)

### Settings

Appearance (theme, accent, frosted/subtle/opaque clarity, sidebar mode), display, sound, default
apps, Windows Update, startup apps, accessibility, privacy, and configuration for the dock, top
bar, launcher and terminal.

![Settings, Appearance page](docs/screenshots/settings.png)

### Installer

Self-contained GPUI setup wizard for install folder selection, Start Menu shortcuts, Open/Save
dialog hooks, default terminal registration, shell replacement, and Firefox theming.

![shellman Installer wizard](docs/screenshots/installer.png)

### Control centre

Wi-Fi, Bluetooth, audio output and microphone controls, per-monitor brightness sliders, media
transport, and lock, sleep, restart, shut down and sign out from the top bar's right end.

![Control centre](docs/screenshots/control-centre.png)

### Dock

Live window previews on hover, drag to reorder, drop files onto icons, badges, progress bars and
the Recycle Bin.

![Dock with window previews](docs/screenshots/dock-previews.png)

![Dock with progress bars and an attention mark](docs/screenshots/dock-badges.png)

### Top bar

A "now" pill with your next event or what's playing, the calendar under the clock, and
notifications under the bell.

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
  make shellman Terminal the default terminal, use shellman Files for other apps' Open and
  Save dialogs, and, when Firefox is installed, give Firefox the Glasshouse chrome look (see below).
- "Also install Blurman" (on unless it is already there) gets Blurman from the Microsoft Store
  without opening the Store. It is an app of its own: uninstalling shellman keeps it unless you
  tick "Also remove Blurman".
- Click Install.

Running a newer setup over an existing install updates it and keeps your settings.

### Updates

An installed shellman updates itself. About 5 minutes after you sign
in, and then once a day, it asks GitHub whether there's a newer release. If there is, it
downloads the setup file and checks it before running anything: every release comes with a
signature made with my release key, and shellman has the public half of that key built in, so a
file that wasn't signed by me, or was changed on the way, or is an older release, is refused.
Then it installs quietly. It waits while something is fullscreen (a game, a video, a
presentation) or while files are being copied. The apps restart by themselves; the shell
process itself switches over the next time you sign in. It never signs you out.

You can turn this off in Settings > About > Update automatically. The same page has Check now,
the version you're running and a link to the release notes. What it did each time is in
%LOCALAPPDATA%\shellman\session.log.

A copy you built and ran from `target\release` never updates itself; only an installed one does.

## Uninstall

Settings > Apps > Installed apps > shellman > Uninstall.

It puts back everything it changed (the shell, the default terminal, the Open and Save dialogs),
closes shellman's apps and removes its files and shortcuts. You can also tell it to remove your
settings. If shellman is the shell running right then, it keeps running until you sign out and
the files go when you sign back in. If Firefox has shellman styling installed, it offers to take it
out too (on by default) and puts back what it replaced; close Firefox first.

## Firefox

shellman can give Firefox unified Glasshouse chrome styling synced to your active accent colour
and theme—clean browser chrome without floating per-element islands. Settings > Appearance > Firefox
shows whether Firefox is installed, lets you pick the profile (the one Firefox opens by default is
preselected), says whether the look is installed there, and has Install, Update and Remove. Close
Firefox first; it takes effect on its next start. Install backs up the profile's `chrome` folder and
`user.js`, and Remove restores them cleanly.

"With scripts" (on by default) enables live accent and theme synchronization without restarting
Firefox. Firefox then runs shellman's script files from your profile with browser rights, and
their small autoconfig loader goes into Firefox's own folder (asks for administrator rights once).
Details, plus standalone PowerShell installers, live in
[integrations/firefox](integrations/firefox/README.md).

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

## What's in here

| Folder | What it is |
|---|---|
| `apps/session` | The shell process Windows starts at sign-in. Starts and watches over everything else |
| `apps/bar` | Top bar, tray, dock, notifications, calendar (Glasshouse shell) |
| `apps/desktop`, `apps/shelf` | Wallpaper, file shelf and desktop widgets |
| `apps/launcher`, `apps/switcher`, `apps/taskview` | App launcher, Alt+Tab, and Task View (Win+Tab) |
| `apps/control` | Control centre popover from the top bar |
| `apps/files`, `apps/pickhook` | File manager (GPUI), and the hook that gives other apps its Open and Save dialogs |
| `apps/terminal` | Terminal (GPUI + bundled ConPTY) |
| `apps/settings`, `apps/tasks` | Settings and Task Manager (GPUI) |
| `apps/elevate` | The administrator helper: actions needing admin rights behind a UAC prompt |
| `apps/setup`, `apps/installer` | Command-line setup (`shellman-setup`) and GPUI one-file installer/updater |
| `apps/update`, `crates/update` | Automatic updates: finding, checking and installing a new release |
| `xtask` | The release command (`cargo xtask release`) |
| `crates/gpui-ui` | Shared Guesthouse GPUI theme palette and components for standalone apps |
| `crates/core`, `crates/ui` | Shared Windows helpers, Glasshouse tokens, glass surfaces, and theme state |
| `integrations/firefox` | Non-island Glasshouse Firefox theme files; `crates/core/src/firefox` installs them |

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
