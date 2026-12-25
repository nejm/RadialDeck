use super::{MenuShape, Point, Rect, WheelLayout, signed_degrees};
use crate::Direction;

/// Eight cards around the center. A group opens a vertical list on its outer side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardsLayout;

impl CardsLayout {
    pub const CENTER_RADIUS: f32 = 20.0;
    const DEAD_ZONE: f32 = 28.0;
    const CARD: (f32, f32) = (156.0, 44.0);
    const LIST_WIDTH: f32 = 172.0;
    const ROW_HEIGHT: f32 = 36.0;
    /// Around the rows, inside the list.
    const LIST_PADDING: f32 = 4.0;
    /// Between a card and its list, and between a list and the other cards.
    const GAP: f32 = 8.0;
    /// The list keeps the pointer this far outside its edges.
    const LIST_MARGIN: f32 = 10.0;
    /// Room for the shadows.
    const EDGE: f32 = 10.0;

    fn card_center(direction: Direction) -> Point {
        let (x, y) = match direction {
            Direction::Up => (0.0, -128.0),
            Direction::UpRight => (160.0, -68.0),
            Direction::Right => (188.0, 0.0),
            Direction::DownRight => (160.0, 68.0),
            Direction::Down => (0.0, 128.0),
            Direction::DownLeft => (-160.0, 68.0),
            Direction::Left => (-188.0, 0.0),
            Direction::UpLeft => (-160.0, -68.0),
        };
        Point { x, y }
    }

    pub fn card(direction: Direction) -> Rect {
        let center = Self::card_center(direction);
        let (width, height) = Self::CARD;
        Rect {
            left: center.x - width / 2.0,
            top: center.y - height / 2.0,
            right: center.x + width / 2.0,
            bottom: center.y + height / 2.0,
        }
    }

    /// The list of a group: above the up card, below the down card, beside all the others.
    pub fn list(group: Direction, count: usize) -> Rect {
        let card = Self::card(group);
        let center = Self::card_center(group);
        let height = count as f32 * Self::ROW_HEIGHT + 2.0 * Self::LIST_PADDING;
        // Beside a diagonal card, stay clear of the left or right card.
        let clear = Self::CARD.1 / 2.0 + Self::GAP;
        let top = match group {
            Direction::Up => card.top - Self::GAP - height,
            Direction::Down => card.bottom + Self::GAP,
            Direction::Left | Direction::Right => center.y - height / 2.0,
            Direction::UpLeft | Direction::UpRight => {
                (center.y - height / 2.0).min(-clear - height)
            }
            Direction::DownLeft | Direction::DownRight => (center.y - height / 2.0).max(clear),
        };
        let left = match group {
            Direction::Up | Direction::Down => -Self::LIST_WIDTH / 2.0,
            Direction::UpRight | Direction::Right | Direction::DownRight => card.right + Self::GAP,
            Direction::UpLeft | Direction::Left | Direction::DownLeft => {
                card.left - Self::GAP - Self::LIST_WIDTH
            }
        };
        Rect {
            left,
            top,
            right: left + Self::LIST_WIDTH,
            bottom: top + height,
        }
    }

    pub fn row(group: Direction, count: usize, index: usize) -> Rect {
        let list = Self::list(group, count);
        let top = list.top + Self::LIST_PADDING + index as f32 * Self::ROW_HEIGHT;
        Rect {
            left: list.left + Self::LIST_PADDING,
            top,
            right: list.right - Self::LIST_PADDING,
            bottom: top + Self::ROW_HEIGHT,
        }
    }
}

