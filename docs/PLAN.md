# shellman: plan and notes

These are my working notes: what each piece does, how it works, what I measured and what's left.
They're long and written for me. For what shellman is and how to install it, see the
[README](../README.md).

A replacement for everything `explorer.exe` does, in one visual style: Windows 11 glass, one
accent color, fast.

## Pieces

| App | Replaces | Status |
| --- | --- | --- |
| `apps/files` | File Explorer windows | working: tabs, list/grid, thumbnails, shell menu, auto-refresh, Ctrl+H hides or shows hidden files, the Recycle Bin as a place (`--recycle-bin`). No settings UI |
| `apps/bar` | taskbar, tray, clock, Start button (as a top bar and a dock) | working: a top bar and a dock on every monitor, tray, pins (helper-process apps such as Steam included), Win+1-9, fullscreen step-aside, hover previews |
| `apps/launcher` | Start menu and search | working: Spotlight-style panel, app grid, ranked search, most used, the Win key (through the switcher's hook), a run box (Win+R), files and folders in the search (Win+S) |
| `apps/switcher` | Alt+Tab; its hook also takes Win, Win+Tab, Win+N, Win+V, Win+R, Win+S, Ctrl+Shift+Esc | working: Alt+Tab with live previews |
| `apps/taskview` | Task View (Win+Tab) | working: every window as a live preview over the monitor in front, keyboard and mouse, close from the tile |
| `apps/snip` | Snipping Tool (Win+Shift+S, Print Screen) | first cut: a frozen overlay on every monitor (rectangle, window, full screen, free-form), the clipboard, a toast, an editor (pen, highlighter, arrow, rectangle, text, crop, undo, copy, save, save as, Files), delayed snips; Windows' tool stays a choice in Settings › Screenshots. Tried by hand on one monitor of three (10 Dec) |
| `apps/clipboard` | clipboard history (Win+V) | working: text (with its HTML and RTF), pictures and file lists, pins, search, paste into the app in front, Settings › Clipboard |
| `apps/desktop` | wallpaper window | working: wallpaper per monitor; keeps Windows' modern-app host running; hands a right-click to the shelf |
| `apps/shelf` | desktop icons, the desktop's right-click menu | stage 1 working: the shelf on every monitor or the primary only (drop zone, Desktop / Downloads / Recent stacks that fan open, drag out, drop in), the right-click menu on every monitor, Settings › Desktop; stage 2 working: the Today and Now playing widgets top right (primary or every monitor); arrange mode (Edit desktop…: drag the shelf and each widget, snapping, saved per monitor) |
| `apps/tasks` | Task Manager (Ctrl+Shift+Esc, through the switcher's hook) | working: Processes (apps and background, grouped, sort, search, End task / End process tree / details), Performance (CPU, memory, GPUs, disks, network), Services (read-only: status, startup type, PID, description, sort, search, go to process; read through the SCM in `crates/core/src/services`, off the UI thread, only while the page shows). End task / tree try unelevated first and, only when Windows refuses, go through `shellman-elevate`'s `end-processes <pid>:<start time>...` behind the UAC prompt (the helper rechecks start time and refuses critical processes); critical processes stay un-endable. Reads through `crates/core/src/procs` |
| `apps/terminal` | Windows Terminal | stage 2: tabs, selection, mouse, profiles; `-d`/`-p`/`-e`/`--hold`; shellman's "Open Terminal here" opens it; can be Windows' default terminal (`--register-default-terminal`). Stage 3: find, split panes, colour schemes, Settings › Terminal, the UI language's names and focus. Next: the warning before a large paste, the wheel over an unfocused pane, splits kept across restarts |
| `apps/settings` | Settings pages for the shell | working: Appearance, Desktop, Dock, Top bar, Launcher, About; rebuilt Windows pages: Sound, Display, Apps, Startup, Fonts, Mouse & keyboard, Power, Date, time & region, Storage, Default apps (changes through Windows Settings), Accessibility, Privacy & security, Windows Update; Screenshots (the snipping tool) |
| `apps/session` | the shell process itself | the shell: the per-user Winlogon `Shell` value points at it (in daily use since 2026-11-12). Starts and supervises the apps, runs startup items, safety net, `--install`/`--uninstall` |
| `apps/setup` | the install engine | `shellman-setup`: `install`, `update [--restart]`, `status`, `uninstall [--revert]`; a library plus a console tool that also works from a release folder (see Install and update) |
| `apps/installer` | the installer and uninstaller | `shellman-installer`: one packed exe with a glass wizard; Apps & features runs its `--uninstall` (see Install and update) |
| `apps/update` | automatic updates | `shellman-update`: finds a newer signed release, verifies it and installs it quietly; started by the session and by Settings' Check now (see Install and update) |

Shared code:

- `crates/ui`: theme (palette from one accent), glass window frame, widgets.
- `crates/core`: shell plumbing that has no layout: file ops, shell images, the Windows context
  menu, folder watching, the app index (the shell's Apps folder), live DWM previews
  (`live_thumb`), shared settings types (`settings::{dock,bar,launcher}`), and settings files
  under `%APPDATA%\shellman`. `SHELLMAN_CONFIG_DIR` overrides that folder, for tests. A save
  (`config::save_to`) writes a temporary file of its own (process, thread, count), flushes it and
  renames it over the file, so two apps saving the shared `appearance.json` at once never leave
  half a file. A file that cannot be read is tried again after 5 ms; still unreadable, the
  forgiving `load` gives defaults but this process then never saves over it while it stays
  unreadable, and code that would save what it read (folding a sidebar, Settings and the terminal
  following a file) uses `try_load` and keeps what it holds.
- `crates/buildinfo`: the build stamp (`<crate version>+<git describe> <commit date>`, or
  `SHELLMAN_BUILD_STAMP`) every exe carries as its `ProductVersion`, put there by each app's
  `build.rs` (`shellman_buildinfo::apply`).
- `crates/update`: signed releases and the update decisions (versions, the release signature,
  the feed, when to check and when to hold off), shared by `apps/update`, the session, Settings
  and the release command (`xtask`).
- `crates/icons`: shellman's own app icons, drawn in code. The build-time `.ico` generator in
  `tools/icongen` and the running apps share it.

Each app is its own process, so a crash in one never takes down the bar. `session` starts
and restarts the others.

## Ground rules

- Fast first: nothing O(n) per frame, no blocking I/O on the UI thread, virtualize long lists.
- Small, readable files: one concern each, a few hundred lines at most.
- Everything is built and tested **next to** the real Explorer. Only the last step, `session`,
  swaps the shell, and that swap is a single registry value that can be set back.

## UI language (15 Nov)

shellman follows the islands language as Espalier carries it on (the `espalier-ui` skill):
frameless windows, a 46 high header pill as the title bar, islands of radius 22 on glass, 12
apart, the accent only where it stands out. What lives in `crates/ui` so every app gets it:

- **Colours** (`theme::Colors`): muted light text 84 (small grey text paled over glass at 110);
  danger text red in dark mode (255,69,58), not pink; a selected row falls back to a text wash
  when the accent fell back or is very light on dark. `Colors::high_contrast()` is Windows' own
  colours (window, text, highlight, grey text, hot light), no washes or shadows, and `colors()`
  returns it while high contrast is on.
- **Controls**: `primary_button` / `secondary_button` / `danger_button` are 30 high pills;
  `widgets::switch` and `toggle` have an `on_accent` knob (a white one vanished on a light
  accent); `theme::checkbox`, `theme::setting_row` and `theme::trailing` (control laid out first,
  text wraps beside it); `chips::round_icon` takes the name a screen reader reads; painted
  controls draw `theme::focus_ring` under the keyboard.
- **Screen readers**: eframe's `accesskit` feature is on (root windows; other viewports get an
  adapter from `access::publish`, see the shell surfaces below). Painted controls (switches, checkboxes,
  round icons, chips, rail pages) say what they are with `widget_info` (egui 0.31 has no Switch,
  Tab or ListItem roles: Checkbox and SelectableLabel stand in). Do not call
  `Context::accesskit_node_builder` while building a frame: in egui 0.31 it kept the installer's
  window from ever painting; name a field with `Response::labelled_by` instead.
- **Environment** (`theme::env`): high contrast, a Remote Desktop session and Windows' text size
  are read from Windows. Over Remote Desktop there is no blur but the island look stays: each
  island painted nearly opaque (alpha 242) with its hairline, the window invisible around them,
  with no Windows corners or border (`bare`). Only high contrast or `SHELLMAN_SOLID` make a plain
  solid window: `glass::islands::solid_window` paints the page and `solid_shapes` opaque cards.
  Windowed apps follow the text size (`env::follow_text_scale`). Previews that leave Windows alone:
  `SHELLMAN_HIGH_CONTRAST`, `SHELLMAN_SOLID`, `SHELLMAN_REMOTE`, `SHELLMAN_NO_TRANSPARENCY`,
  `SHELLMAN_TEXT_SCALE=150`, `SHELLMAN_THEME=light|dark`.
- **Window and Theme** (`theme::window_style`, saved in `appearance.json` as `"window"` and
  `"theme"`, set by `Appearance::apply` so every app that applies the look follows them live).
  Window: Invisible (default; each island on glass), Frosted (one piece of glass under the whole
  client area, Windows 11 corners, with the even page tint `theme::frosted_tint`; the app paints
  its islands over it as translucent cards), No transparency (no backdrop; Windows' own rounded
  corners and border come back, and the app paints a solid page, `islands::under`).
  `window_style::resolve` decides what a window gets: high contrast and transparency effects off
  (`EnableTransparency` = 0) force No transparency, and Settings says why; over Remote Desktop
  Invisible and Frosted become islands without blur. App windows attach with
  `GlassPanel::attach_window`, which checks the look every frame (and on `WM_SETTINGCHANGE`) and
  switches in place; `composed()` is now "each island is on glass", so Frosted apps paint their
  islands like a window without glass. Shell surfaces (bars, dock, popups) keep `attach` and are
  not affected. Theme: Windows, Light or Dark, read by `env::preference` (the preview variables
  still win).
- **Glass amount and the Window choice** are two dials: the choice says where the glass is, the
  amount how much of it shows through its tint. The amount applies to Invisible and Frosted (the
  frosted tint follows it, and is the look's 140 dark / 120 light at the default 0.72); with no
  glass (No transparency, Remote Desktop, high contrast, transparency off) Settings greys the
  slider out and says so.
- **Shared pieces added**: `look_controls::choice_chips` (radio-button chips, accent-filled
  choice, outlined in high contrast), `widgets::name_field` (names a text field for screen
  readers, value withheld for passwords), `slider::Out::named` (sliders say their name and
  percentage; arrow keys, Home and End move them; focus ring), accent swatches named and
  outlined in high contrast, `env::scaled_window` / `grow_to` (a window and its minimum grow with
  the text size within 90% of the screen, also when eframe restored a smaller size). High
  contrast has no hover wash (`control_hover` is the window colour): highlight only under
  highlight text.

The installer is the first window built wholly to it. The other apps pick up the shared parts;
what each still needs:

- **Settings** (15 Nov): done. Appearance has Theme and Window chips; every page probed with UI
  Automation has no unnamed controls (search field, sliders, combo boxes, segmented choices,
  switches in Startup and Desktop rows, search results, font rows); the Terminal page's
  profile combo box and its two fields are named too (15 Nov), and so is the page's scroll bar. The selected font row is a highlight
  outline in high contrast. Edge resize gives the arrows and the cursor comes back to the arrow
  inside, in the glass and solid looks. The rail is compact below 800 (`rail::NARROW_BELOW`,
  which covers the language's 720; Files needs 800 for its tabs). Text size 150 grows the window
  to 1050×810 points.
- **Task Manager** (done 15 Nov): every painted piece is named: process rows (name, note, every
  column, Suspended / Not responding, expanded or collapsed, "cannot be ended"), the group
  chevrons ("Expand X"), the Apps / Background headings with their counts, column headers with
  their sort ("CPU, sorted descending"), the summary tiles (value and detail, "Open in
  Performance"), each Performance island as one image with its numbers, the details card, the
  search field, the services rows and headers. Each list is one Tab stop (the selected row, the
  first when none is); the arrows move the selection and the keyboard goes with it
  (`set_focus_lock_filter`), and Enter, Delete and the arrows are left alone while a button has
  the keyboard. High contrast: the selected row is a highlight outline, no hover washes, graphs
  outlined without fills. Text size grows the window (`scaled_window` / `grow_to`). UI
  Automation on Processes, Performance and Services: no unnamed elements. Edge resize: the arrows
  at the edge, the arrow back inside, glass and solid.
- **Files** (done 15 Nov): rows and cards say name, type, date and size, and selected; tabs (and
  "Close X"), path segments ("Windows, current folder", "More of the path: ..."), "Type a path",
  the path field, the search field, the List / Cards radio buttons, column headers with their
  sort, drives (free of total), the bin's buttons, the folder area ("Windows, 101 items"), the
  empty and error messages, and the details island as one label are named. Items are one Tab
  stop (the cursor's item) as in Task Manager. Narrow windows (`plan::ONE_PANE_BELOW`, and never
  less than 400 for the folder beside the details): one pane at a time; the details button
  shows the details in the folder's place with a back arrow (E72B, "Back to the folder"), wide
  again shows both. High contrast: selected rows and cards outlined in the highlight, cards and
  drives outlined, the active tab outlined. Grows with the text size like Task Manager. UI
  Automation, cards and list view, details beside and alone, This PC, the Recycle Bin, a narrow
  window (the band's buttons go icon-only and keep their names): no unnamed elements. The
  rename box, the picker's file name and the tag menu (check boxes, name fields) are named but
  were not probed. Enter and Space on the item with the keyboard are the folder's keys (open,
  select), not a click. Edge resize checked as for Task Manager.
  Still to do: the details island reads only the name and the line under it, not the facts;
  the arrows were not driven with real keys (no key injection in tests here); the picker and
  the dialogs were not probed; `SHELLMAN_REMOTE` not looked at.
- **Shared, from this work**: `widgets::name_scroll_bar` names egui's own scroll bars ("Scroll
  the folder"; egui leaves them unnamed, and they are Tab stops); `islands::drag_gaps` and the
  rail's background are no longer focusable (they were Tab stops and unnamed `Custom` nodes).
  egui's scroll bars stay Tab stops (egui gives them `click_and_drag`). High contrast danger
  chips (shared `chips`) still carry a tint. Note for probes: PowerShell is not DPI-aware, so `SetWindowPos` sizes from it are scaled by
  the display scale.
- **Terminal** (done 15 Nov, see its section): tabs (`tab_strip::tab` now names each tab and its
  ×, rings them, and outlines the shown one in high contrast), panes, the find field and its
  case toggle are named; the page colour paints under the gaps in a solid window; the focused
  pane holds the keyboard (Ctrl+F6 to the tabs and buttons). UI Automation, two panes and find
  open: every control named but two `Custom` nodes, egui's root and the window's drag area
  (`islands::drag_gaps`, shared; since made no Tab stop, and scroll bars are named by
  `widgets::name_scroll_bar`). Edge resize is Windows' own (`WM_NCHITTEST` in
  `window::frameless`), so the cursor over the edge is Windows' too. Its Settings page is named
  (combo boxes and fields).
- **All windowed apps**: Settings, Files, Task Manager, Terminal and the installer attach with
  `attach_window` and paint `islands::under`, so they follow the Window choice and get the solid
  page and Windows 11 corners in the solid look. Edge resize with the cursor back to
  the arrow inside: checked in Settings, Task Manager and Files. Still to check: Frosted at a
  glance in each.
- **Shell surfaces** (15 Nov: bar, dock, launcher, switcher, Task View, shelf, quick controls).
  - *Screen readers for every window.* eframe 0.31 hands only the root viewport to AccessKit, so
    the bar's windows (its root is a hidden host), the previews, notifications, calendar, the
    shelf's other monitors and widgets, and the popup menu showed UI Automation an empty window.
    `access::publish` (end of each non-root viewport's frame) gives such a window its own
    `accesskit_windows` adapter, found by its title, fed a tree of what its items said through
    `access::describe`: `theme::speak` / `speak_selected` and every shared control (chips, round
    icons, switches, sliders, fields, menu rows, rail, tabs) go through it. Names are only made
    once a screen reader has asked that window for its tree; they run under egui's lock, so a
    name closure must never touch the `Context` or a `Ui`. A screen reader's click is played to
    the window as a mouse click on the item. The arrange bar keeps its own adapter (it never
    publishes); never attach two to one window.
  - *Names* (role, name, selected): tray icons (tooltip, or "Notification icon"), Start, the clock
    ("Calendar, <date>, <time>", pressed while open), the status group in words, the bell with
    its count, dock icons (app, pinned, windows, attention, progress; pressed for the front app),
    previews and their close buttons, calendar days (full date, today, has events, another month;
    the chosen one selected) with the month, day heading and event rows as text, notification
    cards (app, title, body, age), Show more, the Do not disturb switch, the reply field; launcher
    tiles and results (selected follows the arrows), the search field, section headers; switcher
    tiles (selected); Task View's header text; shelf stacks (open = pressed), fan pills, the drop
    zone, Today and Now playing (text and buttons); quick controls' tiles and their switches,
    sliders (Volume, Brightness per screen), Mute, outputs, Microphone, settings links, power
    buttons and choices, media buttons and text; popup menu rows (submenu, hint, checked; the
    lit row holds the focus).
  - *Probed* (test copies, `SHELLMAN_INSTANCE`, counts; names only where nothing personal):
    no unnamed interactive element in any of them. Top bar 9 (Start, Calendar, Quick controls,
    Notifications, 5 tray), dock 6, calendar 47 (42 days, 2 texts, 3 buttons), notifications 19,
    launcher 28 (24 tiles) and its results, quick controls 22, Task View 12, each shelf 4 and an
    open fan 11, Today 2, the desktop menu 8. Screen-reader clicks worked through the bridge:
    UIA Toggle opened the calendar, the notifications and a stack, UIA Invoke turned the calendar
    to the next month; closing and opening the calendar again keeps its tree. Not probed live:
    the switcher (shows only while Alt is held, on its hook) and the previews (hover only); both
    are named in code. Remaining `Custom` nodes are egui's own (the root window's, and the
    launcher's scroll area) and Task View's backdrop (named "Task View").
  - *Keyboard*: quick controls and Task View take the keyboard (focus rings on every painted
    control; Tab order is egui's; checked in quick controls: Tab goes Wi-Fi, its switch,
    Ethernet, Focus, its switch, Mute, the outputs, with the ring drawn). The notifications'
    reply field takes the keyboard when clicked. The launcher keeps its field focused and moves a selection
    with the arrows, which screen readers see as the selected tile or row. The bar, dock, calendar,
    notifications (outside the reply field), shelf, previews and switcher never take the keyboard (no-activate windows; the switcher reads Alt+Tab
    on its hook): reachable by screen reader (UIA) but not by Tab. Win+1-9 reaches dock icons.
  - *High contrast*: Windows' colours, every island outlined (`solid_shapes`), no hover washes
    (`theme::contrast_outline`: 1 px text outline for hover, 2 px highlight outline for the
    selected tile, result, day or row), highlight only under highlight text (menus' lit row,
    switches and tiles that are on, the bell's count). Shared: chips and round icons (the close
    one is highlight, not red), the slider (outlined track, highlight fill, text-coloured knob),
    popup menus. The previews now paint their panel with `solid_shapes` like the other bar
    windows. Looked at with `SHELLMAN_HIGH_CONTRAST`: top bar, dock, calendar, notifications,
    launcher, quick controls; with `SHELLMAN_REMOTE` / `SHELLMAN_SOLID`: the top bar (opaque
    islands with their hairline). Written but not looked at in high contrast: the popup menu's
    lit row, the shelf and its fan, Today / Now playing, Task View, the switcher, the previews.
  - *Text size: not followed* (none of these calls `env::follow_text_scale`; they follow the
    monitor's DPI only). Not followed on purpose where the geometry is a band or a fixed place:
    the top bar is 32 pt and the dock one row of icons, each reserving its band of the work
    area; the switcher and Task View lay tiles out in pixels per monitor; the shelf's stacks and
    widgets sit at fixed places on the desktop. Not tried yet where it may fit: the launcher (a
    fixed 6-column grid and a centred window) and quick controls (a fixed-width panel whose
    height is fitted to the screen); both need their window size to take the factor, as
    `env::scaled_window` does for windowed apps.
  - *Still to do*: text size for the launcher and quick controls (above); Settings › Desktop's
    stack chips should be checkboxes (they say no state); the "1 h" chip reads only "1 h"; the
    previews and the switcher to be probed live; the high contrast looks listed above as not
    looked at; the bar's own right-click menus are the shared popup (named) but were not opened
    in the probe.

## Bar plan: a top bar and a dock

Rule: **the top bar is the system, the dock is apps.** Both are windows of one process,
`apps/bar`, since they share the window list, hooks and icon cache.

| Explorer job | Where |
| --- | --- |
| Start / launcher | top bar, left corner; first icon in the dock (Win key later) |
| Running and pinned apps, switching windows | dock |
| Tray icons, all of them | top bar, right, on every monitor (up to 8, the rest behind a chevron) |
| Network, volume, battery | top bar, one status pill |
| Clock, calendar | top bar, centre island (the calendar opens under the clicked bar's clock, on that monitor, at its scale and work area) |
| Notifications | top bar, a bell at the right end of the right island (the list opens under the clicked bar's bell; toasts under the bell of the display with the window in front) |
| Files, Recycle Bin | dock: Files after the launcher, the bin at the end |
| Space for maximized windows | each monitor reserves its top bar and dock band |

**Top bar**: 32 pt, full width, flush to the edge so edge pixels hit items.
- Left: the launcher glyph in the corner, then the active app's name and window title.
- Centre: the clock ("Thu 12 Nov  14:32"), with the "now" pill just left of it.
- Right: tray, overflow chevron, status (scroll for volume), the notifications bell.
- The clock wakes once a minute on the boundary (each second when it shows seconds), and at
  once on `WM_TIMECHANGE` and on resume (`PBT_APMRESUMEAUTOMATIC` / `PBT_APMRESUMESUSPEND`),
  which the host window hears; the battery is read again on `PBT_APMPOWERSTATUSCHANGE`. Volume,
  mute and the network come from the Control Center's watchers (`SoundWatch`,
  `ConnectivityWatch`), resident on their own threads; no frame reads them.
- The tray appears on every monitor's top bar by default (`tray: all | primary` in `bar.json`).
  `Shell_NotifyIconGetRect` answers with the icon's place on the monitor where it was last
  hovered or clicked (else the primary's), and a click's anchor is that icon's bottom middle
  there, so an app's menu opens on the bar that was used.

### Top bar: the "now" pill, the calendar, notifications (12 Nov)

- **"Now" pill** (`topbar/now`): a fourth island of the top bar window, just left of the clock.
  It shows one thing (`now::pick`, tested): an event starting within 15 min or under way
  ("Design review · in 12 min", "… · now · until 15:00", the calendar's colour; only with a
  calendar connected), else the media session (`core::system::media`: "Title · Artist", a still
  equaliser mark, a play mark while paused; a paused track stays 10 min), else nothing (the pill
  goes). The app in front is not repeated (the left island has it). Click: an event opens the
  calendar on its day; a track plays or pauses; the wheel over a track is next / previous.
  Things cross-fade (220 ms); the glass snaps to the new width once per change, never animated;
  long text is cut with an ellipsis, the full text in the tip. Nothing ticks at rest (the
  countdown moves with the clock's minute repaint; the track's progress is not shown). Settings
  › Top bar: the pill on/off, events, media.
- **Progress and attention in the pill** (15 Nov, `now::pick`, `now::feed`, `core::fsops::busy`):
  the pill also shows what apps tell the taskbar, from the dock's own record (`dock::tasks`, the
  same signals as the dock icons' bars and amber pulse, nothing read twice):
  - Progress: "Copying · 64%" with a ring filling in the accent; "64% · paused" amber with a
    pause mark, "64% · stopped" red with "!", "in progress" a still quarter ring when the app
    gives no amount. The percentage is whole and never 100 before it is; the glass is measured
    for "100%", so it keeps one width while counting (a change of words, not of thing: no
    cross-fade). Several: a stopped, then a paused one, else the one that started first, with
    "+N more". Click: its window comes forward (for a copy, Windows' progress dialog).
  - How a copy is named: shellman Files hands copies, moves and deletes to `SHFileOperationW`, so
    the progress is Windows' own dialog (`OperationStatusWindow`, an unowned titled window of the
    copying process, so the dock lists it and, as the shell, announces its button), whose
    taskbar progress arrives like any app's. Its title says only "64% complete", so while
    `fsops::shell_op_mapped` runs, the window that started it carries a property
    (`ShellmanFileWork`: counts by kind, a plain number another process reads with `GetPropW`);
    the bar sums it over all top-level windows of the dialog's process and says "Copying",
    "Moving" or "Deleting" (mixed work, or a dialog of another app such as Explorer: the app's
    name, "File Explorer · 64%"). Any other app's progress: "Edge · 40%". The shelf passes no
    window to its copies yet, so its copies show as "Shelf · 64%".
  - Attention: an app whose window flashes, "Teams · asks for attention" with an amber dot (in
    high contrast also a ring), the newest call first, "+N more". It stays until that window
    comes forward (a click on the pill brings it, through `notify::window::raise`, which
    answers it); the dock keeps its steady amber dot meanwhile.
  - **Priority**, first that applies: (1) a call for attention in its first 10 minutes,
    something waiting on you now; (2) an event starting within 15 minutes; (3) progress;
    (4) an event under way; (5) a call for attention older than 10 minutes (still shown until
    answered, but no longer above the calendar or a copy, so one ignored flash cannot hide
    everything for hours); (6) what is playing; else nothing. Tested pair by pair in `pick`.
  - Settings: `now.progress` and `now.attention` in `bar.json` (both on); the switches in
    Settings › Top bar are not added yet (the Settings app is being reworked elsewhere).
  - Screen readers: the pill names itself as a button with what it shows and what a click does
    ("Copying, 64%. Show the progress"), with a focus ring. Not yet heard: the bar's monitor
    windows (deferred viewports) expose no accessibility tree at all (UI Automation finds no
    children under any top bar or dock, the clock and bell included); fixing that is bar-wide.
  - Checked 15 Nov in a `--no-shell` test bar: a real shell copy's dialog in a scratch process
    whose window carried the property, its progress handed to the test bar's hook window, read
    "Copying · 29%"; the paused, stopped, in-progress and none states; a flashing window's call
    with "+1 more"; high contrast (`SHELLMAN_HIGH_CONTRAST`). The mark itself, set from a worker
    thread as Files does, is tested in `fsops::busy`. A click: after one, the clicked call's
    window was in front and its call gone, but other sessions were moving windows on the same
    desktop at the time, so this is not confirmed; nor is the light theme looked at, nor the
    cost of every taskbar message now repainting the top bars (measure with a busy copy).
    Not checked end to end: a copy started in Files reaching a bar
    that is the shell (a test bar is not the task window, so it hears progress only as a test
    sends it).
- **Calendar** (`calpanel`): clicking the clock opens one glass island under it: the month (the
  region's first weekday and `iFirstWeekOfYear`; week numbers as the region does, or on/off in
  Settings › Top bar), today on the accent, a dot under days with events, the chosen day's
  events (time, colour bar, title, place) with "N more", previous/next month and "Today". It
  never changes height. Its data is the shelf's calendar worker (`core::calendar::feed`, moved
  from the shelf): the bar runs its own worker, but a regular reading another process cached less
  than 15 min ago (after the password was saved) is taken from the cache, so the shelf and the bar
  do not double the requests. A month outside the regular window (a day back, 14 ahead) is read
  on demand off the UI thread (`core::calendar::span`, recurrences expanded for that range), kept
  15 min, the last 4 months. No calendar: the grid works and "Connect a calendar…" opens
  Settings › Desktop (where the account lives, beside the widgets that use it).
- **Notifications** (`notify`, `topbar/bell`): the bell at the right end of the right island
  (the mockup's count chip): a plain bell, the bell with an accent count (to "9+") of unseen
  ones, a crossed bell while do-not-disturb is on. Click: the list under that bar's bell:
  do-not-disturb (switch, "1 h"; "until 15:42" when timed), "Clear all", then the notifications
  grouped by app, newest app first, each with its icon, name, "4 min", title and body (long ones
  cut at three lines with "Show more"), buttons and reply box from the toast, ✕, and "Clear N"
  on an app's newest when it has several; a click hands it to its app. Right-click: the glass
  popup menu with Do not disturb, For 1 hour, Until tomorrow, Notification settings. Win+N opens
  the list under the bell of the display with the window in front (the switcher's hook,
  `notifykey`, swallows N and sends the mask key so Win's release opens nothing; the bar waits on
  a named event, `notify::summon`).
- **Toasts** pop up under the bell of the display with the window in front (default) or of the
  main display (Settings › Top bar › "Show notifications on"), up to three, newest first; they
  stay 6 s, held while hovered, never take the focus, wait while do-not-disturb is on or while a
  fullscreen app covers that display (they are counted on the bell). A burst stays on the display
  it started on.
- Where they come from: Windows' own store, read with `UserNotificationListener` (needs the
  user's "let apps read notifications" privacy switch; no package identity, no modern host
  needed), noticed through the platform's event log; dismissing removes them from the store;
  clicks, buttons and replies go to the app's COM toast activator, which packaged apps do not
  offer (they are brought forward or started instead). An app that took the click but did not
  come forward within 250 ms has its window raised too (many only open the right page; Windows
  raises them). Its window is the one the dock groups under the toast's app id, else one whose
  program lives where the app's Start menu shortcut points (Discord: toasts as
  `com.squirrel.Discord.Discord`, windows without an id, grouped by their
  program's path under `Discord\`; before 13 Nov nothing matched and a click did nothing). The foreground grant
  (`core::foreground::allow_foreground`, then `CoAllowSetForegroundWindow` on the activator)
  sends one unused key press when Windows refuses it. Not seen yet with a real toast. Tray apps' balloons (`NIF_INFO`), which
  Explorer turns into toasts, now become shellman notifications too (`tray::balloon`; a click
  sends `NIN_BALLOONUSERCLICK`); they live only in the bar process. Not captured: anything an app
  shows in its own window, toasts Windows itself suppresses (Focus, an app's notifications turned
  off in Windows), and toasts while the privacy switch is off.
- Windows' own banner: while the modern-apps host runs, ShellExperienceHost draws its banner
  beside shellman's toast (every notification showed twice, 15 Nov). It is one CoreWindow in the
  notification band (`ZBID_IMMERSIVE_NOTIFICATION`, 4; `EnumWindows` does not list it,
  `FindWindowEx` does), zero pixels tall at rest and grown and shown again for each toast.
  `notify::native` hooks that process (`EVENT_OBJECT_SHOW`..`LOCATIONCHANGE`) and hides it as soon
  as it has height; the toast still reaches the store. Looked for at each successful read of the
  store, never polled; let go while the store cannot be read (privacy switch off), so Windows'
  banner is then the only one. Tried with `examples/native_banner`: the banner hid on its first
  move, within a millisecond.
- Windows: the notifications and calendar panels are one window each, made on first use and
  kept, parked cloaked with no islands between uses, sized to their content (never to the
  monitor; through `glass::guard`), placed in physical pixels on the clicked bar's monitor. One
  panel at a time; Esc or a click outside closes it (`core::dismiss`, a watch per panel with its
  own low-level hooks only while one is open; the clocks, pills and bells count as inside), and
  so does another app coming forward. Measured (test copy, 150 % monitor): 0 ms of CPU in 10 s
  with the notifications open, ~0 at rest; no `dwm.exe` errors.
- Clock: hover tip with the long date (the region's `sLongDate`); Settings › Top bar: weekday,
  seconds.

**Dock**: bottom centre, a floating glass pill.
- Size: a setting, small / medium / large icons (32 / 40 / 48 pt). Cell = icon + 12 pt;
  height = cell + 4 pt (medium: 52 pt cells, 56 pt tall). Reserved space; autohide is a setting.
- Corners: Windows' own 8 pt window radius. DWM paints glass over the whole window and ignores
  window regions (measured), so a larger radius would mean giving up real blur.
- Order: Launcher, Files, pinned apps, divider, running unpinned apps, divider, Recycle Bin.
  Launcher, Files and the bin are fixed.
- Every dock shows all apps.
- Running dots (up to three for several windows); an accent bar marks the app in front;
  attention pulses at most three times.
- Click activates. Clicking an app already in front with several windows steps through them in
  a fixed order (by handle), and so does scrolling. With one window, a click on the app in front
  minimizes it. Middle click opens a new window.
- Hovering shows live DWM previews, and sliding along the dock scrubs them. Done (13 Nov): after
  350 ms resting on an icon with windows, a glass island above it holds one tile per window (up
  to six, wrapping into rows past the work area's width): the live picture and the title, a close
  button on the tile under the pointer, middle click closes, click brings the window forward.
  Another icon switches at once; leaving dock and panel closes it after 200 ms; a click, a drag,
  an open menu, a fullscreen app, the dock hiding or another app coming forward close it. Each
  dock has its own panel window, made at its first preview and then kept (parked cloaked, its
  glass pieces and live pictures released), sized through `glass::guard::popup` and resized at
  most every 40 ms (`guard::Pace`), on its own monitor at its scale, inside the work area. A
  minimized window keeps its tile: DWM still serves its last frame (build 26300); a stub smaller
  than 64 x 48 px gives the app icon on a plate instead. No peek (Aero Peek needs the
  undocumented `DwmpActivateLivePreview`). `SHELLMAN_PREVIEW_LOG=<file>` traces the panels.
- Right-click on an icon: shellman's glass popup menu (see the desktop's right-click menu) with
  Run as administrator (see "Run as administrator" under the launcher), Pin / Unpin and Close.
  Ctrl+Shift+click starts a new instance as administrator, as on Windows' taskbar. On the Launcher
  icon: Settings. On the Recycle Bin: Open (in Files, never Explorer), what is in it ("6 items,
  7.3 MB") and Empty Recycle Bin… (red; grey when empty), whose second step, in the menu itself,
  names what goes ("Delete 6 items, 7.3 MB for good?", red Empty Recycle Bin, Cancel nearest the
  pointer). The bin's empty or full icon and that count are asked of the shell on a thread of its
  own at start and again only when a bin folder changes (the folder watcher Files' bin page
  uses), never polled; the docks are woken when it changes. The dock window is only as tall as its icons, so the menu cannot live in it.
- Drag to rearrange: press an icon and move past 6 pt to pick it up; it rides the pointer along the
  dock, the others slide apart (the dock's own window, no extra window), release drops it, Esc or
  releasing off the dock cancels. Pinned apps reorder among the pinned (saved to `dock.json` at
  once; every dock follows); a running unpinned app dropped among the pinned is pinned there; running
  apps are not reorderable among themselves, and the Launcher, Files, divider and bin never move.
  Unpinning stays in the right-click menu.
- No magnification, which would repaint on every mouse move; a short hover lift instead.
- Win+1 ... Win+9 (done 15 Nov) do what a click on the Nth pinned app does: start it with no
  window, bring its front-most window forward, minimize its only window when that is in front
  (a minimized window is never "in front", so the next press restores it), or step through its
  windows. N counts the pinned apps as shown, from the first after Files (Files, the running
  unpinned apps and the bin are not numbered; a pin that duplicates Files is hidden, so not
  counted). The switcher's hook takes the digit (`dockkey`: Win with no Ctrl, Alt or Shift, main
  row 1-9 only, its repeats and release too, mask key in its place, `AllowSetForegroundWindow`)
  and sets the digit's named event `Local\shellman-dock-key<instance>-<n>`; the bar's
  `dock::numkey` waits on all nine and the host frame calls `Dock::win_key`. Only while shellman
  is the shell. Not done: Win+0, Win+Shift/Ctrl/Alt+digit, numbers shown on the icons while Win
  is held.
- Dropping a file on an icon opens it with that app.
  Done (13 Nov), each dock window an OLE drop target (`dock::drop` rules, `dock::drop_target`):
  resting 700 ms on a running app's icon brings its window forward (spring-loading); a drop on
  an app opens the files with it where that is well defined (`core::open_with`: an app known by
  its exe path gets the paths as arguments, a Store app goes through `ActivateForFile`; other
  AppUserModelIDs, whose exe may be a helper, only spring-load); on Files a folder opens there,
  a file opens its folder with the file selected (`shellman-files --select <file>`); on the bin the
  files go to the Recycle Bin. Folders, programs and shortcuts dragged near the edge between two
  pins (or after Files or the last pin) are pinned there; a pinned folder opens in Files. The
  aimed icon gets an accent plate and ring, a pin boundary an accent bar. Opening and recycling
  run on threads of their own; the dock never takes the focus.
- **Pins are self-sufficient** (15 Nov, `core::settings::{dock, dock_resolve, dock_world}`,
  `bar::dock::resolve`): besides the app id and program that match windows to it, a pin saves its
  name, what a click starts (`Launch`: an Apps-folder entry, a program and arguments, a URL, a
  file) and its icon source, worked out on a worker thread and saved to `dock.json`, so after a
  restart the dock shows and starts the right thing with no window of the app open. The rules, in
  order: a dropped file is itself; the window's own relaunch command
  (`System.AppUserModel.RelaunchCommand`, read with its name and icon in `winlist::identity`)
  when its program is the app's own (in the window program's folder or one above that is not
  Program Files, AppData or the like, or the target of the Start menu shortcut with the app's id,
  or in its own Store package; never in Windows' folders); Store apps through the Apps folder; an
  AppUserModelID the Apps folder knows; Squirrel apps through `Update.exe --processStart`;
  Steam games through `steam://rungameid/<id>`; the Start menu shortcut that starts the program
  (by id, by target when it has no arguments, and only for an app known by a declared id, never
  in Windows' folders, one in a folder above it); the program. Steam is the case it was made for: its client window is
  `steamwebhelper.exe` with the id `Valve.Steam.Client` and the relaunch command `steam.exe`.
  Pinned from its window, it saves `steam.exe`; an older pin (id and helper only) with Steam
  closed finds the Start menu's `Steam.lnk`. Windows go to the pin they match best
  (`dock::pin_for_window`: same id, same package, same program, inside the pin's home folder, or
  the pin's launch program / the window's relaunch program), so a pin of `steam.exe` takes
  Steam's window too. Running unpinned apps are worked out the same way for their icon. Pins
  saved by older bars load, are worked out once and saved; fields a newer version wrote are kept.
  A pin, once worked out, keeps its launch while that still exists: a wrong answer sticks until
  unpinned. `cargo test -p shellman-core -- --ignored --nocapture what_pins_resolve_to` prints
  what this machine's pins resolve to (`SHELLMAN_PINS=<dock.json>`); the `windows_probe` example
  lists the windows with their ids and relaunch commands. Not done: the preview panel's tiles
  still show the window program's icon (the helper's, for Steam).
- Slots for progress and overlay badges; Files' copies show through Windows' progress dialog
  (see the now pill, which names them from `fsops::busy`).
  Done (13 Nov, `dock::tasks`, `dock::status`, `core::taskbar_list`): `ITaskbarList3` runs inside
  the calling app (explorerframe.dll) and sends window messages to the shell's taskbar window:
  `WM_USER+64` progress value (0..65534), `+65` progress state (`TBPFLAG`), `+79` overlay
  `HICON`, the app window in `wParam` (numbers from ManagedShell's `TasksService`, which Cairo
  and RetroBar use as the shell; explorerframe.dll imports `FindWindowW`/`SendMessageTimeoutW`
  and holds the string `Shell_TrayWnd`). The bar's tray window is both `Shell_TrayWnd` and the
  task window (`SetTaskmanWindow`), and hands them to the dock; the overlay's pixels are copied
  at once. Apps send them only once told their button exists, so while the bar is the task
  window the dock posts `TaskbarButtonCreated` to each new app window. A test bar (`--no-shell`)
  is neither, and hears them only on its own hook window, as a test sends them. Flashing
  (`FlashWindowEx`) arrives as `HSHELL_FLASH` at a `RegisterShellHookWindow` window, which any
  process may have. Shown: the badge on a small island of glass of its own at the icon's top
  right; a thin bar under the icon (accent, paused amber, error red; indeterminate a segment
  gliding at about 6 fps, only on the dock of the window's monitor, since a dock frame costs
  about 14 ms); attention pulses the icon amber twice (1.8 s, 30 fps) then a steady amber dot
  until the app comes forward. Repaints from other threads go through the host's frame
  (`dock::wake_docks_from_thread`), and animations leave gaps between frames: a viewport
  repainting without pause starved the other docks' repaints for as long as it ran.
- Tray icons always stay in the top bar, in stable places; they are never folded into the dock,
  because many Windows apps close to the tray and their icon would hop between bars. When a tray
  app that also has a dock icon shows something new (an unread count, an alert), its dock icon
  mirrors it as a badge.

**Behaviour**
- Bars never take focus (`WS_EX_NOACTIVATE`), so "minimize if in front" sees the real
  foreground window.
- Fullscreen apps and games: decided per monitor from the foreground window. It must cover the
  whole monitor (a maximized window with a title bar does not count), and it must not be a shell
  or desktop window (including class `ShellmanDesktop`). The bars on that monitor step aside.
- Hidden bars are woken by a posted message, because hidden windows get no frames.
- The front window's moves are heard through a hook on its thread only.
- Space: each monitor reserves its top strip and a dock band (dock height + two 8 pt gaps),
  measured from the monitor edge, or from what Explorer grants when it runs. Never measured from
  a work area that already includes shellman's own reservation. Next to Explorer this goes
  through `SHAppBarMessage`; as the shell, by setting the work area per monitor directly.
- Monitors: a top bar and a dock on every monitor by default (`docks: all | primary` in
  `bar.json`). The tray likewise (`tray: all | primary`).
- Window list from `RegisterShellHookWindow` plus narrow WinEvent ranges, never polling.
- Tray: copy each icon (owners destroy theirs), coalesce animated updates, check that clicks reach
  elevated apps.

**Architecture**
- The bar's main window is a cloaked host. Every top bar and dock is a deferred viewport keyed by
  monitor, placed with Win32 in physical pixels.
- `--no-shell` runs a test bar that reserves nothing and hosts no tray.

## Launcher

- Resident hidden process. Running the exe again signals it (named mutex + event), so a click is
  a toggle (~10 ms).
- Centred glass panel, large search field.
- Empty query: app grid, with a "most used" row from its own launch counts.
- Typing: ranked list (exact, prefix, word start, substring, fuzzy; ties by launch count), with
  "Run <query>" last.
- Apps come from the shell's Apps folder and launch via `shell:AppsFolder\<id>`. Without Explorer
  that folder never learns of newly installed apps, so the index also reads the per-user and
  common Start menu `.lnk` files (target resolved with `IShellLink`, skipped when the Apps folder
  has the name or target, same noise rules), launching those by path. shellman's own apps (Files,
  Settings, Task Manager, Terminal: the `shellman-*.exe` beside the running binary, when present)
  are built in, rank before a same-named Windows app, are also found by "shellman", and the
  Windows namesake is labelled "Windows".

### Run as administrator (13 Nov)

- Where: the launcher, Ctrl+Shift+Enter or Ctrl+Shift+click on an app or the "Run" row, as in
  Windows' Start (the selected row's hint says "Run as administrator" while both keys are
  held); the dock, "Run as administrator" first in an app icon's menu (Files too) and
  Ctrl+Shift+click; the launcher's right-click menu (below); in Files, "Run as administrator"
  under "Open" for one program, script or shortcut (told by its name, `admin::by_name`; the
  shell's own entry stays in "More options").
- The launcher's right-click menu (`apps/launcher/src/menu.rs`), on an app in the grid or the
  results: Open, Run as administrator, Pin to dock / Unpin from dock, Open file location (Files
  with the program selected); on the "Run" row: Run, Run as administrator. It is the glass
  popup menu, a window of its own that takes the focus, so the launcher does not count the
  focus as lost while it is open (nor for 400 ms after, while it comes back); a click elsewhere
  closes both. The menu opens at once with Open and "Looking…"; what only the shell and the
  disk know (can it elevate, which pin, is it pinned, where is its program) is read on a worker
  and put in when it comes. Pinning writes `dock.json`, which the dock follows; the launcher
  stays open. The pin is made the way the dock groups windows (`core::apps_index::pin`): a
  Store app's id, an id a shortcut names, else the program's path. An app whose shortcut names
  an id its windows do not carry (Discord) gets a second icon while it runs: not solved.
- Seen 13 Nov in a test instance: the launcher's menu on Firefox (Open, Run as administrator,
  Unpin from dock, Open file location; Esc gives the launcher the focus back, a second Esc
  closes it) and Files' entry on `notepad.exe`. Not clicked: the entries themselves.
- How (`core::apps_index::admin`), always on a worker, which waits for the UAC prompt:
  a classic app (program, shortcut, classic Apps folder entry) through the shell's `runas`, so
  the prompt names the program; measured to work without Explorer. A Store app has no `runas`
  without Explorer ("class not registered", as `open`), but a desktop program in a package
  (Terminal, Notepad) started by the activation manager from an elevated process runs elevated
  (measured), so it goes through `shellman-elevate`'s `launch-app <Family>!<App>` (an app id
  and nothing else; the prompt then names shellman's helper). A sandboxed Store app (Calculator)
  cannot be elevated: not offered, and Ctrl+Shift starts it as usual. Saying no at the prompt
  starts nothing.
- Which Store apps: the package's `AppxManifest.xml` (`EntryPoint="Windows.FullTrustApplication"`
  or trust level `mediumIL` on that `<Application>`), read off the UI thread and remembered;
  the dock's menu opens at once and gets the row when the answer comes (`can_elevate_soon`).
  Folders, documents and the bin are told by name alone and never offer it.
- Not seen yet: the prompt itself from an unelevated shellman (built and tested from an elevated
  console, where no prompt shows).

### Run (Win+R) and search (Win+S) (10 Dec)

- Keys: the switcher's hook, only while shellman is the shell (`runkey`, `searchkey`, made like
  `notifykey`). They signal `Local\shellman-launcher-run` / `-search` (`core::summon::launcher_run`,
  `launcher_search`), or start the launcher with `--run` / `--search` when it is not running.
  Win+Shift+S stays the snip's. The launcher has two modes: the key of the mode that shows hides
  it, the other key changes the mode in place, and a Win tap still toggles.
- Run mode (`apps/launcher/src/run`), as Windows' Run box: the line, with `%VAR%` expanded, is a
  link (anything with a scheme of two letters or more: URLs, `shell:`, `ms-settings:`, `mailto:`;
  `www.` gets `https://`) or a program with arguments. An unquoted path with spaces is tried from
  the longest reading down (`C:\Program Files\x\y.exe -a`). A bare name is found as Windows finds
  it: App Paths (user, then machine), a folder in the home folder, then the home folder,
  System32, Windows and PATH, with PATHEXT. Folders, and `shell:` places that are folders on
  disk, open in Files; the rest goes through ShellExecuteEx without UI, so a failure comes back
  as a code and is said under the line in the panel ("Nothing called “x” was found…", no app for
  a link), never in a dialog. Ctrl+Shift+Enter runs it as administrator (`admin::runas`; saying
  no at the prompt is not an error). Programs start in the home folder.
- Completion as you type: up to 6 earlier commands (those starting with the text first, then
  those containing it) and up to 12 entries of the folder being typed, read on a worker; Tab
  completes the selected row. History: `launcher-run.json` in the config folder, newest first,
  50 kept, each once (case ignored), written only for a command that started.
- Search: files and folders by name join the results after the apps (at most 12, in the room
  left), from two characters. Every word must be in the name; scored as apps are (whole, start,
  word start, inside), on the name and on the name without its extension; ties go to recent
  items, then newer, then shorter. A file opens with its default app, a folder in Files.
  Right-click: Open, Run as administrator (programs), Open file location (Files `--select`),
  Copy path.
- The index (`apps/launcher/src/files`): Desktop, Documents, Downloads, Pictures, Music, Videos,
  the folders chosen in Settings, and the targets of Recent items outside them. Read on a
  background-priority thread at start (here 18,830 entries in six folders, published about
  0.25 s after the thread starts); at most 100,000 entries, 16 deep; hidden and system entries,
  dot-names, `node_modules`, `.git` and the like skipped; cloud placeholders (iCloud Photos,
  OneDrive) followed, links not. Kept current by subtree change notifications
  (`watch::notify_tree`), each folder read again at most every 3 s, and published whole, so the
  window searches it on the UI thread without waiting. The window ranks again only when a new
  state is published (`Snapshot::generation`), not on every wake.
- Windows Search, measured against it (10 Dec, this machine): SystemIndex `LIKE '%q%'` took
  76 to 350 ms a query (1.8 s the first); `CONTAINS` word prefixes took 14 to 20 ms but cannot
  match inside a word. The own index takes 0.4 to 2.5 ms a query, 6.5 to 8 ms for two common
  words ("img 2024": thousands of camera file names). So SystemIndex is not used.
- Settings › Launcher: Run (history count, Clear) and Search (the "Files and folders" switch, a
  row per added folder with ✕ to remove it, "Add a folder" with the folder picker). The launcher
  follows the file.
- Tried 10 Dec on a resident test copy (`SHELLMAN_INSTANCE`, release, `SHELLMAN_TIMING`) on the
  third monitor, summoned through the same named events the keys signal, typed with SendInput:
  Win+S's search found the Screenshots folder and files from "screensh"; Win+R over it changed to
  run mode in place, with the history listed; "nosuchprog123" said so under the line;
  `%windir%\sys` listed the folders and files there; "notepad" started Notepad, hid the panel
  and went into the history. Event to panel presented 15 to 70 ms (the first show after start
  the slowest, about 30 ms once warm); a keystroke to its ranked results 3 to 5 ms (the search
  itself about 1.5 ms of it). The panel hides when another window takes the focus (someone
  working on another monitor), as designed. Not tried yet: the keys through the real hook on the
  live shell, which needs the installed switcher and launcher replaced for a while.

## Switcher

- Own resident process. A low-level keyboard hook runs on its own thread, with pure decision
  logic.
- Takes only Alt+Tab and Alt+Shift+Tab, plus Esc, Enter and arrows while open. Alt's release
  always passes through. While shellman is the shell, the same hook also takes Ctrl+Shift+Esc
  (Task Manager), Win+N (notifications), Win+R and Win+S (the launcher's run box and search,
  `runkey`, `searchkey`) and Win+1 ... 9 (the dock's pins, `dockkey`).
- The same hook turns a lone Win tap into the launcher while Explorer is not the shell: Win's
  press always passes, only a lone tap's release is replaced by 0xE8 and the release.
- Hidden between uses. While Alt is held it is awake but cloaked, and it shows after 120 ms or on
  the second Tab, so a quick tap never flashes.
- One press of an unused key (0xE8) wins the foreground and stops apps from opening their menu
  bar.
- Known limits: elevated windows; always-on-top windows sort first.

## Task View (15 Nov)

`apps/taskview` (`shellman-taskview.exe`), a resident process like the launcher: Win+Tab
(the switcher's hook, `taskviewkey`: Win+Tab with no other modifier, only while shellman is the
shell and the exe is there; the Tab and its release are swallowed and the mask key keeps Win's
release from opening Start) signals `Local\shellman-taskview-summon<instance>`, or starts it;
running the exe again does the same. Each signal toggles it. The session starts it with
`--background`.

- **Where**: one overlay on the monitor of the window in front, whichever it is (the desktop's
  too; with nothing in front, the one under the pointer), listing every app window from every
  monitor. One window has one DPI scale and the previews are drawn into one window, so a window
  per monitor would mean a process-wide second viewport for little gain. When the window library
  catches up with a move to a monitor of another scale, the list is cut again for that screen and
  the previews placed again (only once egui's size matches the window's real one).
- **No title strip**: on 26300 a light strip with the window's title showed across the top for
  most of the first showing after a start. Measured on cold starts, it took both of: the window
  one pixel short of the monitor's height (covering it exactly, the strip came every time), and
  the frame taken off once while out of sight (`prepare`), not at the first showing. With both,
  1 sample in 42 had it, none on later showings. Cause inside Windows not known.
- **Unlike the switcher it takes the foreground** while showing, so its keys come to it (no
  hook changes beyond Win+Tab) and screen readers follow its focus. Esc gives the foreground back
  to the window that was in front; losing the foreground closes it.
- **Layout** (`layout.rs`, tested): the header pill (46, "Task View", how many windows, a close
  button) and under it one tile per window in balanced rows, as large as they fit up to a 480
  wide preview, centred, 12 apart. A tile is a title row (icon, title, close button) over a 16:10
  frame the live preview is fitted into. The compositor paints previews above everything, so the
  tests hold the close button, the selection and the focus ring out of every preview. Tiles
  shrink to a 150 wide preview; past that the windows used longest ago are left out and the
  header says "N of M windows". Nothing scrolls (a preview can't be clipped).
- **Keys**: arrows move between tiles (left and right in order, wrapping; up and down to the
  nearest tile across), Tab and Shift+Tab go through tiles and close buttons, Enter or Space
  switches, Delete closes the selected window, Esc leaves. **Mouse**: click switches, middle
  click or the tile's close button closes the window (WM_CLOSE, posted; the tile goes when the
  window does, so a "Save changes?" window stays), a click beside the tiles leaves.
- **Accessibility**: tiles are focusable egui widgets named "title, app" (", minimized"), close
  buttons "Close <title>", the header's "Close Task View"; the selection is the focused tile and
  has a focus ring. Arrows are Task View's (`set_focus_lock_filter`), not egui's focus moves. High
  contrast: a solid page in Windows' colours, tiles outlined in the text colour, the selection a
  3 px highlight outline. No glass (`SHELLMAN_SOLID`, Remote Desktop): a solid page.
- **Look**: the window's own acrylic with the shared tint (`Colors::shell`), as the switcher: the
  overlay is one surface edge to edge, so no floating glass window under it. A light page is
  shaded a little so white cards stand out. Minimized windows show their icon on a plate.
- **The list follows**: the window watcher, a change of screen size, and once a second a look for
  listed windows that no longer exist (a killed process's windows go without the event the
  watcher hears).
- Checked by hand in a test copy (`SHELLMAN_INSTANCE`, summoned by running the exe again;
  `SHELLMAN_TEST_AT=x,y` or `@file` picks the monitor): dark, light, high contrast, solid; arrows,
  Tab and Shift+Tab, Enter, Space, Delete, Esc (the window in front gets the foreground back),
  click, middle click, toggling, a minimized window restored on pick; one copy moved between the
  primary (150 %), the left and the top-left monitor (another scale) with windows opening and
  being killed while showing, previews checked against the tiles each time; UI Automation: every
  element named, focus following the keys. Not checked: Win+Tab itself (a test copy installs no
  hook; `taskviewkey` is unit tested), the monitor chosen from the real window in front (a test
  point stood in), "N of M" (more windows than fit), Remote Desktop, the text size (geometry is
  in points and does not follow it yet).
- Known limits: elevated windows can't be closed from it; no virtual desktops.

## Snipping tool (10 Dec)

`apps/snip` (`shellman-snip.exe`), resident like Task View: the session starts it with
`--background`; Win+Shift+S and Print Screen (the switcher's hook, `snipkey`, under the same rules
as before: Print Screen only while Windows' `PrintScreenKeyForSnippingEnabled` is on) set
`Local\shellman-snip-summon<instance>`, or start the exe, whose first run snips. Settings ›
Screenshots has "Use Windows' Snipping Tool": on, the keys go to `ms-screenclip:` as before. When
the chosen tool is missing the other is used.

- **Why resident**: a new GPUI process takes 200 to 250 ms to show anything (see Opening speed),
  and a snip should freeze the screen at once.
- **Capture**: DXGI desktop duplication per output (`capture/dxgi.rs`), so HDR and
  DirectComposition content (shellman's own glass) come out as the compositor shows them; GDI
  would not. HDR outputs are duplicated as half floats (`DuplicateOutput1`, R16G16B16A16) and
  mapped to sRGB by the monitor's SDR white level, with a soft roll-off above 0.9 of white
  (`capture/hdr.rs`). Rotated outputs are turned back (`capture/rotate.rs`). The D3D devices are
  made at start (170 ms) and kept; a duplication is made per snip. A new duplication's first
  frame is the pointer's alone (`LastPresentTime` 0, a black picture, on every monitor here), and
  the desktop's picture follows 5 to 10 ms later, so frames are taken until one has it (at most
  10). Measured in a release build on three 4K monitors at 115% (two HDR): all three captured in
  50 to 60 ms.
- **The overlay**: one window per monitor, so each draws at its own scale; they stay open and
  cloaked between snips, and each is uncloaked once it has drawn its picture (`on_next_frame`).
  The capture is done on the summon thread and handed to GPUI as its own BGRA frame, without
  another copy. The toolbar (rectangle, window, full screen, free-form, close) sits at the top of
  the monitor the pointer was on, with a line saying what to do; Esc, the close button or the
  foreground going elsewhere gives up. Keys: Tab and Shift+Tab move over the toolbar, Left and
  Right or 1 to 4 change the mode, Enter snips the window in front (Window) or the screen
  (Full screen). The last mode is kept.
- **After a snip**: it goes to the clipboard as CF_DIBV5 and PNG, is saved too when "Save every
  snip" is on (`Pictures\Screenshots` by default, `Screenshot 2026-12-10 093015.png`, PNG or JPEG),
  and a glass toast at the top right of its monitor shows the thumbnail; clicking opens the
  editor, its buttons snip again after 3, 5 or 10 s.
- **The editor**: the steps (marks and crops) are kept on the snip and the picture is drawn again
  by resvg off the UI thread after each one (one SVG for screen, clipboard and file), so undo is
  only taking the last step off. Copy, Save (a new file in the folder), Save as (the Files
  picker), Show in Files, New snip and delayed ones.
- **Tried by hand** (10 Dec, release build, a `SHELLMAN_INSTANCE=-dev` copy on the third monitor,
  driven by synthetic input): rectangle, window, full screen and free-form snips, Esc, the
  clipboard, saving, the toast with its thumbnail and file name, and the editor (pen, highlighter,
  arrow, rectangle, text, undo, crop, copy, save, Show in Files, a snip in 3 s, which
  minimises the editor first) all work.
  Summon to overlay on screen: 97 to 112 ms with the tool resident, 125 to 215 ms with the editor
  open (`SHELLMAN_TIMING=1`: the switcher logs `snip key`, the tool `summoned`, `captured`,
  `revealed … ms after the summon` and `overlay presented`). The real keys were not pressed: the
  test summoned through the same event the switcher's hook sets (`Local\shellman-snip-summon-dev`),
  which leaves out only the hook itself.
- **Not done yet**: Window mode picks top-level windows only; a free-form snip's outline is not
  smoothed.

## Clipboard history (10 Dec)

`apps/clipboard` (`shellman-clipboard.exe`), a resident process like Task View: Win+V (the
switcher's hook, `clipkey`: Win+V with no other modifier, only while shellman is the shell and the
exe is there; the V, its repeats and its release are swallowed and the mask key keeps Win's
release from opening Start) signals `Local\shellman-clipboard-summon<instance>`, or starts it.
The session starts it with `--background`.

- **Where it lives, and why its own process**: the watcher and the panel share one process. The
  panel has to be warm (a cold GPUI start is 0.7 to 1.4 s to a window), the history with its
  pictures has to live where it is drawn (no copying it between processes), and reading other
  apps' clipboard data is the riskiest parsing the shell does: a bad DIB or a hung owner can only
  take this process down, never Alt+Tab, the bar or the launcher, and the session restarts it
  alone. The watcher is a message-only window on its own thread (`AddClipboardFormatListener`),
  asleep in `GetMessageW` until something is copied; the panel is a glass surface, cloaked and
  shrunk until summoned.
- **What it keeps**: text (with its HTML Format and Rich Text Format, so a paste keeps the
  formatting; HTML copied without text gets its text from the HTML; Shift+Enter or Shift+click pastes plain text), pictures (kept as PNG, drawn from a
  240 by 144 thumbnail; a picture over 40 million pixels is not kept) and file lists (with the
  copy or move effect). Text over 4 MiB is not kept. Copying the same thing again moves it to the
  top. 50 unpinned items, and unpinned pictures together under 96 MiB; pinned items are not
  counted.
- **What it never keeps**: anything marked `ExcludeClipboardContentFromMonitorProcessing` or
  `Clipboard Viewer Ignore`, or with `CanIncludeInClipboardHistory` set to 0 (password managers
  mark their copies so). Its own pastes are not recorded again.
- **Saved**: pinned items always, in `%APPDATA%\shellman\clipboard\history.json` with pictures as
  PNGs beside it (written atomically by a saver thread, the newest snapshot winning); unpinned
  ones only with Settings › Clipboard › Keep after restarting.
- **Settings › Clipboard**: history on or off (off clears the unpinned items and records
  nothing), keep after restarting, Clear. Clear is a count in `clipboard.json`; the history clears
  its unpinned items when it differs from the count it last acted on (kept in `history.json`), so
  Clear works whether the history is running or not.
- **The panel**: below the caret of the app in front (`GetGUIThreadInfo`), else above it, else at
  the pointer, on that monitor at its scale. Search, Up and Down, Ctrl+Home and Ctrl+End, Enter
  pastes, Delete removes, Ctrl+P pins, Esc closes; the mouse selects on hover, pastes on a click
  and has pin and delete buttons on each card and Clear all. A paste puts the item on the
  clipboard, gives the foreground back to the window that was in front, waits for Win, Shift,
  Ctrl and Alt to be released and sends Ctrl+V. Every card, button and the search field is named
  for screen readers.
- **Checked**: unit tests for the history (cap, picture budget, de-duplication keeping pins,
  restore), reading and writing every format, HTML without text, exclusion marks, the saved store
  and the clear protocol, `clipkey`'s decisions; the panel in a `--gpui-preview` copy; the real
  watcher (release build, its own config folder) recording text, HTML, a picture and three files
  copied by other processes and leaving out copies marked private, 12 copies in a row with no
  copy failing, the history kept across a restart with Keep after restarting on, Settings ›
  Clipboard; pastes into Notepad and into Edge on a third monitor (HTML kept its bold, italic and
  link, Shift+Enter gave plain text, a picture found by searching "picture" arrived as a PNG), the
  panel opening on that monitor. Idle: 52 MB working set, 100 MB private (13 MB before the
  panel's GPUI starts), CPU like the other residents (0.1 to 0.3 s of CPU each 30 s idle). Not checked: Win+V
  through the real hook (a test copy installs none, and the installed switcher was left alone),
  Remote Desktop.
- **Known limits**: no sync between PCs, no emoji or GIF tabs as in Windows' own; pictures are
  matched by their pixels only, so the same picture copied from two apps is one item.

## Desktop

- Plain Win32 window per monitor (class `ShellmanDesktop`) at the bottom of the z-order. One kept
  bitmap each. No egui.
- `IDesktopWallpaper` needs Explorer. As the shell, it reads the classic settings instead: one
  picture for all monitors, no slideshow.
- Pictures are decoded on a worker, one at a time: a monitor, DPI, wallpaper or resume change
  while one runs only marks one more run for the latest monitors, and a result is shown only for
  the latest generation (older ones never replace newer ones), so recreated windows always get
  their picture.
- No icon grid. The design (`docs/design/desktop-concepts.html`, "Shelf + Widgets") puts a shelf
  on the left edge and two widgets top right; "Clean" (wallpaper only) is the other style.
  Settings in `desktop.json` (`settings::desktop`): style, shelf on/off, edge, stacks, where
  dropped files go, the widgets (on/off each, which displays, the calendar account without its
  password, the weather's place and units), and where Edit desktop… put things (`arrange`).

### The shelf: its own process

Decision: what sits on the wallpaper, and the wallpaper's right-click menu, live in a new app,
`apps/shelf` (`shellman-shelf.exe`), started by the session after the bar (and by the desktop
when no session runs). Not in the desktop process: that one carries Windows' modern-app host and
must stay plain Win32; the shelf loads egui and the GPU, shell thumbnail handlers and OLE drag and
drop, any of which can crash, and the session restarts a crashed shelf without touching the
wallpaper or the host. Not in the bar: the bar is all always-on-top windows and owns the tray, and
a shell extension crashing in a thumbnail must not take the tray down. The cost is one process
(~130 MB working set with its GL surfaces, nothing at rest). What it shares with the bar and Files
is in the crates: `glass`, `thumbs`, `transfer` (drag source, drop target, clipboard), `fsops`,
`watch`, `winlist::fullscreen` and the window watcher, `outside` (the click-outside hook, moved out
of the Control Center).

- On every monitor or the primary only: Settings › Desktop › "Show shelf on" (`shelf.on` in
  `desktop.json`: `Primary` or `All`, default `All`). Every shelf shows the same stacks from the
  same folder watches and thumbnails (one process); one fan is open at a time, on the shelf it
  was opened from. Each is placed in its own monitor's pixels, on the edge setting's side of its
  work area, centred between its bars unless arrange mode moved it up or down.
- Windows: the root viewport carries the primary's shelf (and hears the desktop's menu request);
  every other monitor gets an immediate viewport of its own, keyed by device name
  (`shellman shelf <device>`, never the root's title). Monitors come from
  `core::monitors::all` (the bar still has its own copy of that enumeration). On a display,
  work-area or DPI change the list is read again (`displays::targets`, `reconcile`): a monitor
  still there keeps its window and is only placed again; a monitor gone (or a setting that no
  longer gives it a shelf) has its glass dropped, drop target revoked and subclass removed, and
  its viewport is no longer declared, so the window closes. A monitor reporting a zero, tiny or
  odd rectangle, a work area outside it, or a scale that is not one is skipped until it reports
  something sane: no window is made or sized for it.
- Sizes (`displays::place`): a window is as wide as the shelf plus its fan (660 pt) and as tall
  as the shelf plus the furthest any fan of any stack can open above and below it, plus the
  shadow, cut to the monitor; never the monitor's size (990x1248 px at 150%, 1980x1915 at 300%
  on 3840x2160). The size changes only with the monitor, the edge or the number of stacks, never
  per fan, and must pass `glass::guard::window` unchanged; a monitor too narrow for it (under
  ~660 pt wide) gets no shelf. Its glass is attached once when the window is first found. Only
  its islands show and take clicks (`set_islands_only`).
- Desktop level: a tool window that never activates, so never in Alt+Tab or the dock. Whenever
  anyone moves it in the z-order (showing it, the window library), the move is redirected to just
  above the topmost visible desktop window (`ShellmanDesktop`, `Progman`), found walking from the
  top: other apps keep windows under the wallpaper (an "Open With" helper was found there), so the
  first non-desktop window from the bottom is the wrong place. Other windows coming forward never
  move it, so this costs nothing at rest. While a stack is open the window is topmost and has the
  focus (for Esc); it goes back down when the fan has closed.
- Steps aside for fullscreen apps like the bars, per monitor: the window watcher posts a check
  to the root window, which asks `foreground_covers_monitor_of` for every shelf window; a
  shelf shows no islands while its monitor is covered.
- Idle: no repaint loop. Frames come from the pointer, folder changes (a folder watch per folder,
  reads on worker threads), thumbnails arriving, the settings file, and the menu request; the fan's
  160 ms open/close animation is the only animation. Measured: 0.016 s of CPU in 10 s at rest.
- The fan's animation and the window's region: only the islands show and take clicks, so the
  window's region is cut around them, and until 13 Nov it was cut anew around every moving pill
  on every frame (`SetWindowRgn` with a redraw, on a GL window): slow, and the pills tore.
  Now, while a fan is on its way, the part of the window it moves in (`geometry::swept`, both
  ends of its path plus 8 pt) shows as a whole, and the glass leaves a region alone that
  comes out equal to the one the window has (`EqualRgn`), so the region is set when the fan
  starts and when it has arrived, not per frame. Not seen yet on screen.
- Stacks: Desktop (the user's and the common Desktop), Downloads, Recent (the Recent folder's
  shortcuts resolved, files that still exist, each once). Newest first by the later of created
  and modified; hidden/system files and partial downloads left out. A fan shows the six newest and
  "Open <folder> in Files · N more". Items drag out as a real OLE drag (as from Files).
- Drops: files dropped on the shelf go into the chosen folder through `fsops::shell_op` (progress,
  conflict dialog, undo), with Explorer's rules: a move on the same volume, a copy across volumes,
  Ctrl/Shift/Alt as usual. A browser's picture or text becomes a new file; virtual files (a
  browser's `FileGroupDescriptor` without a path) are refused.
- `SHELLMAN_SHELF_FOLDERS=<dir>` puts Desktop, Downloads, Recent and Documents under one folder
  (tests); `SHELLMAN_WALLPAPER_DRYRUN=<file>` writes the chosen wallpaper there instead of setting
  it; `SHELLMAN_FORCE_LIGHT` / `SHELLMAN_FORCE_DARK`. Log: `%LOCALAPPDATA%\shellman\shelf.log`.

### The right-click menu

The desktop process hears the right-click on a wallpaper window, lets the shelf's process take
the foreground (it received the click, so it may), and posts the shelf window a registered message
with the point (`core::desktop_menu`; `--menu x y` starts a shelf that opens it when none runs).
The shelf shows shellman's glass popup menu there, the component the dock's menu uses: New (Folder,
Text document, Markdown note), Paste (greyed with nothing to paste), Open in Files, Open Terminal
here, Edit desktop…, Change wallpaper…, Desktop settings, Display settings. "Edit desktop…" starts
arrange mode (below); "Desktop settings" opens Settings on the Desktop page (`--page desktop`).
It works on every monitor: shellman's wallpaper window covers each monitor (one per monitor in
the desktop process), each hands its right-click over with the point, and the popup takes the
work area and scale of the monitor at that point (checked at 150% left of the primary and 300%
below right). A shelf started at 18:39 on 12 Nov from the stage-1 build kept running after the
install was replaced, and showed an older menu (white, no icons, no glass) on the 300% monitor; the
running processes must be restarted after an install.

No shortcut hints: none of these has a shortcut on the desktop yet.

A first version drew shellman's own menu on glass in an egui window as large as the clicked
monitor. Opening it repeatedly crashed `dwm.exe` (12 Nov, 18:00:02, `dwmcore.dll`, E_INVALIDARG:
DWM fails fast when a composition surface gets a size of 0, negative or above 16384), from a glass
panel created and destroyed per menu on a monitor-sized window (and, in one state, re-attached
every frame); a monitor-sized topmost window also made the bar hide as for a fullscreen app. Rule
from it: never a window as large as a monitor for a popup, never create glass per click, never a
size that has not been checked.

### Arrange mode

"Edit desktop…" puts the shelf and the widgets into arrange mode, as the design's caption says
(`apps/shelf/src/arrange`). Each piece on each monitor (the shelf, Today, Now playing) can be
dragged to a new place on its monitor; Reset, Cancel and Done are on a bar at the bottom middle
of the monitor the menu was opened on.

- Pieces are the real windows, moved while dragged (from the pointer's screen position, since
  the window moves under it; the drag ends when the button is let go, read from Windows): no
  overlay, as a window the size of a monitor is not allowed. While arranging, every piece is
  raised above the apps, wears an accent ring (heavier when chosen), fans stay shut, the drop
  zone and the widgets' buttons do nothing, a shelf steps aside for no fullscreen app, and Now
  playing shows a stand-in ("Shows when music or a video plays") when nothing plays.
- The shelf keeps to an edge and moves up and down; dragged past the middle of its monitor it
  goes to the other edge. The edge is still one for every monitor (`shelf.edge`, the same setting
  as Settings › Desktop's), the height is per monitor. A widget goes anywhere on its monitor.
- Snapping (`arrange::place`, 12 pt): a widget to the work area's sides (40 pt in) and top and
  bottom (16 pt in), its middle, and the other pieces' edges (lined up, or 16 pt beside); the
  shelf to the middle, 16 pt from the top or bottom, and the widgets' tops, bottoms and middles.
  Now playing dropped right under Today is tied to it again (it follows Today's height, as by
  default).
- Saved on Done in `desktop.json` → `arrange`, per monitor: `primary` for the primary monitor
  (whatever Windows calls it after docking), else the device name; entries of unplugged monitors
  are kept for when they come back, and a monitor without one gets the design's places. A place is
  whole points from an edge or the middle of the work area (`Pin { from: Start | Middle | End, by
  }`, the edge it is nearer to when saved), so a piece by the right edge stays by the right edge
  at another resolution, scale or bar layout. Turning it into a rectangle always cuts it back into
  the work area, and a widget that would then lie over the shelf or the other widget moves to the
  nearest free side of it. Cancel or Esc puts back what was there; Reset puts the design's places
  (left edge, centred; widgets top right) for the monitors plugged in, until Done.
- Windows: each widget now has its own window per monitor (`shellman shelf today|playing
  <device>`), as big as the widget at its tallest plus the shadow (Today about 452x500 pt, Now playing
  452x158 pt), moved up when that would pass the monitor's bottom, never the monitor. A shelf
  window is still as tall as its fans need, worked out for the shelf's height.
- Keyboard and screen readers: the bar is the one window of arrange mode that takes the focus
  (the menu pick lets the shelf process take it). Tab goes through a chip per piece and the
  buttons; with a chip focused the arrow keys move its piece 10 pt (Shift: 1 pt), Left and Right
  put the shelf on that edge, and with no chip focused they move the piece chosen last (by
  dragging it); Enter (nothing focused) is Done, Esc is Cancel. egui 0.31 counts a widget as
  focused only while its window has the focus (`Response::has_focus`), so the keys need the bar
  to be the foreground window. eframe 0.31 gives
  AccessKit only its root window, so the bar has its own adapter (`accesskit_windows`, the
  version eframe uses) fed a small tree: radio buttons named with where each piece is ("Today:
  40 pt from the right, 16 pt from the top"), Reset / Cancel / Done buttons, the help line.
  Screen readers can press the buttons and choose a piece.
- The bar is an immediate viewport made the first time and kept; out of arrange mode it is
  cloaked with no islands (never hidden), its glass attached once. Idle cost unchanged (0.03 s of
  CPU in 10 s after leaving arrange mode).
- `--arrange` starts a (test) shelf in arrange mode.
- Checked by hand on 15 Nov in a test copy (one 3840x2160 monitor at 150%): the pieces' windows
  placed and raised, saved places restored at the start, the bar's names through UI Automation,
  Reset, Done (saved, windows back at desktop level) and Cancel (file untouched) pressed through
  UI Automation, a piece chosen through UI Automation; 0.03 s of CPU in 10 s afterwards. Not yet
  by hand: dragging with the mouse, the arrow keys (the test copy, started from a background
  process, never got the foreground: posted keys reached egui with the Today chip focused in its
  memory, but `has_focus` is false in an unfocused window), the bar taking the focus after a real
  menu pick, several monitors, and a monitor change while arranging. Those are covered by unit
  tests only (placement, snapping, a frame-by-frame drag, keyboard steps, restoring on other
  monitors).

### The widgets (stage 2)

Today and Now playing, as the design's "Shelf + Widgets": stacked top right of the work area
until arranged (372 pt wide, 40 pt from the right, 16 pt under the top bar, 16 pt apart, radius
22), real glass islands following the glass slider, dark and light.

- Where: in the shelf process (`apps/shelf/src/widgets`), not an app of their own: it already has
  desktop-level glass windows that never activate, are never in Alt+Tab, step aside for a
  fullscreen app per monitor, and follow `desktop.json` live. Each monitor with widgets gets one
  viewport per widget (`shellman shelf today|playing <device>`), deferred, so it is drawn when it asks and
  not with every frame of the shelves; its state lives on the window thread. It has the shelf windows' manners
  (`window::prepare_other`), its glass attached once. Size (`arrange::place::widget_window`): the
  widget plus the shadow, as tall as it can grow (Today with three rows and a heading), cut to the
  monitor: never the monitor (and at most half its width), through `glass::guard::window`
  unchanged; moved only when where the widget should be changes.
  Only the islands show and take clicks; an island changes size only when its content does.
- On: Settings › Desktop › "Show widgets on" (`widgets.on`: `Primary` default, or `All`).
  Off in Clean, with "Show widgets" off, or with both widgets off.
- Idle: no repaint loop. Frames come from data arriving (the feeds worker, the media session),
  the pointer, a minute tick for the date and the "in 25 min" chips, and a one-second tick only
  while something plays (its time and progress line); none while a fullscreen app covers the
  monitor. The ticks, the feeds and the media session ask for a frame of the widget windows only;
  the shelves are not drawn for them (before, every tick drew every shelf and widget window).
  Anything that draws the shelves also draws the widgets once. Measured 0 ms of CPU in 15 s at
  rest (debug build, no media session).
- Today: weekday, the day's number large (Segoe UI Light, `theme::light_font`), the month; the
  weather beside it (icon, temperature, "London · light rain", "H 8° · L 3°"); then up to three
  rows of what is left of today (all-day first, then by time; a calendar colour dot; the next one
  heavier with a chip "in 1 h 19 min" or "now"), or tomorrow's under a heading when today is done.
  Never blank: "Calendar not connected", "Sign-in failed", "Connecting to your calendar…", "Can't
  reach the calendar" (cached events still show), "Nothing on today or tomorrow"; the first two
  open Settings › Desktop on a click.
- Calendar (`core::calendar`): CalDAV, built for Fastmail (`https://caldav.fastmail.com/`, any
  server URL works): `/.well-known/caldav` (redirects followed by hand; credentials only ever go
  to the configured host, and over HTTPS unless it is localhost), current-user-principal,
  calendar-home-set, the calendars (Depth 1, VEVENT ones), then a `calendar-query` REPORT per shown
  calendar for a day back to 14 days ahead. iCalendar parsed here (`ical`): folding, parameters,
  escapes, DATE / floating / UTC / TZID times, DURATION; zones from the calendar's VTIMEZONEs, then
  ICU (in Windows) for names it does not define, the viewer's zone from Windows; recurrences
  expanded in the event's wall time (`rrule`: DAILY/WEEKLY/MONTHLY/YEARLY, INTERVAL, COUNT, UNTIL,
  BYDAY with ordinals, BYMONTHDAY, BYMONTH, BYYEARDAY, BYSETPOS, WKST), EXDATE, RDATE, overridden
  and cancelled instances. Every 15 min, on wake (`WM_POWERBROADCAST`) and on a network change
  (`NotifyNetworkConnectivityHintChange`), 30 s then 2 min after a failure. Cached (events only)
  in `%LOCALAPPDATA%\shellman\cache\calendar.json` and shown at once at the start.
- Password: only in Windows Credential Manager (generic credential `shellman/caldav`, UTF-16 as
  Windows' tools write it; `shellman/caldav/<instance>` for a test copy). Never in a json file,
  a log or a debug print. Settings writes it on "Test connection" and bumps `calendar.saved` so
  the shelf tries it at once; "Forget password" deletes it.
- Fastmail: user name = the Fastmail address; an app password from Fastmail › Settings › Privacy
  & Security › App passwords (Manage app passwords and access) › New app password, with access to
  Calendars (CalDAV). Not yet run against Fastmail itself: built and tested on recorded answers
  and a local mock server.
- Weather (`core::weather`): Open-Meteo forecast (current temperature, weather code, is_day;
  today's max/min), no key, generic User-Agent `shellman`, only the coordinates sent. The place
  is typed in Settings and found once through Open-Meteo's geocoding, saved as name + lat/lon; no
  lookup by IP. Units from the Windows region (`iMeasure`) unless set to °C or °F. Every 30 min,
  cached in `cache\weather.json`; a cached reading shows for up to 6 hours without the network.
- HTTP: `core::net`, WinHTTP (system TLS and proxy, no crate, no async runtime), on worker
  threads; redirects are not followed automatically; 15 s timeouts.
- Now playing: `core::system::media` (the Control Center's watcher, now also with the album and
  the timeline): art 54 pt, title, "artist · 1:52 / 4:03", a 4 pt progress line, previous /
  play-pause / next. Hidden when there is no session (the design has no empty state).
- `SHELLMAN_ONLY_MONITOR=<x>,<y>` (tests only) keeps a test copy of the shelf process to the
  monitor holding that point, taken as the primary.
### The glass popup menu (`shellman_ui::menu::popup`)

The one menu of every shellman app: the desktop's (shelf), the dock's (bar), every menu in Files
and the dropdowns in Settings are this component, so they look and behave the same. Files never shows
the Windows context menu itself: it reads the shell's entries (`core::shell_menu`) into the popup and
invokes the picked one.

- API: `popup::declare(ctx)` in every root frame; `PopupMenu::<T>::open(ctx, anchor, entries)`;
  `take_pick()` in a later frame of the viewport that opened it (woken when something is
  picked); `update(entries)` replaces the entries of the open menu in place (rows that arrive
  late; nothing happens when they are equal); `take_opened()` hands back a submenu's `on_open`
  value when it opens (for submenus filled on demand). Anchors, in physical pixels: `at(x, y)`,
  `above(x, y)` (the dock), `in_window(ctx, pos)` for a point of the app's window, `under(ctx,
  rect)` / `over(ctx, rect)` for a dropdown from a button (it flips to the other side of the
  button, never over it).
- Entries: items (glyph or picture icon, `&` letter, hint such as a shortcut, disabled, checked,
  danger in red), separators, headings, quiet notes ("Loading…"), pictures someone else drew
  (owner-drawn shell entries), and submenus three levels deep (deeper ones show disabled).
- `menu::dropdown::dropdown(ui, id, width, shown, rows)`: a select box whose list is the popup,
  the current row ticked, in place of egui's `ComboBox`.
- One window per process: an egui viewport declared from the first open on, found by its title,
  made a topmost popup tool window, and given its glass panel once, while still hidden. An open
  only sizes and places it (hidden, cloaked), lays out the glass islands, shows it with the focus,
  and uncloaks it after two frames at the target monitor's scale. Closing cloaks it, hides its
  glass pieces (empty region, no clicks) and parks it shown-but-cloaked at its last size: a hidden
  egui window spins on a pending frame, and the window is never shrunk to nothing.
- The window is the bounding box of the menu and its open submenus, each an island; the shadow
  lies in the glass's backdrop window. Every size passes `place::guard` (finite, at least 24 px,
  no larger than the work area, never above 8192) before a window or glass sees it.
- Placed in physical pixels on the clicked monitor's work area, laid out at that monitor's scale;
  flips left/up at the edges; a submenu goes right, else left, and deeper ones keep the side the
  first took. A level taller than the work area scrolls (wheel; the keyboard keeps the lit row
  in view; a thin bar shows where it is). Long hints are cut with an ellipsis.
- Closes on a pick, Esc, a click outside (`core::outside`), the focus leaving, or another menu of
  the process opening; the focus goes back to the window that had it on a pick or Esc. Keys:
  arrows, Home/End (and PageUp/PageDown), Left/Right through the submenus, Enter/Space, `&`
  letters and first letters. A submenu also opens after the pointer rests 200 ms. No animation.
- Measured (12 Nov, test instance, secondary monitors at 150 % and 300 %): 0 ms of CPU in 3 s
  after a menu closed; the top bar and dock stay up while it is open; no `dwm.exe` errors.
  `cargo run -p shellman-ui --example popup_menu -- <x> <y> [--sub] [--light] [--glass 0.2]`
  opens one to look at.

Where it is used (13 Nov):

- Files: the item / multi-selection / background menu: Files' own entries (about a dozen rows),
  then one "More options" submenu holding the shell's entries (icons, owner-drawn rows, deferred
  submenus filled on open; entries that repeat Files' own left out). The shell's menu is read
  when the right button goes down (or when More options opens), no longer ahead on every
  selection change. Then the Recycle Bin's item and background
  menus, a tab's menu, the sidebar's row and background menus, both Sort dropdowns, Move to /
  Copy to, and the picker's file type list. The Menu key and Shift+F10 open the menu beside the
  cursor's row. A dropdown's button clicked again closes its menu. Seen on the left monitor, dark
  and light: item menu, Tags submenu, 7-Zip three levels deep, background menu at the bottom
  right (flips up), Sort, a sidebar row, Move to.
- Settings: the dropdowns of Date & time (first day, date patterns), Display (orientation,
  scale, resolution, refresh rate), Sound (spatial, format), Power (plan, timeouts) and Fonts
  (face per weight).
- Still egui popups: Settings' time zone and font family lists (they have a search field),
  Settings › Desktop's drop folder list, Files' tag editor in the details island (its names turn
  into fields), and the terminal's profile menu (an in-window island of flat rows).
- No menus of their own: Task Manager, the launcher, the switcher, the top bar (right-click on
  the Start mark opens Settings), notifications. The Control Center's power choices are an
  inline two-click confirm, not a menu. Tray icons' menus are their apps' own.
- Later: the shell's verbs could also sit in a "More options" submenu (they are read the same
  way); owner-drawn third-party rows stay pictures rendered on an opaque background.
`dwm.exe` crashed 16 times that day (10:24, 12:06, 18:00), always the same fail-fast in
`dwmcore` after `CreateTexture2D` returned E_INVALIDARG: a texture of size 0, negative or past
16384. Glass now defends itself (`glass::guard`, the one choke point before Windows.UI.Composition
and the backdrop window): every side 1 to 8192 px (below 1 the piece or backdrop window is
hidden, never sized to 0; above, clamped), offsets clamped, corner radius at most half the
shorter side, shadow blur and offset clamped, a scale of 0/NaN/inf taken as 1; pieces are made
hidden and their shadow shows only after the mask surface has its size; a panel rebuilds at
most once per 500 ms and never during a rebuild; a thread makes at most 8 backdrop windows in a
burst, then 3 a second (more attaches get no composition and paint their own surface).
`examples/glass_stress.rs` drives a panel through 0x0, 1x1, inverted and absurd shapes, NaN
islands, minimise, hide, resize to nothing, a DPI message, 20 refreshes and 30 attaches in half
a second; run on a secondary monitor it left no dwm event. The rule for callers stays: no
monitor-sized glass popups, no glass made per click or per frame.

"Open Terminal here" is one function (`shelf::terminal`), to be replaced by shellman's own
terminal: Windows Terminal through its app alias `wt.exe -d <folder>` (starts without Explorer,
tested), else the activation manager, else PowerShell.

## Files: Linux (WSL) and `--select` (13 Nov)

- WSL's distributions are places: a "Linux" group at the foot of the sidebar and a "Linux"
  section on This PC, one row / card per distribution, opening `\\wsl.localhost\<name>\`
  (`core::wsl`). Which there are comes from the registry (`HKCU\...\Lxss`, the default first,
  Docker Desktop's own left out, none without `wsl.exe`), read with the drives on their worker;
  never from `wsl.exe` or from `\\wsl.localhost` itself, because touching a distribution's files
  starts it (1.8 s for a stopped Debian here). So the cards show no space, a saved tab inside a
  distribution is not checked at start, and only opening one starts it, on the listing's worker.
  The path bar calls the root "Debian (Linux)", also for a typed `\\wsl$\Debian`. Rows take
  drops and have "Open in new tab".
- Known limits there: Windows sends no change notifications for these folders, so a tab does not
  refresh by itself (F5); there is no Recycle Bin, so Del asks "Delete permanently?" as for any
  network share. Not seen in the window yet (built and tested, the path listed from a console).
- `shellman-files --select <path>` opens the folder the item is in and selects it once listed
  (nothing is looked at before the window shows). Used by the dock (a file dropped on Files),
  Task Manager's "Open location" and a file path clicked in the terminal.
- Still missing in Files: a settings UI, a Network place (shares are reached by typing
  `\\server\share`), real blur behind its dialogs.

## Files: what it never does silently

- Delete: before Del (or a drop on the Recycle Bin in the rail or a tab) does anything, a worker
  asks `fsops::recycle::unrecyclable` which items cannot go to the bin: a volume without one
  (network share, removable drive, optical/RAM drive; `GetDriveTypeW` of `GetVolumePathNameW`),
  the drive's "Don't move files to the Recycle Bin" (`BitBucket\Volume\{guid}\NukeOnDelete`) or
  the `NoRecycleFiles` policy, or an item bigger than the bin's `MaxCapacity` (a folder is added
  up over at most 50,000 entries, metadata only). All can: the usual "Move to Recycle Bin?" (a
  drop goes straight to the bin). Any cannot: a glass "Delete N items permanently?" that names
  how many will be lost, red "Delete permanently", Enter and Esc cancel. The bin operation itself
  carries `FOF_WANTNUKEWARNING`, so a wrong guess makes Windows ask rather than delete for good;
  only after the user agreed (`Op::RecycleOrDelete`) is it left out. Files' dialogs sit on a piece of
  the window's glass of their own while open (its shadow and rim), filled opaque in the glass's
  colour: the glass lies under all Files draws, so a clear dialog would show the list through it.
  Real blur behind a dialog needs a window of its own, as the popup menu has.
- Cloud files (OneDrive, iCloud and other Files On-Demand placeholders: attributes OFFLINE,
  RECALL_ON_OPEN or RECALL_ON_DATA_ACCESS, `fsops::not_local`) are never read unasked: the
  details island reads no pixels or first lines of them ("Available online only" in their line)
  and does not walk such a folder; folder cards do not count one; thumbnails and program icons
  (`core::thumbs`, so Files, the shelf, the dock and the rest) come from the shell's cache only
  (`SIIGBF_INCACHEONLY`). The details island reads an image's header only for image names
  (png, jpg, gif, bmp, webp), never the start of any other file.
- The window's thread never lists a folder or asks whether a path is there (a disconnected
  network path blocks for seconds): a typed path, Reveal / Open file location, the bin's "show
  original" and a drop on a picker are looked at on a worker (`Msg::Probed`; dropped when the
  tab went elsewhere meanwhile); an item menu takes "is a folder" from the listing. After
  "New ▸ …" the tab keeps the paths it listed and its next listings (the folder watcher's, on a
  worker) select and rename the first item not there before, for up to 10 s.

## Settings

- One app writes the shared files under `%APPDATA%\shellman`. Every app follows them through its
  folder watch.
- No OK / Apply: a change applies as it is made.
- Opened from the top bar glyph's right-click, the dock Launcher icon's menu, and the launcher's
  "shellman Settings" row.
- Single instance.
- Sidebars: Settings, Files and Task Manager draw their left rail with one component
  (`shellman_ui::rail`): a blurred-glass island the window's whole height (level with the top
  pill, so no empty corner above it), icon and name per row, group headings (a thin
  line when folded), a fold button at its foot, names as glass pills on hover when folded. Below
  800 px the window shows icons only, whatever the choice. Rule: Appearance › Sidebars ("Show
  names" / "Icons only", `appearance.json` `rail_collapsed`) is the default for every app; an
  app's fold button changes that app only (`"rails": {"files": true}`, an app left out follows
  the default); choosing in Appearance sets the default and drops every app's own choice. Rows
  are data; Files attaches its drops, middle clicks and menus to the rows' responses.
- Windows pages rebuilt here (Windows' own Settings does not open without Explorer): all read the
  live value when shown and write at once, from `crates/core/src/system/` (`pointer`, `power_*`,
  `region*`, `storage`, `default_apps`). Measured unelevated on 26300: mouse and keyboard
  `SystemParametersInfoW`, the plan's timeouts and button actions, power mode and plan
  (`powrprof`), the time zone (`SeTimeZonePrivilege` is held by Users, switched on for the call),
  daylight saving and the `HKCU\Control Panel\International` values all work; nothing needs
  `shellman-elevate`. Rows a machine lacks are hidden (no lid, no battery column on a desktop).
  Default apps: "Change" lists the apps that claim the type (`RegisteredApplications`) and opens
  Windows Settings on the picked one (`ms-settings:defaultapps?registeredAppMachine=` /
  `registeredAppUser=` / `registeredAUMID=`, all three seen working on 26300); Settings writes the
  choice, protected types too, and the page follows `FileExts`/`UrlAssociations` with
  `RegNotifyChangeKeyValue`. Without the host the page offers the modern-apps switch instead.
  Measured on 26300 without Explorer and not usable: `IAssocHandler::MakeDefault` (S_OK, writes
  nothing, even for a made-up type), `SHOpenWithDialog` with the register flags (only a notice
  "go to Settings > Apps > Default apps"), `OpenWith.exe` / `OpenAs_RunDLL` (start, show nothing:
  the flyout is immersive and needs Explorer, also with the host on); a deep link with the host off
  fails at once (0x80040900). `UCPD.sys` (4.9.0.720417) guards `UserChoice`/`UserChoiceLatest` of
  `http`, `https`, `.pdf`, `.htm(l)`, `.doc(x)`, `.xls(x)`, `.ppt(x)`. shellman never writes
  `UserChoice`, never computes its hash and never touches UCPD.
  Storage counts folders on workers, never follows reparse points, and only offers "Open in Files".
- Windows Update talks to the Update Orchestrator through `Windows.Management.Update`
  (`system::updates`; the second contract, missing from the `windows` crate, is generated into
  `system::wu_api` and cast at the call, so older builds fall back to the first). Never WUA for
  downloads or installs; WUA only for the history. A worker holds the manager while the page
  shows and forwards Windows' events. Measured unelevated on 26300: "Check for updates"
  (`StartScan(true)`) works and Windows then downloads and installs by itself; "restart needed"
  comes from the orchestrator (`ReadyToReboot` / `Commit`), not WUA or the registry. Pause is
  `UX\Settings` `Pause*` values (names found in `MoUsoCoreWorker.exe`; the next scan sets
  `UpdatePolicy\Settings` `Paused*Status` and offers nothing; deleting them resumes). Active
  hours and "latest updates as soon as available" are left out: written values changed nothing
  Windows reports. Approving an optional update is built but untested (only drivers were offered),
  so there is no elevate op for it. "Update and restart" is `power::update_and_restart`
  (`InitiateShutdownW` restart + install updates; never run live); the Control Center's power
  menu can offer it on the same signal (`updates::Snapshot` says a restart is needed).
- Accessibility and Privacy & security (15 Nov; `system::access`, `system::privacy`). Rule: write
  only what Windows takes from a program and then honours; show the rest with "Open in Windows
  Settings" (an `ms-settings:` link, off with a note and the host switch while the modern-apps host
  is off, since Windows' Settings cannot open then). Changes run on one worker per page
  (`sections::live`), which writes and then reads again; the page reads every 2 s (5 s for
  privacy) so Narrator started by its shortcut shows. Measured unelevated on 26300, from a process
  outside a packaged registry view, every change put back:
  - `SystemParametersInfoW` takes and reads back: animation effects (`SPI_SETCLIENTAREAANIMATION`),
    text cursor thickness (`SPI_SETCARETWIDTH`), touch indicator (`SPI_SETCONTACTVISUALIZATION`,
    value in the pointer argument), notification time (`SPI_SETMESSAGEDURATION`), underline access
    keys (`SPI_SETKEYBOARDCUES`), sticky / filter / toggle / mouse keys and their shortcuts (struct
    read, one bit flipped, written back whole), flash on sounds (`SPI_SETSOUNDSENTRY`; "off" clears
    only `SSF_SOUNDSENTRYON` and keeps the effect, as the first version did not).
  - Transparency effects: `EnableTransparency` plus `WM_SETTINGCHANGE` "ImmersiveColorSet";
    shellman-session republishes DWM's WNF transparency state on it (stamp 7 → 8 → 9, off → on).
  - Narrator, Magnifier, the on-screen keyboard and Live captions start through ShellExecute: their
    manifests ask for UI access, which `CreateProcess` refuses. A uiAccess window cannot be closed
    from a normal process (WM_CLOSE and termination refused), so the page offers Start only and
    names each one's own off shortcut.
  - Shown only: text size (`TextScaleFactor`), pointer size and style, colour filters, contrast
    theme (`SPI_GETHIGHCONTRAST`), mono audio, always show scroll bars, caption style: Windows'
    Settings applies these with calls of its own.
  - App permissions are shown only: the consent store
    (`CapabilityAccessManager\ConsentStore`, HKLM device switch, HKCU user / per-package /
    `NonPackaged` switches, `AppPrivacy` policies) is kept by `camsvc`: setting the user's or the
    desktop apps' microphone `Value` to `Deny` left WinRT `AppCapability.CheckAccess("microphone")`
    from an unpackaged process at `Allowed` three seconds later (that probe also says
    `UserPromptRequired` for location while HKLM says `Deny`: it is not a one-to-one read of the
    store). Package names come from the package manager.
  - Value and page names were checked in Windows' own binaries (UTF-16 strings):
    `HttpAcceptLanguageOptOut` and `EnableAccountNotifications` in Settings' handlers,
    `Start_TrackProgs` in StartDocked, the `SearchSettings` names in SearchUx, the suggested
    content ids with `SubscribedContent-%...Enabled` in ContentDeliveryManager, `NumberOfSIUFInPeriod`
    in `SettingsHandlers_SIUF`, and all 45 `ms-settings:` pages the two pages link to.
  - Written as HKCU values Windows reads where it uses them (read back, not checked against
    Windows' Settings, which cannot open here): advertising ID (`AdvertisingInfo\Enabled`, locked
    by `DisabledByGroupPolicy`), language list (`HttpAcceptLanguageOptOut`), app-launch tracking
    (`Start_TrackProgs`), suggested content (three `SubscribedContent-*Enabled`), Settings
    notifications, SafeSearch and cloud search / history / highlights (`SearchSettings`).
  - Shown with their source: diagnostic data (`AllowTelemetry`, policy first), feedback
    frequency (`Siuf\Rules`, or the `DoNotShowFeedbackNotifications` policy), activity history
    (`PublishUserActivities` policy), online speech. Windows Security is links only.
- Brightness (Display page and Control Center, one `brightness::BrightnessWatch`): a monitor with
  HDR on gets "Brightness (HDR)", Windows' SDR content brightness (`display::sdr`): read with the
  documented `GET_SDR_WHITE_LEVEL`, set with the private `DisplayConfigSetDeviceInfo` type -18
  (header + level + final flag, 1000..6000 = 80..480 nits, the slider's 0..100 as in Windows).
  Windows stores it itself (`MonitorDataStore\<monitor>\SDRWhiteLevel`). HDR off: DDC/CI or the
  backlight as before (HDR monitors such as the ASUS XG32 OLEDs ignore DDC brightness in HDR).

## Modern apps without Explorer

Settings, Calculator, the Store and every `ms-settings:` link are immersive (CoreWindow) apps.
Without Explorer they cannot open: activation fails with 0x80040900 after ~45 s, `ms-settings:`
fails with error 1155, `shell:AppsFolder\<id>` with 0x80040154. Packaged Win32 apps (Notepad,
Photos, Terminal) are fine. What is missing is the immersive shell; faking Progman, the shell
window or shell-ready events does nothing.

Decision: run Windows' own host, `%SystemRoot%\System32\ShellAppRuntime.exe` (the app half of
Shell Launcher v2), from `shellman_core::app_host`, carried by the desktop process (plain Win32,
the longest lived and first started app). Measured on 26300 (build 10.0.26100.9818 of the exe):

- Started with no arguments, unelevated, with no shell window, it owns the shell window, the
  task window and the immersive-shell windows in 0.2 to 6 s, creates no `Shell_TrayWnd` (the bar
  keeps the tray), and modern apps open in ~0.3 s. Its Progman stays under shellman's desktop.
- It exits at once if a shell window or another copy exists.
- A clean stop is WM_QUIT to the shell window's thread: gone in 0.1 to 8 s, nothing restarts.
  Its exit code is 1 either way, so a crash is told from a stop by Winlogon: after a kill or
  crash it starts Explorer as the shell (via userinit) within 0.2 s; after WM_QUIT it does not.
- It takes the task-window role; the bar's own claim is then refused, minimized windows are still
  hidden, and when the host ends the role is empty, so the supervisor gives it back to the bar.
- It starts StartMenuExperienceHost, SearchHost and TextInputHost (~116 MB); Win alone would open
  Windows' Start (see the switcher's `winkey`). Win+A opens Quick settings; Win+R, Win+V, Win+S,
  Win+N, Win+Shift+S open nothing (shellman's own Win+V is the clipboard history); Win+Tab only focuses an empty staging window.
- `IDesktopWallpaper` is still unavailable with it running.
- Blur does not need it: DWM only needs the transparency state its immersive shell publishes,
  and the session publishes that itself (see "Transparency" under the session). With the host
  on, the host owns the state and the session leaves it alone.

The supervisor starts it when nobody owns the shell window and no Explorer runs, waits on its
process, and when Winlogon replaces it with Explorer stops that one Explorer (started after the
host died, by userinit), re-announces the tray (`TaskbarCreated`) and starts the host again; three
failures in ten minutes and it gives up. A clean stop is left alone. shellman never claims the
shell window itself. On shellman's exit the host is left running: harmless, and ending it any
other way than WM_QUIT would bring Explorer back. "Keep Settings, Calculator and the Store
working" (About page, `shell.json`, default off) turns it off; `SHELLMAN_APP_HOST=off|on` overrides
for tests. Its log is `%LOCALAPPDATA%\shellman\app-host.log`.

The host runs the user's startup items (Run keys without StartupApproved, packaged startup
tasks, Startup folders) when it is the first to create the logon's `RunStuffHasBeenRun` marker;
the session creates that marker itself when it runs them, so the host never repeats them (see
"Startup items" under the session).

The bar puts its work areas back when they change under it: an Explorer that runs even briefly
sets every monitor's for its own taskbar, and again whenever they change while it runs. So the
bar waits: a work-area change or `TaskbarCreated` starts a timer; after 400 ms of quiet, if no
`explorer.exe` owns a `Shell_TrayWnd` (by process: the bar owns one too), its work areas are put
back, otherwise it looks again every second. At most five rounds in 30 s, then a minute's pause.
`SHELLMAN_WORKAREA_LOG=<file>` traces it.

If the exe is missing or does not take the shell window, nothing else changes: modern apps stay
unavailable and the Control Center hides its Settings links, except where a Control Panel applet
opens without Explorer (Bluetooth: `bthprops.cpl`; Sound: `mmsys.cpl`; also `main.cpl`,
`sysdm.cpl`). Never `ncpa.cpl`, `control.exe` or Power Options (they start Explorer) or
`desk.cpl` (it opens Settings).

Not yet tried with the host running: the touch keyboard, snap layouts, sleep and resume,
display changes, long uptime.

### A host of shellman's own (tried; cannot work)

Goal was to replace ShellAppRuntime with a small shellman process doing only the part that brings
up the immersive shell, with ShellAppRuntime as the fallback. It cannot be done: Windows reserves
what the immersive shell needs to Windows' own signed binaries. The experiment is kept off the main
line, on branch `apphost-experiment` (`apps/apphost`).

What ShellAppRuntime 10.0.26100.9818 does for it (read from the exe; twinui.pcshell 9974):

- STA main thread: `CoInitializeEx(APARTMENTTHREADED | DISABLE_OLE1DDE)`; `IGlobalOptions`
  exception handling DONOT_HANDLE_ANY and RO settings 0x218.
- `CoInitializeSecurity(absolute SD, -1, NULL, NULL, AUTHN_LEVEL_DEFAULT, IMP_LEVEL_IDENTIFY, NULL,
  EOAC_NONE, NULL)` with `O:BAG:BAD:(A;;0x3;;;PS)(A;;0x3;;;AC)(A;;0x3;;;SY)(A;;0x3;;;BA)` plus
  `(A;;0x9;;;S-1-5-90-0-<session>)` (the DWM user).
- Legacy init: AUMID `Microsoft.Windows.Explorer`, BAM ioctl, `EnableMouseInPointer(0)`, shell32
  #899(3), #188(1) when configured, `CoInitializeEx` again, shell32 #904(1, 1).
  `SetProcessShutdownParameters(3, NORETRY)`; `OleInitialize` when configured.
- Creates an object (IID {6597eb02-ceb7-4c90-a0a6-e3176d67e179}) kept for the shell's lifetime.
  Then "Progman" / "Program Manager", `WS_EX_TOOLWINDOW`, `WS_POPUP | WS_CLIPCHILDREN`, the virtual
  screen (its WM_CREATE claims `SetShellWindow`); then the taskman window (WM_CREATE: ARW_HIDE
  minimized metrics, `SetTaskmanWindow`, `RegisterShellHookWindow`; each SHELLHOOK message goes to
  `CLSID_ImmersiveShell` {c2f03a33-...} local server -> `IServiceProvider::QueryService(
  {4624bd39-5fc3-44a8-a809-163a836e9031}, {914d9b3a-5e53-4e14-bbba-46062acb35a4})` slot 5
  (wParam, lParam), except code 0x32; HSHELL_APPCOMMAND also to its audio component).
- shell32 #938(), then `CoCreateInstance({c71c41f1-ddad-42dc-a8fc-f5bfc61df957}, INPROC,
  {1c56b3e4-e6ea-4ced-8a74-73b72c6bd435})` (twinui.pcshell's builder), slot 3 ->
  `IImmersiveShellController` {d6948331-eaf5-4365-86ac-d8d1d03b4600}, slot 3 `Start()`.
- After Start: logon tasks and `Local\ShellStartupEvent`, tray window, startup apps,
  `RegisterApplicationRestart`, `ShellReadyEvent`, then a message loop until WM_QUIT; slot 4
  `Stop()` on the way out.

Why it fails (10.0.26300, verified):

- `shellman-apphost` gets through the builder, the controller, the shell window, the task window
  and the shell hook. `Start` then fails fast with `IMSC_E_SHELL_COMPONENT_STARTUP_FAILURE`
  (0x80270233), with or without the shell hook, task window, full-size Progman, AUMID and shell32
  ordinals (two runs: with all of them, and with none; the record below is from the first).
- Before failing fast twinui records the failure under
  `HKCU\Software\Microsoft\Windows\CurrentVersion\ImmersiveShell\Startup` (`PreviousFailure_*`;
  the next Explorer clears it within a second): `pcshell\twinui\appmanager\lib\appmanager.cpp`,
  line 5032, `0x80070005` (access denied). That line creates the application manager's
  `ApplicationManager_ImmersiveShellWindow`, with `CreateWindowInBand(.., band 12)`
  (ZBID_IMMERSIVE_BACKGROUND).
- win32k refuses every band but the default, the desktop and band 16 to an ordinary process
  (`shellman-apphost --band-test`: ERROR_ACCESS_DENIED for bands 2 to 14 and 17). The binaries
  that may use them carry an `.imrsiv` PE section and are Windows-signed (explorer.exe,
  ShellAppRuntime.exe and about fifty other System32 executables). With an `.imrsiv` section of
  its own but no Windows signature the host is refused all the same. So the gate is "a
  Windows-signed image marked immersive": the end of this road. Getting past it would mean
  running inside one of those binaries or defeating the signature check, neither of which a
  shell should do.
- None of the other differences from ShellAppRuntime (OLE, the {6597eb02} object, the start-menu
  cache, logon tasks) matter: the failure is the first band window, before any of them would.

What a failed `Start` costs, for whoever tries a host again: twinui fails fast
(`RaiseFailFastException`, no context), and kernelbase ends the process through a hard error
without running vectored handlers or the unhandled-exception filter, so the host cannot give up
the shell window first; Winlogon then starts Explorer within 0.3 s. twinui fails fast only the
first time a given failure happens (it compares with the recorded one) and skips the component on
a repeat, unless a debugger is attached; since the next Explorer clears the record, every attempt
fails fast.

Decision: no host of our own is possible, and Windows' host is off unless the user turns it on
(see above). Settings pages people use most are to be rebuilt in shellman Settings.

## Terminal

`apps/terminal` (`shellman-terminal.exe`) is to replace Windows Terminal. Order of work: stage 1
(one shell, GPU grid) and stage 2 (tabs, selection, mouse, profiles) are done, shellman's own
entry points open it, and it can be Windows' default terminal (below).

- **Command line** (`cli.rs`, tested): `-d/--dir <folder>` (the first tab starts there; a WSL
  profile gets it as `--cd`), `-p/--profile <name>`, `-e <command line>` or `-- <command line>`
  (run that instead of the shell; the rest of the line reaches CreateProcess exactly as typed,
  taken by offset from the raw line), `--hold` (the tab stays after the program exits, saying
  its exit code). A bare command line (`shellman-terminal cmd /k ver`) still works. Bad
  arguments print usage to the parent console and exit 2.
- **A second start**: `new_instance` in `terminal.json`, `"window"` (default, as Windows
  Terminal) or `"tab"`: the launch (folder, profile, command, hold; nothing else) goes as JSON
  over `\\.\pipe\shellman-terminal-<session>` to the first window, which re-checks it, opens the
  tab and comes forward (`instance.rs`). The pipe refuses remote clients, is made as its first
  instance (also when made again) with a DACL for the user alone; a launch writes (and lets the
  window come forward) only after checking that the pipe's server process runs as this user in
  this session (a pipe name someone else took first gets nothing, and the launch opens its own
  window); the window reads each message within 1 s and 128 KiB, so a client that connects and
  never writes cannot stall it. A launch waits up to 2 s while the window is busy with another.
- **Entry points**: `shellman_core::terminal::open_at(dir)` is the one way shellman opens a
  terminal: the desktop menu's "Open Terminal here" (`apps/shelf`, which had its own
  `wt.exe -d` code) and Files' new "Open Terminal here" (folder background and a folder's menu).
  Launcher, dock and Task Manager start apps by path and have no terminal entry of their own.
  The choice is `default_terminal` in `terminal.json`: `"shellman"` (default), `"windows-terminal"`
  or `"custom"` with `custom_terminal` (a command line, `{dir}` for the folder). A missing choice
  falls back: shellman's terminal (sibling exe), Windows Terminal (app alias `wt.exe -d`, then the
  activation manager), Command Prompt in a new console. Settings › Terminal sets it (below).
- **Settings › Terminal** (stage 3, `apps/settings/src/sections/terminal.rs`; rail entry and
  search words): default profile (the names from `shellman_core::terminal::profiles`, which the
  terminal now builds its profiles from too), font family and size, colours (`color_scheme`,
  below), lines of history,
  copy-on-select, "New terminal opens in" (`new_instance`), "Open Terminal here uses"
  (`default_terminal`, `custom_terminal`), and "Use shellman Terminal for all console programs".
  `terminal.json` is read and written whole through `shellman_core::terminal::file::File`, so
  fields the page does not know are kept (tested). A running terminal follows the file (its
  settings-folder watch): font family and size, history length (`Term::set_options`),
  copy-on-select, default profile and `new_instance` apply live. The console switch shows the
  registry's `DelegationTerminal` (`terminal::handoff::current`: shellman, Windows Terminal,
  Windows decides, or another CLSID) and runs the installed `shellman-terminal.exe`'s own
  `--register-default-terminal` / `--unregister-default-terminal` beside Settings, off the UI
  thread, then reads the state again; it is disabled without Windows Terminal (one line says
  why). Tested: the state from the value and the command it runs; the switch was not flipped.
- **Windows' default terminal** (`defterm/`, `pty.rs`): where a console program shows
  when it starts with no terminal (a `.bat`, Win+R `cmd`, a program spawning `powershell`). Off
  until `shellman-terminal --register-default-terminal`; `--unregister-default-terminal` undoes
  it. Both are per user, no admin, and print the pair before and after.
  - *Mechanism* (microsoft/terminal `DelegationConfig.cpp`, `srvinit.cpp`, `ITerminalHandoff.idl`,
    `winconpty.h`; Windows Terminal 1.24's `AppxManifest.xml`): the inbox conhost reads
    `HKCU\Console\%%Startup` `DelegationConsole` / `DelegationTerminal`, hands the console to the
    delegation console (`IConsoleHandoff`, OpenConsole), which runs it as a pseudo-console and
    calls `ITerminalHandoff3::EstablishPtyHandoff` (`{6F23DA90-…}`, the only version WT 1.24
    registers a proxy for) on the terminal CLSID with `CLSCTX_LOCAL_SERVER`. Settings' picker
    only lists packaged pairs (app extensions `com.microsoft.windows.console.host` /
    `.terminal.host`, both from one package), but the values take any CLSID and OpenConsole
    creates whatever the terminal value names.
  - *Registration*: `HKCU\Software\Classes\CLSID\{39C0509F-90BF-4A6C-A66D-5CF96BDDC7E2}\LocalServer32`
    = this exe; `DelegationConsole` = Windows Terminal's OpenConsole `{2EACA947-…}`,
    `DelegationTerminal` = ours; the previous pair is kept in `HKCU\Software\shellman\Terminal`
    and put back on unregister (only if shellman is still the choice). The plans are pure and
    tested. Needs Windows Terminal installed (its OpenConsole, and its packaged proxy-stub
    `OpenConsoleProxy.dll` for the handoff interfaces, which an unpackaged process uses too);
    register refuses otherwise.
  - *Handoff*: COM starts `shellman-terminal.exe -Embedding`; an MTA thread registers the class
    (`REGCLS_SINGLEUSE`: one console, one window, as WT's default "new window"). The call's
    `[in]` handles are checked (signal is a pipe, server and client are processes) and
    duplicated; we make the input and output pipes and return OpenConsole's ends.
    `pty::Pty` drives them as `alacritty_terminal`'s `Pty` would: output read on a thread and
    posted to the poller, input queued to a writer thread, resize as the 6-byte signal packet
    (`PTY_SIGNAL_RESIZE_WINDOW` = 8, cols, rows), the end when the client (or the console) exits;
    dropping it closes signal, reference, then the console's process, as `ClosePseudoConsole`
    does, so closing the window ends the program. STARTUPINFO's position and minimized state are
    honoured; a hidden console gets no window (in practice conhost does not hand those over). The
    window writes no settings file.
  - *Tested live on 26300* (values switched for ~3 s, restored, CLSID removed): `cmd /c` started
    with a new console showed in a shellman window with its output, `mode con` reported the
    window's grid (120x33, so the resize went through), the window closed when the program ended,
    and closing the window ended the program and its OpenConsole.
  - *Not done*: a Settings control (the two commands for now); consoles without Windows
    Terminal installed. For that, shellman would bundle an OpenConsole of its own: Microsoft's is
    MIT but its CLSID is compiled in (`CConsoleHandoff.h`), so it has to be rebuilt from
    microsoft/terminal with a new CLSID (VS toolset; ~1 MB `OpenConsole.exe`), and its
    `OpenConsoleProxy.dll` (~40 KB) registered as the proxy-stub for the handoff IIDs under HKCU
    `Interface\{…}\ProxyStubClsid32`, which one third-party report (SonicTerm #1655) found broke
    every terminal's handoff while installed, so it must be tested against WT side by side. The
    `OpenConsole.exe` bundled since stage 3 (for throughput, above) does not change this: it is
    Microsoft's build, with Windows Terminal's `CConsoleHandoff` CLSID compiled in, and the
    NuGet package has no `OpenConsoleProxy.dll`. Using it as the delegation console would mean
    registering WT's CLSID per user to it (clashing with WT's own packaged registration while WT
    is installed) plus a proxy-stub for the handoff interfaces, so the rebuild with a CLSID of our
    own (above) is still the clean way. Packaging (an MSIX/sparse package, which needs a signed package) is only needed
    to be listed in Windows Settings' picker, which is unreachable here anyway.

- **ConPTY** (`conpty.rs`, `pty.rs`; stage 3): pseudo-consoles are made through Microsoft's
  redistributable ConPTY, `conpty.dll` + `OpenConsole.exe` from NuGet
  `Microsoft.Windows.Console.ConPTY` 1.25.260930003 (MIT, Microsoft-signed; files, hashes and
  source in `third_party/conpty/README.md`), when both sit beside `shellman-terminal.exe`; else
  through Windows' own API (inbox conhost). `apps/terminal/build.rs` copies the two x64 files next
  to the exe in `target\<profile>`; **the install must put both in the same folder as
  `shellman-terminal.exe`** (and, like the exes, rename them aside rather than overwrite them while
  terminals run: the dll is loaded and each tab runs an OpenConsole). The dll is loaded by full
  path only (alacritty's own ConPTY code also tried `conpty.dll` from PATH, and it leaked the
  console's pipe ends). Created with `PSEUDOCONSOLE_GLYPH_WIDTH_WCSWIDTH`, so OpenConsole measures
  emoji per code point as the emulator does. The tab's pty is ours for both kinds (created and
  handed over): output read on a thread into a 1 MiB buffer, input on a writer thread. The console
  host is released (`ReleasePseudoConsole`) once the program started, so it exits after its last
  program and its output pipe breaks: a program's end is told to the emulator only after that
  and after the parser took every byte (at most 3 s, for a program that left a child on the
  console; a handed-over console, which is not released, waits for output to go quiet). That
  fixed stage 2's lost last line of a program that exits at once.
- **Emulation**: `alacritty_terminal` 0.26: grid, scrollback and VT parser, on a thread of its own
  per tab.
  Its listener answers the pty directly (cursor reports, OSC 4/10/11 colour queries from the
  theme's palette) and wakes the window. The pty's output passes through `osc.rs` on its way:
  OSC 7 / OSC 9;9 (the shell's directory) and DECSET 9 (X10 mouse), which the emulator does not
  keep. That wrapper also fixes a stall in `alacritty_terminal` on Windows: a read pass stops at
  64 KiB and nothing wakes the loop while its pipe still holds data, so a fast writer (`cat` of
  100 MB in WSL) froze it for good (stage 1 too); passes now end at 48 KiB with a "readable"
  posted to the poller.
- **Structure**: `session.rs` is one shell; `tabs.rs` the tab list's rules (pure); `app/` the
  window (`mod` tabs and layout, `input` keys and shortcuts, `pointer` mouse, `strip` tab strip and
  profile menu, `view` snapshot, blink and zoom); `snapshot.rs` turns the visible grid into plain
  cells (palette, inverse, faint, wide characters, combining marks composed by NFC, the
  selection's colour, the hovered link's underline, the cursor); `render/` draws cells and knows
  nothing of the emulator. Pure and tested: `keys.rs`, `mouse.rs` (every tracking mode and
  encoding), `select.rs` (selection to clipboard text, word stops, URLs, against a real `Term`),
  `osc.rs`, `profiles.rs`, `tabs.rs`, `render/boxdraw.rs`, `app/input.rs` shortcuts.
- **Tabs**: Ctrl+Shift+T / + (default profile), Ctrl+Shift+1..9 (n-th profile), the ∨ menu
  (profiles, a glass island); a new tab opens right after the shown one, in its directory when
  the shell reports one (OSC 7 / 9;9; WSL gets it as `--cd`), else home. A reported directory is
  output, so anyone's: it is kept only as an absolute path with no control characters or `"`;
  a Windows one only as a drive-letter path on a local drive (OSC 7 host empty, `localhost` or
  this computer's name; no UNC, no `\\?\`, no network drive: checked by syntax and
  `GetDriveTypeW`, never probed on the UI thread, so a hostile `\\host\share` neither freezes
  the window nor receives credentials); a POSIX one only for a new tab of the same WSL
  distribution as the tab that reported it. A folder that is not there makes the start fall
  back to home. Every argument is quoted by `shellman_core::terminal::quote_arg`
  (`CommandLineToArgvW` rules). Ctrl+Shift+W, middle
  click or × closes (the last closes the window; a shell that exits closes its tab); Ctrl+Tab,
  Ctrl+Shift+Tab, Ctrl+Alt+1..9 (9 the last), click; drag to reorder. Title: the program's OSC
  0/2 title (a console exe's path shortened to its name), else the shell's name and folder. A
  tab not shown keeps parsing but wakes the window only for its activity dot, bell, title or
  exit. The strip is `shellman_ui::tab_strip`, lifted from Files' tab bar (same geometry and
  painting; Files still has its own copy and can switch to it).
- **Selection**: drag (cells), double-click (words: stops are blanks, quotes, brackets, `|`,
  `,`, `;`, so paths and URLs are one word), triple-click (logical lines), Shift+click extends,
  Alt+drag a block; auto-scroll past the edges; drawn into the cells (accent over glass, mixed
  into explicit backgrounds), so it is part of the row hashes and costs no extra pass; it rides
  with its text as output scrolls (alacritty's model). Copy: Ctrl+C with a selection (without,
  ^C), Ctrl+Shift+C, Ctrl+Insert, Enter; right-click copies a selection, else pastes (Windows
  Terminal's way); Esc drops it; copy-on-select is `copy_on_select` in `terminal.json`. Copied
  text joins soft-wrapped lines, trims trailing blanks, uses CR LF, and a whole-line copy has no
  final line break. Paste: Ctrl+V, Ctrl+Shift+V, Shift+Insert, bracketed when asked. A paste is
  text only: every control character but tab and CR (ESC and the rest of C0, DEL, C1) is taken
  out first, so the clipboard can neither end a bracketed paste early nor send escape sequences.
  Input waits for the console: at most 1 MiB is queued for its pipe (`pty.rs` `MAX_QUEUED`);
  past that the writer pushes back and the event loop keeps the rest until the console reads,
  so a huge paste into a program that reads slowly costs one copy, not one per wait. Nothing is
  dropped.
  (Not done: Windows Terminal's warning before a multi-line or very large paste.)
- **Find** (stage 3, `app/find.rs`): Ctrl+Shift+F opens a glass pill in the top row between the
  tabs and the window buttons (as Files' search pill sits in its bar; the tabs' pill gives way).
  It searches as you type, literally (`alacritty_terminal`'s regex search, metacharacters
  escaped), case-insensitive unless "Aa" is lit; Enter goes to the next match up (older),
  Shift+Enter down, wrapping once all are counted; "3 of 120" (a "+" while counting, "No
  results"); Esc or × closes. Matches on screen are marked amber, the current one in the accent,
  inside the cells (so they ride the row hashes like the selection). The count walks the whole
  history bottom-up in 2 000-line slices, 4 ms a frame, so 100 000 lines never stall the window
  (tested: 100k lines counted in slices); the screen's matches are searched afresh per snapshot,
  and the count starts over when output came (at most every 0.4 s), keeping to the view. Stage
  3: it searches the focused pane; a frame is asked for when the count changed or a recount is
  due (the pill had drawn the old count, so "No results" could stay beside a match on screen
  while nothing else drew). In a narrow row the pill takes room from the tabs down to 300
  points, then the whole row while open (the tabs come back when it closes); inside, the count
  goes first, then the case toggle (`find::pill_width`, `find::parts`, tested). The field is
  named with the count ("Find in the terminal, 3 of 120") and "Aa" is a named check box with a
  ring.
- **Split panes** (stage 3, `splits.rs` pure and tested, `app/mod.rs`): each tab is a tree of
  panes, each an island of its own, 12 apart. Alt+Shift+plus splits the focused pane with the new
  one to the right, Alt+Shift+minus below, Alt+Shift+D whichever suits its shape (Windows
  Terminal's keys); the new pane runs the default profile in the focused pane's directory and
  takes the focus. A split that would leave a pane under 120×60 points is refused. Alt+arrows
  move the focus to the pane that way (the nearest, then the one overlapping most), Alt+Shift+
  arrows move the divider beside it, and dragging the gap between two panes moves it (resize
  cursor); a press on a pane focuses it. Ctrl+Shift+W closes the focused pane (the tab with its
  last), and a pane whose shell exits closes the same way; the other half of its split takes
  the room. Alt+arrows are the terminal's only in a tab of several panes (in a tab of one they
  stay the shell's word moves), also with whole key events (`input::keeps`). The focused pane is
  outlined in the accent (highlight in high contrast) and has the solid, blinking cursor, the
  hovered link and find's marks; the others a hollow cursor. The tab's title is the focused
  pane's; a tab not shown is marked when any pane had output or a bell. Drawing: a small pool of
  renderers, one per shown pane, reused whichever tab is shown (each keeps its own atlas and
  GPU buffers; a slot's last snapshot names its pane, so a new pane in it draws afresh). Not
  done: the wheel over a pane without the focus scrolls nothing (press it first); panes do not
  move between tabs; splits are not kept across restarts.
- **Keyboard focus** (stage 3): the focused pane holds egui's focus with Tab, the arrows and Esc
  locked to it. Before, Tab with nothing focused gave egui's focus to the first tab or button,
  and the next Enter pressed it, in any console not sent whole keys. Ctrl+F6 moves the keyboard
  to the shown tab in the strip (Tab goes on to the buttons, Enter presses, Esc comes back);
  keys then go to egui, never the shell. A click elsewhere gives the pane the focus back.
- **Preview** (`SHELLMAN_TERMINAL_SCRIPT`, `app/script.rs`): steps run one a frame once laid out
  (`split-across`, `focus-left`, `resize-right`, `close-pane`, `new-tab`, `find:<text>`,
  `type:<text>`, `focus-chrome`...), so the window's states can be looked at without sending
  keys to the desktop (synthetic keys go to whichever window has the foreground).
- **Mouse to programs**: X10 (9), 1000, 1002, 1003 tracking; normal, UTF-8 (1005) and SGR
  (1006) encodings; focus (1004, also on tab switches); wheel as buttons 64/65 when tracking,
  arrows on the alternate screen with 1007, else scrollback. Shift takes the mouse back.
- **Links**: OSC 8 hyperlinks underline on hover, and a glass hover label shows where the link
  really goes (an OSC 8 link's text can say anything) and what Ctrl+click will do; a URL in the
  text underlines while Ctrl is held. Ctrl+click (`clip::parse_link`, off the UI thread): `http`,
  `https` and `mailto` open with Windows' handler; a `file:` link is never opened (run), only
  shown: its folder (or the folder itself) opens in shellman Files, and only for a drive-letter
  path on a local drive (`local.rs`: no host but `localhost`, no UNC, no `\\?\`, no network
  drive, so nothing reaches another computer). Everything else (other schemes, control
  characters, blanks or `"` in the link, bad `%` escapes, `user@host` web links) is ignored.
  Files has no "select this file" start yet, so a file's folder opens without it selected.
  OSC 52 copies (reads are refused).
- **Cursor**: DECSCUSR shapes; blinking at Windows' caret rate, only while focused, stopping
  (shown) after 15 s without input or output, so an idle window draws nothing.
- **Drawing**: a GPU renderer inside egui's frame (an `egui_glow` paint callback). Glyphs by
  DirectWrite (`crossfont`, with font fallback) into a greyscale atlas page (colour emoji on a page of their own, above),
  sized from the cell (2048 px for ordinary sizes, up to 4096 or the GPU's largest texture for a
  big font on a high-DPI monitor, so about 1000 cells' glyphs fit). A page with no room evicts
  nothing by itself: the renderer starts both pages over and places the screen again only when
  the screen's distinct glyphs would fit (and a quarter fewer than the last time that failed);
  otherwise what found no room is drawn as a fallback (an emoji as text, a glyph as a box
  outline) and every row keeps its hash, so a screen that cannot fit is drawn once, not again
  every frame (it used to stop updating); box drawing
  (light, heavy, double, rounded), blocks, shades, quadrants and Powerline triangles / half
  discs are drawn cell-sized by `render/boxdraw.rs` so they join without gaps (dashes and
  diagonals stay the font's). Three instanced draws: background runs, glyphs, then lines and the
  thin cursor; per-row slots and hashes, only changed rows are sent.
- **Colour emoji** (stage 3, `emoji.rs`, `render/color.rs`): a wide character in the emoji
  blocks, or one with VS16 or a keycap mark, is drawn in colour: Direct2D draws it with
  DirectWrite's colour font (Segoe UI Emoji) into a premultiplied bitmap through WIC (software,
  no device, no window), once, onto a BGRA colour page of its own (1024 px, more for a big font:
  sized for 128 two-cell emoji), drawn by a fourth
  instanced draw. Cell widths stay `wcwidth`'s (the emulator's, and ConPTY measures the same way,
  see ConPTY above), so the cursor never drifts; a ZWJ sequence (👨‍👩‍👧‍👦, four wide cells) or an
  emoji with a skin tone (👍🏽, two) is shaped by DirectWrite into one glyph in the first two cells
  and the cells it took after them stay blank, as `wcwidth` terminals show it. Cells name a
  cluster by number (never reused, so row hashes stay true). No emoji on screen: no colour page,
  no draw, nothing rasterised. Flags stay text (Windows' emoji font has none). VS15 keeps text.
- **Palette** (stage 3, `palette.rs`): the 16 ANSI colours come in two sets. Backgrounds, and
  text on a coloured background (or inverse), use Campbell in both themes, so bright white on red
  is white in the light theme too (it was the light set's dark grey, unreadable). Text on the
  glass uses the theme's set, each colour at least 3:1 (WCAG) against its glass, tested: the
  light set as before (3.2 to 17:1), the dark set Campbell with red, blue, magenta and bright
  magenta lifted (they were 2.0 to 2.7:1 on the dark glass, now 3.2 to 3.9). Black on the dark
  glass is left as it is (meant for light backgrounds).
- **Glass and colour**: as stage 1: cells with the default background draw nothing, so the
  island is the shared glass and follows the slider live; the tab strip, window buttons, the
  profile menu and hover labels are islands too.
- **Profiles and settings**: PowerShell 7 (if installed), Windows PowerShell, Command Prompt,
  each WSL distribution (registry `Lxss`, default first, Docker's skipped), Git Bash. The
  terminal's own `terminal.json` in the shellman config folder (`SHELLMAN_CONFIG_DIR` aware,
  written with defaults the first time): `default_profile`, `font_family`, `font_size` (12),
  `scrollback` (10 000), `copy_on_select` (false), `color_scheme` ("shellman"), `new_instance`
  and `default_terminal` (above). Zoom: Ctrl+wheel, Ctrl+plus/minus, Ctrl+0.
- **Colour schemes** (stage 3, `palette::Scheme`, Settings › Terminal › Colours): shellman's own
  (hand-tuned for the glass, as before), or Windows Terminal's Campbell, One Half (Dark) or Tango
  (Dark). A scheme's colours are kept as they are for backgrounds; as text on the glass each is
  moved towards white (dark glass) or black (light) just enough for 3:1, so no scheme hides
  text (tested for every scheme on both glasses; black on the dark glass stays black). Settings
  lists `shellman_core::terminal::file::COLOR_SCHEMES`, tested to be the terminal's names. A
  running window follows a change.
- **Keyboard**: text comes as Windows composed it (dead keys, AltGr, IME commits), so layouts
  are not assumed; AltGr reaches egui without Ctrl and Alt and its characters go as text.
- **win32-input-mode** (stage 3; `keys.rs` `Win32Key`/`Composer`, `app/win32_input.rs`): ConPTY
  asks for it at its start (`CSI ? 9001 h`, seen by `osc.rs`); from then on keys go to the console
  as whole key events, `CSI Vk;Sc;Uc;Kd;Cs;Rc _` (microsoft/terminal spec #4999), so console
  programs get real key-downs and key-ups with scan codes and modifier state (PSReadLine's own
  Shift+arrow selection and Ctrl+C copy, Ctrl+Alt combinations, Shift on its own). egui has no
  key-ups or scan codes, so a subclass of the window procedure reads `WM_KEYDOWN`/`UP` and the
  `WM_CHAR`s `TranslateMessage` already queued for them (a dead key sends nothing, the next key
  carries the composed character; a key that types nothing goes bare; key-ups carry their
  character by `ToUnicodeEx` without touching the dead-key state) and keeps those messages from
  egui, except the terminal's own keys (`input::keeps`: its shortcuts, paste, Ctrl+C / Enter /
  Escape only while it has a selection, Shift+PgUp/PgDn, Alt+F4 / Alt+Space), modifiers (sent and
  also left to egui) and IME keys (committed text goes as text). The encoding is tested against
  the spec's examples; live, a `ReadKey` loop saw Shift's own key-down and key-up (which the VT
  path never sends).

Measured (release, a 1800x1100 px window on a 4K monitor at 150 %, 240 Hz, same placement for
each; `SHELLMAN_TERMINAL_STATS=<file>` logs frame times):

- `cmd /c dir /s C:\Windows\System32`, median: stage 2 1.63 s (7 runs), stage 1 1.62 s (7),
  Windows Terminal 1.53 s (5). (Stage 1's 3.8 s was a maximized window.)
- `cat` of a 100 MB, 3 M-line file in WSL: stage 2 8.9 s (3 runs), Windows Terminal 2.4 s; stage 1
  never finished (the stall above). During it the system ConPTY's conhost uses a whole core and
  the terminal 1.2 (parser thread and UI); frames take 0.25 ms of CPU at 241 fps. So the gap is
  ConPTY: Windows Terminal brings its own (OpenConsole), which passes output through.
- Stage 3, the bundled ConPTY (release, a 1758x1095 px window on the left 4K monitor at 150 %,
  medians of 3, measured while a game ran on the primary monitor, so absolute times are noisy;
  the ratio is the point; final runs interleaved, 3 each): `cat` of the 100 MB file in WSL,
  stage 2 (inbox conhost) 9.6 s, stage 3 through Windows' ConPTY (the fallback) 7.95 s, stage 3
  with the bundled OpenConsole 2.4 s (Windows Terminal was 2.4 s in stage 2);
  `dir /s C:\Windows\System32` 1.62 s, 1.60 s, 1.53 s.
- Idle 20 s: 0.000 CPU-s focused, 0.016 unfocused. A blinking cursor: 2 frames a second for
  15 s, then none. A tab flooding output in the background: no frames.
- Not yet: splits,
  OSC 10/11 answers through the system ConPTY (it does not forward the queries; the answering is
  in place).

## Session

`apps/session` (`shellman-session.exe`) is the one process Windows starts as the shell. Plain Win32,
no egui; it must be the most robust piece (`shellman-core` only for the registry and startup-item
code Settings shares). Winlogon starts it as the user's shell (`--install`); by hand it runs
beside Explorer for tests.

- **Starts** next to its own exe, in order: desktop, bar, shelf, switcher, launcher `--background`,
  control `--background` (250 ms apart). Every child gets `SHELLMAN_SESSION=1`. The bar then leaves
  the residents to the session; started by hand it still starts them itself.
- **Supervises** with one `MsgWaitForMultipleObjectsEx` on all process handles plus the window's
  messages (no polling). Exit code 0 means ended on purpose (the apps have no quit UI yet, and a
  `--background` start that finds its resident exits 0): not restarted, but another running copy
  is adopted if there is one. Any other code is a crash: restart after 0.5 s, 2 s, then 8 s; five
  crashes within a minute and the app is given up on. All decisions are in `policy.rs`, pure and
  tested. Log: `%LOCALAPPDATA%\shellman\session.log` (64 KB, rotated).
- **Restart requests**: `WM_COPYDATA` (`dwData` `SHMR`, text `restart <app>`) to the session's
  window (class `ShellmanSession`, title `shellman session[ <instance>]`; `restart.rs`), sent by
  `shellman-setup update --restart`. The window answers at once: 1 queued, 0 not an app it
  supervises (on demand: Files, Settings, Tasks, Terminal), 2 ending or parked. The supervisor
  posts WM_CLOSE to the app's windows and records that its exit was asked for; when the process
  ends (any exit code) it starts again at once through `Crashes::on_requested_exit`: nothing is
  added to the crash list, no 0.5/2/8 s pause, no give-up. For the bar the slot goes running ->
  start scheduled, never "lost", and the 20 s `Shell_TrayWnd` deadline counts from the new copy's
  own start, so the safety net cannot fire because of a requested restart; a new copy that then
  crashes by itself is an ordinary crash (a broken update still ends in Explorer). An app that has
  not closed after 6 s is ended (still a requested restart). Nothing restarts while the session is
  ending or parked.
- **Single instance**: mutex `Local\shellman-session[-<SHELLMAN_INSTANCE>]`.
- **Adoption**: at start, an app whose exe already runs in this logon session is held, not
  started again (a session that crashed and was restarted by Winlogon, or a bar started by hand).
  An image renamed aside by an update while it ran (`shellman-bar.oldHHMMSS.exe`, which is the
  path Windows then reports) still counts as that app. At start the session also deletes
  `shellman-*.old<digits>.exe` files beside itself that are not in use.
- **Logoff**: a hidden top-level window answers WM_QUERYENDSESSION with yes at once; on
  WM_ENDSESSION (or WM_CLOSE) it posts WM_CLOSE to every top-level window of the children, waits up
  to 4 s, logs who is left, never kills. An app that exits between the query and the answer is
  not a crash and is not restarted then, and the bar counts as pending (never "lost", so no
  fallback); when the end is cancelled (WM_ENDSESSION FALSE) every app that exited meanwhile is
  started again in order. Apps left stopped or given up on before the query stay as they were.
- **Startup items** (what Explorer does at logon): RunOnce (HKCU; HKLM only if elevated, the value
  is deleted before the command starts, or after with a `!` prefix), Policies\Explorer\Run, HKLM
  Run and its WOW6432Node twin, HKCU Run, then packaged apps' startup tasks, then the common and
  the user Startup folders (via ShellExecute). First start 6 s after the session, then 1.5 s
  apart. `shellman-session --dry-run` prints the apps and each item with why it is enabled or
  disabled, and Windows' run marker (below), and changes nothing.
  - Windows' restart entries: after a restart that restarts apps (Windows Update's), each app
    that called `RegisterApplicationRestart` comes back as an `Application Restart #N` HKCU
    RunOnce value holding its exe and its own restart line, and the shell runs it like any RunOnce
    value (tested in `startup/items.rs`). Firefox's line is its original command line with
    `-os-restarted` in front, `-profile` kept (measured 15 Nov with `GetApplicationRestartSettings`).
    The "unskinned Firefox at sign-in" seen 13 Nov was such a restart of a second Firefox, a test
    copy in `C:\Temp\ffscript\app` started without `-profile`, so it came back on its own
    default profile (`compatibility.ini` `LastPlatformDir`), which never had the look. Not a
    shellman bug; the session log of that day is gone, so the RunOnce step is inferred. Open: the
    Program Files Firefox was also running at that shutdown (its session files stop at 16:42:22)
    and did not come back; why one was restarted and not the other is not known.
  - Switched-off Run and folder items: `...\Explorer\StartupApproved\{Run,Run32,StartupFolder}`,
    read as the shell's own `shell\lib\runonce` code does (ShellAppRuntime.exe 10.0.26100.9818,
    which shares it with Explorer): only the low bit of the first DWORD counts (odd disabled,
    even or 00 enabled), the FILETIME is ignored (`01 00..00` is disabled), missing or unreadable
    means enabled, and an item is judged only in its own hive's key (HKLM items under HKLM).
    Explorer's behaviour agrees (Shell-Core/Operational 9707 events: it never ran Docker Desktop's
    `01` item). See `startup/approved.rs`.
  - Packaged startup tasks (`desktop:`/`uap5:StartupTask` extensions, `windows.startupTask`):
    listed from each package's manifest, judged by
    `HKCU\...\AppModel\SystemAppData\<family>\<TaskId>\State` (`StartupTaskState`: 0
    disabled, 1 disabled by user, 2 enabled, 3 disabled by policy, 4 enabled by policy; missing:
    the manifest's `Enabled`). Started the way the shell does, through the undocumented but
    unrestricted `Windows.ApplicationModel.Internal.StartupTaskInternal` (list of the user's
    enabled tasks) and `...StartupTaskActivator` (activate one; the app runs with its identity,
    launched by sihost), matched by program name. UWP (non full-trust) tasks are skipped while
    modern apps cannot open. See `startup/packaged*.rs`. Not verified end to end on this machine:
    its only enabled task (1Password) already ran; listing is.
  - Once per logon, and only by shellman: a volatile HKCU key `Software\shellman\session-startup`
    (it outlives a crashed session and is removed at logoff; a named kernel object would die
    with the session); a session that adopted apps skips them as well. It also creates Windows'
    own marker, volatile `HKCU\...\Explorer\SessionInfo\<session>\RunStuffHasBeenRun`:
    Explorer and ShellAppRuntime run the Run keys, startup tasks and folders only when they
    create that key themselves. Without it, turning on "Keep Settings, Calculator and the Store
    working" mid-session made the host run everything again (seen: a second
    SecurityHealthSystray, Docker Desktop, and 1Password's task), and the host skips
    StartupApproved for its Run pass (its filter is never configured: the configure call goes to
    `IUnknown_QueryService(NULL, ..)`), so switched-off items came up too. If the marker already
    exists on a fresh logon, Explorer or the host has the run and shellman does not run them.
    The host still processes HKCU RunOnce each time it starts. Not started in test runs.
  - Other places, for the record: RunServices(Once) are obsolete and run by nothing on Windows
    10/11; Active Setup (`HKLM\...\Active Setup\Installed Components` StubPath) is run by
    Explorer's logon tasks (not handled; only matters right after installs that use it);
    `Winlogon\Userinit` runs before any shell (Winlogon's own); `HKCU\...\Windows\Load`/`Run`
    (win.ini era) are honoured by Explorer only on old builds; scheduled tasks "at log on" are
    started by Task Scheduler, not the shell, so they run without Explorer already.
- **Background tasks (`ready.rs`)**: the Background Tasks Infrastructure service (`bisrv.dll`)
  buffers a new session's work (packaged apps' background tasks and app services) until the
  shell says the session is complete (`WaitForNewSessionComplete` = 1 under
  `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\BackgroundModel`, Windows' default). Found
  through Dolby Access OEM: its `SessionConnected` and device-watcher tasks never ran under
  shellman, so Atmos outputs had no licence. What Microsoft's shells do (read from the binaries,
  10.0.26300):
  - `rdpinit.exe`, the RemoteApp shell and the smallest of them: publishes WNF states
    `0x0D83063EA3BC1875` (`SHEL`, sequence 3, machine scope) and `0x0D83063EA3BE3835` (`SHEL`,
    sequence 71, session scope), both with no data, then calls `BiNotifyNewSessionComplete`
    (twinapi.appcore.dll, no arguments, an RPC; the service takes the session from the caller).
    The session does exactly this, in this order. Other publishers of both states: Explorer,
    ShellAppRuntime and CustomShellHost (Shell Launcher). Subscribers include
    AudioSrvPolicyManager.dll, cdpusersvc.dll, PenService.dll, twinui and ContentDeliveryManager.
    Both states' security descriptors give Authenticated Users publish rights.
  - Explorer and ShellAppRuntime (`shell\lib\logontasks\logontasks.cpp`) do the same at the end
    of their logon tasks, plus what the session leaves out on purpose because rdpinit does
    without it: deleting `FSIAInProgress`, message 0x5BD to `Shell_TrayWnd`, setting
    `ShellLauncherReadyEvent`, two private user32 ordinals, and `BiChangeSessionState(5)` in the
    ContentDeliveryManager logon task, right before it registers its OEM-preinstall background
    task (CustomShellHost links the same logon-task code). That none of these is needed is not
    proven: what state 5 does inside the service was not found. If tasks still do not start at
    a shellman sign-in, adding `BiChangeSessionState(5)` before the publishes is the first thing
    to try.
  - The session-scoped state's change stamp says whether this session was announced already
    (Explorer, the host, or an earlier session process after `update --restart`): then only the
    call is made, which is harmless there (it answers 0x8007054F, `ERROR_INTERNAL_ERROR`,
    measured beside Explorer). It is made on a thread at the session's start, retried up to five
    times over 52 s while it fails (0x8007054F included: it may also mean the service does not
    know the session yet); every step's result is logged.
  - Measured beside Explorer (15 Nov): both stamps 2, so the session would skip the publishes;
    the call answers 0x8007054F (what the service means by it is still unknown). The publish
    code ran once against a temporary WNF state of its own (stamp 0 to 1; `live_publish`). Not yet seen: the log of a fresh shellman sign-in (stamp 0,
    publishes succeed, the call's answer) and whether Dolby's tasks then start, with the
    modern-app host on and with it off.
  - Packaged apps' startup tasks are a separate thing, run by the session itself ("Startup
    items" above).
- **Safety net**: if Shift is held at the session's start, or the bar's exe is missing, or the bar
  was given up on (crash budget spent) or ended with exit code 0, or a running bar has no
  `Shell_TrayWnd` 20 s after its own latest (re)start, the session falls back to Explorer. A bar
  asked to close for a restart (`shellman-setup update --restart`) counts as pending from the
  asking on: on 13 Nov its tray window, gone while it closed, read as "running, no tray" and
  handed the session to Explorer. A bar
  whose restart is pending is never "lost" (a single crash after 80 minutes used to hand the
  session to Explorer, because the 20 s were counted from the session's start), and nothing is
  decided while Windows is asking to end the session. Shift also skips every shellman app.
  - The fleet is *parked*: nothing is started or restarted, apps that run are left running,
    restart requests are answered 2. Parking is not ending: the startup items carry on (only a
    real logoff or the window closing stops them; a park used to end them, and the Explorer
    started as fallback skipped them too because the session had already claimed the run).
  - The hand-over (`fallback.rs`, on a thread of its own so the window keeps answering) makes
    Explorer the shell, which it becomes only when nobody owns the shell window; otherwise it
    opens a folder window and nothing else. So, up to two attempts: (1) Explorer already the
    shell (`app_host::explorer_is_shell`: Explorer owns `Shell_TrayWnd` or the shell window; an
    `explorer.exe` folder window does not count) -> nothing to do. (2) The modern-app host
    (ShellAppRuntime, kept by the desktop) owns the shell window -> WM_QUIT to it
    (`app_host::quit_shell`, its clean stop: Winlogon does not start Explorer for it and the
    desktop's host supervisor leaves it stopped), wait up to 12 s for it to exit; another owner
    is logged loudly. (3) Start `explorer.exe` (without `SHELLMAN_SESSION`). (4) Wait up to 15 s
    for a `Shell_TrayWnd` owned by explorer.exe. Not there: the second attempt does (1) to (4)
    again; still not: logged as an ERROR.
  - Once Explorer is the shell (already, or its taskbar came up) the session tells the desktop
    process to hide its wallpaper windows (`core::desktop_aside`, a registered message to its
    controller; windows made later stay hidden too). On 13 Nov they stayed up, one per monitor
    and as large as it, over Explorer's desktop, and Explorer's taskbars on two of three
    monitors sat under them: nothing on them could be clicked. The shelves and widgets are
    left where they are.
  - After it: no Explorer taskbar after both attempts -> supervising resumes once per session,
    with a fresh crash budget (never after Shift); anything else (taskbar, Explorer already the
    shell, or a second failure) -> parked under the watchdog.
  - The watchdog: while parked, every 60 s it looks for any `Shell_TrayWnd` (the bar's or
    Explorer's). None, and still none 10 s later -> the hand-over runs again. At most 5 times an
    hour; when they are spent it logs an ERROR with the manual way out (Ctrl+Alt+Del, Task
    Manager, Run new task, `explorer.exe`) and tries again when the hour has passed. So a parked
    session never stays without a taskbar for more than about 70 s plus one hand-over, unless
    Explorer itself cannot start.
  - The session stays alive throughout, so Winlogon does not restart it in a loop.
- **Transparency (blur)**: DWM draws every blur (the glass's host backdrop, acrylic, Mica) flat
  unless the session WNF state `0x0F950324A3BC4035` (family IMSN, probably
  `WNF_IMSN_TRANSPARENCYPOLICY`; read from uDWM's `CWindowList` on 10.0.26300) holds a non-zero
  u32. Windows' immersive shell (`twinui.pcshell`, in Explorer or ShellAppRuntime) publishes it;
  without either it has no data and everything is flat. Its security descriptor lets INTERACTIVE
  users publish, so the session does (`core::system::transparency`, `NtUpdateWnfStateData` with
  no type id, the current session's scope, no stamp check): at its start, before any app, with
  the user's `HKCU\...\Themes\Personalize` `EnableTransparency` (default 1). It queries first and
  writes only when the state is empty or differs, never while Explorer or ShellAppRuntime owns the
  shell window (or the immersive shell's window exists): that shell owns the state then. A thread
  follows the setting's key, that shell's end, and the session window's `ImmersiveColorSet` and
  `shellman-glass-refresh` messages; after a publish that changed the value it broadcasts
  `shellman-glass-refresh` (a backdrop made while DWM said no stays flat). One session-log line
  each time (`transparency (start): published 1 (stamp 0 value none -> stamp 1 value 1)`, or the
  NTSTATUS). The kernel keeps the data until the logon ends, so blur survives the host stopping.
  Only the real session; a test session with `SHELLMAN_TRANSPARENCY=on`, `off` stops it. Measured:
  a write of the value already there succeeds and bumps the stamp (1 -> 2); flat -> blur at a
  fresh sign-in is still to be seen. Not handled: the real shell may also turn it off under
  energy saver; which signal it follows is not known yet.
- **Tests**: `SHELLMAN_SESSION_APPS="exe|arg|arg;exe2"` replaces the app list (and turns off
  startup items and the safety net, which `SHELLMAN_SESSION_SAFETY=on` brings back;
  `SHELLMAN_SESSION_FALLBACK=<exe>|<arg>...` stands in for explorer.exe: it "has a taskbar"
  while it runs, and a test run never looks at or touches the real shell window, host or
  Explorer; without it the hand-over only logs). `examples/child.rs` is a throwaway child
  (`wait` plays an Explorer that works, `exit 0` one that gives no taskbar). The fleet
  (`supervisor::Os`) and the hand-over (`fallback::Shell`) have fakes for unit tests.

### The shell swap

`shellman-session --install` saves the current per-user value
(`HKCU\Software\shellman\session`) and sets `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon`
`Shell` to the session's full path; it refuses if `shellman-bar.exe` is not beside it. Windows
reads the per-user value before the machine's (`explorer.exe`). It takes effect at the next
sign-in. `--uninstall` puts the saved value back, or deletes the value, and leaves a Shell value
that is not shellman's alone. Both are unit-tested against a fake registry and have never been run.

If the screen is empty after the swap: hold Shift at sign-in (the safety net starts Explorer); or
Ctrl+Alt+Del, Task Manager, Run new task, `explorer.exe` (then `shellman-session --uninstall`
from a terminal); or `reg delete "HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon" /v Shell /f`
from Run new task with `cmd`. Signing in as another user is unaffected (the value is per user).

## Firefox look (15 Nov)

The Islands look for Firefox (`integrations/firefox`: CSS, `user.js` prefs, optional chrome
scripts with an autoconfig loader) ships in the installer: `install-manifest` lists every file
into `<install>\firefox\` (a test checks the list against `firefox::shipped_files`). The glass
DLL (`shellman-firefox-glass`, real gaps) is not shipped and stays a source-checkout option.

`shellman_core::firefox` does what `install.ps1` / `uninstall.ps1` do, in Rust:
- `detect`: installations from `TaskBarIDs` (HKLM, then HKCU; folder as value name, the 16-hex
  install id as data; kept when `firefox.exe` is there), the profiles folder, `in_use` (Firefox
  holds `parent.lock` with no sharing). Tests redirect with `SHELLMAN_FIREFOX_ROOT` (folder of
  `profiles.ini`), `SHELLMAN_FIREFOX_DIR` and `SHELLMAN_FIREFOX_ID`.
- `profiles`: `profiles.ini` read only. The default profile is the installation's own
  `[Install<id>]` `Default=`, never the stale `Default=1` flag (on this PC it points at an empty
  profile); no such section, nothing preselected.
- `look`: install (first time: backup of `chrome\` and `user.js` into
  `<profile>\shellman-islands-backup\<yyyyMMdd-HHmmss>\`, `state.json` written before anything
  changes), update (files again, backup kept), remove (exactly what was added, what the backup
  holds of it put back, a `chrome\` or `user.js` it created deleted once empty, the backup folder
  last), status (not installed / installed / outdated, by comparing bytes with the shipped files
  and the loader). `state.json` is the scripts' own format (BOM tolerated, unknown fields kept)
  plus `userJsBreak`, so either tool undoes the other; an install the scripts did with `-Force`
  over another autoconfig is left to `uninstall.ps1`. Nothing changes while Firefox holds the
  profile.
- `userjs`: the marked block on bytes; the begin marker is matched by its start (the scripts used
  a longer text). A line break install had to add after a `user.js` without one is taken out again
  (`userJsBreak` in `state.json`; `install.ps1` / `uninstall.ps1` now record and honour it too:
  before, the scripts left that line break behind).
- `loader`: `config.js` and `defaults\pref\config-prefs.js`, their text built in
  (`include_str!`). Ours = says "shellman Islands"; another setup's files are never replaced or
  removed (the scripts are then not installed). Written directly when Firefox's folder is
  writable, else by the administrator helper: `shellman-elevate firefox-loader <install|remove>
  <id>`, which finds the folder of that id in HKLM `TaskBarIDs` only and writes only the built-in
  text. The loader is written before the profile changes (a declined UAC prompt changes nothing)
  and removed after, only when no profile in `profiles.ini` still has `chrome\shellman-scripts`.
- `actions`: a button press put together (loader, then profile; messages).

Settings › Appearance › Firefox (`apps/settings/src/sections/firefox.rs`): "Firefox is installed"
with the folder, a profile list (default marked and preselected), the look's state, a red line
while Firefox has the profile open (buttons off), "With scripts" (on by default where the look is
not installed, else as installed; detail says the full-privilege trade-off and the one UAC
prompt), Install, or Update (when outdated or the switch differs) and Remove; the result under
them. Profiles are read every 4 s on a thread; the work runs on another.
The wizard has "Also style Firefox" (off; shown only when Firefox is installed): with the scripts,
into the first installation's default profile, after the install; when the loader cannot go in
(UAC declined, another autoconfig) it installs CSS only and says so; a refusal (Firefox open) is a
line in the log, never a failed install. The uninstaller has "Also remove the look from Firefox" (on when a
profile has it); with Firefox open, Uninstall says so and waits. It runs in the interactive pass
only, before shellman's files go (the loader through the helper in the install folder). `--quiet`
uninstalls leave the look.

Verified 15 Nov on Firefox 160 with a throwaway profile (`C:\Temp\fftest\prof`, with its own
`userChrome.css`, another file in `chrome\` and a `user.js` without a final line break):
install then remove with Firefox closed gives the same tree (all 455 entries); installed, Firefox
started on it showed the islands; a changed CSS file read as outdated, Update fixed it and kept
the backup; Remove gave `chrome\` and `user.js` back byte for byte and no backup folder (Firefox's
own `prefs.js` keeps the prefs it copied, as documented). Settings (redirected root, driven
through UI Automation): the default profile preselected, Install, the "Firefox is open" line with
Remove off while the lock was held, Remove, byte-identical again. A packed debug installer, all
redirected (setup variables, `SHELLMAN_SETUP_REGISTRY`, the Firefox root): "Also style Firefox"
installed shellman with `firefox\` and the look (the Program Files loader not writable without a
prompt there, so the CSS-only fallback, logged); the uninstaller showed "Also remove the look from
Firefox" on, refused with "Firefox is open" while the lock was held, then removed shellman and gave
the profile back byte for byte. With scripts, against a fake writable Firefox folder
(`SHELLMAN_FIREFOX_DIR`): Settings' switch on by default, Install wrote the loader, switch off +
Update removed it (and the switch stayed off, no Update button: the switch is set again only from a
read that started after the work), on again + Update, Remove: loader gone, profile byte-identical;
the wizard with "Also style Firefox" wrote the loader and the uninstaller removed it, profile
byte-identical. Interop, each from a fresh profile with a `chrome\` and a `user.js` without a final
line break: `install.ps1` → `uninstall.ps1`, Rust → `uninstall.ps1`, `install.ps1` → Rust, Rust →
Rust, and a profile with no `user.js`: all byte-identical. Not run: the scripts through the UAC
prompt into Program Files (the helper's op is unit-tested for its arguments only), and the
wizard and uninstall window looked at on screen (screen capture failed; checked through UI
Automation, and the window made 40 px taller, 660, for the Firefox and Blurman rows).

## Install and update

`apps/setup` is `shellman-setup.exe`, a console tool with no UI. Everything it touches can be
redirected for tests: `--prefix` / `SHELLMAN_SETUP_PREFIX` (install folder, default
`%LOCALAPPDATA%\Programs\shellman`), `--start-menu` / `SHELLMAN_SETUP_START_MENU`
(`%APPDATA%\Microsoft\Windows\Start Menu\Programs\shellman`), `SHELLMAN_SETUP_CONFIG` /
`SHELLMAN_SETUP_DATA` (`%APPDATA%\shellman`, `%LOCALAPPDATA%\shellman`, only for
`--purge-config`), `SHELLMAN_INSTANCE` (which session to talk to; a test session has its own),
`SHELLMAN_SETUP_SHELL` / `SHELLMAN_SETUP_TERMINAL` (stand-ins for the Winlogon `Shell` and
`DelegationTerminal` values, `none` = absent). `--dry-run` on install, update and uninstall prints
what would happen and changes nothing.

**What is installed** (`manifest.rs`): every `shellman-*.exe` in the source folder (setup itself
included), `shellman_pickhook.dll` (copied, never registered), licence files (`LICENSE*`,
`NOTICE*`, `THIRD-PARTY*`), everything below an `extras\` folder there (or `--extras <dir>`),
keeping sub-paths, and the lines of an `install-manifest` file (`[?] source [-> destination]`;
the one in the folder, else the first in its parents, so the repo's serves `target
elease`).
The terminal's `conpty.dll` and `OpenConsole.exe` go in as lines there once they exist in the repo.
Icon packs are compiled into the exes; there are no font files.

**Safety**: destinations are checked relative names (`paths.rs`: no `..`, drive, device name;
re-checked with link resolution before every write, rename or delete). A file is copied to
`<name>.new<pid>.tmp`, hash-verified, then the installed one is renamed aside to
`<name>.old<HHmmss>.ext` (works for a running exe) and the new one renamed in; if that fails the
aside is renamed back. A named mutex per install folder stops two setups interleaving. The
`shellman-install.txt` record in the install folder lists what setup put there (uninstall removes
exactly that, and its asides).

**First start after an install or update** (`core::warm`): Windows Defender scans an exe the
first time it runs after it was written. Measured 13 Nov with never-seen copies of
`shellman-files.exe`: 1.25 s to the window (2.3 s for a run that exits at once), then 0.2 s
every time; the process uses no CPU meanwhile. So Files, Settings, Task Manager and the terminal
answer `--warm` by returning from `main` first thing, and are run so once each: by setup after
an update wrote them, and by the session 4 s after its start (`session/src/warm.rs`, logged
with each one's time). The residents need none; the session starts them anyway.

**Updating a running app**: the file differs by SHA-256; a running exe goes aside and the report
says "replaced (running: takes effect when the app restarts)". Without `--restart` nothing is
closed or restarted. With `--restart` setup asks the session (see Session, Restart requests)
to restart each replaced app that runs; the session itself is only replaced on disk ("takes effect
at next sign-in"); apps the session does not supervise are never closed: setup lists their open
windows as still on the old build. The session clears leftovers at its start; setup also removes
the ones whose process has ended.

**Integrations** (`integrate.rs`, all HKCU, all through the `reg::Registry` trait; with
`SHELLMAN_SETUP_REGISTRY=<file>` a text file stands in for HKCU, so a test install writes no real
registry): every install and update writes the Apps & features entry
(`...\CurrentVersion\Uninstall\shellman`; its uninstall command is the installed
`shellman-installer.exe --uninstall --prefix <dir>`, plus `--quiet` for the quiet one). Opt-in,
with `--shell`, `--default-terminal`, `--picker-hook` (the wizard's switches): the shell runs
`shellman-session --install`, the terminal `shellman-terminal --register-default-terminal`, and the
picker hook writes the two dialog CLSIDs `apps/pickhook/register.ps1` writes (refusing over a
registration that is not the hook's). Each is checked by reading the value back; the stand-in
gets the same values written directly.

**Uninstall** without `--revert` refuses while shellman is the Winlogon shell or the default
terminal, and while a process runs from the install folder. With `--revert` (what the uninstaller
does), in order: the dialog hook and the "shellman font check" Run value go; the default terminal
and the shell are put back by the apps' own `--unregister-default-terminal` / `--uninstall` (from
the values they saved; if the exe is gone, setup restores them itself). Then, if shellman is the
shell running right now (its session runs from the folder and Explorer has no taskbar), nothing
is closed: a RunOnce value runs the uninstall again at the next sign-in, under Explorer. Otherwise
the processes are ended (session first, so it restarts nothing), the files removed (one in use,
such as the hook dll loaded in some app, is moved to `%TEMP%` instead), the shortcuts, with
`--purge-config` the settings folders and each app's eframe state (`%APPDATA%\shellman-<app>`),
and the Apps & features entry last.

**The installer** (`apps/installer`): the built `shellman-installer.exe` is a stub; it is installed
like any `shellman-*.exe` and serves as the uninstaller. `--pack <folder> [--out <file>]` appends
the files: deflate of (name, size, bytes) entries at their install paths, plus a generated
`install-manifest` for the non-`shellman-*` ones, then a footer with the length, SHA-256 and a
magic. The wizard checks the hash, unpacks to `%TEMP%\shellman-install-<pid>`, runs the library's
`install` (or `update --restart` when a record exists) from there, then matches the integrations
to the switches (on what was asked, off what was turned off). `--uninstall` started from the
install folder copies itself to `%TEMP%\shellman-uninstall-<pid>` and runs the copy, which waits
for the first to end and removes its own folder when done. `--quiet` installs or uninstalls with
no window. Nothing needs admin rights or is written machine-wide.

A RunOnce command may be at most 260 characters; a longer finish command goes into `finish.cmd`
beside the temp copy and RunOnce runs that. A trailing `\` is dropped from the install folder
(`"C:\x\"` would end a quoted argument). For tests, `SHELLMAN_SETUP_EXPLORER=none` acts as if
Explorer had no taskbar (the deferred path), and `SHELLMAN_INSTALLER_TEST_START=1` presses the
wizard's Install / Uninstall at once.

Tested 15 Nov with everything redirected (prefix, Start Menu, config, the stand-in registry):
pack, quiet install with all three integrations, re-run as an update (0 changed), uninstall from
the installed stub with `--purge-config` (nothing left: files, shortcuts, settings, eframe
folders, temp copies; shell and terminal values back); the deferred uninstall with a stand-in
session (a renamed `ping.exe`) and `SHELLMAN_SETUP_EXPLORER=none`, then its RunOnce command run by
hand (all gone, temp copy too); the real-registry code on a throwaway HKCU key (a unit test).
The wizard's install, uninstall and done pages were looked at. Not yet run: the apps' own
`--install` / `--register-default-terminal` against the real registry, a real sign-out, and a
real RunOnce at sign-in.

(a) Installing from a release folder (unzipped anywhere):

    .\shellman-setup.exe install                 :: or  install --dry-run  first
    .\shellman-setup.exe status
    :: then, when you want it as your shell:
    %LOCALAPPDATA%\Programs\shellman\shellman-session.exe --install   :: next sign-in; undo: --uninstall

Updating later: an installed shellman updates itself (see below). By hand: unzip or run the new
release, or run `.\shellman-setup.exe update --restart` from a release folder (`--from <folder>`
otherwise).

(b) The developer loop:

    cargo build --release
    target
elease\shellman-setup.exe update --restart

(`status` shows each installed file against `target
elease`, which processes still run from old
images, and the shell and default terminal state.)

### Blurman from the Store (15 Nov)

The wizard has "Also install Blurman" (on; replaced by "Blurman is already installed." when the
package family `xnixy.Blurman_nz2sgw67tcfww` is there for the user, `PackageManager`), and
`--quiet --blurman` does the same. It runs after shellman's files and integrations
(`apps/installer/src/blurman`): Windows' Store install service, `AppInstallManager`
(`GetIsAppAllowedToInstallAsync`, then `StartProductInstallAsync("9NQ3GQNBM4LK", client
"shellman")`, its items polled every 0.5 s for state and percent, for at most 5 minutes), which
needs no Store window (the Store's UI cannot open under shellman without the modern-app host). Only
when the service does not take the job (it fails, refuses, or returns no items) does `winget
install 9NQ3GQNBM4LK --source msstore --accept-package-agreements --accept-source-agreements
--disable-interactivity` run, no window; once the Store has the job, a failure, a pause or the
5 minutes running out is reported and not tried again (a second install would race the Store's).
Either way the result is a log line
and never fails the install. The `windows` crate leaves the Store namespaces out, so
`store_api.rs` is generated with `windows-bindgen` 0.62.1 (command in its header). The uninstall
window offers "Also remove Blurman" (off; `PackageManager.RemovePackageAsync`), since it is an
app of its own; `--quiet` uninstalls keep it.

Checked 15 Nov on this PC (Blurman 0.8.0.0 already installed from the Store): it is found, the
wizard shows "already installed" and does nothing, the Store service answers
`GetIsAppAllowedToInstallAsync` (true) without installing (`cargo test -p shellman-installer --
--ignored`), and the uninstall window shows the row off. Not run: an actual install through the
service or winget, a removal, and the wizard with the Blurman row shown (only on a PC without it). Unknown: whether the Store's automatic updates for Blurman run
while shellman is the shell (they need the Store's update service, not its window; not checked).

### Automatic updates and signed releases (15 Nov)

**Releases** are GitHub Releases of `xnixy/shellman`, tagged `vX.Y.Z` (no pre-release tags).
Each has two files: `shellman-X.Y.Z-setup.exe` (the packed installer) and
`shellman-X.Y.Z-setup.exe.sig`, a short text naming the version, file name, size and SHA-256,
signed with Ed25519 (`crates/update/src/sig.rs` has the format). Signing the version stops a
downgrade: an old, validly signed release served as the newest still says its own version, and
only a greater X.Y.Z is installed (`crates/update/src/version.rs`).

**The key.** Made 15 Nov by `cargo xtask keygen`, which generates the seed in memory, starts
1Password's local MCP server (`1password-mcp`, from the desktop app) and stores it through that,
so it never touched a file, a log or a chat transcript. It is the concealed secret
`SHELLMAN_RELEASE_SIGNING_KEY` in the 1Password Environment `shellman/release-signing` (id
`ojhbajp6vr6dp33bdkrjjgldci`; `SHELLMAN_RELEASE_PUBLIC_KEY` beside it). Only the public key is
in the repo, compiled into shellman: fingerprint `0e5f:c242:acb4:9c9f:3192:2ea2:71b6:d4bf`
(the first 16 bytes of its SHA-256). Keygen refuses if that Environment already exists; to
replace the key, rename the old Environment, run keygen, paste the new public key into
`sig.rs`, and know that installs with the old key cannot verify releases made with the new one
(ship one release signed with the old key that carries the new key first).

**The release command** is `cargo xtask release --version X.Y.Z [--publish]` (a cargo xtask:
the signing and the check before upload are the very code the updater verifies with, and it
needs nothing but cargo). It refuses a dirty tree, a version not greater than the last `v*` tag,
and a tag or Release that already exists; reads the key from `SHELLMAN_RELEASE_SIGNING_KEY` and
refuses unless it is the pair of the compiled-in public key; builds the workspace with
`SHELLMAN_BUILD_STAMP="X.Y.Z <commit date>"`; packs into `target\dist`; signs; checks the result
as the updater will (signature against the compiled-in key, name, size, hash, payload hash);
writes release notes from the commit subjects since the last tag
(`target\dist\release-notes-X.Y.Z.md`). Without `--publish` it stops there and prints the
`gh release create` it would run. With `--publish` the commit must already be on GitHub; the
tag is created there by `gh`. The key gets into the environment from 1Password's CLI (`op`,
`winget install AgileBits.1Password.CLI`):

    op run --environment ojhbajp6vr6dp33bdkrjjgldci -- cargo xtask release --version 0.1.0
    op run --environment ojhbajp6vr6dp33bdkrjjgldci -- cargo xtask release --version 0.1.0 --publish

`--test-key` signs with a throwaway key so the whole path can be tried without 1Password (such
a release cannot be published, and no install would accept it).

**Versions.** A release build is stamped `X.Y.Z <date>`. A developer build is
`<crate version>+<git describe> <date>`; when the describe starts at a release tag
(`v0.2.0-5-gabc`) it counts as 0.2.0 plus 5 commits, newer than 0.2.0, so only a later release
replaces it. Settings > About shows the stamp's first word.

**Checking** is `shellman-update.exe` (`apps/update`, installed like any `shellman-*.exe`), in
its own process so the session never waits on the network:

- The session (`session/src/autoupdate.rs`, a thread) starts `shellman-update --auto --prefix
  <its folder>` about 5 minutes after it starts, then daily counted from the last check in
  `update.json` (`schedule::next_check`: a failed check again after 3 h, a held one after 1 h).
  Only when setup's record (`shellman-install.txt`) and the helper are beside the session (a
  build folder or a test session never updates), never while the session is ending or parked
  behind Explorer, and not while "Update automatically" (`shell.json` `auto_update`, on by
  default) is off.
- Settings > About > Updates: the switch, Check now (`shellman-update --now`: installs what it
  finds, whatever the switch says), its result line from `update.json`, when it last checked,
  the version, and a link to the release's notes (else the Releases page).
- The helper: one at a time (a named mutex, per `SHELLMAN_INSTANCE`). Nothing unless the record
  is in the prefix. The feed (`/releases/latest`; `SHELLMAN_UPDATE_FEED` overrides it) must name
  a greater version; the `.sig` is fetched first and verified; its version must be the feed's.
  Then the exe is downloaded to `%TEMP%\shellman-update-<pid>` (HTTPS only, redirects followed
  to GitHub's storage host, at most the signed size: `core::net::download`), and must match the
  signed name, size and SHA-256, and its payload footer its own hash. Then it waits while the
  window in front is fullscreen on its monitor (`winlist::fullscreen::foreground_is_fullscreen`)
  or file work is under way (a visible `OperationStatusWindow`, or a window with
  `fsops::busy`'s property), looking every 30 s for at most 2 h (then "held"). Then
  `<setup> --quiet --prefix <dir>` with no window: setup's update with `--restart`, so the
  supervised apps restart and the session switches at the next sign-in. It never signs out.
  Every step is a line in `session.log` (`update: ...`); the outcome goes to `update.json`
  (`%LOCALAPPDATA%\shellman`, or `<SHELLMAN_CONFIG_DIR>-update.json` in tests).
- For tests a debug build also trusts the hex key in `SHELLMAN_UPDATE_TEST_KEY` and plain HTTP
  from 127.0.0.1; a release build reads neither.

**CI**: `.github/workflows/ci.yml` builds the workspace and runs `cargo test --workspace` on
windows-latest for every push and pull request. No secrets; releases are never made there.

**The bar's "updated" notice (not built).** The helper leaves `update.json` with
`outcome: "installed"`, `version` and `last_check`. The bar could read it at its start (it is
restarted by the update) and, when `outcome` is `installed` and `last_check` is within the last
hour and newer than the last one it showed (kept in its own state), show "Updated to X.Y.Z" in
the now pill once, with the release-notes `page` as its click. No new protocol is needed.

Tested 15 Nov. `cargo xtask release --version 0.1.0 --test-key --allow-dirty`: the full release
build, pack (19 files, `shellman-update.exe` among them, 46 MB), sign, check and notes, ending
at the printed `gh release create`; without the key it refuses and names the `op run` command,
with a key that is not the compiled-in pair it refuses to sign, and `--publish` refuses a dirty
tree and `--test-key`. Then, everything redirected (`SHELLMAN_SETUP_PREFIX`, Start Menu,
config, data, the stand-in registry, `SHELLMAN_INSTANCE`, `SHELLMAN_CONFIG_DIR`), a quiet
install of that 0.1.0 into a scratch folder and a debug `shellman-update` against a fake feed on
127.0.0.1 serving a "0.2.0" signed with a throwaway key (`SHELLMAN_UPDATE_TEST_KEY`), with
GitHub's redirect from the download URL to the file imitated: `--check` says available;
`--now` verified, downloaded, checked and ran setup, which replaced the one installed file made
to differ ("1 file(s) changed, 18 unchanged"), outcome `installed` in `update.json` and the steps
in the log. Refused, nothing run: the same release without the test key (not shellman's key),
the exe with one byte changed (SHA-256 differs), a feed over plain HTTP from another host, a
feed whose newest is the installed version (up to date). A folder without setup's record is
left alone; `--auto` with the switch off checks nothing; a feed with no release (404) is "no
release is published yet". The release-built helper against the real GitHub API: "no release
is published yet" over HTTPS; given a plain-HTTP feed it refuses. `net::download` (an ignored
live test) fetched a public GitHub release asset through GitHub's redirect to its storage host,
and refused it over the size cap or with a filter refusing that host, leaving no file.
Settings > About in a debug copy with its own config folder, driven through UI Automation: the
Updates group shows the version, the switch writes `auto_update` false and back, Check now ran
the helper and showed "This copy was not installed by setup" and "Last checked just now", and a
`working` left in `update.json` with no helper running reads "the check was interrupted" with
Check now enabled (the helper's mutex tells a live check from a dead one).

Known: a quiet update re-creates Start Menu shortcuts the user deleted (the installer's quiet
path asks for shortcuts). After `--publish` the release command fetches the new tag, so builds
here count from it; on another clone run `git fetch --tags`, or a developer build there still
reads as the crate version and a release above that would replace it. The session never starts
a check less than an hour after its last one (`schedule::MIN_GAP`), whatever `update.json` says.
Not run: a real release (none is published), the real key through `op run` (the `op` CLI is not
installed on this PC), the session's own timer at a real sign-in, and CI (nothing is pushed).

## Icons

- shellman's own apps are drawn in the user's accent wherever shellman shows them: dock,
  switcher, launcher, settings, window icons.
- The icon embedded in each exe is fixed at the default accent.
- Icon packs (`crates/core/src/icon_pack`): freedesktop themes or folders of images, added in
  Settings › Appearance › Icon pack, matched to Windows apps by exe name, AUMID and shortcut name
  through an alias table. `icons.json` holds the choice and per-app overrides.
- **Neon**, the built-in pack and the default (it replaced Islands, 8 Dec): other apps' tiles in
  the look of shellman's own Neon icons, 60 icons (the Recycle Bin empty and full, ~35 kinds of
  app, ~23 well-known apps in their own hues; none for shellman's own apps, which keep their
  accent-aware `crates/icons` icons). Sources in `assets/icon-packs/neon` (written by
  `tools/neon/make.py`; README there), compiled into every app by `crates/core/build.rs` (about
  270 KB an exe) and known by paths that exist nowhere on disk. A small variant (larger glyph,
  heavier lines, less detail) is drawn at 64 px and under. No `icons.json`, or one without a
  `pack` key, means Neon; a saved `"pack": "Islands"` is read as Neon, and no imported folder can
  take either name; `"pack": null` is "Windows icons" and stays so. Shellman's own apps take a
  pack's icon only by exact name (`shellman-files`), so other packs leave them in the accent.

## Opening speed (15 Nov)

The README's known problem: shellman's own apps and panels opened slowly after a few idle
minutes. Measured on this PC (Ryzen 9 9950X3D, RTX 5090, 96 GB, Explorer as the shell, release
test copies beside it), the slowdown after idle did not come back; the one large cost found is
Microsoft Defender's scan of an exe on its first start after it was written, which `core::warm`
(added after the complaint was written) already pays ahead.

**Measuring.** `SHELLMAN_TIMING=1` makes every app write `timing-<app>.log` in its data folder
(`%LOCALAPPDATA%\shellman`, or a test copy's `SHELLMAN_CONFIG_DIR`); without it each call is one
atomic load. A line is `<filetime> <pid> <app> +<ms since the process was created> <what>
[| detail]`: process created, main entered, window and GL context ready, app built, and the first
frame with real content painted and presented (two `DwmFlush` after it). From outside,
`crates/core/examples/open_watch.rs` times a request to the window being shown and uncloaked,
plus one composition: `summon <event> <title>` (set a resident's event), `run <title> <exe>` (start
the exe, as the top bar did per click), `spawn <title> <exe> [args]` (a new app); `trim <pid>`
empties working sets, `display off|on` turns the monitors off as the display timeout does and
wakes them. `open_probe` (same folder) reads the fleet's memory and throttling and times a bare
OpenGL context.

**Idle** (from outside, ms to the window on screen; Files to its listing presented):

| | warm | after 5 min idle |
|---|---|---|
| launcher, event | 11.5 to 22.5 | 13.8, 14.0 |
| control centre, event | 15.6 to 25.4 | 17.3, 20.2 |
| launcher, exe start (the installed bar's way) | 19.1 to 21.0 | 20.2 to 24.7 (monitors off) |
| control centre, exe start | 31.5, 31.7 | 26.9 to 30.0 (monitors off) |
| Files, new process | 204 to 228 | 202 to 258 |

- Monitors off for 20 s then woken, 3 rounds: no change (launcher 10 to 16, control centre 17 to
  23, Files 227 to 248), except one Files open at 908 ms in which every stage, `main` included,
  was about 4 times slower: the whole machine was slow then (sibling sessions build all day),
  not the display. The monitors-off request was sent, not confirmed on screen.
- Emptied working sets (what Windows does to idle processes when memory runs short): +2 to 5 ms
  for the launcher and control centre; 63 GB were free, so nothing was paged out for real.
- The GPU stayed in P0 throughout and the machine was never quiet; lock and sleep were not tried
  (both need the user's password to come back). An idle machine elsewhere, or with less memory,
  may still differ.
- The first showing of a resident after it starts is slow: launcher 128 to 142 ms, control
  centre 138 to 258, against 10 to 25 after. It is not idle: it did not come back after 5 min.

**Defender** (an exe run with `--warm`, which returns from `main` at once; the whole run is
timed, about 78 ms when nothing is scanned):

- A never-seen exe (a copy with bytes appended): first start 0.98 to 1.30 s, then 76 to 79 ms
  from the second start on. A new copy of an exe already seen: 233 to 288 ms, then 76 to 80.
  A real Files open of a never-seen copy: 1.26 to 1.50 s; after one `--warm` run: 0.21 s.
- Unchanged copies left untouched, then started: 82 ms after 2 min, 72 after 5, 87 after 10
  (monitors off by then), 76 after 15. No rescan seen up to 15 min; longer gaps were not run.
- Defender's cloud signature deliveries (event 2010, hundreds an hour while sibling sessions
  build) did not bring a scan back. Full signature updates (event 2000, a few a day here) were
  not tried: that would mean starting one.
- So Defender costs a second or more on the first start after an install or update; the session
  (4 s after its start) and setup (after an update) already run each on-demand app once with
  `--warm`. The build the complaint was written against had neither.

**Done.** The top bar sets the resident launcher's and control centre's events itself
(`core::summon`) instead of starting their exe on each click: about 10 ms less per open by the
numbers above (from separate runs; a paired run was stopped before it gave numbers).

**Not done, worth weighing.** Files, Settings, Task Manager and the terminal take 200 to 250 ms
to open every time; a bare OpenGL context is about 95 ms of it, so only a warm hidden instance
would make them open like the panels. The residents' first showing could be done once, hidden,
at start. Whether a full signature update makes Defender scan unchanged exes again is open; if
it does, warming again after event 2000 would cover it.

## Glasshouse look (19 Nov)

The shell took the look of the user's Glasshouse GTK theme (`~/Projects/glasshouse`, its
`src/gtk4/` palette and shapes), kept native to Windows where it counts: Windows' own window
buttons, its 8 pt window corners, the Windows accent by default. App windows (Settings, Files,
Task Manager, Terminal, the installer) are one sheet of glass (`crates/ui/src/sheet.rs`): the
sidebar on the window's glass, a 48 pt header bar with the page's title and tools, the content
pane a shade denser, boxed lists with rows and hairlines. Shapes live in `theme::shape`. The
shell's own surfaces (bar, dock, launcher, panels, Alt+Tab, Task View, shelf) stay floating glass
in the same palette. Window style is Frosted or No transparency (Invisible folded into Frosted).

- Any translucent light fill egui paints on these see-through windows goes through
  `glass::islands::shows_as`, or it shows as a light grey slab; the theme's colours already are,
  so never wrap them twice.
- Blurman got the same look in its own copy of the egui code (it ships alone in the Store, MIT),
  on its branch `glasshouse-look`. That evening Blurman's `main` dropped egui for a native WinUI 3
  window (Mica, Mica Alt or Acrylic) and shipped 0.10.0, so that branch is not merged and will
  not be. Whether Blurman's WinUI window should take the Glasshouse look is open.

Left to do:
- Look on Windows at the installer, and at light mode everywhere (Settings, Files, Task Manager,
  Terminal, the launcher and the control centre were seen in dark on 20 Nov, as the real shell).
- Terminal: cargo's progress bar left the end of an older, longer line behind ("Finished ... in
  1m 09sminal(bin)"), so a line rewritten after `\r` may not clear what it does not cover; check
  against Windows Terminal before calling it a bug.
- Win+Shift+S and Print Screen (20 Nov, `apps/switcher/src/snipkey.rs`): the switcher's hook
  opens Snipping Tool's overlay with `ms-screenclip:`. Print Screen only while
  `PrintScreenKeyForSnippingEnabled` is on or absent. The link works only while the modern-app
  host runs, so a press starts the host if it is not up (not when Windows apps is Never); with no
  host, `SnippingTool.exe` opens its window. Left: press the real keys by hand. Keys sent by
  SendInput opened the overlay, but the host was already up and the PC was locked.
- Snap layouts: hovering a window's maximize button should show Windows' layouts. The buttons are
  drawn by shellman, and `window.rs` answers `HTCLIENT` there, so it needs `HTMAXBUTTON` over the
  button's rect and the non-client mouse messages handled.
- README screenshots (8 Dec): all retaken on GPUI, with made-up content only. Test copies
  (`SHELLMAN_INSTANCE=readme`, `SHELLMAN_CONFIG_DIR` with staged `dock.json`, `desktop.json` and
  `cache/calendar.json`, `SHELLMAN_ONLY_MONITOR`, `SHELLMAN_SHELF_FOLDERS`) on a spare monitor over a
  gradient window, with the installed shell stopped meanwhile. The calendar shows the cached events
  of an account whose server does not exist, which needs a throwaway password under
  `shellman/caldav/<instance>` (delete it after). The bar's `--gpui-preview` gives the sample
  notifications; it starts no calendar feed, so the now pill and the calendar come from
  `--no-shell`. The shelf's `--gpui-preview` reads the test config folder when one is given. The
  dock lists every running app, so its shots are cropped to the pinned part. The dock's progress
  bars reach only the real shell's task window, so they have no shot. Task Manager is shown on
  Performance: its process list names the owner's windows. The launcher has none: it lists the
  installed apps of whoever takes it. Alt+Tab and Task View have none: they preview every open
  window on every monitor.
- Motion: open, close and slide panels on the compositor (Windows.UI.Composition animations)
  instead of egui frames. That needs egui drawn into the glass's own visual tree (a Direct3D 11
  painter into a composition swapchain) rather than an OpenGL window over it; first measure the
  dock's 14 ms frame. Plan: a launcher prototype first.

## Order of work

1. Dock hover previews (done 13 Nov).
2. Win+1-9: done (15 Nov), with dock pins for helper-process apps (Steam). Left: Win+0 and the
   Shift/Ctrl/Alt variants, numbers on the icons while Win is held.
3. Dock: drag-and-drop onto icons, badges and progress, Recycle Bin empty / full (done 13 Nov).
   Left open: the design's live-activity pill beside the dock ("Copying · 64%"): this plan gives
   copy progress and attention to the top bar's "now" pill, so what the dock's pill would show
   besides it is undecided; not built.
4. Top bar: "now" pill, notifications and calendar: done (12 Nov); copy progress and attention
   in the pill: done (15 Nov); left: their switches in Settings › Top bar, and the bar's
   screen-reader tree.
5. Desktop: arrange mode (drag the shelf and widgets about); widgets done (Today, Now playing).
6. Task View: done (15 Nov).
7. `session`: done, and it is the real shell (the swap is made; `--uninstall` puts the previous
   value back).
