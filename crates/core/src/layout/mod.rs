//! Where things are, in device-independent pixels from the wheel's center (y points down).

mod cards;
mod radial;
mod sector;

pub use cards::CardsLayout;
pub use radial::RadialLayout;
pub use sector::Sector;

use crate::Direction;
use crate::config::{Content, Menu};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn from_polar(degrees: f32, radius: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self {
            x: cos * radius,
            y: sin * radius,
        }
    }

    pub fn radius(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn degrees(self) -> f32 {
        self.y.atan2(self.x).to_degrees()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// What a direction holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Slot {
    #[default]
    Empty,
    Action,
    /// A group and its number of items.
    Group(usize),
}

/// The part of the menu that layout and interaction need.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MenuShape([Slot; 8]);

impl MenuShape {
    pub fn new(slots: [Slot; 8]) -> Self {
        Self(slots)
    }

    pub fn slot(&self, direction: Direction) -> Slot {
        self.0[direction.index()]
    }

    /// Size of the group in a direction, if it holds one.
    pub fn group(&self, direction: Direction) -> Option<usize> {
        match self.slot(direction) {
            Slot::Group(count) => Some(count),
            _ => None,
        }
    }
}

impl From<&Menu> for MenuShape {
    fn from(menu: &Menu) -> Self {
        Self(Direction::ALL.map(
            |direction| match menu.get(direction).map(|entry| &entry.content) {
                None => Slot::Empty,
                Some(Content::Action(_)) => Slot::Action,
                Some(Content::Group(items)) => Slot::Group(items.len()),
            },
        ))
    }
}

/// Brings an angle into -180..180.
fn signed_degrees(degrees: f32) -> f32 {
    (degrees + 180.0).rem_euclid(360.0) - 180.0
}

pub trait WheelLayout {
    /// The direction aimed at, or `None` in the center dead zone.
    fn main_at(&self, at: Point) -> Option<Direction>;

    /// The item aimed at in a group's submenu, or `None` when the pointer is not in it.
    fn submenu_at(&self, group: Direction, count: usize, at: Point) -> Option<usize>;

    /// Area that contains everything this menu can display.
    fn bounds(&self, menu: &MenuShape) -> Rect;
}

impl<L: WheelLayout + ?Sized> WheelLayout for &L {
    fn main_at(&self, at: Point) -> Option<Direction> {
        (**self).main_at(at)
    }

    fn submenu_at(&self, group: Direction, count: usize, at: Point) -> Option<usize> {
        (**self).submenu_at(group, count, at)
    }

    fn bounds(&self, menu: &MenuShape) -> Rect {
        (**self).bounds(menu)
    }
}
