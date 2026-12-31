use glide_core::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Monitor {
    fn contains(self, p: Point) -> bool {
        (self.left..self.right).contains(&p.x) && (self.top..self.bottom).contains(&p.y)
    }

    pub fn near_corner(self, p: Point) -> bool {
        self.contains(p)
            && p.x.abs_diff(self.left).min(p.x.abs_diff(self.right - 1)) <= 12
            && p.y.abs_diff(self.top).min(p.y.abs_diff(self.bottom - 1)) <= 12
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MonitorTransition {
    pub from: usize,
    pub to: usize,
    pub boundary_distance: f64,
    pub heading_deg: f64,
    pub expected_px: f64,
    pub speed: f64,
}

pub(crate) fn geometry(
    displays: &[Monitor],
    origin: Point,
    target: Point,
) -> (Option<MonitorTransition>, bool) {
    let Some(to) = displays.iter().position(|screen| screen.contains(target)) else {
        return (None, false);
    };
    let corner = displays[to].near_corner(target);
    let Some(from) = displays.iter().position(|screen| screen.contains(origin)) else {
        return (None, corner);
    };
    if from == to {
        return (None, corner);
    }
    let screen = displays[from];
    let dx = f64::from(target.x) - f64::from(origin.x);
    let dy = f64::from(target.y) - f64::from(origin.y);
    let exit = |start, delta, lower, upper| {
        if delta == 0.0 {
            f64::INFINITY
        } else {
            (f64::from(if delta > 0.0 { upper } else { lower }) - f64::from(start)) / delta
        }
    };
    let fraction = exit(origin.x, dx, screen.left, screen.right).min(exit(
        origin.y,
        dy,
        screen.top,
        screen.bottom,
    ));
    (
        Some(MonitorTransition {
            from,
            to,
            boundary_distance: fraction * dx.hypot(dy),
            heading_deg: dy.atan2(dx).to_degrees(),
            expected_px: 0.,
            speed: 0.,
        }),
        corner,
    )
}
