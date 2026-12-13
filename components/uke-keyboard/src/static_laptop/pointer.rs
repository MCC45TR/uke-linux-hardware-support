#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerPosition {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRectangle {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl ScreenRectangle {
    pub fn intersects(self, other: Self) -> bool {
        let right = |rect: Self| i64::from(rect.x) + i64::from(rect.width);
        let bottom = |rect: Self| i64::from(rect.y) + i64::from(rect.height);
        self.width > 0
            && self.height > 0
            && other.width > 0
            && other.height > 0
            && i64::from(self.x) < right(other)
            && i64::from(other.x) < right(self)
            && i64::from(self.y) < bottom(other)
            && i64::from(other.y) < bottom(self)
    }
}

/// When the pointer crosses to the tablet, find the closest point on an external screen.
pub fn project_pointer(
    point: PointerPosition,
    external: &[ScreenRectangle],
) -> Option<PointerPosition> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return None;
    }
    let mut nearest: Option<(f64, PointerPosition)> = None;
    for screen in external {
        if screen.width == 0 || screen.height == 0 {
            continue;
        }
        let left = f64::from(screen.x);
        let top = f64::from(screen.y);
        let right = left + f64::from(screen.width);
        let bottom = top + f64::from(screen.height);
        if (left..right).contains(&point.x) && (top..bottom).contains(&point.y) {
            return None;
        }
        let target = PointerPosition {
            x: point.x.clamp(left, right - 1.0),
            y: point.y.clamp(top, bottom - 1.0),
        };
        let distance = (target.x - point.x).hypot(target.y - point.y);
        if nearest.is_none_or(|(best, _)| distance < best) {
            nearest = Some((distance, target));
        }
    }
    nearest.map(|(_, target)| target)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXTERNAL: [ScreenRectangle; 2] = [
        ScreenRectangle {
            x: 800,
            y: -200,
            width: 600,
            height: 400,
        },
        ScreenRectangle {
            x: 800,
            y: 200,
            width: 600,
            height: 400,
        },
    ];

    #[test]
    fn clamps_crossing_to_the_nearest_external_output() {
        assert_eq!(
            project_pointer(PointerPosition { x: 790.0, y: 200.3 }, &EXTERNAL),
            Some(PointerPosition { x: 800.0, y: 200.3 })
        );
        assert_eq!(
            project_pointer(
                PointerPosition {
                    x: 790.0,
                    y: -900.0
                },
                &EXTERNAL
            ),
            Some(PointerPosition {
                x: 800.0,
                y: -200.0
            })
        );
    }

    #[test]
    fn preserves_fractional_positions_and_right_edge_pixels_inside_outputs() {
        for x in [800.0, 1000.5, 1399.75] {
            assert_eq!(
                project_pointer(PointerPosition { x, y: 10.5 }, &EXTERNAL),
                None
            );
        }
        assert_eq!(
            project_pointer(
                PointerPosition {
                    x: f64::NAN,
                    y: 10.0
                },
                &EXTERNAL
            ),
            None
        );
        assert_eq!(
            project_pointer(PointerPosition { x: 200.0, y: 10.0 }, &[]),
            None
        );
    }
}
