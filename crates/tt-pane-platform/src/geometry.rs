#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// Desktop coordinates, in the native backend's units. Origins may be negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Insets in native desktop units, matching Hyprland's per-window gap defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SnapGaps {
    pub inner: u32,
    pub outer: u32,
}

impl Default for SnapGaps {
    fn default() -> Self {
        Self {
            inner: 5,
            outer: 20,
        }
    }
}

impl SnapGaps {
    pub fn inset(self, area: Rect, target: Rect) -> Rect {
        let left = if target.x == area.x {
            self.outer
        } else {
            self.inner
        };
        let top = if target.y == area.y {
            self.outer
        } else {
            self.inner
        };
        let right = if i64::from(target.x) + i64::from(target.width)
            == i64::from(area.x) + i64::from(area.width)
        {
            self.outer
        } else {
            self.inner
        };
        let bottom = if i64::from(target.y) + i64::from(target.height)
            == i64::from(area.y) + i64::from(area.height)
        {
            self.outer
        } else {
            self.inner
        };
        inset_rect(target, left, top, right, bottom)
    }

    pub fn work_area(self, area: Rect) -> Rect {
        self.inset(area, area)
    }
}

/// Clamp insets so even very small work areas retain a positive rectangle.
pub fn inset_rect(rect: Rect, left: u32, top: u32, right: u32, bottom: u32) -> Rect {
    let left = left.min((rect.width.max(1) - 1) as u32 / 2) as i32;
    let right = right.min((rect.width.max(1) - 1) as u32 / 2) as i32;
    let top = top.min((rect.height.max(1) - 1) as u32 / 2) as i32;
    let bottom = bottom.min((rect.height.max(1) - 1) as u32 / 2) as i32;
    Rect {
        x: rect.x + left,
        y: rect.y + top,
        width: rect.width - left - right,
        height: rect.height - top - bottom,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HorizontalAnchor {
    Left,
    Center,
    Right,
}

impl HorizontalAnchor {
    /// Keep the edge on the window's side of the monitor, or its center when centered.
    pub fn for_window(area: Rect, current: Rect) -> Self {
        let offset = 2 * i64::from(current.x) + i64::from(current.width)
            - 2 * i64::from(area.x)
            - i64::from(area.width);
        if offset.abs() <= 2 {
            Self::Center
        } else if offset < 0 {
            Self::Left
        } else {
            Self::Right
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    Maximize,
    ShrinkWidth,
    ExpandWidth,
    FillGap,
    ResizeUp,
    ResizeDown,
    FocusLeft,
    FocusDown,
    FocusUp,
    FocusRight,
    ToggleFloat,
    SwapLeft,
    SwapDown,
    SwapUp,
    SwapRight,
    ToggleSplit,
    SplitGrow,
    SplitShrink,
    ToggleTiling,
    ResizeLeft,
    ResizeRight,
    /// A shortcut-only mode: H/J/K/L move dividers until Escape or Enter.
    #[value(skip)]
    ResizeMode,
    SizeNarrower,
    SizeWider,
    SizeShorter,
    SizeTaller,
    /// Pull one edge of the window in, keeping the opposite edge fixed.
    TrimTop,
    TrimBottom,
    TrimLeft,
    TrimRight,
    /// Push one edge of the window out, keeping the opposite edge fixed.
    ExtendTop,
    ExtendBottom,
    ExtendLeft,
    ExtendRight,
    /// Put back every window the last resize moved.
    UndoResize,
    /// Move the window into the dock panel, or take a docked one back out.
    Dock,
    /// A shortcut-only mode: digits, arrows or H/J/K/L bring docked windows out.
    #[value(skip)]
    DockPick,
}

impl Action {
    pub const POSITIONS: [Self; 10] = [
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::Center,
        Self::Maximize,
    ];

    pub const ALL: [Self; 46] = [
        Self::Left,
        Self::Right,
        Self::Top,
        Self::Bottom,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
        Self::Center,
        Self::Maximize,
        Self::ShrinkWidth,
        Self::ExpandWidth,
        Self::FillGap,
        Self::ResizeUp,
        Self::ResizeDown,
        Self::FocusLeft,
        Self::FocusDown,
        Self::FocusUp,
        Self::FocusRight,
        Self::ToggleFloat,
        Self::SwapLeft,
        Self::SwapDown,
        Self::SwapUp,
        Self::SwapRight,
        Self::ToggleSplit,
        Self::SplitGrow,
        Self::SplitShrink,
        Self::ToggleTiling,
        Self::ResizeLeft,
        Self::ResizeRight,
        Self::ResizeMode,
        Self::SizeNarrower,
        Self::SizeWider,
        Self::SizeShorter,
        Self::SizeTaller,
        Self::TrimTop,
        Self::TrimBottom,
        Self::TrimLeft,
        Self::TrimRight,
        Self::ExtendTop,
        Self::ExtendBottom,
        Self::ExtendLeft,
        Self::ExtendRight,
        Self::UndoResize,
        Self::Dock,
        Self::DockPick,
    ];

    pub const TILING: [Self; 11] = [
        Self::ToggleFloat,
        Self::SwapLeft,
        Self::SwapDown,
        Self::SwapUp,
        Self::SwapRight,
        Self::ToggleSplit,
        Self::SplitGrow,
        Self::SplitShrink,
        Self::ToggleTiling,
        Self::ResizeLeft,
        Self::ResizeRight,
    ];

    pub fn is_tiling(self) -> bool {
        Self::TILING.contains(&self)
    }

    pub fn focuses(self) -> bool {
        matches!(
            self,
            Self::FocusLeft | Self::FocusDown | Self::FocusUp | Self::FocusRight
        )
    }

    /// Shortcut-only modes that grab plain keys while they last. They have no
    /// one-shot `tt-pane apply` form.
    pub fn is_mode(self) -> bool {
        matches!(self, Self::ResizeMode | Self::DockPick)
    }

    pub fn adjusts_pair(self) -> bool {
        matches!(self, Self::ResizeUp | Self::ResizeDown)
    }

    pub fn sizes_alone(self) -> bool {
        matches!(
            self,
            Self::SizeNarrower
                | Self::SizeWider
                | Self::SizeShorter
                | Self::SizeTaller
                | Self::TrimTop
                | Self::TrimBottom
                | Self::TrimLeft
                | Self::TrimRight
                | Self::ExtendTop
                | Self::ExtendBottom
                | Self::ExtendLeft
                | Self::ExtendRight
        )
    }

    /// Resizes that `UndoResize` can take back: everything resize mode's keys do.
    pub fn resizes(self) -> bool {
        self.sizes_alone()
            || self.adjusts_pair()
            || matches!(self, Self::ResizeLeft | Self::ResizeRight)
    }

    /// Resize one window by 5% of the work area. The edge nearer the screen edge
    /// stays put, so a left window narrows toward the left and a right one
    /// toward the right. Sizes stay between a tenth and all of the work area.
    pub fn sized_alone(self, area: Rect, current: Rect) -> Rect {
        fn axis(start: i32, size: i32, area_start: i32, area_size: i32, delta: i32) -> (i32, i32) {
            let next = (size + delta).clamp((area_size / 10).max(1), area_size.max(1));
            let before = start - area_start;
            let after = area_start + area_size - (start + size);
            let start = if before <= after {
                start
            } else {
                start + size - next
            };
            (start.clamp(area_start, area_start + area_size - next), next)
        }
        let (dx, dy) = (area.width / 20, area.height / 20);
        // A trim pulls the named edge in and keeps the opposite one where it is.
        let trim = |start: i32, size: i32, area_size: i32, step: i32, from_start: bool| {
            let next = (size - step).max((area_size / 10).max(1)).min(size);
            (
                if from_start {
                    start + size - next
                } else {
                    start
                },
                next,
            )
        };
        let mut trimmed = current;
        match self {
            Self::TrimTop | Self::TrimBottom => {
                (trimmed.y, trimmed.height) = trim(
                    current.y,
                    current.height,
                    area.height,
                    dy,
                    self == Self::TrimTop,
                );
                return trimmed;
            }
            Self::TrimLeft | Self::TrimRight => {
                (trimmed.x, trimmed.width) = trim(
                    current.x,
                    current.width,
                    area.width,
                    dx,
                    self == Self::TrimLeft,
                );
                return trimmed;
            }
            _ => {}
        }
        // An extension pushes the named edge out, up to the work area's edge,
        // and never pulls in an edge that already sits past it.
        let (left, top) = (current.x, current.y);
        let (right, bottom) = (left + current.width, top + current.height);
        let mut extended = current;
        match self {
            Self::ExtendTop => {
                extended.y = (top - dy).max(area.y).min(top);
                extended.height = bottom - extended.y;
                return extended;
            }
            Self::ExtendBottom => {
                extended.height = (bottom + dy).min(area.y + area.height).max(bottom) - top;
                return extended;
            }
            Self::ExtendLeft => {
                extended.x = (left - dx).max(area.x).min(left);
                extended.width = right - extended.x;
                return extended;
            }
            Self::ExtendRight => {
                extended.width = (right + dx).min(area.x + area.width).max(right) - left;
                return extended;
            }
            _ => {}
        }
        let (dx, dy) = match self {
            Self::SizeNarrower => (-dx, 0),
            Self::SizeWider => (dx, 0),
            Self::SizeShorter => (0, -dy),
            Self::SizeTaller => (0, dy),
            _ => return current,
        };
        let mut target = current;
        if dx != 0 {
            (target.x, target.width) = axis(current.x, current.width, area.x, area.width, dx);
        }
        if dy != 0 {
            (target.y, target.height) = axis(current.y, current.height, area.y, area.height, dy);
        }
        target
    }

    pub fn adjusts_width(self) -> bool {
        matches!(self, Self::ShrinkWidth | Self::ExpandWidth)
    }

    pub fn horizontal_anchor(self) -> Option<HorizontalAnchor> {
        match self {
            Self::Left | Self::TopLeft | Self::BottomLeft => Some(HorizontalAnchor::Left),
            Self::Right | Self::TopRight | Self::BottomRight => Some(HorizontalAnchor::Right),
            Self::Top | Self::Bottom | Self::Center | Self::Maximize => {
                Some(HorizontalAnchor::Center)
            }
            Self::ShrinkWidth
            | Self::ExpandWidth
            | Self::FillGap
            | Self::ResizeUp
            | Self::ResizeDown
            | Self::FocusLeft
            | Self::FocusDown
            | Self::FocusUp
            | Self::FocusRight
            | Self::ToggleFloat
            | Self::SwapLeft
            | Self::SwapDown
            | Self::SwapUp
            | Self::SwapRight
            | Self::ToggleSplit
            | Self::SplitGrow
            | Self::SplitShrink
            | Self::ToggleTiling
            | Self::ResizeLeft
            | Self::ResizeRight
            | Self::ResizeMode
            | Self::SizeNarrower
            | Self::SizeWider
            | Self::SizeShorter
            | Self::SizeTaller
            | Self::TrimTop
            | Self::TrimBottom
            | Self::TrimLeft
            | Self::TrimRight
            | Self::ExtendTop
            | Self::ExtendBottom
            | Self::ExtendLeft
            | Self::ExtendRight
            | Self::UndoResize
            | Self::Dock
            | Self::DockPick => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
            Self::Center => "center",
            Self::Maximize => "maximize",
            Self::ShrinkWidth => "shrink-width",
            Self::ExpandWidth => "expand-width",
            Self::FillGap => "fill-gap",
            Self::ResizeUp => "resize-up",
            Self::FocusLeft => "focus-left",
            Self::FocusDown => "focus-down",
            Self::FocusUp => "focus-up",
            Self::FocusRight => "focus-right",
            Self::ToggleFloat => "toggle-float",
            Self::SwapLeft => "swap-left",
            Self::SwapDown => "swap-down",
            Self::SwapUp => "swap-up",
            Self::SwapRight => "swap-right",
            Self::ToggleSplit => "toggle-split",
            Self::SplitGrow => "split-grow",
            Self::SplitShrink => "split-shrink",
            Self::ToggleTiling => "toggle-tiling",
            Self::ResizeLeft => "resize-left",
            Self::ResizeRight => "resize-right",
            Self::ResizeMode => "resize-mode",
            Self::SizeNarrower => "size-narrower",
            Self::SizeWider => "size-wider",
            Self::SizeShorter => "size-shorter",
            Self::SizeTaller => "size-taller",
            Self::TrimTop => "trim-top",
            Self::TrimBottom => "trim-bottom",
            Self::TrimLeft => "trim-left",
            Self::TrimRight => "trim-right",
            Self::ExtendTop => "extend-top",
            Self::ExtendBottom => "extend-bottom",
            Self::ExtendLeft => "extend-left",
            Self::ExtendRight => "extend-right",
            Self::UndoResize => "undo-resize",
            Self::Dock => "dock",
            Self::DockPick => "dock-pick",

            Self::ResizeDown => "resize-down",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left half",
            Self::Right => "Right half",
            Self::Top => "Top half",
            Self::Bottom => "Bottom half",
            Self::TopLeft => "Top left quarter",
            Self::TopRight => "Top right quarter",
            Self::BottomLeft => "Bottom left quarter",
            Self::BottomRight => "Bottom right quarter",
            Self::Center => "Center window",
            Self::Maximize => "Fill work area",
            Self::ShrinkWidth => "Shrink width",
            Self::ExpandWidth => "Expand width",
            Self::FillGap => "Fill last gap",
            Self::ResizeUp => "Move shared boundary up",
            Self::FocusLeft => "Focus left",
            Self::FocusDown => "Focus down",
            Self::FocusUp => "Focus up",
            Self::FocusRight => "Focus right",
            Self::ToggleFloat => "Toggle floating",
            Self::SwapLeft => "Swap tile left",
            Self::SwapDown => "Swap tile down",
            Self::SwapUp => "Swap tile up",
            Self::SwapRight => "Swap tile right",
            Self::ToggleSplit => "Toggle tile split",
            Self::SplitGrow => "Grow tile split",
            Self::SplitShrink => "Shrink tile split",
            Self::ToggleTiling => "Toggle experimental tiling",
            Self::ResizeLeft => "Move tile boundary left",
            Self::ResizeRight => "Move tile boundary right",
            Self::ResizeMode => "Resize mode (H/J/K/L)",
            Self::SizeNarrower => "Make window narrower",
            Self::SizeWider => "Make window wider",
            Self::SizeShorter => "Make window shorter",
            Self::SizeTaller => "Make window taller",
            Self::TrimTop => "Pull top edge down",
            Self::TrimBottom => "Pull bottom edge up",
            Self::TrimLeft => "Pull left edge right",
            Self::TrimRight => "Pull right edge left",
            Self::ExtendTop => "Push top edge up",
            Self::ExtendBottom => "Push bottom edge down",
            Self::ExtendLeft => "Push left edge left",
            Self::ExtendRight => "Push right edge right",
            Self::UndoResize => "Undo last resize",
            Self::Dock => "Dock / undock window",
            Self::DockPick => "Pick a docked window",

            Self::ResizeDown => "Move shared boundary down",
        }
    }

    pub fn target(self, area: Rect, current: Rect) -> Rect {
        let half_w = area.width / 2;
        let half_h = area.height / 2;
        let mut target = area;
        match self {
            // Contextual action: the coordinator resolves its saved rectangle.
            Self::FillGap
            | Self::ResizeUp
            | Self::ResizeDown
            | Self::FocusLeft
            | Self::FocusDown
            | Self::FocusUp
            | Self::FocusRight
            | Self::ToggleFloat
            | Self::SwapLeft
            | Self::SwapDown
            | Self::SwapUp
            | Self::SwapRight
            | Self::ToggleSplit
            | Self::SplitGrow
            | Self::SplitShrink
            | Self::ToggleTiling
            | Self::ResizeLeft
            | Self::ResizeRight
            | Self::ResizeMode
            | Self::SizeNarrower
            | Self::SizeWider
            | Self::SizeShorter
            | Self::SizeTaller
            | Self::TrimTop
            | Self::TrimBottom
            | Self::TrimLeft
            | Self::TrimRight
            | Self::ExtendTop
            | Self::ExtendBottom
            | Self::ExtendLeft
            | Self::ExtendRight
            | Self::UndoResize
            | Self::Dock
            | Self::DockPick => return current,
            Self::ShrinkWidth | Self::ExpandWidth => {
                return current.adjust_width(
                    area,
                    HorizontalAnchor::for_window(area, current),
                    if self == Self::ShrinkWidth { -25 } else { 25 },
                );
            }
            Self::Center => {
                target.width = half_w;
                target.height = half_h;
                target.x += (area.width - target.width) / 2;
                target.y += (area.height - target.height) / 2;
            }
            Self::Maximize => {}
            Self::Left | Self::Right => {
                target.width = if self == Self::Left {
                    half_w
                } else {
                    area.width - half_w
                };
                if self == Self::Right {
                    target.x += half_w;
                }
            }
            Self::Top | Self::Bottom => {
                target.height = if self == Self::Top {
                    half_h
                } else {
                    area.height - half_h
                };
                if self == Self::Bottom {
                    target.y += half_h;
                }
            }
            _ => {
                let right = matches!(self, Self::TopRight | Self::BottomRight);
                let bottom = matches!(self, Self::BottomLeft | Self::BottomRight);
                target.width = if right { area.width - half_w } else { half_w };
                target.height = if bottom { area.height - half_h } else { half_h };
                if right {
                    target.x += half_w;
                }
                if bottom {
                    target.y += half_h;
                }
            }
        }
        target
    }

    /// Scale the original placement while keeping its corner/edge/center anchored.
    /// Dimensions are independently capped at the current monitor's work area.
    pub fn grown_target(self, area: Rect, base: Rect, multiplier: f64) -> Rect {
        // Avoid rounding exact half-pixels down due to accumulated binary float error.
        let width = ((f64::from(base.width) * multiplier + 1e-9).round() as i32)
            .clamp(1, area.width.max(1));
        let height = ((f64::from(base.height) * multiplier + 1e-9).round() as i32)
            .clamp(1, area.height.max(1));
        let x = match self {
            Self::Left | Self::TopLeft | Self::BottomLeft => area.x,
            Self::Right | Self::TopRight | Self::BottomRight => area.x + area.width - width,
            _ => area.x + (area.width - width) / 2,
        };
        let y = match self {
            Self::Top | Self::TopLeft | Self::TopRight => area.y,
            Self::Bottom | Self::BottomLeft | Self::BottomRight => area.y + area.height - height,
            _ => area.y + (area.height - height) / 2,
        };
        Rect {
            x,
            y,
            width,
            height,
        }
    }
}

/// Why two windows can't share a boundary for a paired vertical resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairRejection {
    /// One of the windows has no area.
    Empty,
    /// The left or right edges are further apart than `slack` pixels.
    EdgesMisaligned { left: i64, right: i64, slack: i64 },
    /// The windows overlap vertically by more than `slack` pixels.
    Overlap { overlap: i64, slack: i64 },
    /// The space between the windows is larger than `max` pixels.
    Gap { gap: i64, max: i64 },
}

impl std::fmt::Display for PairRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Self::Empty => write!(f, "it has no area"),
            Self::EdgesMisaligned { left, right, slack } => write!(
                f,
                "its edges don't line up with this window's: left edge off by {left} px, right edge off by {right} px (at most {slack} px allowed)"
            ),
            Self::Overlap { overlap, slack } => write!(
                f,
                "it overlaps this window by {overlap} px (at most {slack} px allowed)"
            ),
            Self::Gap { gap, max } => write!(
                f,
                "there are {gap} px between them (at most {max} px allowed)"
            ),
        }
    }
}

