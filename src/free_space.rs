//! Finding the space windows leave free, for tiling and for corner snaps.
use crate::{
    geometry::{Rect, SnapGaps},
    platform::{StackedWindow, dock, dock::DockEdge, is_edge_snapped},
};

/// Window edges this far past their gap still count as touching a corner's side.
const SLACK: i64 = 12;
/// Windows considered per corner; the search grows with the fourth power.
const MAX_WINDOWS: usize = 8;

/// The free part of `corner`, a quarter of the work area `area`, when other
/// windows take up some of it. `windows` come front to back, without the one
/// being snapped. None when nothing is in the corner, or nothing useful is left.
///
/// A window covering the whole corner is background, along with everything
/// behind it: only what is in front of it takes up space. The dock's panel is
/// never free, but the result reaches under it, as an ordinary snap does before
/// it is squeezed.
pub(crate) fn free_corner(
    corner: Rect,
    area: Rect,
    gaps: SnapGaps,
    panel: Option<(Rect, DockEdge)>,
    windows: &[StackedWindow],
    centered: &[u64],
) -> Option<Rect> {
    let clear = |rect: Rect| match panel {
        Some((panel, edge)) => dock::avoid(rect, panel, edge, gaps.inner),
        None => rect,
    };
    let slot = clear(corner);
    // Beside the panel, windows keep the inner gap instead of the outer one.
    let beside_panel = SnapGaps {
        outer: gaps.inner,
        ..gaps
    };
    let mut cells = Vec::new();
    for window in windows {
        let Some((cell, sides)) = cell(window.bounds, slot, area, gaps) else {
            continue;
        };
        if cell == slot {
            break;
        }
        let snapped = is_edge_snapped(window.bounds, area, gaps)
            || panel.is_some() && is_edge_snapped(window.bounds, clear(area), beside_panel);
        // A few pixels over the line is rounding or a slightly wide neighbor.
        let sliver = cell.width * 20 < slot.width || cell.height * 20 < slot.height;
        if sides >= 2 && snapped && !sliver && !centered.contains(&window.handle) {
            cells.push(cell);
        }
        if cells.len() == MAX_WINDOWS {
            break;
        }
    }
    free_region(slot, &cells).map(|free| reach(free, slot, corner))
}

/// The part of `slot` a window holds, gap included, and how many of the slot's
/// sides it reaches.
fn cell(bounds: Rect, slot: Rect, area: Rect, gaps: SnapGaps) -> Option<(Rect, u32)> {
    // One axis: where the window starts and ends in the slot, and how
    // many of the two ends it reaches.
    let axis = |start: i32, size: i32, slot: (i32, i32), area: (i32, i32)| {
        let ends = |(start, size): (i32, i32)| (i64::from(start), i64::from(start + size));
        let ((start, end), (from, to), (first, last)) =
            (ends((start, size)), ends(slot), ends(area));
        let near = |outer: bool| SLACK + i64::from(if outer { gaps.outer } else { gaps.inner });
        let inner = i64::from(gaps.inner);
        let (at_start, at_end) = (
            start - from <= near(from == first),
            to - end <= near(to == last),
        );
        let start = if at_start { from } else { start - inner };
        let end = if at_end { to } else { end + inner };
        (start < end).then_some((
            start as i32,
            (end - start) as i32,
            u32::from(at_start) + u32::from(at_end),
        ))
    };
    if bounds.width <= 0 || bounds.height <= 0 || !dock::intersects(bounds, slot) {
        return None;
    }
    let (x, width, across) = axis(
        bounds.x,
        bounds.width,
        (slot.x, slot.width),
        (area.x, area.width),
    )?;
    let (y, height, down) = axis(
        bounds.y,
        bounds.height,
        (slot.y, slot.height),
        (area.y, area.height),
    )?;
    let cell = Rect {
        x,
        y,
        width,
        height,
    };
    Some((cell, across + down))
}

