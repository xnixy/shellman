//! Points, sizes and rectangles in logical pixels (points) of a bar window's client area, for the
//! bars' own layout arithmetic. Small and plain on purpose: the layout code is pure and tested
//! without windows, and only turns into GPUI's types where it is drawn (`ui`).

use std::ops::{Add, AddAssign, Div, Mul, Neg, RangeInclusive, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pos2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

pub const fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2 { x, y }
}

pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Pos2 {
    pub const ZERO: Self = pos2(0.0, 0.0);

    pub fn distance(self, other: Pos2) -> f32 {
        (self - other).length()
    }

    pub fn to_vec2(self) -> Vec2 {
        vec2(self.x, self.y)
    }
}

impl Vec2 {
    pub const ZERO: Self = vec2(0.0, 0.0);

    pub const fn new(x: f32, y: f32) -> Self {
        vec2(x, y)
    }

    pub const fn splat(v: f32) -> Self {
        vec2(v, v)
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn max_elem(self) -> f32 {
        self.x.max(self.y)
    }
}

impl Add<Vec2> for Pos2 {
    type Output = Pos2;
    fn add(self, v: Vec2) -> Pos2 {
        pos2(self.x + v.x, self.y + v.y)
    }
}

impl AddAssign<Vec2> for Pos2 {
    fn add_assign(&mut self, v: Vec2) {
        *self = *self + v;
    }
}

impl Sub<Vec2> for Pos2 {
    type Output = Pos2;
    fn sub(self, v: Vec2) -> Pos2 {
        pos2(self.x - v.x, self.y - v.y)
    }
}

impl Sub for Pos2 {
    type Output = Vec2;
    fn sub(self, p: Pos2) -> Vec2 {
        vec2(self.x - p.x, self.y - p.y)
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, v: Vec2) -> Vec2 {
        vec2(self.x + v.x, self.y + v.y)
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, v: Vec2) -> Vec2 {
        vec2(self.x - v.x, self.y - v.y)
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        vec2(-self.x, -self.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, k: f32) -> Vec2 {
        vec2(self.x * k, self.y * k)
    }
}

impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, k: f32) -> Vec2 {
        vec2(self.x / k, self.y / k)
    }
}

/// A closed range of one coordinate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rangef {
    pub min: f32,
    pub max: f32,
}

impl Rangef {
    pub const fn new(min: f32, max: f32) -> Self {
        Self { min, max }
    }

    pub fn expand(self, by: f32) -> Self {
        Self::new(self.min - by, self.max + by)
    }
}

impl From<RangeInclusive<f32>> for Rangef {
    fn from(r: RangeInclusive<f32>) -> Self {
        Self::new(*r.start(), *r.end())
    }
}

/// A rectangle from its top-left (`min`) to its bottom-right (`max`) corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Pos2,
    pub max: Pos2,
}

impl Rect {
    pub const ZERO: Self = Self { min: Pos2::ZERO, max: Pos2::ZERO };

    pub const fn from_min_max(min: Pos2, max: Pos2) -> Self {
        Self { min, max }
    }

    pub fn from_min_size(min: Pos2, size: Vec2) -> Self {
        Self { min, max: min + size }
    }

    pub fn from_center_size(center: Pos2, size: Vec2) -> Self {
        Self { min: center - size / 2.0, max: center + size / 2.0 }
    }

    pub fn from_x_y_ranges(x: impl Into<Rangef>, y: impl Into<Rangef>) -> Self {
        let (x, y) = (x.into(), y.into());
        Self { min: pos2(x.min, y.min), max: pos2(x.max, y.max) }
    }

    /// `[left, top, width, height]`.
    pub fn ltwh(self) -> [f32; 4] {
        [self.left(), self.top(), self.width(), self.height()]
    }

    pub fn left(&self) -> f32 {
        self.min.x
    }

    pub fn right(&self) -> f32 {
        self.max.x
    }

    pub fn top(&self) -> f32 {
        self.min.y
    }

    pub fn bottom(&self) -> f32 {
        self.max.y
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    pub fn center(&self) -> Pos2 {
        pos2((self.min.x + self.max.x) / 2.0, (self.min.y + self.max.y) / 2.0)
    }

    pub fn x_range(&self) -> Rangef {
        Rangef::new(self.min.x, self.max.x)
    }

    pub fn y_range(&self) -> Rangef {
        Rangef::new(self.min.y, self.max.y)
    }

    pub fn contains(&self, p: Pos2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    pub fn expand(self, by: f32) -> Self {
        self.expand2(Vec2::splat(by))
    }

    pub fn expand2(self, by: Vec2) -> Self {
        Self { min: self.min - by, max: self.max + by }
    }

    pub fn shrink(self, by: f32) -> Self {
        self.expand(-by)
    }

    pub fn shrink2(self, by: Vec2) -> Self {
        self.expand2(-by)
    }

    pub fn translate(self, by: Vec2) -> Self {
        Self { min: self.min + by, max: self.max + by }
    }

    pub fn intersect(self, other: Rect) -> Self {
        Self {
            min: pos2(self.min.x.max(other.min.x), self.min.y.max(other.min.y)),
            max: pos2(self.max.x.min(other.max.x), self.max.y.min(other.max.y)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_measure_and_move() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(30.0, 40.0));
        assert_eq!((r.left(), r.top(), r.right(), r.bottom()), (10.0, 20.0, 40.0, 60.0));
        assert_eq!(r.center(), pos2(25.0, 40.0));
        assert_eq!(Rect::from_center_size(r.center(), r.size()), r);
        assert!(r.contains(pos2(10.0, 60.0)) && !r.contains(pos2(9.9, 30.0)));
        assert_eq!(r.expand(2.0).width(), 34.0);
        assert_eq!(r.translate(vec2(1.0, -1.0)).min, pos2(11.0, 19.0));
        assert_eq!(Rect::from_x_y_ranges(1.0..=3.0, r.y_range()).height(), 40.0);
        assert_eq!(r.intersect(Rect::from_min_size(pos2(0.0, 0.0), vec2(20.0, 30.0))).ltwh(), [10.0, 20.0, 10.0, 10.0]);
        assert_eq!(pos2(0.0, 0.0).distance(pos2(3.0, 4.0)), 5.0);
    }
}
