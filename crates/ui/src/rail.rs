//! The rail's widths: the list of pages (or places) at a window's left, an icon and a name per
//! row, folded to icons only by the user's choice or in a narrow window.

/// Below this window width the rail shows icons only, whatever the user chose. The islands
/// language asks for compact under 720; Files needs it up to 800 to keep room for its tabs.
pub const NARROW_BELOW: f32 = 800.0;
/// The folded rail's width.
pub const FOLDED_W: f32 = 56.0;
