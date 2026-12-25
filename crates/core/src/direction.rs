/// The 8 fixed directions, clockwise from up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    Up,
    UpRight,
    Right,
    DownRight,
    Down,
    DownLeft,
    Left,
    UpLeft,
}

impl Direction {
    pub const ALL: [Self; 8] = [
        Self::Up,
        Self::UpRight,
        Self::Right,
        Self::DownRight,
        Self::Down,
        Self::DownLeft,
        Self::Left,
        Self::UpLeft,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// The key used in the config file.
    pub fn name(self) -> &'static str {
        [
            "up",
            "upRight",
            "right",
            "downRight",
            "down",
            "downLeft",
            "left",
            "upLeft",
        ][self.index()]
    }

    /// Center angle in degrees: 0 is right, clockwise, up is -90.
    pub fn angle(self) -> f32 {
        self.index() as f32 * 45.0 - 90.0
    }

    /// The 45° sector containing an angle. A boundary belongs to the next sector clockwise.
    pub fn from_angle(degrees: f32) -> Self {
        let sector = ((degrees + 90.0 + 22.5) / 45.0).floor() as i32;
        Self::ALL[sector.rem_euclid(8) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sector_boundary() {
        for direction in Direction::ALL {
            let previous = Direction::ALL[(direction.index() + 7) % 8];
            let next = Direction::ALL[(direction.index() + 1) % 8];
            let (start, end) = (direction.angle() - 22.5, direction.angle() + 22.5);
            for turn in [-360.0, 0.0, 360.0] {
                let at = |degrees: f32| Direction::from_angle(degrees + turn);
                assert_eq!(at(start - 0.1), previous);
                assert_eq!(at(start), direction);
                assert_eq!(at(direction.angle()), direction);
                assert_eq!(at(end - 0.1), direction);
                assert_eq!(at(end), next);
            }
        }
    }

    #[test]
    fn wraps_at_180_degrees() {
        for degrees in [180.0, -180.0, 179.9, -179.9] {
            assert_eq!(Direction::from_angle(degrees), Direction::Left);
        }
        assert_eq!(Direction::from_angle(157.4), Direction::DownLeft);
        assert_eq!(Direction::from_angle(157.5), Direction::Left);
        assert_eq!(Direction::from_angle(-157.6), Direction::Left);
        assert_eq!(Direction::from_angle(-157.5), Direction::UpLeft);
    }
}