impl WheelLayout for CardsLayout {
    /// The nearest card by angle.
    fn main_at(&self, at: Point) -> Option<Direction> {
        if at.radius() <= Self::DEAD_ZONE {
            return None;
        }
        let distance = |direction: &Direction| {
            signed_degrees(at.degrees() - Self::card_center(*direction).degrees()).abs()
        };
        Direction::ALL
            .into_iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    fn submenu_at(&self, group: Direction, count: usize, at: Point) -> Option<usize> {
        let list = Self::list(group, count);
        let margin = Self::LIST_MARGIN;
        let is_inside = (list.left - margin..=list.right + margin).contains(&at.x)
            && (list.top - margin..=list.bottom + margin).contains(&at.y);
        if count == 0 || !is_inside {
            return None;
        }
        let row = (at.y - list.top - Self::LIST_PADDING) / Self::ROW_HEIGHT;
        Some((row.max(0.0) as usize).min(count - 1))
    }

    fn bounds(&self, menu: &MenuShape) -> Rect {
        let cards = Direction::ALL.into_iter().map(Self::card);
        let lists = Direction::ALL.into_iter().filter_map(|direction| {
            let count = menu.group(direction).filter(|&count| count > 0)?;
            Some(Self::list(direction, count))
        });
        let all = cards.chain(lists).fold(Rect::default(), |a, b| Rect {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        });
        Rect {
            left: all.left - Self::EDGE,
            top: all.top - Self::EDGE,
            right: all.right + Self::EDGE,
            bottom: all.bottom + Self::EDGE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interaction::{Selection, Target, Wheel};
    use crate::layout::Slot;

    fn middle(area: Rect) -> Point {
        Point {
            x: f32::midpoint(area.left, area.right),
            y: f32::midpoint(area.top, area.bottom),
        }
    }

    fn overlap(a: Rect, b: Rect) -> bool {
        a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
    }

    #[test]
    fn nearest_card_by_angle() {
        let at = |degrees, radius| CardsLayout.main_at(Point::from_polar(degrees, radius));
        for direction in Direction::ALL {
            let card = CardsLayout::card_center(direction);
            assert_eq!(CardsLayout.main_at(card), Some(direction));
            assert_eq!(at(card.degrees(), 27.5), None);
            assert_eq!(at(card.degrees(), 28.5), Some(direction));
            assert_eq!(at(card.degrees(), 2000.0), Some(direction));
        }
        // Diagonal cards sit at 23 degrees, so sectors are not even.
        assert_eq!(at(11.0, 100.0), Some(Direction::Right));
        assert_eq!(at(12.0, 100.0), Some(Direction::DownRight));
        assert_eq!(at(56.0, 100.0), Some(Direction::DownRight));
        assert_eq!(at(57.0, 100.0), Some(Direction::Down));
        assert_eq!(at(180.0, 100.0), Some(Direction::Left));
        assert_eq!(at(-169.0, 100.0), Some(Direction::Left));
        assert_eq!(at(-168.0, 100.0), Some(Direction::UpLeft));
    }

    #[test]
    fn lists_open_outward() {
        for count in 1..=8 {
            let list = |group| CardsLayout::list(group, count);
            assert_eq!(list(Direction::Up).bottom, -158.0);
            assert_eq!(list(Direction::Down).top, 158.0);
            assert_eq!(list(Direction::Right).left, 274.0);
            assert_eq!(list(Direction::Left).right, -274.0);
            assert_eq!(list(Direction::UpRight).left, 246.0);
            assert_eq!(list(Direction::DownLeft).right, -246.0);
        }
    }

    #[test]
    fn lists_never_cover_a_card() {
        for group in Direction::ALL {
            for count in 1..=8 {
                let list = CardsLayout::list(group, count);
                for card in Direction::ALL {
                    assert!(
                        !overlap(list, CardsLayout::card(card)),
                        "{group:?} with {count} items covers {card:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn rows_on_every_side() {
        for group in Direction::ALL {
            for count in 1..=8 {
                for index in 0..count {
                    let row = CardsLayout::row(group, count, index);
                    let x = middle(row).x;
                    for y in [row.top + 0.1, middle(row).y, row.bottom - 0.1] {
                        let hit = CardsLayout.submenu_at(group, count, Point { x, y });
                        assert_eq!(hit, Some(index), "{group:?} {count}");
                    }
                }
            }
        }
    }

    #[test]
    fn list_margin_on_every_side() {
        for group in [
            Direction::Up,
            Direction::Right,
            Direction::Down,
            Direction::Left,
        ] {
            let list = CardsLayout::list(group, 3);
            let Point { x, y } = middle(list);
            let hit = |x, y| CardsLayout.submenu_at(group, 3, Point { x, y });
            assert_eq!(hit(x, list.top - 9.9), Some(0));
            assert_eq!(hit(x, list.bottom + 9.9), Some(2));
            assert_eq!(hit(list.left - 9.9, y), Some(1));
            assert_eq!(hit(list.right + 9.9, y), Some(1));
            assert_eq!(hit(x, list.top - 10.1), None);
            assert_eq!(hit(x, list.bottom + 10.1), None);
            assert_eq!(hit(list.left - 10.1, y), None);
            assert_eq!(hit(list.right + 10.1, y), None);
            assert_eq!(CardsLayout.submenu_at(group, 0, Point { x, y }), None);
        }
    }

    #[test]
    fn bounds_hold_everything() {
        let mut slots = [Slot::Action; 8];
        let small = CardsLayout.bounds(&MenuShape::new(slots));
        assert_eq!((small.right, small.bottom), (276.0, 160.0));
        slots[Direction::Up.index()] = Slot::Group(8);
        slots[Direction::Left.index()] = Slot::Group(2);
        let bounds = CardsLayout.bounds(&MenuShape::new(slots));
        assert_eq!(bounds.top, CardsLayout::list(Direction::Up, 8).top - 10.0);
        assert_eq!(bounds.left, -456.0);
        assert_eq!((bounds.right, bounds.bottom), (276.0, 160.0));
    }

    #[test]
    fn select_through_the_wheel() {
        for group in Direction::ALL {
            let mut slots = [Slot::Action; 8];
            slots[group.index()] = Slot::Group(8);
            let mut wheel = Wheel::new(CardsLayout, MenuShape::new(slots));
            wheel.pointer_moved(CardsLayout::card_center(group));
            assert_eq!(wheel.selection(), Selection::Main(group));
            // Every row stays reachable, although most are nearer to another card by angle.
            for index in [0, 7, 3] {
                wheel.pointer_moved(middle(CardsLayout::row(group, 8, index)));
                assert_eq!(wheel.selection(), Selection::Submenu(group, index));
            }
            let row = middle(CardsLayout::row(group, 8, 5));
            assert_eq!(wheel.commit(row), Some(Target::Submenu(group, 5)));
        }
    }
}
