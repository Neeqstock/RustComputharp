use crate::keyboard::KeyPressState;

/// Distinguishes the extended numpad Enter key from the main Return key.
pub const NUMPAD_ENTER: u16 = 0x10D;

/// One coherent touchpad frame. Coordinates are normalized to 0..=1;
/// positive Y runs from the top to the bottom of the surface.
#[derive(Debug, Clone, PartialEq)]
pub struct TouchpadFrame {
    pub position: Option<(f64, f64)>,
    /// Every live non-palm contact, independent of the single musical contact.
    pub contacts: Vec<(f64, f64)>,
    /// Stable tracking IDs aligned with `contacts`; empty for unidentified legacy input.
    pub contact_ids: Vec<u64>,
    pub at: std::time::Duration,
}

pub fn multitouch_pair(contacts: &[(f64, f64)]) -> Option<[(f64, f64); 2]> {
    let [first, second] = contacts else { return None };
    Some([*first, *second])
}

/// Boundary of the contacts in geometric order, excluding duplicate/interior points.
pub fn multitouch_hull(contacts: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut points = contacts.to_vec();
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let append = |hull: &mut Vec<(f64, f64)>, point: (f64, f64)| {
        while hull.len() >= 2 {
            let a = hull[hull.len() - 2];
            let b = hull[hull.len() - 1];
            if (b.0 - a.0) * (point.1 - a.1) - (b.1 - a.1) * (point.0 - a.0) > 0.0 {
                break;
            }
            hull.pop();
        }
        hull.push(point);
    };
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for &point in &points { append(&mut lower, point); }
    for &point in points.iter().rev() { append(&mut upper, point); }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

pub fn multitouch_area(hull: &[(f64, f64)]) -> f64 {
    hull.iter().zip(hull.iter().cycle().skip(1))
        .map(|(&(x1, y1), &(x2, y2))| x1 * y2 - x2 * y1)
        .sum::<f64>().abs() / 2.0
}

/// A raw key event from a physical keyboard.
/// The device_name is used to discriminate between multiple keyboards.
#[derive(Debug, Clone)]
pub struct RawKeyEvent {
    pub device_name: String,
    pub key_code: u16,
    pub state: KeyPressState,
}

/// Trait for raw keyboard input sources.
/// Implemented per-OS: Windows (Raw Input API), Linux (evdev), macOS (IOKit).
/// Core depends only on this trait — no OS-specific code.
pub trait KeyboardSource: Send + 'static {
    /// Poll for new raw key events. Returns all pending events.
    fn poll_events(&mut self) -> Vec<RawKeyEvent>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convex_area_ignores_contact_order_interior_points_duplicates_and_collinearity() {
        let contacts = [(0.0, 0.0), (1.0, 1.0), (1.0, 0.0), (0.0, 1.0), (0.5, 0.5), (0.0, 0.0)];
        let hull = multitouch_hull(&contacts);
        assert_eq!(hull, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        assert_eq!(multitouch_area(&hull), 1.0);
        assert_eq!(multitouch_area(&multitouch_hull(&[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)])), 0.5);
        assert_eq!(multitouch_area(&multitouch_hull(&[(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)])), 0.0);
        assert_eq!(multitouch_area(&multitouch_hull(&[(0.3, 0.4); 3])), 0.0);
    }
}
