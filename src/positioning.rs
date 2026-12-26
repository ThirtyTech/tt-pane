//! Repeated-position cycles shared by tray shortcuts and standalone CLI processes.
use crate::{
    config::{Config, Growth},
    free_space::free_corner,
    geometry::{Action, HorizontalAnchor, Rect},
    platform,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Gap {
    source: String,
    area: Rect,
    base: Rect,
    source_bounds: Rect,
    anchor: HorizontalAnchor,
    target: Rect,
    #[serde(default)]
    middle: bool,
}

impl Gap {
    fn usable_on(&self, area: Rect) -> bool {
        self.area == area
            && self.target.width > 0
            && self.target.height > 0
            && self.target.x >= area.x
            && self.target.y >= area.y
            && i64::from(self.target.x) + i64::from(self.target.width)
                <= i64::from(area.x) + i64::from(area.width)
            && i64::from(self.target.y) + i64::from(self.target.height)
                <= i64::from(area.y) + i64::from(area.height)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Cycle {
    version: u32,
    window: String,
    action: Action,
    area: Rect,
    base: Rect,
    last: Rect,
    step: u32,
    growth: Growth,
    #[serde(default)]
    middle: bool,
    #[serde(default)]
    width_anchor: Option<HorizontalAnchor>,
    #[serde(default)]
    gaps: Vec<Gap>,
    /// Sizing presses on one window, newest last, each with the rect before it,
    /// so a reversing press restores that rect exactly.
    #[serde(default)]
    undo: Vec<(Action, Rect)>,
    /// The window went into the free part of a corner; the next press gives it
    /// the whole corner.
    #[serde(default)]
    filled: bool,
}

impl Cycle {
    fn fill_gap(previous: Option<&Self>, window: &str, area: Rect, growth: Growth) -> Result<Self> {
        let gap = previous
            .filter(|p| p.version == 1)
            .and_then(|p| p.gaps.iter().rev().find(|g| g.usable_on(area)))
            .context("No saved gap on this monitor. Shrink a positioned window first.")?;
        ensure!(
            gap.source != window,
            "Select a different window to fill this gap"
        );
        Ok(Self {
            version: 1,
            window: window.to_owned(),
            action: Action::FillGap,
            area,
            middle: gap.middle,
            base: gap.target,
            last: gap.target,
            step: 0,
            growth,
            width_anchor: None,
            gaps: Vec::new(),
            undo: Vec::new(),
            filled: false,
        })
    }

    fn record_result(&mut self, previous: Option<&Self>, actual: Rect) {
        self.last = actual;
        self.gaps = previous
            .filter(|p| p.version == 1)
            .map_or_else(Vec::new, |p| p.gaps.clone());
        // A source moved by tt-pane, an occupied target, or a consumed gap is no longer free.
        self.gaps.retain(|g| {
            g.usable_on(g.area)
                && g.source != self.window
                && g.target.intersection(actual).is_none()
                && !(self.action == Action::FillGap && g.area == self.area)
        });
        let freed = if self.action.adjusts_width() {
            self.base.freed_width_gap(actual)
        } else if self.action.sizes_alone() {
            freed_strip(self.base, actual)
        } else {
            None
        };
        if let Some(target) = freed.and_then(|r| r.intersection(self.area)) {
            self.gaps.retain(|g| g.area != self.area);
            self.gaps.push(Gap {
                middle: self.middle,
                source: self.window.clone(),
                area: self.area,
                base: self.base,
                source_bounds: actual,
                anchor: self
                    .width_anchor
                    .unwrap_or_else(|| HorizontalAnchor::for_window(self.area, actual)),
                target,
            });
        }
        if self.gaps.len() > 16 {
            self.gaps.drain(..self.gaps.len() - 16);
        }
    }

    /// Individual sizing keeps the first size as its base, so repeated presses
    /// free one growing strip that fill-gap can use.
    fn size_alone(
        previous: Option<&Self>,
        window: &str,
        action: Action,
        area: Rect,
        current: Rect,
        config: &Config,
    ) -> Self {
        let previous = previous.filter(|p| {
            p.version == 1
                && p.window == window
                && p.area == area
                && p.action.sizes_alone()
                && near(p.last, current)
        });
        let base = previous.map_or(current, |p| p.base);
        // Each step keeps the edge nearer the screen edge and stays inside the
        // work area, so the reverse step can land elsewhere. A press that
        // reverses the last one puts the window back exactly where it was.
        let reverses = |pressed: Action| {
            matches!(
                (pressed, action),
                (Action::SizeTaller, Action::SizeShorter)
                    | (Action::SizeShorter, Action::SizeTaller)
                    | (Action::SizeWider, Action::SizeNarrower)
                    | (Action::SizeNarrower, Action::SizeWider)
                    | (Action::TrimTop, Action::ExtendTop)
                    | (Action::ExtendTop, Action::TrimTop)
                    | (Action::TrimBottom, Action::ExtendBottom)
                    | (Action::ExtendBottom, Action::TrimBottom)
                    | (Action::TrimLeft, Action::ExtendLeft)
                    | (Action::ExtendLeft, Action::TrimLeft)
                    | (Action::TrimRight, Action::ExtendRight)
                    | (Action::ExtendRight, Action::TrimRight)
            )
        };
        let mut undo = previous.map_or_else(Vec::new, |p| p.undo.clone());
        let last = match undo.last() {
            Some(&(pressed, before)) if reverses(pressed) => {
                undo.pop();
                before
            }
            _ => {
                let sized = action.sized_alone(area, current);
                // A press that changes nothing leaves nothing to undo.
                if sized != current {
                    undo.push((action, current));
                }
                sized
            }
        };
        if undo.len() > 32 {
            undo.drain(..undo.len() - 32);
        }
        Self {
            version: 1,
            window: window.to_owned(),
            action,
            area,
            base,
            middle: previous.map_or_else(
                || !platform::is_edge_snapped(base, area, config.gaps),
                |p| p.middle,
            ),
            last,
            step: 0,
            growth: config.growth,
            width_anchor: None,
            gaps: Vec::new(),
            undo,
            filled: false,
        }
    }

    fn adjust_width(
        previous: Option<&Self>,
        window: &str,
        action: Action,
        area: Rect,
        current: Rect,
        config: &Config,
    ) -> Self {
        let saved_gap = previous.filter(|p| p.version == 1).and_then(|p| {
            p.gaps
                .iter()
                .rev()
                .find(|g| g.source == window && g.usable_on(area) && near(g.source_bounds, current))
        });
        let previous = previous.filter(|p| {
            p.version == 1 && p.window == window && p.area == area && near(p.last, current)
        });
        let anchor = previous
            .and_then(|p| p.width_anchor.or_else(|| p.action.horizontal_anchor()))
            .or_else(|| saved_gap.map(|g| g.anchor))
            .unwrap_or_else(|| HorizontalAnchor::for_window(area, current));
        let base = previous
            .filter(|p| p.action.adjusts_width())
            .map(|p| p.base)
            .or_else(|| saved_gap.map(|g| g.base))
            .unwrap_or(current);
        let middle = previous
            .map(|p| p.middle || p.action == Action::Center)
            .or_else(|| saved_gap.map(|g| g.middle))
            .unwrap_or_else(|| !platform::is_edge_snapped(current, area, config.gaps));
        let percent =
            config.width_resize.percent as i32 * if action == Action::ShrinkWidth { -1 } else { 1 };
        Self {
            version: 1,
            window: window.to_owned(),
            action,
            area,
            base,
            middle,
            last: current.adjust_width_from(
                if !middle {
                    config.gaps.work_area(area)
                } else {
                    area
                },
                anchor,
                percent,
                base,
            ),
            step: 0,
            growth: config.growth,
            width_anchor: Some(anchor),
            gaps: Vec::new(),
            undo: Vec::new(),
            filled: false,
        }
    }

    /// Whether this press repeats the last one, on a window left where it was.
    fn continues(
        &self,
        window: &str,
        action: Action,
        area: Rect,
        current: Rect,
        growth: Growth,
    ) -> bool {
        self.version == 1
            && self.window == window
            && self.action == action
            && self.area == area
            && self.growth == growth
            // Ignore baselines produced by older placement rules (e.g. Center).
            && self.base == action.target(area, current)
            && self.step <= growth.steps
            && near(self.last, current)
    }

    fn next(
        previous: Option<&Self>,
        window: &str,
        action: Action,
        area: Rect,
        current: Rect,
        growth: Growth,
    ) -> Self {
        let previous = previous.filter(|p| p.continues(window, action, area, current, growth));
        let (base, step) = match previous {
            Some(p) if p.filled => (p.base, 0),
            Some(p) => (p.base, if p.step < growth.steps { p.step + 1 } else { 0 }),
            None => (action.target(area, current), 0),
        };
        let last = if step == 0 {
            base
        } else {
            action.grown_target(
                area,
                base,
                (1.0 + f64::from(growth.percent) / 100.0).powi(step as i32),
            )
        };
        Self {
            version: 1,
            window: window.to_owned(),
            action,
            area,
            base,
            last,
            middle: action == Action::Center,
            step,
            growth,
            width_anchor: None,
            gaps: Vec::new(),
            undo: Vec::new(),
            filled: false,
        }
    }

    /// `next` for a corner: a first press goes into the part of the corner `free`
    /// finds, if any. Not when the window is there already, so the press still
    /// does something, and not when it has the whole corner. `place` gives the
    /// bounds a target ends up at, gaps and dock included.
    #[allow(clippy::too_many_arguments)]
    fn next_in_corner(
        previous: Option<&Self>,
        window: &str,
        action: Action,
        area: Rect,
        current: Rect,
        growth: Growth,
        free: impl FnOnce(Rect) -> Option<Rect>,
        place: impl Fn(Rect) -> Rect,
    ) -> Self {
        let mut cycle = Self::next(previous, window, action, area, current, growth);
        if !previous.is_some_and(|p| p.continues(window, action, area, current, growth))
            && !near(place(cycle.base), current)
            && let Some(free) = free(cycle.base)
            && !near(place(free), current)
        {
            cycle.last = free;
            cycle.filled = true;
        }
        cycle
    }
}

/// The largest strip of `base` that `actual` no longer covers, when the window
/// shrank inside its original bounds.
fn freed_strip(base: Rect, actual: Rect) -> Option<Rect> {
    let (base_end, actual_end) = (base.x + base.width, actual.x + actual.width);
    let (base_bottom, actual_bottom) = (base.y + base.height, actual.y + actual.height);
    if actual.x < base.x
        || actual.y < base.y
        || actual_end > base_end
        || actual_bottom > base_bottom
    {
        return None;
    }
    [
        Rect {
            width: actual.x - base.x,
            ..base
        },
        Rect {
            x: actual_end,
            width: base_end - actual_end,
            ..base
        },
        Rect {
            height: actual.y - base.y,
            ..base
        },
        Rect {
            y: actual_bottom,
            height: base_bottom - actual_bottom,
            ..base
        },
    ]
    .into_iter()
    .filter(|r| r.width > 0 && r.height > 0)
    .max_by_key(|r| i64::from(r.width) * i64::from(r.height))
}

// Fractional scaling and decoration rounding can differ by a pixel across reads.
pub(crate) fn near(a: Rect, b: Rect) -> bool {
    [
        a.x.abs_diff(b.x),
        a.y.abs_diff(b.y),
        a.width.abs_diff(b.width),
        a.height.abs_diff(b.height),
    ]
    .into_iter()
    .all(|difference| difference <= 2)
}

pub(crate) fn sidecar(config: &Path, suffix: &str) -> PathBuf {
    let mut name = config.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Serialize concurrent tray/plugin/CLI requests using a separate lock file.
/// Only successful native requests advance the persisted cycle. Cache loss resets it.
pub fn apply(config: &Config, path: &Path, action: Action, window: Option<u64>) -> Result<()> {
    apply_gesture(config, path, action, window, false)
}

/// A hold enters covered middle windows from an edge, or exits them to background edges.
pub fn apply_gesture(
    config: &Config,
    path: &Path,
    action: Action,
    window: Option<u64>,
    include_hidden: bool,
) -> Result<()> {
    ensure!(
        !include_hidden || matches!(action, Action::FocusLeft | Action::FocusRight),
        "Only horizontal focus supports hold navigation"
    );
    // Capture the source before placement; focus actions resolve their destination afterward.
    #[cfg(windows)]
    let source = window.or_else(platform::foreground_handle);
    let result = apply_inner(config, path, action, window, include_hidden);
    // Focus always confirms where it landed, even when nothing lies in that
    // direction and the already-selected window keeps focus.
    #[cfg(windows)]
    if (result.is_ok() || action.focuses()) && config.focus.glow_enabled {
        let target = if action.focuses() {
            platform::foreground_handle()
        } else {
            source
        };
        if let (Some(target), Some(color)) = (target, config.focus.glow_rgb()) {
            platform::show_focus_glow(target, color);
        }
    }
    result
}

fn apply_inner(
    config: &Config,
    path: &Path,
    action: Action,
    window: Option<u64>,
    include_hidden: bool,
) -> Result<()> {
    config.validate()?;
    ensure!(
        !action.is_mode(),
        "{} is a shortcut mode; press its shortcut while tt-pane is running",
        action.label()
    );
    platform::set_snap_gaps(config.gaps);
    let visibility = if include_hidden {
        platform::FocusVisibility::Hold
    } else if !config.focus.include_middle_windows {
        platform::FocusVisibility::BackgroundOnly
    } else if config.focus.visibility_filter_enabled {
        platform::FocusVisibility::MoreThanPercent(config.focus.minimum_visible_percent)
    } else {
        platform::FocusVisibility::IncludeHidden
    };
    // Resolve symlinks when the config exists so aliases share one cycle.
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let tiling = config.tiling.enabled || sidecar(&path, ".tiling.json").exists();
    // Snaps stop short of the dock panel, so focus looks for them beside it too.
    platform::set_snap_panel(if action.focuses() && config.dock.enabled {
        crate::dock::Dock::load(&path)
            .ok()
            .and_then(|dock| dock.panel())
            .map(|panel| (panel, config.dock.edge))
    } else {
        None
    });
    #[cfg(not(any(windows, target_os = "linux")))]
    if action.focuses() && !tiling {
        return platform::focus_window_filtered(window, action, visibility, &[]);
    }
    #[cfg(any(windows, target_os = "linux"))]
    if action.focuses() && !sidecar(&path, ".centered.json").exists() && !tiling {
        return platform::focus_window_filtered(window, action, visibility, &[]);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(sidecar(&path, ".cycle.lock"))
        .context("Open positioning cycle lock")?;
    lock.lock().context("Lock positioning cycle")?;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if action == Action::UndoResize {
        return crate::undo::undo(config, &path);
    }
    if action == Action::Dock {
        ensure!(platform::dock_supported(), platform::DOCK_UNSUPPORTED);
        return crate::dock::toggle(config, &path, window);
    }
    // Positioning a docked window by any other means takes it out of the dock.
    if !action.focuses() && platform::dock_supported() {
        crate::dock::release(&path, window)?;
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if action.resizes() {
        let recording = crate::undo::Recording::start(config, &path, window);
        let moved = position(config, &path, action, window, visibility, tiling)?;
        return recording.finish(config, &path, moved);
    }
    position(config, &path, action, window, visibility, tiling).map(drop)
}

/// Focus or place the window, with the cycle lock held. Returns the windows a
/// shared edge or boundary moved, neighbors included.
fn position(
    config: &Config,
    path: &Path,
    action: Action,
    window: Option<u64>,
    visibility: platform::FocusVisibility,
    tiling: bool,
) -> Result<Vec<crate::undo::Moved>> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if let Some(moved) = crate::tiling::action(config, path, action, window)? {
        return Ok(moved);
    }
    // Centered groups are Windows and GNOME only; macOS focus falls through here.
    #[cfg(target_os = "macos")]
    if action.focuses() {
        return platform::focus_window_filtered(window, action, visibility, &[])
            .map(|()| Vec::new());
    }
    #[cfg(any(windows, target_os = "linux"))]
    let mut group = crate::centered::Group::load(path)?;
    #[cfg(any(windows, target_os = "linux"))]
    let group_before = group.clone();
    #[cfg(any(windows, target_os = "linux"))]
    group.prune();
    #[cfg(any(windows, target_os = "linux"))]
    if action.focuses() {
        // Focusing a centered member glides it into the center (experimental).
        let result = platform::with_snap_animation(config.animation.duration(), || {
            if visibility == platform::FocusVisibility::Hold
                || !group.focus(
                    window,
                    action,
                    platform::FocusVisibility::IncludeHidden,
                    config.center_layout,
                )?
            {
                platform::focus_window_with_members(
                    window,
                    action,
                    visibility,
                    &group.exit_members(window, action),
                    &group.handles(),
                )?;
                group.refresh(config.center_layout)?;
            }
            if config.focus.lower_centered_windows {
                group.lower_for_focus(&mut Default::default(), config.gaps)?;
            }
            Ok(())
        });
        if group != group_before {
            group.save(path)?;
        }
        return result.map(|()| Vec::new());
    }
    let state_path = sidecar(path, ".cycle.json");
    // With no window above or below to share a boundary with, Up/Down resize
    // the window alone: Up makes it shorter, Down taller.
    let mut moved = Vec::new();
    let action = if action.adjusts_pair() {
        // Paired moves, newest last, so pressing back undoes each exactly.
        let pair_path = sidecar(path, ".pair.json");
        let mut moves: Vec<platform::PairMove> = std::fs::read(&pair_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        match platform::resize_pair(window, action == Action::ResizeUp, moves.last())? {
            Some(done) => {
                moved = crate::undo::paired(&done);
                if done.restored {
                    moves.pop();
                } else {
                    moves.push(done);
                }
                if moves.len() > 32 {
                    moves.drain(..moves.len() - 32);
                }
                let mut file = tempfile::NamedTempFile::new_in(parent)?;
                file.write_all(&serde_json::to_vec(&moves)?)?;
                file.persist(&pair_path)
                    .map_err(|e| e.error)
                    .context("Save paired resize state")?;
                action
            }
            None if action == Action::ResizeUp => Action::SizeShorter,
            None => Action::SizeTaller,
        }
    } else {
        action
    };
    if action.adjusts_pair() {
        #[cfg(any(windows, target_os = "linux"))]
        {
            group.prune();
            if group != group_before {
                group.save(path)?;
            }
        }
        // Both windows changed. Discard stale growth baselines and saved gaps.
        match std::fs::remove_file(&state_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("Reset positioning state after paired resize"),
        }
        return Ok(moved);
    }
    let previous: Option<Cycle> = match File::open(&state_path) {
        Ok(file) => serde_json::from_reader(file.take(64 * 1024)).ok(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("Read positioning cycle"),
    };
    if action == Action::FillGap {
        ensure!(
            previous
                .as_ref()
                .is_some_and(|p| p.version == 1 && !p.gaps.is_empty()),
            "No saved gap. Shrink a positioned window first."
        );
    }
    let mut next = None;
    // Snaps stop short of the dock panel where it covers them.
    let mut dock = if config.dock.enabled && crate::dock::Dock::exists(path) {
        Some(crate::dock::Dock::load(path)?)
    } else {
        None
    };
    let dock_panel = dock.as_ref().and_then(|d| d.panel());
    let mut squeeze: Option<(String, Rect, Rect)> = None;
    // A corner snap goes beside the windows already in that corner first. Read
    // them before the snap starts using the native connection. Tiling keeps its
    // tiles out of snapped windows' way itself.
    let corner = matches!(
        action,
        Action::TopLeft | Action::TopRight | Action::BottomLeft | Action::BottomRight
    );
    let others = if corner && !crate::tiling::active(config, path) {
        platform::stacked_windows().unwrap_or_default()
    } else {
        Vec::new()
    };
    #[cfg(any(windows, target_os = "linux"))]
    let centered = group.handles();
    #[cfg(target_os = "macos")]
    let centered = Vec::new();
    // Animate this single-window snap from its live bounds,
    // snapped or not. Tiling and group moves above and below stay instant.
    let actual = platform::with_snap_animation(config.animation.duration(), || {
        platform::apply_with(window, &mut |id, area, current| {
            let panel = dock_panel
                .filter(|&panel| platform::dock::intersects(area, panel))
                .map(|panel| (panel, config.dock.edge));
            let clear = |rect: Rect| match panel {
                Some((panel, edge)) => platform::dock::avoid(
                    rect,
                    panel,
                    edge,
                    platform::dock::snap_gap(config.gaps.inner),
                ),
                None => rect,
            };
            let mut cycle = if action == Action::FillGap {
                Cycle::fill_gap(previous.as_ref(), id, area, config.growth)?
            } else if action.adjusts_width() {
                Cycle::adjust_width(previous.as_ref(), id, action, area, current, config)
            } else if action.sizes_alone() {
                Cycle::size_alone(previous.as_ref(), id, action, area, current, config)
            } else if corner {
                let others: Vec<_> = others.iter().filter(|w| w.id != id).cloned().collect();
                Cycle::next_in_corner(
                    previous.as_ref(),
                    id,
                    action,
                    area,
                    current,
                    config.growth,
                    |corner| free_corner(corner, area, config.gaps, panel, &others, &centered),
                    |rect| clear(config.gaps.inset(area, rect)),
                )
            } else {
                Cycle::next(previous.as_ref(), id, action, area, current, config.growth)
            };
            if Action::POSITIONS.contains(&action) && action != Action::Center {
                cycle.last = config.gaps.inset(area, cycle.last);
            } else if action == Action::FillGap {
                // The saved strip already has its outer margins. Add spacing only
                // along the source boundary, and leave floating-window strips alone.
                if let Some(gap) = previous
                    .as_ref()
                    .and_then(|p| p.gaps.iter().rev().find(|g| g.usable_on(area)))
                    && !gap.middle
                    && platform::is_edge_snapped(gap.source_bounds, area, config.gaps)
                {
                    let spacing = config.gaps.inner * 2;
                    let source = gap.source_bounds;
                    cycle.last = if gap.target.x >= source.x + source.width {
                        crate::geometry::inset_rect(cycle.last, spacing, 0, 0, 0)
                    } else if gap.target.y >= source.y + source.height {
                        crate::geometry::inset_rect(cycle.last, 0, spacing, 0, 0)
                    } else if gap.target.y + gap.target.height <= source.y {
                        crate::geometry::inset_rect(cycle.last, 0, 0, 0, spacing)
                    } else {
                        crate::geometry::inset_rect(cycle.last, 0, 0, spacing, 0)
                    };
                }
            }
            let original = cycle.last;
            cycle.last = clear(original);
            if cycle.last != original {
                squeeze = Some((id.to_owned(), original, cycle.last));
            }
            let target = cycle.last;
            next = Some(cycle);
            Ok(target)
        })
    })?;
    if let (Some(dock), Some((id, original, _))) = (dock.as_mut(), squeeze)
        && let Some(handle) = id.rsplit(':').next().and_then(|s| s.parse().ok())
    {
        dock.remember_squeeze(handle, &id, original, actual);
        dock.save(path)?;
    }
    if let Some(mut cycle) = next {
        cycle.record_result(previous.as_ref(), actual);
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&serde_json::to_vec(&cycle)?)?;
        file.persist(&state_path)
            .map_err(|e| e.error)
            .context("Save positioning cycle")?;
        #[cfg(any(windows, target_os = "linux"))]
        {
            let result = if action == Action::Center {
                group.register(&cycle.window, actual);
                match cycle.window.rsplit(':').next().and_then(|s| s.parse().ok()) {
                    Some(handle) => group.arrange(handle, config.center_layout),
                    None => Ok(()),
                }
            } else if action.adjusts_width()
                && cycle.width_anchor == Some(HorizontalAnchor::Center)
                && group.resize(&cycle.window, actual)
            {
                // A member resized around its center stays in its group.
                group.refresh(config.center_layout)
            } else {
                group.remove(&cycle.window);
                group.refresh(config.center_layout)
            };
            if group != group_before {
                group.save(path)?;
            }
            result?;
        }
    }
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    if tiling {
        crate::tiling::settle(config, path)?;
    }
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: Rect = Rect {
        x: -2000,
        y: 40,
        width: 2000,
        height: 1200,
    };
    const CURRENT: Rect = Rect {
        x: -1800,
        y: 100,
        width: 800,
        height: 600,
    };

    fn shrink(previous: Option<&Cycle>, source: &str, area: Rect, current: Rect) -> Cycle {
        let mut cycle = Cycle::adjust_width(
            previous,
            source,
            Action::ShrinkWidth,
            area,
            current,
            &Config::default(),
        );
        cycle.record_result(previous, cycle.last);
        cycle
    }

    #[test]
    fn sizing_a_window_alone_leaves_a_gap_to_fill() {
        let size = |previous: Option<&Cycle>, action, current| {
            let mut cycle = Cycle::size_alone(
                previous,
                "source",
                action,
                AREA,
                current,
                &Config::default(),
            );
            cycle.record_result(previous, cycle.last);
            cycle
        };
        // Bottom-left window: narrowing keeps its left edge, freeing its right side.
        let base = Action::BottomLeft.target(AREA, CURRENT);
        let first = size(None, Action::SizeNarrower, base);
        let second = size(Some(&first), Action::SizeNarrower, first.last);
        assert_eq!(second.base, base);
        let gap = second.gaps[0].target;
        assert_eq!(gap.x, second.last.x + second.last.width);
        assert_eq!(gap.x + gap.width, base.x + base.width);
        assert_eq!((gap.y, gap.height), (base.y, base.height));
        let filled = Cycle::fill_gap(Some(&second), "destination", AREA, Growth::default());
        assert_eq!(filled.unwrap().last, gap);
        // Shorter frees the top strip of a bottom window.
        let shorter = size(None, Action::SizeShorter, base);
        let gap = shorter.gaps[0].target;
        assert_eq!((gap.y, gap.y + gap.height), (base.y, shorter.last.y));
        // Growing back to the original size leaves nothing to fill.
        let wider = size(Some(&first), Action::SizeWider, first.last);
        assert!(wider.gaps.is_empty());
    }

    #[test]
    fn reversing_a_sizing_press_returns_the_window_exactly_where_it_was() {
        let press = |previous: Option<Cycle>, action, current| {
            let mut cycle = Cycle::size_alone(
                previous.as_ref(),
                "terminal",
                action,
                AREA,
                current,
                &Config::default(),
            );
            cycle.record_result(previous.as_ref(), cycle.last);
            cycle
        };
        let run = |start: Rect, actions: &[Action]| {
            let mut cycle: Option<Cycle> = None;
            let mut current = start;
            for &action in actions {
                let next = press(cycle, action, current);
                current = next.last;
                cycle = Some(next);
            }
            current
        };
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let starts = [
            // Growing moves it nearer the bottom, so the step back keeps the
            // other edge: it used to land 60 px lower than it started.
            rect(-1800, 320, 800, 600),
            CURRENT,
        ];
        let (taller, shorter) = (Action::SizeTaller, Action::SizeShorter);
        let (wider, narrower) = (Action::SizeWider, Action::SizeNarrower);
        for start in starts {
            for presses in 1..=3 {
                for (grow, shrink) in [(taller, shorter), (shorter, taller), (wider, narrower)] {
                    let mut actions = vec![grow; presses];
                    actions.extend(vec![shrink; presses]);
                    assert_eq!(run(start, &actions), start, "{start:?} {actions:?}");
                }
            }
        }
        // Growing hits the work area's edge and is clamped; one press back
        // still restores it, and a press that could grow no further isn't kept.
        let clamped = rect(-1800, 60, 800, 1170);
        assert_eq!(run(clamped, &[taller, shorter]), clamped);
        assert_eq!(run(clamped, &[taller, taller, shorter]), clamped);
        assert_eq!(run(clamped, &[shorter, shorter, taller, taller]), clamped);
        // Shift and Ctrl on the same edge undo each other, even when the work
        // area's edge stopped the push after 20 px.
        let near_top = rect(-1800, AREA.y + 20, 800, 500);
        for (trim, extend) in [
            (Action::TrimTop, Action::ExtendTop),
            (Action::TrimBottom, Action::ExtendBottom),
            (Action::TrimLeft, Action::ExtendLeft),
            (Action::TrimRight, Action::ExtendRight),
        ] {
            assert_eq!(run(near_top, &[extend, trim]), near_top, "{extend:?}");
            assert_eq!(run(near_top, &[trim, trim, extend, extend]), near_top);
        }
        // The old step landed elsewhere for the first start.
        let start = starts[0];
        let grown = taller.sized_alone(AREA, start);
        assert_ne!(shorter.sized_alone(AREA, grown), start);
        // A press that changes nothing doesn't have to be undone first.
        let full = rect(-1800, AREA.y, 800, AREA.height);
        let after = run(full, &[taller, shorter]);
        assert_eq!(after, shorter.sized_alone(AREA, full));
        // Pressing past the start keeps stepping, and a moved window starts over.
        assert_eq!(
            run(CURRENT, &[taller, shorter, shorter]),
            shorter.sized_alone(AREA, CURRENT)
        );
        let moved = press(None, taller, CURRENT);
        let elsewhere = rect(-1700, 200, 800, 600);
        assert_eq!(
            press(Some(moved), shorter, elsewhere).last,
            shorter.sized_alone(AREA, elsewhere)
        );
    }

    #[test]
    fn gaps_survive_window_switches_and_are_consumed_once() {
        let base = Action::BottomLeft.target(AREA, CURRENT);
        let first = shrink(None, "source", AREA, base);
        let second = shrink(Some(&first), "source", AREA, first.last);
        assert_eq!(
            second.gaps[0].target.x + second.gaps[0].target.width,
            base.x + base.width
        );
        let persisted: Cycle =
            serde_json::from_str(&serde_json::to_string(&second).unwrap()).unwrap();
        assert!(Cycle::fill_gap(Some(&persisted), "source", AREA, Growth::default()).is_err());
        let mut filled =
            Cycle::fill_gap(Some(&persisted), "destination", AREA, Growth::default()).unwrap();
        assert_eq!(filled.last, base.freed_width_gap(second.last).unwrap());
        filled.record_result(Some(&persisted), filled.last);
        assert!(Cycle::fill_gap(Some(&filled), "third", AREA, Growth::default()).is_err());
        // A later shrink starts a fresh gap beside the now smaller source, excluding the filled slot.
        let next = shrink(Some(&filled), "source", AREA, second.last);
        assert_eq!(next.gaps[0].target.intersection(filled.last), None);
    }

    #[test]
    fn saved_gap_keeps_original_baseline_after_unrelated_action() {
        let base = Action::BottomLeft.target(AREA, CURRENT);
        let source = shrink(None, "source", AREA, base);
        let mut other = Cycle::next(
            Some(&source),
            "other",
            Action::TopRight,
            AREA,
            CURRENT,
            Growth::default(),
        );
        other.record_result(Some(&source), other.last);
        let next = shrink(Some(&other), "source", AREA, source.last);
        assert_eq!(next.base, base);
        assert!(next.gaps[0].target.width > source.gaps[0].target.width);
        let mut moved = Cycle::next(
            Some(&next),
            "source",
            Action::Top,
            AREA,
            next.last,
            Growth::default(),
        );
        moved.record_result(Some(&next), moved.last);
        assert!(moved.gaps.is_empty());
    }

    #[test]
    fn gaps_are_scoped_to_monitors_and_removed_when_expanded_away() {
        let source = shrink(None, "one", AREA, Action::BottomLeft.target(AREA, AREA));
        let other_area = Rect { x: 0, ..AREA };
        let other = shrink(
            Some(&source),
            "two",
            other_area,
            Action::BottomRight.target(other_area, other_area),
        );
        assert_eq!(other.gaps.len(), 2);
        let mut fill = Cycle::fill_gap(Some(&other), "three", AREA, Growth::default()).unwrap();
        assert!(fill.last.x < 0);
        fill.record_result(Some(&other), fill.last);
        assert_eq!(fill.gaps.len(), 1);
        assert_eq!(fill.gaps[0].area, other_area);
        assert!(Cycle::fill_gap(Some(&fill), "four", AREA, Growth::default()).is_err());
        let mut expanded = Cycle::adjust_width(
            Some(&fill),
            "two",
            Action::ExpandWidth,
            other_area,
            other.last,
            &Config::default(),
        );
        // Application result reaches the original baseline, eliminating the gap.
        expanded.record_result(Some(&fill), other.base);
        assert!(expanded.gaps.is_empty());
    }

    #[test]
    fn width_actions_keep_anchor_past_saturation_without_resetting() {
        let config = Config {
            gaps: crate::geometry::SnapGaps { inner: 0, outer: 0 },
            ..Config::default()
        };
        for placement in [Action::BottomLeft, Action::BottomRight, Action::Center] {
            let mut cycle = Cycle::next(None, "window", placement, AREA, CURRENT, config.growth);
            let base = cycle.last;
            let mut previous_width = base.width;
            for _ in 0..4 {
                cycle = Cycle::adjust_width(
                    Some(&cycle),
                    "window",
                    Action::ShrinkWidth,
                    AREA,
                    cycle.last,
                    &config,
                );
                assert!(cycle.last.width < previous_width);
                previous_width = cycle.last.width;
                assert_eq!((cycle.last.y, cycle.last.height), (base.y, base.height));
            }
            for _ in 0..30 {
                cycle = Cycle::adjust_width(
                    Some(&cycle),
                    "window",
                    Action::ExpandWidth,
                    AREA,
                    cycle.last,
                    &config,
                );
                assert!(cycle.last.width >= previous_width);
                previous_width = cycle.last.width;
            }
            assert_eq!(cycle.last.width, AREA.width);
            cycle = Cycle::adjust_width(
                Some(&cycle),
                "window",
                Action::ShrinkWidth,
                AREA,
                cycle.last,
                &config,
            );
            // Steps follow the ladder through the 1000px placement: 1000 * 1.25^2.
            assert_eq!(cycle.last.width, 1563);
            assert_eq!(cycle.width_anchor, placement.horizontal_anchor());
            assert_eq!(
                cycle.last.x,
                match placement {
                    Action::BottomLeft => -2000,
                    Action::BottomRight => -1563,
                    _ => -1782,
                }
            );
            let moved = Rect {
                x: -1000,
                y: 100,
                width: 800,
                height: 400,
            };
            cycle = Cycle::adjust_width(
                Some(&cycle),
                "other-window",
                Action::ShrinkWidth,
                AREA,
                moved,
                &config,
            );
            assert_eq!(cycle.base, moved);
            assert_eq!(cycle.width_anchor, Some(HorizontalAnchor::Right));
        }
    }

    #[test]
    fn fully_grown_center_keeps_gap_free_width_and_fill_behavior() {
        let config = Config::default();
        let mut cycle = Cycle::next(None, "middle", Action::Center, AREA, CURRENT, config.growth);
        cycle.last = AREA;
        cycle.middle = true;
        for action in [Action::ShrinkWidth; 2]
            .into_iter()
            .chain([Action::ExpandWidth; 12])
        {
            let before = cycle.clone();
            cycle =
                Cycle::adjust_width(Some(&before), "middle", action, AREA, before.last, &config);
            cycle.record_result(Some(&before), cycle.last);
            assert!(cycle.middle);
            assert_eq!((cycle.last.y, cycle.last.height), (AREA.y, AREA.height));
            for gap in &cycle.gaps {
                assert!(gap.middle);
            }
        }
        assert_eq!(cycle.last, AREA);
    }

    #[test]
    fn center_replaces_old_full_height_baseline_then_grows_and_resets() {
        let mut previous = Cycle::next(
            None,
            "one",
            Action::Center,
            AREA,
            CURRENT,
            Growth::default(),
        );
        previous.base = Rect {
            x: -1500,
            y: 40,
            width: 1000,
            height: 1200,
        };
        previous.last = previous.base;
        let mut cycle = Cycle::next(
            Some(&previous),
            "one",
            Action::Center,
            AREA,
            previous.last,
            previous.growth,
        );
        let base = Rect {
            x: -1500,
            y: 340,
            width: 1000,
            height: 600,
        };
        assert_eq!((cycle.step, cycle.last), (0, base));
        for expected_step in [1, 2, 3, 0] {
            cycle = Cycle::next(
                Some(&cycle),
                "one",
                Action::Center,
                AREA,
                cycle.last,
                cycle.growth,
            );
            assert_eq!(cycle.step, expected_step);
            assert!(cycle.last.height < AREA.height);
            assert!((2 * (cycle.last.x - AREA.x) + cycle.last.width - AREA.width).abs() <= 1);
            assert!((2 * (cycle.last.y - AREA.y) + cycle.last.height - AREA.height).abs() <= 1);
        }
        assert_eq!(cycle.last, base);
    }

    #[test]
    fn three_growth_steps_then_original_for_every_anchor() {
        for action in Action::POSITIONS {
            let base = Cycle::next(None, "window", action, AREA, CURRENT, Growth::default());
            let first = Cycle::next(Some(&base), "window", action, AREA, base.last, base.growth);
            let second = Cycle::next(
                Some(&first),
                "window",
                action,
                AREA,
                first.last,
                first.growth,
            );
            let third = Cycle::next(
                Some(&second),
                "window",
                action,
                AREA,
                second.last,
                second.growth,
            );
            let reset = Cycle::next(
                Some(&third),
                "window",
                action,
                AREA,
                third.last,
                third.growth,
            );
            assert_eq!(
                (base.step, first.step, second.step, third.step, reset.step),
                (0, 1, 2, 3, 0)
            );
            assert_eq!(reset.last, base.last, "{action:?}");
            assert_eq!(
                first.last.width,
                (f64::from(base.last.width) * 1.15)
                    .round()
                    .min(f64::from(AREA.width)) as i32
            );
            assert_eq!(
                second.last.height,
                (f64::from(base.last.height) * 1.3225)
                    .round()
                    .min(f64::from(AREA.height)) as i32
            );
            assert_eq!(third.last.intersection(AREA), Some(third.last));
            assert_eq!(
                third.last.height,
                (f64::from(base.last.height) * 1.520875)
                    .round()
                    .min(f64::from(AREA.height)) as i32
            );
        }
    }

    /// Presses `action` on a window at `current` beside `others`, gaps included.
    fn snap(
        previous: Option<&Cycle>,
        action: Action,
        current: Rect,
        others: &[Rect],
        growth: Growth,
    ) -> Cycle {
        let gaps = crate::geometry::SnapGaps::default();
        let others: Vec<_> = others
            .iter()
            .zip(1..)
            .map(|(&bounds, handle)| platform::StackedWindow {
                handle,
                id: format!("test:{handle}"),
                bounds,
            })
            .collect();
        let place = |rect| gaps.inset(AREA, rect);
        let mut cycle = Cycle::next_in_corner(
            previous,
            "snapped",
            action,
            AREA,
            current,
            growth,
            |corner| free_corner(corner, AREA, gaps, None, &others, &[]),
            place,
        );
        let actual = place(cycle.last);
        cycle.record_result(previous, actual);
        cycle
    }

    #[test]
    fn a_corner_press_fills_the_free_part_then_the_whole_corner_then_grows() {
        let gaps = crate::geometry::SnapGaps::default();
        for action in [
            Action::TopLeft,
            Action::TopRight,
            Action::BottomLeft,
            Action::BottomRight,
        ] {
            for growth in [
                Growth::default(),
                Growth {
                    percent: 15,
                    steps: 0,
                },
            ] {
                let whole = gaps.inset(AREA, action.target(AREA, CURRENT));
                let half = Rect {
                    width: whole.width / 2,
                    ..whole
                };
                let filled = snap(None, action, CURRENT, &[half], growth);
                assert!(filled.filled);
                assert_eq!(filled.last.intersection(half), None);
                assert_eq!(
                    filled.last.x,
                    half.x + half.width + gaps.inner as i32 * 2,
                    "{action:?}"
                );
                assert_eq!(filled.last.x + filled.last.width, whole.x + whole.width);
                assert_eq!((filled.last.y, filled.last.height), (whole.y, whole.height));
                // The state is shared by separate processes through a file.
                let filled: Cycle =
                    serde_json::from_str(&serde_json::to_string(&filled).unwrap()).unwrap();
                let mut cycle = snap(Some(&filled), action, filled.last, &[half], growth);
                assert_eq!((cycle.last, cycle.filled), (whole, false));
                for _ in 0..growth.steps {
                    let next = snap(Some(&cycle), action, cycle.last, &[half], growth);
                    assert!(next.last.width > cycle.last.width);
                    cycle = next;
                }
                cycle = snap(Some(&cycle), action, cycle.last, &[half], growth);
                assert_eq!(cycle.last, whole);
                // Moved away, by hand or with another shortcut, it starts over.
                let dragged = snap(Some(&cycle), action, CURRENT, &[half], growth);
                assert_eq!(dragged.last, filled.last);
                let mut away = Cycle::next(
                    Some(&cycle),
                    "snapped",
                    Action::Right,
                    AREA,
                    cycle.last,
                    growth,
                );
                away.record_result(Some(&cycle), away.last);
                let back = snap(Some(&away), action, away.last, &[half], growth);
                assert_eq!(back.last, filled.last);
                // Another window's snap replaces the saved cycle. The window goes
                // on from where it is instead of standing still or shrinking.
                let lost = snap(None, action, filled.last, &[half], growth);
                assert_eq!(lost.last, whole);
                let lost = snap(None, action, whole, &[half], growth);
                assert_eq!(lost.last, whole);
            }
        }
    }

    #[test]
    fn an_empty_corner_and_older_saved_state_snap_as_before() {
        let whole = Action::TopLeft.target(AREA, CURRENT);
        let cycle = snap(None, Action::TopLeft, CURRENT, &[], Growth::default());
        assert_eq!((cycle.base, cycle.filled), (whole, false));
        let mut saved = serde_json::to_value(&cycle).unwrap();
        saved.as_object_mut().unwrap().remove("filled").unwrap();
        let old: Cycle = serde_json::from_value(saved).unwrap();
        let next = snap(
            Some(&old),
            Action::TopLeft,
            old.last,
            &[],
            Growth::default(),
        );
        assert_eq!(next.step, 1);
    }

    #[test]
    fn changes_start_a_new_cycle() {
        let base = Cycle::next(
            None,
            "one",
            Action::Center,
            AREA,
            CURRENT,
            Growth::default(),
        );
        let growth = Cycle::next(
            Some(&base),
            "one",
            Action::Center,
            AREA,
            base.last,
            base.growth,
        );
        for (id, action, area, current, settings) in [
            ("two", growth.action, AREA, growth.last, growth.growth),
            ("one", Action::TopLeft, AREA, growth.last, growth.growth),
            (
                "one",
                growth.action,
                Rect { x: 0, ..AREA },
                growth.last,
                growth.growth,
            ),
            ("one", growth.action, AREA, CURRENT, growth.growth),
            (
                "one",
                growth.action,
                AREA,
                growth.last,
                Growth {
                    percent: 20,
                    steps: 1,
                },
            ),
        ] {
            let next = Cycle::next(Some(&growth), id, action, area, current, settings);
            assert_eq!(next.step, 0);
            assert_eq!(next.last, action.target(area, current));
        }
    }

    #[test]
    fn custom_growth_and_disabled_cycle() {
        for steps in [0, 1, 4] {
            let settings = Growth { percent: 25, steps };
            let mut cycle = Cycle::next(None, "one", Action::Center, AREA, CURRENT, settings);
            let original = cycle.last;
            for step in 1..=steps {
                cycle = Cycle::next(
                    Some(&cycle),
                    "one",
                    cycle.action,
                    AREA,
                    cycle.last,
                    settings,
                );
                assert_eq!(cycle.step, step);
            }
            cycle = Cycle::next(
                Some(&cycle),
                "one",
                cycle.action,
                AREA,
                cycle.last,
                settings,
            );
            assert_eq!(cycle.last, original);
        }
    }
}
