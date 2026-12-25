use crate::Direction;
use crate::layout::{MenuShape, Point, Slot, WheelLayout};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    /// Center dead zone, or an empty direction.
    #[default]
    None,
    /// An item of the main ring. If it is a group, its submenu is displayed.
    Main(Direction),
    /// A submenu item. The group is locked: only leaving its submenu changes it.
    Submenu(Direction, usize),
}

impl Selection {
    /// The highlighted direction, whose submenu is displayed if it is a group.
    pub fn direction(self) -> Option<Direction> {
        match self {
            Self::None => None,
            Self::Main(direction) | Self::Submenu(direction, _) => Some(direction),
        }
    }
}

/// An action to run, by its place in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Main(Direction),
    Submenu(Direction, usize),
}

/// One open wheel, from opening to closing. Cancelling is dropping it.
pub struct Wheel<L> {
    layout: L,
    menu: MenuShape,
    selection: Selection,
}

impl<L: WheelLayout> Wheel<L> {
    pub fn new(layout: L, menu: MenuShape) -> Self {
        Self {
            layout,
            menu,
            selection: Selection::None,
        }
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    /// Returns whether the selection changed, so the wheel needs a redraw.
    pub fn pointer_moved(&mut self, at: Point) -> bool {
        let selection = self.select(at);
        std::mem::replace(&mut self.selection, selection) != selection
    }

    /// Releases at a point. `None` means close and do nothing.
    pub fn commit(mut self, at: Point) -> Option<Target> {
        self.pointer_moved(at);
        match self.selection {
            Selection::Submenu(group, index) => Some(Target::Submenu(group, index)),
            Selection::Main(direction) if self.menu.slot(direction) == Slot::Action => {
                Some(Target::Main(direction))
            }
            Selection::Main(_) | Selection::None => None,
        }
    }

    fn select(&self, at: Point) -> Selection {
        // The displayed submenu comes first: this is what keeps its group locked while the
        // pointer is over another direction's sector.
        if let Some(selection) = self.selection.direction().and_then(|d| self.submenu(d, at)) {
            return selection;
        }
        match self.layout.main_at(at) {
            Some(direction) if self.menu.slot(direction) != Slot::Empty => self
                .submenu(direction, at)
                .unwrap_or(Selection::Main(direction)),
            _ => Selection::None,
        }
    }

    fn submenu(&self, group: Direction, at: Point) -> Option<Selection> {
        let count = self.menu.group(group)?;
        let index = self.layout.submenu_at(group, count, at)?;
        Some(Selection::Submenu(group, index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::RadialLayout;

    /// `up` is a group of `count`, `right` a group of 2, `downRight` is empty, the rest actions.
    fn wheel(count: usize) -> Wheel<RadialLayout> {
        let mut slots = [Slot::Action; 8];
        slots[Direction::Up.index()] = Slot::Group(count);
        slots[Direction::Right.index()] = Slot::Group(2);
        slots[Direction::DownRight.index()] = Slot::Empty;
        Wheel::new(RadialLayout::SEGMENTS, MenuShape::new(slots))
    }

    const CENTER: Point = Point { x: 0.0, y: 0.0 };

    fn at(degrees: f32, radius: f32) -> Point {
        Point::from_polar(degrees, radius)
    }

    #[test]
    fn main_ring_selection() {
        let mut wheel = wheel(4);
        assert!(!wheel.pointer_moved(CENTER));
        assert!(wheel.pointer_moved(at(-90.0, 100.0)));
        assert_eq!(wheel.selection(), Selection::Main(Direction::Up));
        assert!(
            !wheel.pointer_moved(at(-95.0, 120.0)),
            "no redraw within an item"
        );
        assert!(wheel.pointer_moved(at(180.0, 400.0)));
        assert_eq!(wheel.selection(), Selection::Main(Direction::Left));
        assert!(wheel.pointer_moved(at(45.0, 100.0)));
        assert_eq!(wheel.selection(), Selection::None, "empty direction");
        wheel.pointer_moved(at(180.0, 100.0));
        assert!(wheel.pointer_moved(CENTER));
        assert_eq!(wheel.selection(), Selection::None);
    }

    #[test]
    fn group_locks_and_unlocks() {
        for count in [1, 4, 8] {
            let edge = count as f32 * 13.0 + 10.0;
            for side in [-1.0, 1.0] {
                let mut wheel = wheel(count);
                wheel.pointer_moved(at(-90.0, 100.0));
                wheel.pointer_moved(at(-90.0, 200.0));
                assert!(matches!(
                    wheel.selection(),
                    Selection::Submenu(Direction::Up, _)
                ));

                // Still locked up to the edge, even over other directions.
                let last = if side < 0.0 { 0 } else { count - 1 };
                wheel.pointer_moved(at(-90.0 + side * (edge - 0.5), 200.0));
                assert_eq!(wheel.selection(), Selection::Submenu(Direction::Up, last));

                // Past the edge, whatever is there gets the pointer.
                wheel.pointer_moved(at(-90.0 + side * (edge + 0.5), 200.0));
                assert_ne!(wheel.selection().direction(), Some(Direction::Up));
            }

            // Back inside the main ring: the submenu selection clears.
            let mut wheel = wheel(count);
            wheel.pointer_moved(at(-90.0, 200.0));
            wheel.pointer_moved(at(-90.0, 150.0));
            assert_eq!(wheel.selection(), Selection::Main(Direction::Up));
        }
    }

    #[test]
    fn unlocking_can_lock_the_next_group() {
        let mut wheel = wheel(1);
        wheel.pointer_moved(at(-90.0, 200.0));
        wheel.pointer_moved(at(5.0, 200.0));
        assert_eq!(wheel.selection(), Selection::Submenu(Direction::Right, 1));
    }

    #[test]
    fn main_ring_is_free_under_a_wide_submenu() {
        let mut wheel = wheel(8);
        wheel.pointer_moved(at(-90.0, 200.0));
        wheel.pointer_moved(at(0.0, 200.0));
        assert_eq!(wheel.selection().direction(), Some(Direction::Up));
        wheel.pointer_moved(at(0.0, 100.0));
        assert_eq!(wheel.selection(), Selection::Main(Direction::Right));
    }

    #[test]
    fn commit_targets() {
        let release = |points: &[Point]| {
            let mut wheel = wheel(4);
            let (last, before) = points.split_last().unwrap();
            for &point in before {
                wheel.pointer_moved(point);
            }
            wheel.commit(*last)
        };
        assert_eq!(
            release(&[at(180.0, 100.0)]),
            Some(Target::Main(Direction::Left))
        );
        assert_eq!(release(&[CENTER]), None);
        assert_eq!(release(&[at(180.0, 100.0), CENTER]), None);
        assert_eq!(release(&[at(-90.0, 100.0)]), None, "a group itself");
        assert_eq!(release(&[at(45.0, 100.0)]), None, "an empty direction");
        // A flick: the release is the only position ever seen.
        assert_eq!(
            release(&[at(-90.0 - 39.0, 260.0)]),
            Some(Target::Main(Direction::UpLeft))
        );
        assert_eq!(
            release(&[at(-90.0 - 20.0, 260.0)]),
            Some(Target::Submenu(Direction::Up, 1))
        );
    }

    #[test]
    fn empty_group_never_takes_the_pointer() {
        let mut wheel = wheel(0);
        wheel.pointer_moved(at(-90.0, 300.0));
        assert_eq!(wheel.selection(), Selection::Main(Direction::Up));
        assert_eq!(wheel.commit(at(-90.0, 300.0)), None);
    }
}
