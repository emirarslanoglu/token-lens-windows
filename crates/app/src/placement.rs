//! Where the flyout goes. Everything is in physical pixels.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The top left corner of a window of this size: centered on the tray icon,
/// inside the work area and `margin` away from its edges. The flyout stays at
/// the bottom, or at the top if the taskbar is there.
pub fn beside_icon(icon: Option<Area>, work: Area, size: (i32, i32), margin: i32) -> (i32, i32) {
    let fit = |wanted: i32, low: i32, high: i32| wanted.clamp(low, high.max(low));
    let last_x = work.right - size.0 - margin;
    let last_y = work.bottom - size.1 - margin;

    let x = icon.map_or(last_x, |icon| (icon.left + icon.right - size.0) / 2);
    let taskbar_on_top = icon.is_some_and(|icon| icon.bottom <= work.top);
    let y = if taskbar_on_top {
        work.top + margin
    } else {
        last_y
    };

    (fit(x, work.left + margin, last_x), fit(y, work.top, last_y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: Area = area(0, 0, 1920, 1032);

    const fn area(left: i32, top: i32, right: i32, bottom: i32) -> Area {
        Area {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn centers_on_the_icon() {
        let icon = area(1400, 1040, 1424, 1072);
        assert_eq!(beside_icon(Some(icon), WORK, (360, 420), 12), (1232, 600));
    }

    #[test]
    fn stays_inside_at_the_right_edge() {
        let icon = area(1880, 1040, 1904, 1072);
        assert_eq!(beside_icon(Some(icon), WORK, (360, 420), 12), (1548, 600));
    }

    #[test]
    fn goes_to_the_corner_without_an_icon() {
        assert_eq!(beside_icon(None, WORK, (360, 420), 12), (1548, 600));
    }

    #[test]
    fn opens_below_a_taskbar_at_the_top() {
        let icon = area(1400, 8, 1424, 40);
        let work = area(0, 48, 1920, 1080);
        assert_eq!(beside_icon(Some(icon), work, (360, 420), 12), (1232, 60));
    }

    #[test]
    fn works_left_of_the_main_monitor() {
        let icon = area(-400, 1040, -376, 1072);
        let work = area(-1920, 0, 0, 1032);
        assert_eq!(beside_icon(Some(icon), work, (360, 420), 12), (-568, 600));
    }

    #[test]
    fn a_screen_that_is_too_small_shows_the_top() {
        assert_eq!(
            beside_icon(None, area(0, 0, 300, 300), (360, 420), 12),
            (12, 0)
        );
    }
}