/// Pixels by which paired windows' left and right edges may differ, and by which
/// they may overlap: DPI rounding and app frames leave tt-pane's own tiles a few
/// pixels off. Never below 4 px, and at least the configured inner gap.
fn pair_slack() -> i64 {
    i64::from(crate::SNAP_GAPS.get().inner).max(4)
}

/// The largest space between paired windows: twice the inner gap, at least 16 px.
fn pair_max_gap() -> i64 {
    i64::from(crate::SNAP_GAPS.get().inner * 2).max(16)
}

/// The vertical space between `a` and `b` (negative when they overlap), with the
/// higher window first.
fn vertical_gap(a: Rect, b: Rect) -> i64 {
    let (top, bottom) = if a.y < b.y { (a, b) } else { (b, a) };
    i64::from(bottom.y) - i64::from(top.y) - i64::from(top.height)
}

/// Check that `neighbor` sits directly above or below `selected` with matching
/// left and right edges, so the two can share a boundary.
pub fn vertical_pair_fit(selected: Rect, neighbor: Rect) -> Result<(), PairRejection> {
    if selected.width <= 0 || neighbor.width <= 0 || selected.height <= 0 || neighbor.height <= 0 {
        return Err(PairRejection::Empty);
    }
    let slack = pair_slack();
    let left = (i64::from(selected.x) - i64::from(neighbor.x)).abs();
    let right = (i64::from(selected.x) + i64::from(selected.width)
        - i64::from(neighbor.x)
        - i64::from(neighbor.width))
    .abs();
    if left > slack || right > slack {
        return Err(PairRejection::EdgesMisaligned { left, right, slack });
    }
    let gap = vertical_gap(selected, neighbor);
    if gap < -slack {
        return Err(PairRejection::Overlap {
            overlap: -gap,
            slack,
        });
    }
    let max = pair_max_gap();
    if gap > max {
        return Err(PairRejection::Gap { gap, max });
    }
    Ok(())
}

