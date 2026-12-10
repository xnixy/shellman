//! Freezing the screen: every monitor's picture at the moment of the key, as the compositor
//! showed it, with the monitors' places and scales.
//!
//! The pictures come from desktop duplication (DXGI), not GDI: GDI misses what DirectComposition
//! draws (shellman's own glass, many modern apps) and cannot see HDR. HDR monitors are read as
//! half floats and brought down to SDR as they look (`hdr`). The pointer is not in the pictures.

mod dxgi;
pub mod hdr;
pub mod rotate;

use crate::bitmap::Bitmap;
use crate::geom::{Rect, Screen};

pub use dxgi::Capturer;

/// One monitor's frozen picture.
pub struct Shot {
    pub screen: Screen,
    /// The monitor's pixels, `screen.rect`'s size.
    pub image: Bitmap,
}

/// The monitors now, as `Screen`s, with their HDR state: device, place, scale, and the SDR white
/// level to divide by when HDR is on (None when it is off).
pub fn screens() -> Vec<(Screen, Option<f32>)> {
    let hdr = shellman_core::system::display::sdr::states();
    shellman_core::monitors::all()
        .into_iter()
        .map(|m| {
            let white = hdr.iter().find(|s| s.device == m.device && s.hdr).map(|s| hdr::white_from_level(s.level));
            let r = m.rect;
            (Screen { device: m.device, rect: Rect::new(r.left, r.top, r.right, r.bottom), scale: m.scale }, white)
        })
        .collect()
}
