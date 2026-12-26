//! Rectangle-based occlusion in desktop coordinates, independent of native APIs.
use crate::{FocusVisibility, geometry::Rect};

#[derive(Clone, Copy)]
struct Bounds {
    left: i64,
    top: i64,
    right: i64,
    bottom: i64,
}

impl Bounds {
    fn from_rect(r: Rect) -> Self {
        Self {
            left: r.x.into(),
            top: r.y.into(),
            right: i64::from(r.x) + i64::from(r.width),
            bottom: i64::from(r.y) + i64::from(r.height),
        }
    }

    fn intersection(self, other: Self) -> Option<Self> {
        let r = Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }

    fn area(self) -> i128 {
        i128::from(self.right - self.left) * i128::from(self.bottom - self.top)
    }

    fn subtract(self, cover: Self, output: &mut Vec<Self>) {
        let Some(hit) = self.intersection(cover) else {
            output.push(self);
            return;
        };
        for r in [
            Self {
                bottom: hit.top,
                ..self
            },
            Self {
                top: hit.bottom,
                ..self
            },
            Self {
                top: hit.top,
                bottom: hit.bottom,
                right: hit.left,
                ..self
            },
            Self {
                top: hit.top,
                bottom: hit.bottom,
                left: hit.right,
                ..self
            },
        ] {
            if r.right > r.left && r.bottom > r.top {
                output.push(r);
            }
        }
    }
}

/// Snapped windows remain navigable even when covered.
pub(crate) fn focus_eligible(
    window: Rect,
    snapped: bool,
    screens: &[Rect],
    above: &[Rect],
    visibility: FocusVisibility,
) -> bool {
    focus_visible(
        window,
        screens,
        above,
        if snapped {
            FocusVisibility::IncludeHidden
        } else {
            visibility
        },
    )
}

/// Whether a window touches an edge of the work area, or the line along the
/// dock panel, which snaps stop short of.
pub(crate) fn is_snapped(window: Rect, work_area: Option<Rect>) -> bool {
    let gaps = crate::SNAP_GAPS.get();
    is_snapped_with_gaps(window, work_area, gaps)
        || work_area
            .zip(crate::SNAP_PANEL.get())
            .is_some_and(|(area, (panel, edge))| {
                // The whole line counts, also past the ends of a short panel: a
                // corner shared by several windows is cut back as one.
                let clear = crate::dock::avoid(area, panel, edge, 0);
                let beside = crate::geometry::SnapGaps {
                    outer: crate::dock::snap_gap(gaps.inner),
                    ..gaps
                };
                clear != area && is_snapped_with_gaps(window, Some(clear), beside)
            })
}

/// A window as focus navigation sees it, to tell snapped ones from floating ones.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    pub rect: Rect,
    /// None for windows that can't be snapped, such as panels and utilities.
    pub work_area: Option<Rect>,
    /// A centered-group member stays a middle window: nothing is snapped to it.
    pub middle: bool,
}

/// Which windows are snapped. Use live positions so native OS snaps and resized
/// tiles qualify without stale history. Besides those at an edge, this finds the
/// ones that only touch others in a corner they share: at least two sides sit one
/// gap from a snapped window, or on a middle line of the work area. One side
/// alone could be a floating window that happens to line up.
pub(crate) fn snapped(windows: &[Placed]) -> Vec<bool> {
    let mut found: Vec<bool> = windows
        .iter()
        .map(|w| is_snapped(w.rect, w.work_area))
        .collect();
    let inner = i64::from(crate::SNAP_GAPS.get().inner);
    let near = |distance: i64, gap: i64| (distance - gap).abs() <= 2;
    // Windows found in one round can hold up others in the next.
    loop {
        let joined: Vec<usize> = (0..windows.len())
            .filter(|&i| {
                let w = windows[i];
                let Some(area) = w.work_area else {
                    return false;
                };
                if found[i] || w.middle || w.rect.width <= 0 || w.rect.height <= 0 {
                    return false;
                }
                let (r, a) = (Bounds::from_rect(w.rect), Bounds::from_rect(area));
                let (x, y) = ((a.left + a.right) / 2, (a.top + a.bottom) / 2);
                // Left, top, right, bottom.
                let mut held = [
                    near(r.left - x, inner),
                    near(r.top - y, inner),
                    near(x - r.right, inner),
                    near(y - r.bottom, inner),
                ];
                for (j, other) in windows.iter().enumerate() {
                    if !found[j] || other.middle || other.work_area != w.work_area {
                        continue;
                    }
                    let o = Bounds::from_rect(other.rect);
                    let across = r.top < o.bottom && o.top < r.bottom;
                    let down = r.left < o.right && o.left < r.right;
                    held[0] |= across && near(r.left - o.right, 2 * inner);
                    held[1] |= down && near(r.top - o.bottom, 2 * inner);
                    held[2] |= across && near(o.left - r.right, 2 * inner);
                    held[3] |= down && near(o.top - r.bottom, 2 * inner);
                }
                held.into_iter().filter(|&side| side).count() >= 2
            })
            .collect();
        if joined.is_empty() {
            return found;
        }
        for i in joined {
            found[i] = true;
        }
    }
}