/// How far `candidate` is from pairing with `selected`, for explaining a refusal:
/// `None` when it isn't above or below `selected` at all (no shared columns, or
/// it covers most of `selected`, as a window behind it does).
pub fn vertical_pair_distance(selected: Rect, candidate: Rect) -> Option<i64> {
    let shared = i64::from(selected.x.saturating_add(selected.width))
        .min(i64::from(candidate.x.saturating_add(candidate.width)))
        - i64::from(selected.x).max(i64::from(candidate.x));
    let gap = vertical_gap(selected, candidate);
    let smaller = i64::from(selected.height.min(candidate.height));
    if shared <= 0 || -gap * 2 > smaller {
        return None;
    }
    let left = (i64::from(selected.x) - i64::from(candidate.x)).abs();
    let right = (i64::from(selected.x) + i64::from(selected.width)
        - i64::from(candidate.x)
        - i64::from(candidate.width))
    .abs();
    Some(gap.abs() + left + right)
}

/// Resize a vertically adjacent pair with matching horizontal edges (see
/// `vertical_pair_fit`). Preserve the outside edges and the existing gap. Each
/// press moves the shared boundary by the same number of pixels: 25% of half the
/// pair's combined height, which a boundary move never changes, so shrinking and
/// expanding undo each other. A press that would reach or cross the midpoint lands
/// on equal heights instead. Odd totals give bottom the extra pixel. Returns bounds
/// in the same order as the inputs.
pub fn resize_vertical_pair(selected: Rect, neighbor: Rect, up: bool) -> Option<(Rect, Rect)> {
    vertical_pair_fit(selected, neighbor).ok()?;
    let selected_above = selected.y < neighbor.y;
    let (top, bottom) = if selected_above {
        (selected, neighbor)
    } else {
        (neighbor, selected)
    };
    let total = i64::from(top.height) + i64::from(bottom.height);
    let step = ((total + 4) / 8).max(1);
    let to_midpoint = total / 2 - i64::from(top.height);
    let mut delta = if up { -step } else { step };
    if to_midpoint.signum() == delta.signum() && to_midpoint.abs() <= step {
        delta = to_midpoint;
    }
    let delta = delta.clamp(1 - i64::from(top.height), i64::from(bottom.height) - 1);
    let top = Rect {
        height: i32::try_from(i64::from(top.height) + delta).ok()?,
        ..top
    };
    let bottom = Rect {
        y: i32::try_from(i64::from(bottom.y) + delta).ok()?,
        height: i32::try_from(i64::from(bottom.height) - delta).ok()?,
        ..bottom
    };
    Some(if selected_above {
        (top, bottom)
    } else {
        (bottom, top)
    })
}

