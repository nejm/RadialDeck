use super::{MenuShape, Point, Rect, WheelLayout, signed_degrees};
use crate::Direction;

/// Two rings: 8 directions, and a fan of submenu items centered on its group's angle.
/// Shared by the Segments and Glass themes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadialLayout {
    pub dead_zone: f32,
    /// From this radius on, a group's submenu takes the pointer.
    pub submenu_start: f32,
    /// Farthest radius drawn, without and with submenus.
    pub main_extent: f32,
    pub submenu_extent: f32,
}

impl RadialLayout {
    /// Angle covered by one submenu item.
    pub const ITEM_DEGREES: f32 = 26.0;
    /// How far past each end of the fan the group stays locked.
    const LOCK_MARGIN_DEGREES: f32 = 10.0;

    pub const SEGMENTS: Self = Self {
        dead_zone: 64.0,
        submenu_start: 172.0,
        main_extent: 170.0,
        submenu_extent: 252.0,
    };

    /// 48 px circles at radius 232, plus room for the label under each one.
    pub const GLASS: Self = Self {
        dead_zone: 50.0,
        submenu_start: 165.0,
        main_extent: 168.0,
        submenu_extent: 284.0,
    };

    /// Center angle of a submenu item. Items run clockwise.
    pub fn item_angle(group: Direction, count: usize, index: usize) -> f32 {
        let from_middle = index as f32 - (count as f32 - 1.0) / 2.0;
        group.angle() + from_middle * Self::ITEM_DEGREES
    }
}

impl WheelLayout for RadialLayout {
    fn main_at(&self, at: Point) -> Option<Direction> {
        (at.radius() > self.dead_zone).then(|| Direction::from_angle(at.degrees()))
    }

    /// Past either end of the fan, but within the lock margin, the end item stays aimed at.
    fn submenu_at(&self, group: Direction, count: usize, at: Point) -> Option<usize> {
        if count == 0 || at.radius() < self.submenu_start {
            return None;
        }
        let fan = count as f32 * Self::ITEM_DEGREES;
        let from_middle = signed_degrees(at.degrees() - group.angle());
        if from_middle.abs() > fan / 2.0 + Self::LOCK_MARGIN_DEGREES {
            return None;
        }
        let index = ((from_middle + fan / 2.0) / Self::ITEM_DEGREES).floor();
        Some((index.max(0.0) as usize).min(count - 1))
    }

    fn bounds(&self, menu: &MenuShape) -> Rect {
        let has_submenu = Direction::ALL
            .into_iter()
            .any(|direction| menu.group(direction).is_some_and(|count| count > 0));
        let extent = if has_submenu {
            self.submenu_extent
        } else {
            self.main_extent
        };
        Rect {
            left: -extent,
            top: -extent,
            right: extent,
            bottom: extent,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Slot;

    const LAYOUTS: [RadialLayout; 2] = [RadialLayout::SEGMENTS, RadialLayout::GLASS];

    #[test]
    fn main_ring() {
        for layout in LAYOUTS {
            assert_eq!(layout.main_at(Point { x: 0.0, y: 0.0 }), None);
            for direction in Direction::ALL {
                let at = |radius| layout.main_at(Point::from_polar(direction.angle(), radius));
                assert_eq!(at(layout.dead_zone - 0.5), None);
                assert_eq!(at(layout.dead_zone + 0.5), Some(direction));
                assert_eq!(at(3000.0), Some(direction));
            }
        }
    }

    #[test]
    fn every_submenu_item_is_reachable() {
        for layout in LAYOUTS {
            for group in Direction::ALL {
                for count in 1..=8 {
                    for index in 0..count {
                        let angle = RadialLayout::item_angle(group, count, index);
                        for offset in [-12.9, 0.0, 12.9] {
                            let at = Point::from_polar(angle + offset, 210.0);
                            assert_eq!(layout.submenu_at(group, count, at), Some(index));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn submenu_edges() {
        let layout = RadialLayout::SEGMENTS;
        for group in Direction::ALL {
            for count in [1, 4, 8] {
                let half = count as f32 * 13.0;
                let at = |offset: f32, radius| {
                    let at = Point::from_polar(group.angle() + offset, radius);
                    layout.submenu_at(group, count, at)
                };
                assert_eq!(at(0.0, 171.5), None);
                assert!(at(0.0, 172.5).is_some());
                assert_eq!(at(-half - 9.9, 210.0), Some(0));
                assert_eq!(at(half + 9.9, 210.0), Some(count - 1));
                assert_eq!(at(-half - 10.1, 210.0), None);
                assert_eq!(at(half + 10.1, 210.0), None);
            }
        }
        let up = Point { x: 0.0, y: -210.0 };
        assert_eq!(layout.submenu_at(Direction::Up, 0, up), None);
    }

    #[test]
    fn bounds_depend_on_submenus() {
        let layout = RadialLayout::SEGMENTS;
        let with_right = |slot| {
            let mut slots = [Slot::Action; 8];
            slots[Direction::Right.index()] = slot;
            layout.bounds(&MenuShape::new(slots)).right
        };
        assert_eq!(with_right(Slot::Action), 170.0);
        assert_eq!(with_right(Slot::Group(0)), 170.0);
        assert_eq!(with_right(Slot::Group(3)), 252.0);
    }
}
