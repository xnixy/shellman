//! Pure 2D geometry shim (`Pos2`, `Vec2`, `Rect`, `Rangef`) for terminal split layout, hit
//! testing, and viewport math without `egui`.

#![allow(dead_code)]

use std::ops::{Add, Div, Mul, Sub};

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
pub struct Rangef {
    pub min: f32,
    pub max: f32,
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
}

impl Add<Vec2> for Pos2 {
    type Output = Pos2;
    fn add(self, rhs: Vec2) -> Self::Output {
        pos2(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub<Vec2> for Pos2 {
    type Output = Pos2;
    fn sub(self, rhs: Vec2) -> Self::Output {
        pos2(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Sub<Pos2> for Pos2 {
    type Output = Vec2;
    fn sub(self, rhs: Pos2) -> Self::Output {
        vec2(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Add<Vec2> for Vec2 {
    type Output = Vec2;
    fn add(self, rhs: Vec2) -> Self::Output {
        vec2(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub<Vec2> for Vec2 {
    type Output = Vec2;
    fn sub(self, rhs: Vec2) -> Self::Output {
        vec2(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, rhs: f32) -> Self::Output {
        vec2(self.x * rhs, self.y * rhs)
    }
}

impl Div<f32> for Vec2 {
    type Output = Vec2;
    fn div(self, rhs: f32) -> Self::Output {
        vec2(self.x / rhs, self.y / rhs)
    }
}

impl Rect {
    pub const NOTHING: Self = Self {
        min: pos2(f32::INFINITY, f32::INFINITY),
        max: pos2(f32::NEG_INFINITY, f32::NEG_INFINITY),
    };

    pub const fn from_min_max(min: Pos2, max: Pos2) -> Self {
        Self { min, max }
    }

    pub fn from_min_size(min: Pos2, size: Vec2) -> Self {
        Self {
            min,
            max: pos2(min.x + size.x, min.y + size.y),
        }
    }

    pub fn from_center_size(center: Pos2, size: Vec2) -> Self {
        let half = vec2(size.x * 0.5, size.y * 0.5);
        Self {
            min: pos2(center.x - half.x, center.y - half.y),
            max: pos2(center.x + half.x, center.y + half.y),
        }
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
        pos2((self.min.x + self.max.x) * 0.5, (self.min.y + self.max.y) * 0.5)
    }

    pub fn x_range(self) -> Rangef {
        Rangef { min: self.min.x, max: self.max.x }
    }

    pub fn y_range(self) -> Rangef {
        Rangef { min: self.min.y, max: self.max.y }
    }

    pub fn contains(self, p: Pos2) -> bool {
        p.x >= self.min.x && p.x <= self.max.x && p.y >= self.min.y && p.y <= self.max.y
    }

    pub fn contains_rect(self, other: Rect) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }

    pub fn shrink(self, margin: f32) -> Self {
        Self {
            min: pos2(self.min.x + margin, self.min.y + margin),
            max: pos2(self.max.x - margin, self.max.y - margin),
        }
    }

    pub fn expand(self, margin: f32) -> Self {
        Self {
            min: pos2(self.min.x - margin, self.min.y - margin),
            max: pos2(self.max.x + margin, self.max.y + margin),
        }
    }

    pub fn split_left_right_at_x(self, x: f32) -> (Self, Self) {
        (
            Self::from_min_max(self.min, pos2(x, self.max.y)),
            Self::from_min_max(pos2(x, self.min.y), self.max),
        )
    }

    pub fn split_top_bottom_at_y(self, y: f32) -> (Self, Self) {
        (
            Self::from_min_max(self.min, pos2(self.max.x, y)),
            Self::from_min_max(pos2(self.min.x, y), self.max),
        )
    }
}