impl Rect {
    /// The largest full-height strip freed by a width reduction; ties prefer right.
    pub fn freed_width_gap(self, reduced: Self) -> Option<Self> {
        if reduced.width <= 0
            || reduced.width >= self.width
            || reduced.y != self.y
            || reduced.height != self.height
            || reduced.x < self.x
            || i64::from(reduced.x) + i64::from(reduced.width)
                > i64::from(self.x) + i64::from(self.width)
        {
            return None;
        }
        let left = reduced.x - self.x;
        let right = self.width - left - reduced.width;
        if right >= left && right > 0 {
            Some(Self {
                x: reduced.x + reduced.width,
                width: right,
                ..self
            })
        } else if left > 0 {
            Some(Self {
                width: left,
                ..self
            })
        } else {
            None
        }
    }
    /// Preserve a width-only request's anchor when an application enforces size limits.
    pub fn align_width_result(self, requested: Self, actual: Self) -> Self {
        if requested.y != self.y
            || requested.height != self.height
            || requested.width == self.width
            || actual.width == requested.width
            || requested.x == self.x
        {
            return actual;
        }
        let right = i64::from(self.x) + i64::from(self.width);
        let x = if i64::from(requested.x) + i64::from(requested.width) == right {
            right - i64::from(actual.width)
        } else if (2 * i64::from(requested.x) + i64::from(requested.width)
            - 2 * i64::from(self.x)
            - i64::from(self.width))
        .abs()
            <= 1
        {
            i64::from(self.x) + (i64::from(self.width) - i64::from(actual.width)).div_euclid(2)
        } else {
            return actual;
        };
        Self {
            x: x as i32,
            ..actual
        }
    }

    /// Adjust only width, preserving the chosen edge or midpoint and all vertical geometry.
    pub fn adjust_width(self, area: Rect, anchor: HorizontalAnchor, percent: i32) -> Self {
        self.adjust_width_from(area, anchor, percent, self)
    }

    /// Reuse the initial rectangle's anchor to avoid half-pixel drift over many presses.
    ///
    /// Widths step along a ladder anchored at `reference`: below it each step
    /// multiplies by `1 - p`, above it by `1 + p`. Shrinking then expanding
    /// therefore returns to the reference width instead of compounding.
    pub fn adjust_width_from(
        self,
        area: Rect,
        anchor: HorizontalAnchor,
        percent: i32,
        reference: Rect,
    ) -> Self {
        let current_width = i64::from(self.width.max(1));
        let width = width_step(
            i64::from(reference.width.max(1)),
            current_width,
            percent.clamp(-99, 100),
        );
        let width = if percent < 0 {
            width.min((current_width - 1).max(1))
        } else if percent > 0 {
            width.max(current_width + 1)
        } else {
            width
        };
        let left = i64::from(reference.x);
        let right = left + i64::from(reference.width);
        let area_left = i64::from(area.x);
        let area_right = area_left + i64::from(area.width);
        let max_width = match anchor {
            HorizontalAnchor::Left => area_right - left,
            HorizontalAnchor::Right => right - area_left,
            HorizontalAnchor::Center => {
                (left + right - 2 * area_left).min(2 * area_right - left - right)
            }
        }
        .clamp(1, i64::from(i32::MAX));
        // Expanding an already oversized/off-screen window must not shrink it.
        let width = if percent > 0 {
            width.min(max_width).max(current_width)
        } else {
            width
        };
        let width = width.min(i64::from(i32::MAX)) as i32;
        let x = match anchor {
            HorizontalAnchor::Left => reference.x,
            HorizontalAnchor::Right => (right - i64::from(width)) as i32,
            HorizontalAnchor::Center => {
                (left + (i64::from(reference.width) - i64::from(width)).div_euclid(2)) as i32
            }
        };
        Self { x, width, ..self }
    }
    pub fn intersection(self, other: Self) -> Option<Self> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let width = (self.x + self.width).min(other.x + other.width) - x;
        let height = (self.y + self.height).min(other.y + other.height) - y;
        (width > 0 && height > 0).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }
}

/// The next width on the ladder through `base` in the direction of `percent`.
/// The first rung at least half a step away from the current width is used,
/// so rounding, minimum sizes, monitor clamps, and manual nudges never
/// accumulate or produce a near-empty step.
fn width_step(base: i64, current: i64, percent: i32) -> i64 {
    if percent == 0 {
        return current;
    }
    let p = f64::from(percent.unsigned_abs()) / 100.0;
    let (down, up) = ((1.0 - p.min(0.99)).max(0.01), 1.0 + p);
    let rung = |n: i32| -> f64 {
        let factor = if n < 0 { down.powi(-n) } else { up.powi(n) };
        base as f64 * factor
    };
    let current_f = current as f64;
    let ratio = current_f / base as f64;
    let mut n = if current < base {
        -(ratio.ln() / down.ln()).round() as i32
    } else {
        (ratio.ln() / up.ln()).round() as i32
    } - percent.signum();
    for _ in 0..256 {
        n += percent.signum();
        let width = rung(n);
        let far_enough = if percent < 0 {
            width <= current_f * (1.0 - (1.0 - down) / 2.0)
        } else {
            width >= current_f * (1.0 + p / 2.0)
        };
        if far_enough {
            return (width.round() as i64).max(1);
        }
    }
    current
}

/// Largest overlap wins; windows completely off-screen use the nearest monitor.
pub fn monitor_for(window: Rect, monitors: &[Rect]) -> Option<usize> {
    monitors
        .iter()
        .enumerate()
        .max_by_key(|(_, monitor)| {
            let overlap = window
                .intersection(**monitor)
                .map_or(0, |r| i64::from(r.width) * i64::from(r.height));
            let cx = i64::from(window.x) * 2 + i64::from(window.width);
            let cy = i64::from(window.y) * 2 + i64::from(window.height);
            let mx = i64::from(monitor.x) * 2 + i64::from(monitor.width);
            let my = i64::from(monitor.y) * 2 + i64::from(monitor.height);
            (overlap, -((cx - mx).pow(2) + (cy - my).pow(2)))
        })
        .map(|(index, _)| index)
}

/// Leave a centered group spatially; vertical exits prefer the leftmost column.
/// Candidates have already been filtered to non-members on the same monitor.
pub fn focus_group_exit(current: Rect, candidates: &[Rect], action: Action) -> Option<usize> {
    if matches!(action, Action::FocusLeft | Action::FocusRight) {
        return focus_neighbor(current, candidates, action);
    }
    let cy = 2 * i64::from(current.y) + i64::from(current.height);
    candidates
        .iter()
        .enumerate()
        .filter_map(|(index, rect)| {
            if rect.width <= 0 || rect.height <= 0 {
                return None;
            }
            let dy = 2 * i64::from(rect.y) + i64::from(rect.height) - cy;
            let forward = match action {
                Action::FocusUp => -dy,
                Action::FocusDown => dy,
                _ => return None,
            };
            (forward > 0).then_some((index, rect.x, forward))
        })
        .min_by_key(|&(index, x, forward)| (x, forward, index))
        .map(|(index, _, _)| index)
}

/// Like [`focus_neighbor`], but a preferred candidate in that direction wins
/// over any nearer one. Without a preferred candidate there, all compete.
pub fn focus_neighbor_preferring(
    current: Rect,
    candidates: &[Rect],
    preferred: &[bool],
    action: Action,
) -> Option<usize> {
    let favored: Vec<usize> = (0..candidates.len())
        .filter(|&i| preferred.get(i).copied().unwrap_or(false))
        .collect();
    let subset: Vec<Rect> = favored.iter().map(|&i| candidates[i]).collect();
    focus_neighbor(current, &subset, action)
        .map(|i| favored[i])
        .or_else(|| focus_neighbor(current, candidates, action))
}

