//! Points, sizes and rectangles in logical pixels, for the shelf's pure layout (`geometry`,
//! `displays`, `arrange::place`): the few operations the layout and its tests use.

use std::ops::{Add, AddAssign, Div, Mul, Sub};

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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub min: Pos2,
    pub max: Pos2,
}

pub const fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2 { x, y }
}

pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

impl Pos2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Vec2 {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub const fn splat(v: f32) -> Self {
        Self { x: v, y: v }
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

impl Add<Vec2> for Pos2 {
    type Output = Pos2;
    fn add(self, rhs: Vec2) -> Pos2 {
        pos2(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub<Vec2> for Pos2 {
    type Output = Pos2;
    fn sub(self, rhs: Vec2) -> Pos2 {
        pos2(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Sub<Pos2> for Pos2 {
    type Output = Vec2;
    fn sub(self, rhs: Pos2) -> Vec2 {
        vec2(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, rhs: Vec2) -> Vec2 {
        vec2(self.x + rhs.x, self.y + rhs.y)
    }
}

impl AddAssign for Vec2 {
    fn add_assign(&mut self, rhs: Vec2) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, rhs: Vec2) -> Vec2 {
        vec2(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, rhs: f32) -> Vec2 {
        vec2(self.x * rhs, self.y * rhs)
    }
}

impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, rhs: f32) -> Vec2 {
        vec2(self.x / rhs, self.y / rhs)
    }
}

impl Rect {
    pub const NOTHING: Self = Self { min: pos2(f32::INFINITY, f32::INFINITY), max: pos2(f32::NEG_INFINITY, f32::NEG_INFINITY) };

    pub const fn from_min_max(min: Pos2, max: Pos2) -> Self {
        Self { min, max }
    }

    pub const fn from_min_size(min: Pos2, size: Vec2) -> Self {
        Self { min, max: pos2(min.x + size.x, min.y + size.y) }
    }

    pub fn from_center_size(center: Pos2, size: Vec2) -> Self {
        Self::from_min_size(pos2(center.x - size.x / 2.0, center.y - size.y / 2.0), size)
    }

    pub fn left(self) -> f32 {
        self.min.x
    }

    pub fn right(self) -> f32 {
        self.max.x
    }

    pub fn top(self) -> f32 {
        self.min.y
    }

    pub fn bottom(self) -> f32 {
        self.max.y
    }

    pub fn width(self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn size(self) -> Vec2 {
        vec2(self.width(), self.height())
    }

    pub fn center(self) -> Pos2 {
        pos2((self.min.x + self.max.x) / 2.0, (self.min.y + self.max.y) / 2.0)
    }

    pub fn is_positive(self) -> bool {
        self.min.x < self.max.x && self.min.y < self.max.y
    }

    pub fn area(self) -> f32 {
        self.width().max(0.0) * self.height().max(0.0)
    }

    pub fn translate(self, d: Vec2) -> Self {
        Self { min: self.min + d, max: self.max + d }
    }

    pub fn contains(self, p: Pos2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    #[cfg(test)]
    pub fn contains_rect(self, o: Self) -> bool {
        self.min.x <= o.min.x && self.min.y <= o.min.y && self.max.x >= o.max.x && self.max.y >= o.max.y
    }

    pub fn intersects(self, o: Self) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }

    pub fn intersect(self, o: Self) -> Self {
        Self { min: pos2(self.min.x.max(o.min.x), self.min.y.max(o.min.y)), max: pos2(self.max.x.min(o.max.x), self.max.y.min(o.max.y)) }
    }

    pub fn union(self, o: Self) -> Self {
        Self { min: pos2(self.min.x.min(o.min.x), self.min.y.min(o.min.y)), max: pos2(self.max.x.max(o.max.x), self.max.y.max(o.max.y)) }
    }

    pub fn expand(self, by: f32) -> Self {
        self.expand2(vec2(by, by))
    }

    pub fn expand2(self, by: Vec2) -> Self {
        Self { min: pos2(self.min.x - by.x, self.min.y - by.y), max: pos2(self.max.x + by.x, self.max.y + by.y) }
    }

    pub fn shrink(self, by: f32) -> Self {
        self.expand(-by)
    }

    pub fn shrink2(self, by: Vec2) -> Self {
        self.expand2(vec2(-by.x, -by.y))
    }

    /// `[left, top, width, height]`, as glass islands and screen reader items take it.
    pub fn ltwh(self) -> [f32; 4] {
        [self.left(), self.top(), self.width(), self.height()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_grow_meet_and_move() {
        let a = Rect::from_min_size(pos2(0.0, 0.0), vec2(10.0, 10.0));
        let b = Rect::from_center_size(pos2(10.0, 10.0), vec2(4.0, 4.0));
        assert_eq!(a.union(b).max, pos2(12.0, 12.0));
        assert_eq!(a.intersect(b).area(), 4.0);
        assert!(a.expand(2.0).contains_rect(b.translate(vec2(-2.0, -2.0))));
        assert!(!Rect::NOTHING.is_positive());
        assert_eq!(Rect::NOTHING.union(a), a);
        assert_eq!(a.ltwh(), [0.0, 0.0, 10.0, 10.0]);
    }
}
