//! A turned monitor (portrait, or upside down): desktop duplication hands over the picture as
//! the panel scans it out, not as the desktop lies, so each pixel is fetched from where the turn
//! put it. The mapping is the one Microsoft's desktop duplication sample draws with.

/// How the monitor is turned (DXGI_MODE_ROTATION less one: 0 none, then 90, 180 and 270 degrees).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    /// From `DXGI_OUTDUPL_DESC::Rotation` (`DXGI_MODE_ROTATION`): 2 is 90 degrees, 3 is 180, 4
    /// is 270; anything else is unturned.
    pub fn from_dxgi(rotation: i32) -> Turn {
        match rotation {
            2 => Turn::Quarter,
            3 => Turn::Half,
            4 => Turn::ThreeQuarters,
            _ => Turn::None,
        }
    }

    /// Whether the panel's width and height are the desktop's swapped.
    pub fn swaps(self) -> bool {
        matches!(self, Turn::Quarter | Turn::ThreeQuarters)
    }
}

/// For the desktop pixel `(x, y)` of a monitor `w` x `h` (desktop orientation), the pixel of the
/// panel's picture (`h` x `w` when turned a quarter) that holds it.
pub fn source(turn: Turn, x: u32, y: u32, w: u32, h: u32) -> (u32, u32) {
    match turn {
        Turn::None => (x, y),
        // The panel's picture is `h` wide and `w` tall.
        Turn::Quarter => (y, w - 1 - x),
        Turn::Half => (w - 1 - x, h - 1 - y),
        Turn::ThreeQuarters => (h - 1 - y, x),
    }
}

/// The panel's picture (`bytes_per_pixel` each, rows `pitch` bytes apart) turned into the
/// desktop's orientation as `w` x `h` pixels, each converted by `put` into 4 bytes.
pub fn unturn(
    turn: Turn,
    panel: &[u8],
    pitch: usize,
    bytes_per_pixel: usize,
    (w, h): (u32, u32),
    put: impl Fn(&[u8], &mut [u8]),
) -> Vec<u8> {
    let mut out = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = source(turn, x, y, w, h);
            let si = sy as usize * pitch + sx as usize * bytes_per_pixel;
            let di = (y as usize * w as usize + x as usize) * 4;
            put(&panel[si..si + bytes_per_pixel], &mut out[di..di + 4]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_turn_is_a_one_to_one_mapping_onto_the_panel() {
        let (w, h) = (5u32, 3u32);
        for turn in [Turn::None, Turn::Quarter, Turn::Half, Turn::ThreeQuarters] {
            let (pw, ph) = if turn.swaps() { (h, w) } else { (w, h) };
            let mut seen = vec![false; (pw * ph) as usize];
            for y in 0..h {
                for x in 0..w {
                    let (sx, sy) = source(turn, x, y, w, h);
                    assert!(sx < pw && sy < ph, "{turn:?} {x},{y} -> {sx},{sy}");
                    assert!(!std::mem::replace(&mut seen[(sy * pw + sx) as usize], true), "{turn:?} twice");
                }
            }
        }
    }

    #[test]
    fn turns_come_from_dxgi_rotations() {
        assert_eq!(Turn::from_dxgi(1), Turn::None);
        assert_eq!(Turn::from_dxgi(0), Turn::None, "unspecified");
        assert_eq!(Turn::from_dxgi(2), Turn::Quarter);
        assert_eq!(Turn::from_dxgi(3), Turn::Half);
        assert_eq!(Turn::from_dxgi(4), Turn::ThreeQuarters);
        // Half a turn: the desktop's top-left corner is the panel's bottom-right.
        assert_eq!(source(Turn::Half, 0, 0, 4, 2), (3, 1));
        // A quarter: the desktop's top-left is the panel's bottom-left (the panel is h wide).
        assert_eq!(source(Turn::Quarter, 0, 0, 4, 2), (0, 3));
    }

    #[test]
    fn unturning_moves_whole_pixels() {
        // A 2 x 1 panel picture (one byte a pixel) of a monitor turned a quarter: 1 x 2 desktop.
        let panel = [10u8, 20];
        let out = unturn(Turn::Quarter, &panel, 2, 1, (1, 2), |s, d| d.copy_from_slice(&[s[0]; 4]));
        // Desktop (0,0) comes from panel (0, 0); (0,1) from (1, 0).
        assert_eq!(out, [10, 10, 10, 10, 20, 20, 20, 20]);
    }
}