/// Rank windows by center distance in a 90-degree directional cone. This permits
/// diagonal steps through a center window without jumping past it to a far edge.
/// Equal scores retain native Z-order (the topmost candidate wins). A window
/// straight beside the current one wins over a nearer diagonal one it sits
/// alongside, so narrow windows above or below don't draw focus out of its row.
pub fn focus_neighbor(current: Rect, candidates: &[Rect], action: Action) -> Option<usize> {
    if !action.focuses() || current.width <= 0 || current.height <= 0 {
        return None;
    }
    let center = |r: Rect| {
        (
            2 * i64::from(r.x) + i64::from(r.width),
            2 * i64::from(r.y) + i64::from(r.height),
        )
    };
    let (cx, cy) = center(current);
    let ranked = candidates.iter().enumerate().filter_map(|(index, &rect)| {
        if rect.width <= 0 || rect.height <= 0 {
            return None;
        }
        let (x, y) = center(rect);
        let (dx, dy) = (x - cx, y - cy);
        let (forward, sideways) = match action {
            Action::FocusLeft => (-dx, dy),
            Action::FocusRight => (dx, dy),
            Action::FocusUp => (-dy, dx),
            Action::FocusDown => (dy, dx),
            _ => return None,
        };
        if forward <= 0 || sideways.abs() > forward {
            return None;
        }
        let distance = i128::from(dx).pow(2) + i128::from(dy).pow(2);
        Some((index, distance))
    });
    let nearest = |&(index, distance): &(usize, i128)| (distance, index);
    let (first, _) = ranked.clone().min_by_key(nearest)?;
    let across = matches!(action, Action::FocusLeft | Action::FocusRight);
    // Whether two windows share part of a row (or column); a few pixels don't count.
    let share = |a: Rect, b: Rect, row: bool| {
        let span = |r: Rect| {
            let (start, size) = if row { (r.y, r.height) } else { (r.x, r.width) };
            (i64::from(start), i64::from(start) + i64::from(size))
        };
        let ((a, b), (c, d)) = (span(a), span(b));
        b.min(d) - a.max(c) > 2
    };
    if share(current, candidates[first], across) {
        return Some(first);
    }
    ranked
        .filter(|&(index, _)| {
            let rect = candidates[index];
            share(current, rect, across) && share(candidates[first], rect, !across)
        })
        .min_by_key(nearest)
        .map_or(Some(first), |(index, _)| Some(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_prefer_centered_members_over_nearer_floating_windows() {
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        // Right-snapped source; a stray floating window sits between it and
        // the centered group's active member.
        let source = rect(1920, 0, 1920, 2112);
        let candidates = [
            rect(650, 357, 2539, 1397), // centered member
            rect(2100, 900, 500, 300),  // floating, nearer
            rect(0, 0, 1920, 2112),     // left half
        ];
        let preferred = [true, false, false];
        assert_eq!(
            focus_neighbor(source, &candidates, Action::FocusLeft),
            Some(1)
        );
        assert_eq!(
            focus_neighbor_preferring(source, &candidates, &preferred, Action::FocusLeft),
            Some(0)
        );
        // No member in that direction: everything competes as before.
        assert_eq!(
            focus_neighbor_preferring(source, &candidates, &preferred, Action::FocusRight),
            None
        );
        let from_left = rect(0, 0, 640, 2112);
        // The member lies behind the source, so the floating window wins.
        let only_floating = [rect(0, 1500, 200, 200), rect(800, 900, 400, 300)];
        assert_eq!(
            focus_neighbor_preferring(
                from_left,
                &only_floating,
                &[true, false],
                Action::FocusRight
            ),
            Some(1)
        );
    }

    #[test]
    fn sizing_alone_keeps_the_screen_side_edge_and_stays_on_screen() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 1000,
            height: 800,
        };
        let left = Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 400,
        };
        let right = Rect {
            x: 500,
            y: 400,
            width: 500,
            height: 400,
        };
        assert_eq!(
            Action::SizeNarrower.sized_alone(area, left),
            Rect { width: 450, ..left }
        );
        assert_eq!(
            Action::SizeNarrower.sized_alone(area, right),
            Rect {
                x: 550,
                width: 450,
                ..right
            }
        );
        assert_eq!(
            Action::SizeTaller.sized_alone(area, right),
            Rect {
                y: 360,
                height: 440,
                ..right
            }
        );
        assert_eq!(
            Action::SizeShorter.sized_alone(area, left),
            Rect {
                height: 360,
                ..left
            }
        );
        // Never past the work area or below a tenth of it.
        let full = Rect {
            width: 1000,
            ..left
        };
        assert_eq!(Action::SizeWider.sized_alone(area, full), full);
        let thin = Rect { width: 100, ..left };
        assert_eq!(Action::SizeNarrower.sized_alone(area, thin), thin);
    }
    #[test]
    fn centered_vertical_exit_reaches_wide_screen_corners_left_first() {
        let area = Rect {
            x: -3440,
            y: 40,
            width: 3440,
            height: 1440,
        };
        let center = Action::Center.target(area, area);
        let corners = [
            Action::TopRight,
            Action::BottomRight,
            Action::TopLeft,
            Action::BottomLeft,
        ]
        .map(|action| action.target(area, area));
        assert_eq!(focus_neighbor(center, &corners, Action::FocusDown), None);
        assert_eq!(focus_neighbor(center, &corners, Action::FocusUp), None);
        assert_eq!(
            focus_group_exit(center, &corners, Action::FocusDown),
            Some(3)
        );
        assert_eq!(focus_group_exit(center, &corners, Action::FocusUp), Some(2));
        assert_eq!(
            focus_group_exit(center, &corners[..2], Action::FocusDown),
            Some(1)
        );
        assert_eq!(
            focus_group_exit(center, &corners[..1], Action::FocusDown),
            None
        );
        assert_eq!(focus_group_exit(center, &[], Action::FocusUp), None);
        assert_eq!(
            focus_group_exit(center, &corners, Action::FocusLeft),
            Some(2)
        );
        assert_eq!(
            focus_group_exit(center, &corners, Action::FocusRight),
            Some(0)
        );
        assert_eq!(
            focus_group_exit(center, &corners[..2], Action::FocusLeft),
            None
        );
    }
    #[test]
    fn freed_gap_covers_only_the_reduced_part_of_the_original_position() {
        let area = Rect {
            x: -2000,
            y: 40,
            width: 2000,
            height: 1200,
        };
        for percent in [25, 50] {
            let left = Action::BottomLeft.target(area, area);
            let reduced = left.adjust_width(area, HorizontalAnchor::Left, -percent);
            let gap = left.freed_width_gap(reduced).unwrap();
            assert_eq!(
                gap,
                Rect {
                    x: reduced.x + reduced.width,
                    width: 1000 - reduced.width,
                    ..left
                }
            );
            assert_eq!(gap.x + gap.width, left.x + left.width);
            assert_eq!(gap.intersection(reduced), None);
            let right = Action::BottomRight.target(area, area);
            let reduced = right.adjust_width(area, HorizontalAnchor::Right, -percent);
            assert_eq!(
                right.freed_width_gap(reduced).unwrap(),
                Rect {
                    width: 1000 - reduced.width,
                    ..right
                }
            );
        }
        let base = Action::Center.target(area, area);
        let reduced = base.adjust_width(area, HorizontalAnchor::Center, -50);
        assert_eq!(
            base.freed_width_gap(reduced),
            Some(Rect {
                x: -750,
                y: 340,
                width: 250,
                height: 600
            })
        );
        assert_eq!(base.freed_width_gap(base), None);
        assert_eq!(
            base.freed_width_gap(Rect {
                height: 400,
                ..reduced
            }),
            None
        );
    }
    #[test]
    fn paired_resize_steps_a_quarter_of_half_the_pair_and_preserves_outer_edges() {
        for (y, height, gap) in [(-1000, 500, 0), (40, 501, 8)] {
            let top = Rect {
                x: -1920,
                y,
                width: 960,
                height,
            };
            let bottom = Rect {
                y: y + height + gap,
                ..top
            };
            let step = (2 * height + 4) / 8;
            for selected_top in [false, true] {
                let (selected, neighbor) = if selected_top {
                    (top, bottom)
                } else {
                    (bottom, top)
                };
                let (a, b) = resize_vertical_pair(selected, neighbor, true).unwrap();
                let (new_top, new_bottom) = if selected_top { (a, b) } else { (b, a) };
                assert_eq!(new_top.height, height - step);
                assert_eq!(new_bottom.height, height + step);
                assert_eq!(new_top.y, top.y);
                assert_eq!(new_bottom.y + new_bottom.height, bottom.y + bottom.height);
                assert_eq!(new_bottom.y - new_top.y - new_top.height, gap);
                assert_eq!(
                    resize_vertical_pair(a, b, false),
                    Some((selected, neighbor))
                );
            }
        }
    }

    #[test]
    fn paired_resize_moves_the_boundary_the_same_distance_on_every_press() {
        let top = Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 400,
        };
        let bottom = Rect { y: 400, ..top };
        let (bottom, top) = resize_vertical_pair(bottom, top, true).unwrap();
        assert_eq!((bottom.height, top.height), (500, 300)); // 62.5 / 37.5
        let (bottom, top) = resize_vertical_pair(bottom, top, true).unwrap();
        assert_eq!((bottom.height, top.height), (600, 200)); // The same 100 px again
        let (bottom, top) = resize_vertical_pair(bottom, top, false).unwrap();
        assert_eq!((bottom.height, top.height), (500, 300)); // Back where it was
        let (bottom, top) = resize_vertical_pair(bottom, top, false).unwrap();
        assert_eq!((bottom.height, top.height), (400, 400)); // Equal again
        let (bottom, top) = resize_vertical_pair(bottom, top, false).unwrap();
        assert_eq!((bottom.height, top.height), (300, 500)); // Can continue past equal
        let (bottom, top) = resize_vertical_pair(bottom, top, true).unwrap();
        assert_eq!((bottom.height, top.height), (400, 400)); // Return from smaller side too
    }

    #[test]
    fn shrinking_and_expanding_returns_an_uneven_pair_to_its_start() {
        let mut checked = 0;
        for (top_height, bottom_height) in [
            (300, 500),
            (250, 550),
            (301, 500),
            (550, 251),
            (700, 300),
            (100, 900),
        ] {
            for gap in [0, 8] {
                let top = Rect {
                    x: -1920,
                    y: 40,
                    width: 960,
                    height: top_height,
                };
                let bottom = Rect {
                    y: top.y + top_height + gap,
                    height: bottom_height,
                    ..top
                };
                let total = i64::from(top_height + bottom_height);
                let step = (total + 4) / 8;
                let offset = i64::from(top_height) - total / 2;
                let smaller = i64::from(top_height.min(bottom_height));
                // Up shrinks the top window: away from equal when the top one is already smaller.
                let away_up = offset < 0;
                for select_top in [false, true] {
                    let start = if select_top {
                        (top, bottom)
                    } else {
                        (bottom, top)
                    };
                    for presses in 1..=3 {
                        for away_first in [true, false] {
                            // Skip runs that hit the 1 px clamp or the 50/50 stop.
                            let fits = if away_first {
                                smaller - presses * step >= 1
                            } else {
                                offset.abs() > presses * step
                            };
                            if !fits {
                                continue;
                            }
                            let first_up = away_first == away_up;
                            let mut pair = start;
                            for _ in 0..presses {
                                pair = resize_vertical_pair(pair.0, pair.1, first_up).unwrap();
                            }
                            assert_ne!(pair, start);
                            for _ in 0..presses {
                                pair = resize_vertical_pair(pair.0, pair.1, !first_up).unwrap();
                            }
                            assert_eq!(
                                pair, start,
                                "{top_height}/{bottom_height}, gap {gap}, {presses} presses, away first {away_first}"
                            );
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(checked >= 20, "only {checked} round trips checked");
    }

    #[test]
    fn equal_split_is_reachable_from_both_directions_and_either_selected_window() {
        for total in [800, 801] {
            let top = Rect {
                x: -1000,
                y: -600,
                width: 400,
                height: total / 2,
            };
            let bottom = Rect {
                y: top.y + top.height + 8,
                height: total - top.height,
                ..top
            };
            for select_top in [false, true] {
                let original = if select_top {
                    (top, bottom)
                } else {
                    (bottom, top)
                };
                for up in [false, true] {
                    let changed = resize_vertical_pair(original.0, original.1, up).unwrap();
                    assert_ne!(changed, original);
                    assert_eq!(
                        resize_vertical_pair(changed.0, changed.1, !up),
                        Some(original)
                    );
                }
            }
        }
    }

    #[test]
    fn paired_resize_rejects_non_neighbors_and_never_collapses() {
        let top = Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 500,
        };
        let bottom = Rect { y: 500, ..top };
        for invalid in [
            Rect { x: 500, ..bottom },
            Rect {
                width: 250,
                ..bottom
            },
            Rect { y: 600, ..bottom },
            Rect { y: 400, ..bottom },
            Rect {
                height: 0,
                ..bottom
            },
        ] {
            assert!(resize_vertical_pair(top, invalid, true).is_none());
        }
        let mut pair = (top, bottom);
        for _ in 0..40 {
            pair = resize_vertical_pair(pair.0, pair.1, true).unwrap();
        }
        assert_eq!(pair.0.height, 1);
        assert_eq!(pair.1.height, 999);
        assert_eq!(pair.1.y, 1);
    }

    #[test]
    fn paired_resize_accepts_edges_and_overlaps_a_few_pixels_off() {
        let top = Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 500,
        };
        let bottom = Rect { y: 500, ..top };
        for close in [
            Rect { x: 3, ..bottom },
            Rect { x: -4, ..bottom },
            Rect {
                width: 496,
                ..bottom
            },
            Rect {
                x: 2,
                width: 501,
                ..bottom
            },
            Rect { y: 496, ..bottom },
            Rect { y: 516, ..bottom },
        ] {
            assert_eq!(vertical_pair_fit(top, close), Ok(()), "{close:?}");
            let (a, b) = resize_vertical_pair(top, close, true).unwrap();
            // Each window keeps its own left and right edges and the existing spacing.
            assert_eq!((a.x, a.width), (top.x, top.width));
            assert_eq!((b.x, b.width), (close.x, close.width));
            assert_eq!(b.y - a.y - a.height, close.y - top.height);
        }
    }

    #[test]
    fn paired_resize_says_why_a_window_does_not_pair() {
        let top = Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 500,
        };
        let bottom = Rect { y: 500, ..top };
        assert_eq!(
            vertical_pair_fit(top, Rect { x: 5, ..bottom }),
            Err(PairRejection::EdgesMisaligned {
                left: 5,
                right: 5,
                slack: 4
            })
        );
        assert_eq!(
            vertical_pair_fit(
                top,
                Rect {
                    width: 250,
                    ..bottom
                }
            ),
            Err(PairRejection::EdgesMisaligned {
                left: 0,
                right: 250,
                slack: 4
            })
        );
        assert_eq!(
            vertical_pair_fit(top, Rect { y: 495, ..bottom }),
            Err(PairRejection::Overlap {
                overlap: 5,
                slack: 4
            })
        );
        assert_eq!(
            vertical_pair_fit(top, Rect { y: 517, ..bottom }),
            Err(PairRejection::Gap { gap: 17, max: 16 })
        );
        assert_eq!(
            vertical_pair_fit(
                top,
                Rect {
                    height: 0,
                    ..bottom
                }
            ),
            Err(PairRejection::Empty)
        );
        // Selected below works the same way.
        assert_eq!(
            vertical_pair_fit(Rect { y: 520, ..bottom }, top),
            Err(PairRejection::Gap { gap: 20, max: 16 })
        );
    }

    #[test]
    fn closest_rejected_window_ignores_side_by_side_and_background_windows() {
        let selected = Rect {
            x: 0,
            y: 500,
            width: 500,
            height: 500,
        };
        // Beside it, sharing no columns.
        assert_eq!(
            vertical_pair_distance(selected, Rect { x: 500, ..selected }),
            None
        );
        // Behind it, covering it.
        assert_eq!(
            vertical_pair_distance(
                selected,
                Rect {
                    y: 0,
                    height: 1000,
                    ..selected
                }
            ),
            None
        );
        // A narrower window above, and one with a gap, are near misses.
        let narrower = Rect {
            y: 0,
            width: 250,
            ..selected
        };
        let spaced = Rect { y: -40, ..selected };
        assert_eq!(vertical_pair_distance(selected, narrower), Some(250));
        assert_eq!(vertical_pair_distance(selected, spaced), Some(40));
    }

    #[test]
    fn pair_slack_follows_the_inner_gap() {
        crate::set_snap_gaps(SnapGaps {
            inner: 12,
            outer: 0,
        });
        let top = Rect {
            x: 0,
            y: 0,
            width: 500,
            height: 500,
        };
        assert_eq!(
            vertical_pair_fit(
                top,
                Rect {
                    x: 10,
                    y: 512,
                    ..top
                }
            ),
            Ok(())
        );
        assert_eq!(
            vertical_pair_fit(
                top,
                Rect {
                    x: 13,
                    y: 512,
                    ..top
                }
            ),
            Err(PairRejection::EdgesMisaligned {
                left: 13,
                right: 13,
                slack: 12
            })
        );
        assert_eq!(
            vertical_pair_fit(top, Rect { y: 525, ..top }),
            Err(PairRejection::Gap { gap: 25, max: 24 })
        );
        crate::set_snap_gaps(SnapGaps { inner: 0, outer: 0 });
    }

    const LEFT: Rect = Rect {
        x: -1920,
        y: 80,
        width: 1920,
        height: 1040,
    };
    #[test]
    fn width_adjustments_preserve_vertical_bounds_and_anchor() {
        for (action, expected_x) in [
            (Action::BottomLeft, -1920),
            (Action::BottomRight, -720),
            (Action::Center, -1320),
        ] {
            let base = action.target(LEFT, LEFT);
            let anchor = action.horizontal_anchor().unwrap();
            let smaller = base.adjust_width(LEFT, anchor, -25);
            assert_eq!(
                smaller,
                Rect {
                    x: expected_x,
                    width: 720,
                    ..base
                }
            );
            let larger = base.adjust_width(LEFT, anchor, 25);
            assert_eq!(larger.width, 1200);
            assert_eq!((larger.y, larger.height), (base.y, base.height));
            let max = base.adjust_width(LEFT, anchor, 100);
            assert_eq!((max.x, max.width), (LEFT.x, LEFT.width));
            assert_eq!(max.adjust_width(LEFT, anchor, 25), max);
        }
    }

    #[test]
    fn trims_pull_in_one_edge_and_keep_the_opposite_one() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 2000,
            height: 1200,
        };
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let current = rect(100, 100, 800, 600);
        // 5% of the work area: 60 px vertically, 100 px horizontally.
        assert_eq!(
            Action::TrimBottom.sized_alone(area, current),
            rect(100, 100, 800, 540)
        );
        assert_eq!(
            Action::TrimTop.sized_alone(area, current),
            rect(100, 160, 800, 540)
        );
        assert_eq!(
            Action::TrimLeft.sized_alone(area, current),
            rect(200, 100, 700, 600)
        );
        assert_eq!(
            Action::TrimRight.sized_alone(area, current),
            rect(100, 100, 700, 600)
        );
        // A tenth of the work area is the floor, and the far edge still holds.
        let short = rect(100, 100, 800, 130);
        assert_eq!(
            Action::TrimTop.sized_alone(area, short),
            rect(100, 110, 800, 120)
        );
        let floor = rect(100, 100, 800, 120);
        assert_eq!(Action::TrimTop.sized_alone(area, floor), floor);
        assert_eq!(Action::TrimBottom.sized_alone(area, floor), floor);
        assert!(Action::TrimTop.sizes_alone());
    }

    #[test]
    fn extensions_push_out_one_edge_and_stop_at_the_work_area() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 2000,
            height: 1200,
        };
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let current = rect(100, 100, 800, 600);
        assert_eq!(
            Action::ExtendBottom.sized_alone(area, current),
            rect(100, 100, 800, 660)
        );
        assert_eq!(
            Action::ExtendTop.sized_alone(area, current),
            rect(100, 40, 800, 660)
        );
        assert_eq!(
            Action::ExtendLeft.sized_alone(area, current),
            rect(0, 100, 900, 600)
        );
        assert_eq!(
            Action::ExtendRight.sized_alone(area, current),
            rect(100, 100, 900, 600)
        );
        // Each one undoes the trim on the same edge away from the work area's edge.
        for (trim, extend) in [
            (Action::TrimTop, Action::ExtendTop),
            (Action::TrimBottom, Action::ExtendBottom),
            (Action::TrimLeft, Action::ExtendLeft),
            (Action::TrimRight, Action::ExtendRight),
        ] {
            let trimmed = trim.sized_alone(area, current);
            assert_eq!(extend.sized_alone(area, trimmed), current, "{extend:?}");
        }
        // The work area's edge stops it, and an edge already past it stays put.
        assert_eq!(
            Action::ExtendTop.sized_alone(area, rect(100, 20, 800, 600)),
            rect(100, 0, 800, 620)
        );
        let full = rect(0, 0, 2000, 1200);
        assert_eq!(Action::ExtendRight.sized_alone(area, full), full);
        let outside = rect(-10, 100, 800, 600);
        assert_eq!(Action::ExtendLeft.sized_alone(area, outside), outside);
        assert!(Action::ExtendTop.sizes_alone());
    }

    #[test]
    fn shrinking_then_expanding_returns_to_the_placed_width() {
        for action in [Action::BottomLeft, Action::BottomRight, Action::Center] {
            let base = action.target(LEFT, LEFT);
            let anchor = action.horizontal_anchor().unwrap();
            // Half-width placements reach the monitor edge on the third expand.
            for (out, back, max_steps) in [(-25, 25, 4), (25, -25, 2)] {
                for steps in 1..=max_steps {
                    let mut window = base;
                    for _ in 0..steps {
                        window = window.adjust_width_from(LEFT, anchor, out, base);
                    }
                    assert_ne!(window.width, base.width);
                    for _ in 0..steps {
                        window = window.adjust_width_from(LEFT, anchor, back, base);
                    }
                    assert_eq!(window, base, "{action:?} {out}% x{steps}");
                }
            }
        }
        // A window that started 1000 wide goes 750 and then back to 1000.
        let base = Rect {
            width: 1000,
            ..Action::BottomLeft.target(LEFT, LEFT)
        };
        let smaller = base.adjust_width_from(LEFT, HorizontalAnchor::Left, -25, base);
        assert_eq!(smaller.width, 750);
        let restored = smaller.adjust_width_from(LEFT, HorizontalAnchor::Left, 25, base);
        assert_eq!(restored, base);
    }

    #[test]
    fn offcenter_expansion_stops_at_nearest_available_boundary() {
        let current = Rect {
            x: -1700,
            y: 320,
            width: 800,
            height: 500,
        };
        for (anchor, expected_x, expected_width) in [
            (HorizontalAnchor::Left, -1700, 1700),
            (HorizontalAnchor::Right, -1920, 1020),
            (HorizontalAnchor::Center, -1920, 1240),
        ] {
            let mut window = current;
            for _ in 0..20 {
                window = window.adjust_width_from(LEFT, anchor, 25, current);
            }
            assert_eq!(
                window,
                Rect {
                    x: expected_x,
                    width: expected_width,
                    ..current
                }
            );
        }
        assert_eq!(
            HorizontalAnchor::for_window(LEFT, current),
            HorizontalAnchor::Left
        );
        assert_eq!(
            HorizontalAnchor::for_window(LEFT, Action::Right.target(LEFT, LEFT)),
            HorizontalAnchor::Right
        );
        assert_eq!(
            HorizontalAnchor::for_window(LEFT, Action::Center.target(LEFT, LEFT)),
            HorizontalAnchor::Center
        );
    }

    #[test]
    fn width_minimum_and_rounding_do_not_drift_the_anchor() {
        let base = Rect {
            x: -1441,
            y: 51,
            width: 961,
            height: 703,
        };
        let mut current = base;
        for _ in 0..80 {
            current = current.adjust_width_from(LEFT, HorizontalAnchor::Center, -25, base);
            assert!(current.width >= 1);
            assert!((2 * current.x + current.width - 2 * base.x - base.width).abs() <= 1);
            assert_eq!((current.y, current.height), (base.y, base.height));
        }
        assert_eq!(current.width, 1);
        for anchor in [HorizontalAnchor::Right, HorizontalAnchor::Center] {
            let requested = base.adjust_width(LEFT, anchor, -25);
            let actual = Rect {
                width: 850,
                ..requested
            };
            let aligned = base.align_width_result(requested, actual);
            if anchor == HorizontalAnchor::Right {
                assert_eq!(aligned.x + aligned.width, base.x + base.width);
            } else {
                assert!((2 * aligned.x + aligned.width - 2 * base.x - base.width).abs() <= 1);
            }
        }
    }
    #[test]
    fn growth_preserves_each_anchor_on_negative_origin_monitor() {
        let area = Rect {
            x: -2000,
            y: -1000,
            width: 2000,
            height: 1000,
        };
        for (action, x, y) in [
            (Action::TopLeft, -2000, -1000),
            (Action::TopRight, -1150, -1000),
            (Action::BottomLeft, -2000, -575),
            (Action::BottomRight, -1150, -575),
        ] {
            assert_eq!(
                action.grown_target(area, action.target(area, area), 1.15),
                Rect {
                    x,
                    y,
                    width: 1150,
                    height: 575
                }
            );
        }
        for (action, expected) in [
            (
                Action::Left,
                Rect {
                    x: -2000,
                    y: -1000,
                    width: 1150,
                    height: 1000,
                },
            ),
            (
                Action::Right,
                Rect {
                    x: -1150,
                    y: -1000,
                    width: 1150,
                    height: 1000,
                },
            ),
            (
                Action::Top,
                Rect {
                    x: -2000,
                    y: -1000,
                    width: 2000,
                    height: 575,
                },
            ),
            (
                Action::Bottom,
                Rect {
                    x: -2000,
                    y: -575,
                    width: 2000,
                    height: 575,
                },
            ),
        ] {
            assert_eq!(
                action.grown_target(area, action.target(area, area), 1.15),
                expected
            );
        }
        let current = Rect {
            width: 800,
            height: 400,
            ..area
        };
        let base = Action::Center.target(area, current);
        assert_eq!(
            Action::Center.grown_target(area, base, 1.15),
            Rect {
                x: -1575,
                y: -788,
                width: 1150,
                height: 575
            }
        );
        assert_eq!(Action::Center.grown_target(area, base, 100.0), area);
    }
    #[test]
    fn quarters_are_relative_to_secondary_work_area() {
        assert_eq!(
            Action::TopLeft.target(LEFT, LEFT),
            Rect {
                x: -1920,
                y: 80,
                width: 960,
                height: 520
            }
        );
        assert_eq!(
            Action::BottomRight.target(LEFT, LEFT),
            Rect {
                x: -960,
                y: 600,
                width: 960,
                height: 520
            }
        );
    }
    #[test]
    fn odd_dimensions_have_no_missing_pixel() {
        let area = Rect {
            x: 0,
            y: -1001,
            width: 1921,
            height: 1001,
        };
        let left = Action::Left.target(area, area);
        let right = Action::Right.target(area, area);
        assert_eq!(left.width + right.width, area.width);
        assert_eq!(left.x + left.width, right.x);
    }
    #[test]
    fn monitor_uses_overlap_and_offscreen_fallback() {
        let right = Rect { x: 0, ..LEFT };
        assert_eq!(
            monitor_for(
                Rect {
                    x: -1000,
                    y: 100,
                    width: 1200,
                    height: 500
                },
                &[LEFT, right]
            ),
            Some(0)
        );
        assert_eq!(
            monitor_for(
                Rect {
                    x: 4000,
                    y: 0,
                    width: 500,
                    height: 500
                },
                &[LEFT, right]
            ),
            Some(1)
        );
        assert_eq!(monitor_for(LEFT, &[]), None);
    }
    #[test]
    fn center_resizes_both_dimensions_after_every_placement() {
        let expected = Rect {
            x: -1440,
            y: 340,
            width: 960,
            height: 520,
        };
        for previous in Action::POSITIONS {
            let current = previous.target(LEFT, LEFT);
            assert_eq!(
                Action::Center.target(LEFT, current),
                expected,
                "after {previous:?}"
            );
        }
        for size in [100, 9000] {
            assert_eq!(
                Action::Center.target(
                    LEFT,
                    Rect {
                        width: size,
                        height: size,
                        ..LEFT
                    }
                ),
                expected
            );
        }
        let odd = Rect {
            x: -1921,
            y: -1001,
            width: 1921,
            height: 1001,
        };
        let target = Action::Center.target(odd, odd);
        assert_eq!((target.width, target.height), (960, 500));
        let left = target.x - odd.x;
        let top = target.y - odd.y;
        assert!((left - (odd.width - target.width - left)).abs() <= 1);
        assert!((top - (odd.height - target.height - top)).abs() <= 1);
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;
    fn rect(x: i32, y: i32) -> Rect {
        Rect {
            x,
            y,
            width: 400,
            height: 400,
        }
    }
    #[test]
    fn visits_center_before_far_right_then_stops() {
        let left = rect(0, 400);
        let center = rect(400, 200);
        let right = rect(800, 400);
        assert_eq!(
            focus_neighbor(left, &[right, center], Action::FocusRight),
            Some(1)
        );
        assert_eq!(
            focus_neighbor(center, &[left, right], Action::FocusRight),
            Some(1)
        );
        assert_eq!(
            focus_neighbor(right, &[left, center], Action::FocusRight),
            None
        );
        assert_eq!(
            focus_neighbor(right, &[left, center], Action::FocusLeft),
            Some(1)
        );
    }
    #[test]
    fn a_window_in_the_same_row_or_column_wins_over_a_nearer_diagonal_one() {
        let area = Rect {
            x: 0,
            y: 0,
            width: 1600,
            height: 1000,
        };
        let source = Action::BottomRight.target(area, area);
        let beside = Action::BottomLeft.target(area, area);
        let narrow = Rect {
            x: 500,
            y: 0,
            width: 200,
            height: 500,
        };
        assert_eq!(
            focus_neighbor(source, &[narrow, beside], Action::FocusLeft),
            Some(1)
        );
        // Alone, or with the one in the row wholly past it, the diagonal wins.
        assert_eq!(
            focus_neighbor(source, &[narrow], Action::FocusLeft),
            Some(0)
        );
        let far = Rect { x: -1600, ..beside };
        assert_eq!(
            focus_neighbor(source, &[narrow, far], Action::FocusLeft),
            Some(0)
        );
        let area = Rect {
            width: 1000,
            height: 1600,
            ..area
        };
        let source = Action::BottomRight.target(area, area);
        let above = Action::TopRight.target(area, area);
        let flat = Rect {
            x: 0,
            y: 500,
            width: 500,
            height: 200,
        };
        assert_eq!(
            focus_neighbor(source, &[flat, above], Action::FocusUp),
            Some(1)
        );
    }
    #[test]
    fn directions_ignore_wrong_axis_and_identical_bounds() {
        let current = rect(-800, -400);
        let windows = [
            current,
            rect(-1200, -400),
            rect(-400, -400),
            rect(-800, -800),
            rect(-800, 0),
        ];
        for (action, expected) in [
            (Action::FocusLeft, 1),
            (Action::FocusRight, 2),
            (Action::FocusUp, 3),
            (Action::FocusDown, 4),
        ] {
            assert_eq!(focus_neighbor(current, &windows, action), Some(expected));
        }
        assert_eq!(
            focus_neighbor(current, &[current], Action::FocusRight),
            None
        );
        assert_eq!(focus_neighbor(current, &[], Action::FocusDown), None);
    }
    #[test]
    fn ties_keep_z_order_and_overlapping_windows_are_reachable() {
        let current = rect(0, 0);
        assert_eq!(
            focus_neighbor(current, &[rect(100, 0), rect(100, 0)], Action::FocusRight),
            Some(0)
        );
        assert_eq!(
            focus_neighbor(current, &[rect(10, 500)], Action::FocusRight),
            None
        );
    }
}

