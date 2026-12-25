use super::{Point, signed_degrees};

/// A piece of ring, by its middle angle and its sweep in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sector {
    pub middle: f32,
    pub sweep: f32,
    pub inner: f32,
    pub outer: f32,
}

impl Sector {
    pub fn contains(&self, at: Point) -> bool {
        (self.inner..=self.outer).contains(&at.radius())
            && signed_degrees(at.degrees() - self.middle).abs() <= self.sweep / 2.0
    }

    /// Half the width of the widest box centered on a point, `half_height` tall on each side,
    /// that stays inside the sector. To within one pixel.
    pub fn half_width_at(&self, center: Point, half_height: f32) -> f32 {
        let fits = |half_width: f32| {
            [-1.0, 0.0, 1.0].into_iter().all(|side: f32| {
                [-half_height, 0.0, half_height].into_iter().all(|dy| {
                    self.contains(Point {
                        x: center.x + side * half_width,
                        y: center.y + dy,
                    })
                })
            })
        };
        let mut half_width = 0.0;
        while fits(half_width + 1.0) {
            half_width += 1.0;
        }
        half_width
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Direction;

    #[test]
    fn labels_have_room_in_every_wedge() {
        for direction in Direction::ALL {
            let main = Sector {
                middle: direction.angle(),
                sweep: 45.0,
                inner: 72.0,
                outer: 170.0,
            };
            let mut line = Point::from_polar(main.middle, 121.0);
            line.y += 14.0;
            let width = main.half_width_at(line, 7.0);
            assert!((28.0..60.0).contains(&width), "{direction:?}: {width}");
        }
    }

    #[test]
    fn nothing_fits_outside() {
        let sector = Sector {
            middle: 0.0,
            sweep: 45.0,
            inner: 72.0,
            outer: 170.0,
        };
        assert_eq!(sector.half_width_at(Point { x: 0.0, y: 0.0 }, 5.0), 0.0);
        assert!(!sector.contains(Point { x: -100.0, y: 0.0 }));
    }

    #[test]
    fn contains_across_180_degrees() {
        let sector = Sector {
            middle: 180.0,
            sweep: 45.0,
            inner: 72.0,
            outer: 170.0,
        };
        assert!(sector.contains(Point { x: -100.0, y: 10.0 }));
        assert!(sector.contains(Point {
            x: -100.0,
            y: -10.0
        }));
    }
}
