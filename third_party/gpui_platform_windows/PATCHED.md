# gpui_platform_windows 0.3.0, patched

GPUI's Windows backend (crates.io `gpui_platform_windows` **0.3.0**, Apache-2.0, `LICENSE-APACHE`
here, https://github.com/zed-industries/gpui), used in place of the published crate through
`[patch.crates-io]` in the workspace `Cargo.toml`. Everything is as published except the one
change below.

## Frame demand: an idle window is not painted on every vsync

The published backend's vsync thread invalidates every window on every vsync, so each window takes
a WM_PAINT per refresh (240 a second on a 240 Hz display) only to find, most of the time, nothing
to draw. Shellman has many windows that sit idle all day (a top bar and a dock per monitor, the
shelf, panels waiting out of sight): the bar alone took 11-17% of a core doing nothing, the shelf
5-8%. Patched, 1-4% and under 1%.

GPUI already says when a window needs a frame, through `PlatformWindow::frame_waker` (macOS uses it
to pause its display link): when it becomes dirty, when a next-frame callback or an animation is
waiting, when a throttled frame must be retried. The Windows backend did not implement it. Now:

- `src/frame_demand.rs` (new): a window's `FrameDemand`, a "frame wanted" flag plus a deadline
  for touchpad gestures.
- `window.rs`: `WindowsWindowState::frame_demand`; `frame_waker` sets the flag.
- `platform.rs`: the vsync thread invalidates a window only when its flag was set (taking it) or
  a gesture is running, and sets it when the window is shown or hidden.
- `events.rs`: a draw deferred because one was in progress asks for the next vsync.
- `direct_manipulation.rs`: DirectManipulation is updated from the paint, so a touchpad contact
  keeps the window painting for 10 s, and a running gesture (or its inertia) until it ends.

Every change is marked `shellman patch`. Moving to a newer GPUI: check whether its Windows backend
implements `frame_waker` itself (then drop this crate and the `[patch]`); otherwise copy the new
release here and apply the same change.