/// `free` with the sides it shares with `slot` moved out to those of `corner`.
fn reach(free: Rect, slot: Rect, corner: Rect) -> Rect {
    let axis = |free: (i32, i32), slot: (i32, i32), corner: (i32, i32)| {
        let end = |(start, size): (i32, i32)| start + size;
        let start = if free.0 == slot.0 { corner.0 } else { free.0 };
        let to = if end(free) == end(slot) {
            end(corner)
        } else {
            end(free)
        };
        (start, to - start)
    };
    let (x, width) = axis(
        (free.x, free.width),
        (slot.x, slot.width),
        (corner.x, corner.width),
    );
    let (y, height) = axis(
        (free.y, free.height),
        (slot.y, slot.height),
        (corner.y, corner.height),
    );
    Rect {
        x,
        y,
        width,
        height,
    }
}

/// The largest rectangle of `area` that no cell covers, preferring the squarer
/// one on a tie. None means tiles use the whole area: nothing is snapped, or
/// what is left is under a fifth of the area across or down.
pub(crate) fn free_region(area: Rect, cells: &[Rect]) -> Option<Rect> {
    if cells.is_empty() {
        return None;
    }
    let edges = |start: fn(&Rect) -> i32, size: fn(&Rect) -> i32| {
        let mut edges: Vec<i64> = std::iter::once(&area)
            .chain(cells)
            .flat_map(|r| {
                [
                    i64::from(start(r)),
                    i64::from(start(r)) + i64::from(size(r)),
                ]
            })
            .collect();
        edges.sort_unstable();
        edges.dedup();
        edges
    };
    let xs = edges(|r| r.x, |r| r.width);
    let ys = edges(|r| r.y, |r| r.height);
    let span = |r: &Rect| {
        let (x, y) = (i64::from(r.x), i64::from(r.y));
        (x, y, x + i64::from(r.width), y + i64::from(r.height))
    };
    let (al, at, ar, ab) = span(&area);
    let cells: Vec<_> = cells.iter().map(span).collect();
    // Scored by area, then by the shorter side.
    let mut best: Option<((i64, i64), Rect)> = None;
    for (i, &l) in xs.iter().enumerate() {
        for &r in &xs[i + 1..] {
            for (j, &t) in ys.iter().enumerate() {
                for &b in &ys[j + 1..] {
                    if l < al || r > ar || t < at || b > ab {
                        continue;
                    }
                    if cells
                        .iter()
                        .any(|&(cl, ct, cr, cb)| cl < r && l < cr && ct < b && t < cb)
                    {
                        continue;
                    }
                    let score = ((r - l) * (b - t), (r - l).min(b - t));
                    if best.is_none_or(|(s, _)| score > s) {
                        let region = Rect {
                            x: l as i32,
                            y: t as i32,
                            width: (r - l) as i32,
                            height: (b - t) as i32,
                        };
                        best = Some((score, region));
                    }
                }
            }
        }
    }
    let (_, region) = best?;
    if region.width * 5 < area.width || region.height * 5 < area.height {
        return None;
    }
    (region != area).then_some(region)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Action;

    const AREA: Rect = Rect {
        x: -2000,
        y: 40,
        width: 2000,
        height: 1200,
    };
    const CORNERS: [Action; 4] = [
        Action::TopLeft,
        Action::TopRight,
        Action::BottomLeft,
        Action::BottomRight,
    ];
    const NONE: SnapGaps = SnapGaps { inner: 0, outer: 0 };

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// Windows front to back, with handles from 1.
    fn windows(bounds: &[Rect]) -> Vec<StackedWindow> {
        bounds
            .iter()
            .zip(1..)
            .map(|(&bounds, handle)| StackedWindow {
                handle,
                id: format!("test:{handle}"),
                bounds,
            })
            .collect()
    }

    fn free(action: Action, gaps: SnapGaps, bounds: &[Rect]) -> Option<Rect> {
        let corner = action.target(AREA, AREA);
        free_corner(corner, AREA, gaps, None, &windows(bounds), &[])
    }

    #[test]
    fn the_free_half_is_found_in_every_corner() {
        for gaps in [NONE, SnapGaps::default()] {
            for action in CORNERS {
                let c = action.target(AREA, AREA);
                let halves = [
                    rect(c.x, c.y, c.width / 2, c.height),
                    rect(c.x + c.width / 2, c.y, c.width / 2, c.height),
                    rect(c.x, c.y, c.width, c.height / 2),
                    rect(c.x, c.y + c.height / 2, c.width, c.height / 2),
                ];
                for (taken, left) in [(0, 1), (1, 0), (2, 3), (3, 2)] {
                    let window = gaps.inset(AREA, halves[taken]);
                    assert_eq!(
                        free(action, gaps, &[window]),
                        Some(halves[left]),
                        "{action:?} {taken} {gaps:?}"
                    );
                }
                let both = [halves[0], halves[1]].map(|h| gaps.inset(AREA, h));
                assert_eq!(free(action, gaps, &both), None);
            }
        }
    }

    #[test]
    fn a_third_window_goes_beside_the_two_already_there() {
        let gaps = SnapGaps::default();
        let taken = [rect(-2000, 40, 500, 600), rect(-1500, 40, 250, 600)];
        assert_eq!(
            free(Action::TopLeft, gaps, &taken.map(|r| gaps.inset(AREA, r))),
            Some(rect(-1250, 40, 250, 600))
        );
    }

    #[test]
    fn a_window_over_the_whole_corner_is_background() {
        let gaps = SnapGaps::default();
        let half = gaps.inset(AREA, rect(-2000, 40, 500, 600));
        let left = Some(rect(-1500, 40, 500, 600));
        for whole in [
            gaps.inset(AREA, Action::TopLeft.target(AREA, AREA)),
            gaps.inset(AREA, Action::Left.target(AREA, AREA)),
            AREA,
            // Floating, larger than the corner.
            rect(-2000, 40, 1500, 900),
        ] {
            assert_eq!(free(Action::TopLeft, gaps, &[half, whole]), left);
            assert_eq!(free(Action::TopLeft, gaps, &[whole, half]), None);
            assert_eq!(free(Action::TopLeft, gaps, &[whole]), None);
        }
    }

    #[test]
    fn floating_centered_and_barely_overlapping_windows_take_no_space() {
        let gaps = SnapGaps::default();
        for window in [
            Action::Center.target(AREA, AREA),
            rect(-1700, 200, 400, 300),
            // Along the top edge only, or a neighbor a few pixels too wide.
            rect(-1700, 60, 400, 300),
            rect(-1020, 60, 1000, 575),
            gaps.inset(AREA, Action::TopRight.target(AREA, AREA)),
            gaps.inset(AREA, Action::BottomLeft.target(AREA, AREA)),
        ] {
            assert_eq!(free(Action::TopLeft, gaps, &[window]), None, "{window:?}");
        }
        // A centered-group member grown to the edges stays a middle window.
        let grown = rect(-1900, 40, 1800, 1200);
        let corner = Action::TopLeft.target(AREA, AREA);
        let grown = windows(&[grown]);
        assert!(free_corner(corner, AREA, NONE, None, &grown, &[]).is_none_or(|r| r != corner));
        assert_eq!(free_corner(corner, AREA, NONE, None, &grown, &[1]), None);
    }

    #[test]
    fn a_strip_too_thin_to_use_is_not_filled() {
        let window = |width| [rect(-2000, 40, width, 600)];
        assert_eq!(free(Action::TopLeft, NONE, &window(850)), None);
        assert_eq!(
            free(Action::TopLeft, NONE, &window(750)),
            Some(rect(-1250, 40, 250, 600))
        );
    }

    #[test]
    fn the_strip_under_the_dock_is_not_free() {
        let gaps = SnapGaps::default();
        let edge = DockEdge::Bottom;
        let panel = rect(-2000, 1040, 2000, 200);
        let corner = Action::BottomLeft.target(AREA, AREA);
        let squeezed =
            |r| dock::avoid(gaps.inset(AREA, r), panel, edge, dock::snap_gap(gaps.inner));
        let free = |bounds: &[Rect]| {
            free_corner(
                corner,
                AREA,
                gaps,
                Some((panel, edge)),
                &windows(bounds),
                &[],
            )
        };
        assert_eq!(free(&[squeezed(corner)]), None);
        // The result still reaches under the panel, so the snap is remembered
        // as squeezed and grows back when the panel goes.
        let halves = [rect(-2000, 640, 500, 600), rect(-1500, 640, 500, 600)];
        assert_eq!(free(&[squeezed(halves[0])]), Some(halves[1]));
        // This one touches only the panel and the middle of the screen.
        assert_eq!(free(&[squeezed(halves[1])]), Some(halves[0]));
    }
}
