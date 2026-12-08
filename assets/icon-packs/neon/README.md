# Neon

shellman's own icon pack and its default: other apps' tiles in the look of shellman's own app
icons (`crates/icons`, `assets/icons/preview.png`). Every icon is a rounded plate with a deep
gradient of the app's hue, a glossy light from the top, a thin bright rim and a soft drop shadow,
and on it a vivid glyph with a glow.

It is compiled into every shellman app (`crates/core/build.rs` reads this folder), so it needs no
installing. The folder is also an ordinary freedesktop icon theme: Settings › Appearance ›
Icon pack › *Add pack from folder…* takes it as it is, and other launchers and docks that read
icon themes can use it too.

Before Neon the built-in pack was Islands (white line glyphs on coloured tiles). An `icons.json`
that still names `Islands` is read as Neon; Islands itself is in the git history.

## Layout

    index.theme              the theme's name and its two directories
    scalable/apps/<name>.svg the tile, for 32 px and up
    24x24/apps/<name>.svg    the same tile for 16-24 px: glyph larger, lines heavier, detail dropped

Both are written by `python tools/neon/make.py`, which holds every glyph and colour. Edit the
script, not the SVGs, and run it again.

## Grid and style, for adding an icon that matches

- Canvas 100 x 100; the plate is 4..96 with corner radius 22, as shellman's own icons, so a pack
  tile and a shellman app sit at the same size side by side in the dock.
- Plate: a linear gradient from oklch(0.31 0.04 h) to oklch(0.16 0.022 h), a radial light from
  the top in oklch(0.72 0.17 h), a 1-unit rim and a drop shadow, all in the app's hue h.
- Glyph: drawn on a 24 x 24 grid (content inside about 3..21), scaled 3.05 into the plate (3.45
  for the small variant). Lines 6.4 canvas units (8.8 small), round caps and joins.
- Paint by role (see the script's docstring): bright lines and fills in a gradient from
  oklch(0.93 0.11 h-18) to oklch(0.75 0.19 h+12) with a glow; slabs (bright filled shapes) with
  dark ink cut into them; dark screens with a glowing rim; a second hue for a second part.
  Brands of several colours (Chrome, Slack) give parts their own hue.
- Colour: one hue per app, its own where it has one (Discord blurple, Spotify green); system
  tools are near neutral (low chroma). Every tile must read on dark and on light glass.
- Small variant: the same drawing, scaled up with heavier lines. If a glyph turns to mush at
  16 px, give it a simpler drawing in the script's `SMALL` table rather than thinning it.
- Look at it whole: `cargo run -p shellman-core --example neon_sheet -- <dir>` draws a contact
  sheet at 96, 48, 24 and 16 px on dark and light, the small sizes enlarged, and each app tile next
  to that app's real icon from the machine.

## How names map to apps

A file's name is the name an app is looked up by (`shellman-core`, `icon_pack/names.rs`):

- shellman's own apps: `shellman-<app>` for `shellman-<app>.exe`. Only exact names count, so packs
  not made for shellman leave them alone. Neon has none of these: shellman's apps keep their own,
  accent-aware icons (`crates/icons`) under it.
- The Recycle Bin: `user-trash` and `user-trash-full`.
- Kinds of app, by their freedesktop names: `web-browser`, `utilities-terminal`,
  `accessories-text-editor`, `system-file-manager`, `internet-mail`, `office-calendar`,
  `internet-chat`, `multimedia-audio-player`, `multimedia-video-player`,
  `multimedia-photo-manager`, `applications-games`, `accessories-calculator`, `camera`, `clock`,
  `accessories-notes`, `maps`, `software-store`, `preferences-system`, `utilities-system-monitor`,
  `archive-manager`, `document-viewer`, `code-editor`, `preferences-desktop-remote-desktop`,
  `virtual-machine`, `accessories-screenshot-tool`, `accessories-drawing`,
  `audio-input-microphone`, `download-manager`, `password-manager`, `x-office-document`,
  `x-office-spreadsheet`, `x-office-presentation`, `preferences-desktop-accessibility`,
  `administration`, `preferences-system-privacy`. Windows' own apps and many others reach these
  through the alias table (`notepad` is `accessories-text-editor`, `taskmgr` is
  `utilities-system-monitor`, Discord falls back to `internet-chat` in a pack without `discord`).
- Well-known apps, by the names packs usually give them: `firefox`, `google-chrome`,
  `microsoft-edge`, `brave-browser`, `discord`, `steam`, `spotify`, `visual-studio-code`, `slack`,
  `telegram`, `whatsapp`, `zoom`, `com.obsproject.studio`, `vlc`, `notion`, `obsidian`,
  `github-desktop`, `qbittorrent`, `1password`, `tailscale`, `zed`, `git`, `xbox`, `claude`, `gemini`, `rex`.

Apps that match none of these keep their own icon.

## The apps' marks

The tiles for well-known apps are independent, stylised icons drawn for this pack, in its style,
only so that the apps can be told apart at a glance. They are not the apps' logos, are not
official, and are not endorsed by or affiliated with the apps' makers. App names and marks belong
to their owners.

## Licence

MIT, as the rest of shellman (the `license` in the workspace's `Cargo.toml`).