#[cfg(test)]
mod gap_tests {
    use super::*;

    #[test]
    fn adjacent_tiles_have_inner_spacing_and_outer_margins() {
        let area = Rect {
            x: -2001,
            y: 41,
            width: 2001,
            height: 1201,
        };
        for gaps in [
            SnapGaps::default(),
            SnapGaps {
                inner: 17,
                outer: 40,
            },
            SnapGaps { inner: 0, outer: 0 },
        ] {
            let left = gaps.inset(area, Action::TopLeft.target(area, area));
            let right = gaps.inset(area, Action::TopRight.target(area, area));
            let bottom = gaps.inset(area, Action::BottomLeft.target(area, area));
            assert_eq!(left.x - area.x, gaps.outer as i32);
            assert_eq!(left.y - area.y, gaps.outer as i32);
            assert_eq!(right.x - left.x - left.width, (2 * gaps.inner) as i32);
            assert_eq!(bottom.y - left.y - left.height, (2 * gaps.inner) as i32);
            assert_eq!(
                area.x + area.width - right.x - right.width,
                gaps.outer as i32
            );
            assert!(crate::is_edge_snapped(left, area, gaps));
            assert!(!crate::is_edge_snapped(
                Action::Center.target(area, area),
                area,
                gaps
            ));
        }
        let tiny = Rect {
            x: -3,
            y: 2,
            width: 3,
            height: 1,
        };
        let inset = SnapGaps {
            inner: 100,
            outer: 100,
        }
        .work_area(tiny);
        assert!(inset.width > 0 && inset.height > 0);
        assert_eq!(inset.intersection(tiny), Some(inset));
    }

    #[test]
    fn paired_resize_preserves_custom_spacing() {
        crate::set_snap_gaps(SnapGaps {
            inner: 30,
            outer: 20,
        });
        let top = Rect {
            x: 20,
            y: 20,
            width: 400,
            height: 300,
        };
        let bottom = Rect { y: 380, ..top };
        let (a, b) = resize_vertical_pair(top, bottom, true).unwrap();
        assert_eq!(b.y - a.y - a.height, 60);
        assert_eq!(a.y, top.y);
        assert_eq!(b.y + b.height, bottom.y + bottom.height);
        crate::set_snap_gaps(SnapGaps { inner: 0, outer: 0 });
    }
}