pub(crate) fn is_snapped_with_gaps(
    window: Rect,
    work_area: Option<Rect>,
    gaps: crate::geometry::SnapGaps,
) -> bool {
    work_area.is_some_and(|area| {
        if window.width <= 0 || window.height <= 0 || area.width <= 0 || area.height <= 0 {
            return false;
        }
        let w = Bounds::from_rect(window);
        let a = Bounds::from_rect(area);
        let contained = w.left >= a.left - 2
            && w.top >= a.top - 2
            && w.right <= a.right + 2
            && w.bottom <= a.bottom + 2;
        contained
            && [
                (w.left - a.left),
                (w.top - a.top),
                (a.right - w.right),
                (a.bottom - w.bottom),
            ]
            .into_iter()
            .any(|distance| distance.abs() <= 2 || (distance - i64::from(gaps.outer)).abs() <= 2)
    })
}

fn focus_visible(
    window: Rect,
    screens: &[Rect],
    above: &[Rect],
    visibility: FocusVisibility,
) -> bool {
    if window.width <= 0 || window.height <= 0 {
        return false;
    }
    if matches!(
        visibility,
        FocusVisibility::IncludeHidden | FocusVisibility::Hold
    ) {
        return true;
    }
    let window = Bounds::from_rect(window);
    let mut offscreen = vec![window];
    let mut visible = Vec::new();
    // Subtract each screen from the remainder to avoid counting mirrored displays twice.
    for &screen in screens {
        let screen = Bounds::from_rect(screen);
        let mut remaining = Vec::new();
        for piece in offscreen {
            if let Some(hit) = piece.intersection(screen) {
                visible.push(hit);
            }
            piece.subtract(screen, &mut remaining);
        }
        offscreen = remaining;
    }
    // Each subtraction leaves disjoint pieces, so overlapping covers count only once.
    for &cover in above {
        let mut remaining = Vec::new();
        for piece in visible {
            piece.subtract(Bounds::from_rect(cover), &mut remaining);
        }
        visible = remaining;
    }
    let visible_area = visible.iter().map(|r| r.area()).sum::<i128>();
    match visibility {
        FocusVisibility::BackgroundOnly => false,
        FocusVisibility::MoreThanPercent(percent) => {
            visible_area * 100 > window.area() * i128::from(percent)
        }
        FocusVisibility::AtLeastHalf => visible_area * 2 >= window.area(),
        FocusVisibility::IncludeHidden | FocusVisibility::Hold => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn r(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    /// Eligibility of a window on its own, with no others to be snapped to.
    fn focus_eligible(
        window: Rect,
        work_area: Option<Rect>,
        screens: &[Rect],
        above: &[Rect],
        visibility: FocusVisibility,
    ) -> bool {
        let snapped = is_snapped(window, work_area);
        super::focus_eligible(window, snapped, screens, above, visibility)
    }
    const WINDOW: Rect = Rect {
        x: 0,
        y: 0,
        width: 100,
        height: 100,
    };

    const AREA: Rect = Rect {
        x: 0,
        y: 0,
        width: 3840,
        height: 2112,
    };

    /// Which of these windows, on one monitor with the default gaps, are snapped.
    fn snapped_on_area(
        panel: Option<(Rect, crate::dock::DockEdge)>,
        windows: &[Rect],
    ) -> Vec<bool> {
        let gaps = crate::SNAP_GAPS.replace(crate::geometry::SnapGaps::default());
        crate::set_snap_panel(panel);
        let placed: Vec<_> = windows
            .iter()
            .map(|&rect| Placed {
                rect,
                work_area: Some(AREA),
                middle: false,
            })
            .collect();
        let found = snapped(&placed);
        crate::set_snap_panel(None);
        crate::set_snap_gaps(gaps);
        found
    }

    #[test]
    fn windows_sharing_a_corner_beside_the_dock_panel_are_all_snapped() {
        use crate::{
            dock::DockEdge,
            geometry::{Action, focus_neighbor},
        };
        // A layout from a real desktop. The panel ends before the third window.
        let panel = Some((r(0, 0, 1104, 216), DockEdge::Top));
        let windows = [
            r(20, 226, 551, 825),
            r(581, 226, 524, 825),
            r(1115, 226, 800, 825),
            r(1925, 20, 1895, 1031),
            r(20, 1061, 1895, 1031),
            r(1925, 1061, 1895, 1031),
            // Floating.
            r(288, 298, 322, 633),
            r(923, 698, 1920, 1056),
        ];
        let found = snapped_on_area(panel, &windows);
        assert_eq!(found, [true, true, true, true, true, true, false, false]);
        let next = |from: usize, action| {
            let to: Vec<usize> = (0..windows.len())
                .filter(|&i| i != from && found[i])
                .collect();
            let rects: Vec<_> = to.iter().map(|&i| windows[i]).collect();
            focus_neighbor(windows[from], &rects, action).map(|i| to[i])
        };
        for (from, to) in [(3, 2), (2, 1), (1, 0)] {
            assert_eq!(next(from, Action::FocusLeft), Some(to));
            assert_eq!(next(to, Action::FocusRight), Some(from));
        }
        // The bottom row keeps to itself, though the third window is nearer.
        assert_eq!(next(5, Action::FocusLeft), Some(4));
        assert_eq!(next(4, Action::FocusRight), Some(5));
        // Without the panel, the first still touches the left edge. The others
        // are held up by it and by each other only on their sides.
        assert!(snapped_on_area(None, &windows)[0]);
    }

    #[test]
    fn windows_touching_only_others_in_a_corner_are_snapped() {
        // Left half of the corner, then its right half split in two; the lower
        // one touches no edge of the screen. Mirrored into all four corners.
        let corner = [
            r(20, 20, 935, 1031),
            r(965, 20, 950, 508),
            r(965, 538, 950, 513),
        ];
        let mirror = |rect: Rect, across: bool, down: bool| Rect {
            x: if across {
                AREA.width - rect.x - rect.width
            } else {
                rect.x
            },
            y: if down {
                AREA.height - rect.y - rect.height
            } else {
                rect.y
            },
            ..rect
        };
        for (across, down) in [(false, false), (true, false), (false, true), (true, true)] {
            let windows = corner.map(|rect| mirror(rect, across, down));
            assert_eq!(snapped_on_area(None, &windows), [true; 3]);
        }
        // The corner's own edge moved, and the split with it.
        let resized = [
            r(20, 20, 935, 1231),
            r(965, 20, 750, 508),
            r(965, 538, 750, 713),
            r(20, 1261, 1695, 831),
        ];
        assert_eq!(snapped_on_area(None, &resized), [true; 4]);
        // A row of windows, each held up by the one before.
        let chain = [
            r(20, 20, 3800, 500),
            r(20, 530, 480, 500),
            r(510, 530, 480, 500),
            r(1000, 530, 480, 500),
        ];
        assert_eq!(snapped_on_area(None, &chain), [true; 4]);
    }

    #[test]
    fn floating_windows_near_snapped_ones_stay_floating() {
        let left = r(20, 20, 1895, 2072);
        for floating in [
            // One side in line with the snapped window, or a few pixels off.
            r(1925, 300, 700, 500),
            r(1930, 1066, 700, 500),
            // Over the snapped window, and centered.
            r(400, 300, 700, 500),
            r(960, 528, 1920, 1056),
        ] {
            let found = snapped_on_area(None, &[left, floating]);
            assert_eq!(found, [true, false], "{floating:?}");
        }
        // Neither a centered member nor a utility window holds up another one.
        let gaps = crate::SNAP_GAPS.replace(crate::geometry::SnapGaps::default());
        let window = |rect, work_area, middle| Placed {
            rect,
            work_area,
            middle,
        };
        let lower = window(r(965, 538, 700, 400), Some(AREA), false);
        let above = r(965, 20, 950, 508);
        let beside = r(20, 20, 935, 1031);
        for (work_area, middle, expected) in [
            (Some(AREA), false, true),
            (Some(AREA), true, false),
            (None, false, false),
        ] {
            let others = [above, beside].map(|rect| window(rect, work_area, middle));
            let found = snapped(&[lower, others[0], others[1]]);
            assert_eq!(found[0], expected, "{work_area:?} {middle}");
        }
        crate::set_snap_gaps(gaps);
    }

    #[test]
    fn background_only_excludes_even_fully_visible_middle_windows() {
        use crate::geometry::Action;
        let area = r(0, 0, 1600, 1000);
        assert!(!focus_eligible(
            Action::Center.target(area, area),
            Some(area),
            &[area],
            &[],
            FocusVisibility::BackgroundOnly
        ));
        assert!(focus_eligible(
            Action::Left.target(area, area),
            Some(area),
            &[area],
            &[area],
            FocusVisibility::BackgroundOnly
        ));
    }

    #[test]
    fn taps_use_configured_threshold_and_holds_reach_covered_middle_windows() {
        use crate::geometry::{Action, focus_neighbor};
        let area = r(0, 0, 1000, 1000);
        let middle = Action::Center.target(area, area);
        let left = Action::Left.target(area, area);
        let right = Action::Right.target(area, area);
        for percent in [0, 10, 25, 50, 99] {
            // At the boundary the middle window is excluded; one pixel more qualifies.
            for visible_width in [
                middle.width * percent as i32 / 100,
                middle.width * percent as i32 / 100 + 1,
            ] {
                let cover = r(
                    middle.x + visible_width,
                    middle.y,
                    middle.width - visible_width,
                    middle.height,
                );
                let eligible = focus_eligible(
                    middle,
                    Some(area),
                    &[area],
                    &[cover],
                    FocusVisibility::MoreThanPercent(percent),
                );
                assert_eq!(
                    eligible,
                    visible_width * 100 > middle.width * percent as i32
                );
                for (source, action, edge) in [
                    (left, Action::FocusRight, right),
                    (right, Action::FocusLeft, left),
                ] {
                    let candidates: Vec<_> = [middle, edge]
                        .into_iter()
                        .filter(|rect| {
                            focus_eligible(
                                *rect,
                                Some(area),
                                &[area],
                                &[cover],
                                FocusVisibility::MoreThanPercent(percent),
                            )
                        })
                        .collect();
                    let target = candidates[focus_neighbor(source, &candidates, action).unwrap()];
                    assert_eq!(target, if eligible { middle } else { edge });
                }
            }
            assert!(!focus_eligible(
                middle,
                Some(area),
                &[area],
                &[area],
                FocusVisibility::MoreThanPercent(percent)
            ));
            assert!(focus_eligible(
                middle,
                Some(area),
                &[area],
                &[area],
                FocusVisibility::IncludeHidden
            ));
        }
        assert!(!focus_eligible(
            middle,
            Some(area),
            &[],
            &[],
            FocusVisibility::MoreThanPercent(10)
        ));
    }

    #[test]
    fn covered_snaps_remain_eligible_but_middle_windows_require_half_visible() {
        use crate::geometry::Action;
        let area = r(-1600, 40, 1600, 1000);
        for action in Action::POSITIONS {
            let window = action.target(area, area);
            assert_eq!(
                focus_eligible(
                    window,
                    Some(area),
                    &[area],
                    &[area],
                    FocusVisibility::AtLeastHalf
                ),
                action != Action::Center,
                "{action:?}"
            );
        }
        let middle = Action::Center.target(area, area);
        assert!(focus_eligible(
            middle,
            Some(area),
            &[area],
            &[r(middle.x, middle.y, middle.width / 2, middle.height)],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_eligible(
            middle,
            Some(area),
            &[area],
            &[r(middle.x, middle.y, middle.width / 2 + 1, middle.height)],
            FocusVisibility::AtLeastHalf
        ));
        assert!(focus_eligible(
            middle,
            Some(area),
            &[area],
            &[area],
            FocusVisibility::IncludeHidden
        ));
    }

    #[test]
    fn resized_edge_tiles_qualify_until_moved_into_the_middle() {
        let area = r(-1600, 40, 1600, 1000);
        let edge = r(-1600, 140, 333, 400);
        assert!(focus_eligible(
            edge,
            Some(area),
            &[area],
            &[area],
            FocusVisibility::AtLeastHalf
        ));
        assert!(focus_eligible(
            Rect {
                x: edge.x + 2,
                ..edge
            },
            Some(area),
            &[area],
            &[area],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_eligible(
            Rect {
                x: edge.x + 3,
                ..edge
            },
            Some(area),
            &[area],
            &[area],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_eligible(
            Rect {
                x: edge.x - 20,
                ..edge
            },
            Some(area),
            &[area],
            &[area],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_eligible(
            edge,
            None,
            &[area],
            &[area],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_eligible(
            Rect { width: 0, ..edge },
            Some(area),
            &[area],
            &[],
            FocusVisibility::AtLeastHalf
        ));
    }

    #[test]
    fn exact_half_is_included_but_less_is_not() {
        for (covered, expected) in [(0, true), (49, true), (50, true), (51, false), (100, false)] {
            assert_eq!(
                focus_visible(
                    WINDOW,
                    &[WINDOW],
                    &[r(0, 0, covered, 100)],
                    FocusVisibility::AtLeastHalf
                ),
                expected
            );
        }
    }

    #[test]
    fn overlapping_covers_are_not_counted_twice() {
        let covers = [r(0, 0, 30, 100), r(20, 0, 30, 100)];
        assert!(focus_visible(
            WINDOW,
            &[WINDOW],
            &covers,
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_visible(
            WINDOW,
            &[WINDOW],
            &[covers[0], r(30, 0, 21, 100)],
            FocusVisibility::AtLeastHalf
        ));
    }

    #[test]
    fn offscreen_area_and_monitor_gaps_are_not_visible() {
        assert!(focus_visible(
            WINDOW,
            &[r(0, 0, 50, 100)],
            &[],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_visible(
            WINDOW,
            &[r(0, 0, 49, 100)],
            &[],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_visible(
            WINDOW,
            &[r(0, 0, 25, 100), r(75, 0, 25, 100)],
            &[r(0, 0, 1, 100)],
            FocusVisibility::AtLeastHalf
        ));
        assert!(!focus_visible(
            WINDOW,
            &[r(0, 0, 40, 100); 2],
            &[],
            FocusVisibility::AtLeastHalf
        ));
        assert!(focus_visible(
            r(-100, -100, 200, 100),
            &[r(-100, -100, 100, 100), r(0, -100, 100, 100)],
            &[],
            FocusVisibility::AtLeastHalf
        ));
    }

    #[test]
    fn toggle_bypasses_occlusion_and_offscreen_filter() {
        assert!(focus_visible(
            WINDOW,
            &[WINDOW],
            &[WINDOW],
            FocusVisibility::IncludeHidden
        ));
        assert!(focus_visible(
            WINDOW,
            &[],
            &[],
            FocusVisibility::IncludeHidden
        ));
        assert!(!focus_visible(
            r(0, 0, 0, 100),
            &[WINDOW],
            &[],
            FocusVisibility::IncludeHidden
        ));
    }
}
