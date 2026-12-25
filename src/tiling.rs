//! Tiling polling coordinator for Windows, GNOME on Wayland and macOS. Tray and
//! CLI share state under the cycle lock.
use crate::{
    config::{Config, Tiling},
    geometry::{Action, Rect},
    platform,
    positioning::{near, sidecar},
    undo::Moved,
};
use anyhow::{Context, Result, ensure};
use platform::tiling::Dwindle;
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Member {
    handle: u64,
    id: String,
    last: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Group {
    workspace: String,
    area: Rect,
    tree: Dwindle,
    members: Vec<Member>,
    focused: Option<u64>,
    /// The part of `area` left free by snapped floating windows, where tiles go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    region: Option<Rect>,
}

impl Group {
    fn region(&self) -> Rect {
        self.region.unwrap_or(self.area)
    }

    fn layout(
        &self,
        tree: &Dwindle,
        gaps: crate::geometry::SnapGaps,
    ) -> Result<Vec<(u64, Rect)>, platform::tiling::LayoutError> {
        tree.layout_in(self.region(), self.area, gaps)
    }

    fn same_place(&self, other: &Self) -> bool {
        self.workspace == other.workspace && self.area == other.area
    }

    /// The same windows in the same tiles. Compares where the tiles land, as
    /// split ratios can lose their last digit on the way through JSON.
    fn arranged_like(&self, other: &Self) -> bool {
        let tiles = |group: &Self| {
            let none = crate::geometry::SnapGaps { inner: 0, outer: 0 };
            group.tree.layout(group.area, none).ok()
        };
        let (Some(a), Some(b)) = (tiles(self), tiles(other)) else {
            return false;
        };
        a.len() == b.len()
            && a.iter()
                .zip(&b)
                .all(|((a, at), (b, to))| a == b && near(*at, *to))
            && self
                .members
                .iter()
                .all(|m| other.members.iter().any(|o| o.id == m.id))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Floating {
    workspace: String,
    id: String,
    /// Floated on purpose with toggle-float.
    #[serde(default)]
    explicit: bool,
    /// Snapped by a half/quarter snap or moved into a corner by the user. Only
    /// these take their space out of the layout, and only while in a corner;
    /// tiles that float for other reasons (drift, a refused size) don't.
    #[serde(default)]
    snapped: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct State {
    settings: Option<Tiling>,
    override_enabled: Option<bool>,
    active: bool,
    groups: Vec<Group>,
    floating: Vec<Floating>,
}

impl State {
    fn load(path: &Path) -> Result<Self> {
        match File::open(sidecar(path, ".tiling.json")) {
            Ok(file) => {
                let state: Self =
                    serde_json::from_reader(file.take(1024 * 1024)).unwrap_or_default();
                if state.groups.len() > 128
                    || state.floating.len() > 4096
                    || state.groups.iter().any(|g| {
                        !g.tree.validate()
                            || g.members.len() > 1024
                            || !g
                                .tree
                                .layout(g.area, crate::geometry::SnapGaps { inner: 0, outer: 0 })
                                .is_ok_and(|tiles| tiles.len() == g.members.len())
                            || g.region.is_some_and(|r| !within(r, g.area))
                            || g.members.iter().any(|m| !g.tree.contains(m.handle))
                            || g.members
                                .iter()
                                .map(|m| m.handle)
                                .collect::<std::collections::HashSet<_>>()
                                .len()
                                != g.members.len()
                    })
                {
                    return Ok(Self::default());
                }
                Ok(state)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).context("Read tiling state"),
        }
    }

    fn save(&self, path: &Path) -> Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.persist(sidecar(path, ".tiling.json"))
            .map_err(|e| e.error)
            .context("Save tiling state")?;
        Ok(())
    }

    fn configure(&mut self, settings: &Tiling) {
        // The retired snap setting never changes layouts, so it can't reset them.
        let settings = &Tiling {
            retired_snap_rearranges: false,
            ..settings.clone()
        };
        if self.settings.as_ref() != Some(settings) {
            self.settings = Some(settings.clone());
            self.override_enabled = None;
            self.groups.clear();
            self.floating.clear();
        }
        let active = self.override_enabled.unwrap_or(settings.enabled);
        if self.active != active {
            self.groups.clear();
            self.floating.clear();
            self.active = active;
        }
    }

    fn mark_snapped(&mut self, id: &str, snapped: bool) {
        for floating in &mut self.floating {
            if floating.id == id {
                floating.snapped = snapped;
            }
        }
    }

    fn float(&mut self, workspace: &str, id: &str) {
        if !self.floating.iter().any(|f| f.id == id) {
            self.floating.push(Floating {
                workspace: workspace.to_owned(),
                id: id.to_owned(),
                explicit: false,
                snapped: false,
            });
        }
        for group in &mut self.groups {
            if let Some(member) = group.members.iter().find(|m| m.id == id) {
                group.tree.remove(member.handle);
            }
            group.members.retain(|m| m.id != id);
        }
    }

    /// Keep each visible group's tiles out of the space its snapped floating
    /// windows hold, measured from where those windows are now, so re-snapping
    /// or resizing one frees its old space for the tiles.
    fn refresh_regions(&mut self, config: &Config, desktop: &platform::TilingDesktop) {
        for group in &mut self.groups {
            if !desktop.workspaces.contains(&group.workspace) {
                continue;
            }
            let cells: Vec<_> = desktop
                .windows
                .iter()
                .filter(|w| {
                    w.workspace == group.workspace
                        && w.snapshot.area == group.area
                        && !group.tree.contains(w.snapshot.handle)
                        && self
                            .floating
                            .iter()
                            .any(|f| f.id == w.snapshot.id && f.snapped)
                })
                .filter_map(|w| snapped_cell(w.snapshot.bounds, group.area, config.gaps))
                .take(MAX_SNAPPED)
                .collect();
            group.region = free_region(group.area, &cells);
        }
    }

    fn reconcile(
        &mut self,
        config: &Config,
        desktop: &platform::TilingDesktop,
        focused: Option<u64>,
        centered: &[u64],
        mut move_window: impl FnMut(&platform::TilingWindow, Rect) -> Result<Rect>,
    ) -> Result<()> {
        if !self.active || desktop.interacting {
            return Ok(());
        }
        self.floating.retain(|f| {
            !desktop.workspaces.contains(&f.workspace) || desktop.identities.contains(&f.id)
        });
        for floating in &mut self.floating {
            if let Some(live) = desktop
                .windows
                .iter()
                .find(|w| w.snapshot.id == floating.id)
            {
                floating.workspace = live.workspace.clone();
            }
        }
        let mut floats = Vec::new();
        for group in &mut self.groups {
            group.members.retain(|member| {
                let live = desktop
                    .windows
                    .iter()
                    .find(|w| w.snapshot.handle == member.handle);
                if let Some(live) = live {
                    // Evict stale membership when a window arrives from another
                    // desktop or its handle is reused by a different process.
                    if live.snapshot.id == member.id && live.workspace == group.workspace {
                        if !near(member.last, live.snapshot.bounds)
                            || live.snapshot.area != group.area
                        {
                            // A real move that ends in a corner is a snap (native
                            // snaps included); a few pixels of drift is not.
                            let (a, b) = (member.last, live.snapshot.bounds);
                            let moved = [
                                (a.x, b.x),
                                (a.y, b.y),
                                (a.x + a.width, b.x + b.width),
                                (a.y + a.height, b.y + b.height),
                            ]
                            .iter()
                            .any(|(a, b)| a.abs_diff(*b) > MOVED);
                            let snapped =
                                moved && snapped_cell(b, live.snapshot.area, config.gaps).is_some();
                            floats.push((live.workspace.clone(), member.id.clone(), snapped));
                        } else {
                            return true;
                        }
                    }
                } else if !desktop.workspaces.contains(&group.workspace) {
                    return true;
                }
                group.tree.remove(member.handle);
                false
            });
        }
        for (workspace, id, snapped) in floats {
            self.float(&workspace, &id);
            self.mark_snapped(&id, snapped);
        }
        for window in &desktop.windows {
            let live = &window.snapshot;
            if centered.contains(&live.handle)
                || config
                    .tiling
                    .float_apps
                    .iter()
                    .any(|app| app.eq_ignore_ascii_case(&window.app))
            {
                self.float(&window.workspace, &live.id);
            }
            if self.floating.iter().any(|f| f.id == live.id) {
                continue;
            }
            let index = self
                .groups
                .iter()
                .position(|g| g.workspace == window.workspace && g.area == live.area)
                .unwrap_or_else(|| {
                    self.groups.push(Group {
                        workspace: window.workspace.clone(),
                        area: live.area,
                        tree: config.tiling.tree().expect("validated config"),
                        members: Vec::new(),
                        focused: None,
                        region: None,
                    });
                    self.groups.len() - 1
                });
            let group = &mut self.groups[index];
            if group.tree.contains(live.handle) {
                continue;
            }
            let target = focused
                .filter(|id| group.tree.contains(*id))
                .or(group.focused);
            if group
                .tree
                .insert(live.handle, target, group.region())
                .is_ok()
            {
                group.members.push(Member {
                    handle: live.handle,
                    id: live.id.clone(),
                    last: live.bounds,
                });
            } else {
                self.float(&window.workspace, &live.id);
            }
        }
        self.refresh_regions(config, desktop);
        // Reflow after constraints reject a tile. A rejected window is relocated into
        // the largest other tile it has not tried (never splitting the focused window,
        // which is usually the one being resized); only when no tile remains is it
        // floated. Each attempt consumes a (window, tile) pair, so this converges
        // without a repeating polling fight with the application.
        let mut failure = None;
        for group in &mut self.groups {
            if !desktop.workspaces.contains(&group.workspace) {
                continue;
            }
            let mut live_windows = desktop.windows.clone();
            let mut originals = std::collections::HashMap::new();
            let mut tried: std::collections::HashMap<u64, Vec<u64>> =
                std::collections::HashMap::new();
            let members = group.members.len();
            for _ in 0..=members * members {
                let targets = match group.layout(&group.tree, config.gaps) {
                    Ok(targets) => targets,
                    Err(e) => {
                        failure = Some(anyhow::anyhow!("Cannot lay out tiles: {e:?}"));
                        break;
                    }
                };
                let mut rejected = Vec::new();
                for (handle, target) in targets {
                    let Some(live) = live_windows
                        .iter_mut()
                        .find(|w| w.snapshot.handle == handle)
                    else {
                        continue;
                    };
                    let original = live.snapshot.bounds;
                    let result = if fits(live, original, target) {
                        Ok(original)
                    } else {
                        move_window(live, target)
                    };
                    match result {
                        Ok(actual) if fits(live, actual, target) => {
                            live.snapshot.bounds = actual;
                            if let Some(member) =
                                group.members.iter_mut().find(|m| m.handle == handle)
                            {
                                member.last = actual;
                            }
                        }
                        result => {
                            originals.entry(handle).or_insert(original);
                            if let Ok(actual) = &result {
                                live.snapshot.bounds = *actual;
                            }
                            rejected.push((handle, live.snapshot.id.clone(), result.err()));
                        }
                    }
                }
                if rejected.is_empty() {
                    break;
                }
                for (handle, id, error) in rejected {
                    group.tree.remove(handle);
                    let tried = tried.entry(handle).or_default();
                    let candidate = group
                        .layout(&group.tree, config.gaps)
                        .ok()
                        .and_then(|tiles| {
                            tiles
                                .into_iter()
                                .filter(|(other, _)| {
                                    Some(*other) != focused && !tried.contains(other)
                                })
                                .max_by_key(|(_, r)| i64::from(r.width) * i64::from(r.height))
                        })
                        .map(|(other, _)| other);
                    if let Some(other) = candidate
                        && group
                            .tree
                            .insert(handle, Some(other), group.region())
                            .is_ok()
                    {
                        tried.push(other);
                        continue;
                    }
                    // Nowhere left: restore its prior placement when possible and float.
                    if let Some(live) = live_windows
                        .iter_mut()
                        .find(|w| w.snapshot.handle == handle)
                        && let Some(original) = originals.get(&handle)
                        && error.is_none()
                    {
                        let _ = move_window(live, *original);
                    }
                    failure = Some(error.unwrap_or_else(|| {
                        anyhow::anyhow!("Window rejected its tile size; left floating")
                    }));
                    group.members.retain(|m| m.handle != handle);
                    self.floating.push(Floating {
                        workspace: group.workspace.clone(),
                        id,
                        explicit: false,
                        snapped: false,
                    });
                }
            }
            if focused.is_some_and(|id| group.tree.contains(id)) {
                group.focused = focused;
            }
        }
        self.groups.retain(|g| !g.members.is_empty());
        failure.map_or(Ok(()), Err)
    }
}

/// Window edges this far past the outer gap still count as touching the work area.
const SNAP_SLACK: i64 = 12;
/// A tile that moves further than this was moved on purpose, not drifted.
const MOVED: u32 = 32;
/// Snapped windows considered per monitor; the search grows with the fourth power.
const MAX_SNAPPED: usize = 8;

fn within(inner: Rect, outer: Rect) -> bool {
    inner.width > 0
        && inner.height > 0
        && inner.x >= outer.x
        && inner.y >= outer.y
        && i64::from(inner.x) + i64::from(inner.width)
            <= i64::from(outer.x) + i64::from(outer.width)
        && i64::from(inner.y) + i64::from(inner.height)
            <= i64::from(outer.y) + i64::from(outer.height)
}

/// The space a snapped window holds: its bounds plus the inner gap, reaching the
/// work-area edges it is anchored to. A window counts as snapped when it touches
/// two perpendicular edges (halves touch three, quarters two), so windows left
/// floating in the middle or along one edge don't take space from the tiles.
fn snapped_cell(bounds: Rect, area: Rect, gaps: crate::geometry::SnapGaps) -> Option<Rect> {
    let (l, t) = (i64::from(bounds.x), i64::from(bounds.y));
    let (r, b) = (l + i64::from(bounds.width), t + i64::from(bounds.height));
    let (al, at) = (i64::from(area.x), i64::from(area.y));
    let (ar, ab) = (al + i64::from(area.width), at + i64::from(area.height));
    let touches =
        |distance: i64| (-SNAP_SLACK..=i64::from(gaps.outer) + SNAP_SLACK).contains(&distance);
    let (left, top, right, bottom) = (
        touches(l - al),
        touches(t - at),
        touches(ar - r),
        touches(ab - b),
    );
    if !(left || right) || !(top || bottom) || bounds.width <= 0 || bounds.height <= 0 {
        return None;
    }
    let inner = i64::from(gaps.inner);
    let cl = if left { al } else { (l - inner).max(al) };
    let ct = if top { at } else { (t - inner).max(at) };
    let cr = if right { ar } else { (r + inner).min(ar) };
    let cb = if bottom { ab } else { (b + inner).min(ab) };
    (cl < cr && ct < cb).then(|| Rect {
        x: cl as i32,
        y: ct as i32,
        width: (cr - cl) as i32,
        height: (cb - ct) as i32,
    })
}

/// The largest rectangle of `area` that no cell covers, preferring the squarer
/// one on a tie. None means tiles use the whole area: nothing is snapped, or
/// what is left is under a fifth of the area across or down.
fn free_region(area: Rect, cells: &[Rect]) -> Option<Rect> {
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

fn lock(path: &Path) -> Result<File> {
    std::fs::create_dir_all(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(sidecar(path, ".cycle.lock"))?)
}

/// Whether automatic tiling is arranging windows now: on in the settings, or
/// turned on with Toggle tiling. The `.tiling.json` sidecar outlives tiling
/// being turned off, so its existence alone doesn't say.
pub(crate) fn active(config: &Config, path: &Path) -> bool {
    config.tiling.enabled
        || State::load(path).is_ok_and(|state| state.active || state.override_enabled == Some(true))
}

pub fn observe(config: &Config, path: &Path) -> Result<()> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !platform::tiling_supported()
        || !config.tiling.enabled && !sidecar(&path, ".tiling.json").exists()
    {
        return Ok(());
    }
    let lock = lock(&path)?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    observe_locked(config, &path)
}

/// Reconcile right after a placement, with the cycle lock already held, so the
/// tiles move once into the space a snap left them instead of on the next poll.
pub(crate) fn settle(config: &Config, path: &Path) -> Result<()> {
    if !platform::tiling_supported() || !sidecar(path, ".tiling.json").exists() {
        return Ok(());
    }
    observe_locked(config, path)
}

fn observe_locked(config: &Config, path: &Path) -> Result<()> {
    let path = path.to_path_buf();
    config.validate()?;
    let mut state = State::load(&path)?;
    let before = state.clone();
    state.configure(&config.tiling);
    let result = if state.active {
        let desktop = platform::tiling_desktop()?;
        let mut centers = crate::centered::Group::load(&path)?;
        centers.prune();
        let centered = centers.handles();
        state.reconcile(
            config,
            &desktop,
            platform::foreground_handle(),
            &centered,
            platform::move_tiling_window,
        )
    } else {
        Ok(())
    };
    if state != before {
        state.save(&path)?;
    }
    result
}

/// Saving Settings makes the saved toggle authoritative over CLI runtime overrides.
pub fn saved_settings(config: &Config, path: &Path) -> Result<()> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if !config.tiling.enabled && !sidecar(&path, ".tiling.json").exists() {
        return Ok(());
    }
    let lock = lock(&path)?;
    lock.lock()?;
    let mut state = State::load(&path)?;
    state.override_enabled = None;
    state.configure(&config.tiling);
    state.save(&path)
}

/// Called with the cycle lock already held. Returns None when not
/// handled, else the windows that moving a shared edge moved.
pub(crate) fn action(
    config: &Config,
    path: &Path,
    action: Action,
    handle: Option<u64>,
) -> Result<Option<Vec<Moved>>> {
    if !config.tiling.enabled && !action.is_tiling() && !sidecar(path, ".tiling.json").exists() {
        return Ok(None);
    }
    // Sessions without a backend (other Wayland compositors, X11 without a display) keep ordinary snaps.
    if !platform::tiling_supported() {
        ensure!(
            !action.is_tiling(),
            "Automatic tiling on Linux supports GNOME on Wayland and X11 sessions only"
        );
        return Ok(None);
    }
    let mut state = State::load(path)?;
    state.configure(&config.tiling);
    if action == Action::ToggleTiling {
        state.override_enabled = Some(!state.active);
        state.configure(&config.tiling);
        state.save(path)?;
        // The next tray tick enrolls existing windows; CLI also reconciles now.
        if !state.active {
            return Ok(Some(Vec::new()));
        }
    } else if !state.active {
        // Without tiling, swaps still trade places with the nearest window and
        // left/right move the edge shared with neighboring windows.
        let free = matches!(action, Action::ResizeLeft | Action::ResizeRight);
        if swap_direction(action).is_some() || free {
            let desktop = platform::tiling_desktop()?;
            ensure!(
                !desktop.interacting,
                "Finish moving or resizing the window first"
            );
            let handle = handle
                .or_else(platform::foreground_handle)
                .context("Select a window first")?;
            if free {
                return move_shared_edge(
                    &desktop,
                    handle,
                    action == Action::ResizeRight,
                    platform::move_tiling_window,
                )
                .map(Some);
            }
            if let Some(direction) = swap_direction(action) {
                swap_windows(&desktop, handle, direction, platform::move_tiling_window)?;
            }
            return Ok(Some(Vec::new()));
        }
        ensure!(!action.is_tiling(), "Enable experimental tiling first");
        return Ok(None);
    }
    let desktop = platform::tiling_desktop()?;
    ensure!(
        !desktop.interacting,
        "Finish moving or resizing the window first"
    );
    let handle = handle.or_else(platform::foreground_handle);
    let mut centers = crate::centered::Group::load(path)?;
    centers.prune();
    let mut centered = centers.handles();
    // Synchronize topology before interpreting the action, including CLI-only use.
    let result = state.reconcile(
        config,
        &desktop,
        handle,
        &centered,
        platform::move_tiling_window,
    );
    state.save(path)?;
    result?;
    if action == Action::ToggleTiling {
        return Ok(Some(Vec::new()));
    }
    let Some(live) = desktop
        .windows
        .iter()
        .find(|w| Some(w.snapshot.handle) == handle)
    else {
        ensure!(
            !action.is_tiling(),
            "Select an eligible restored application window"
        );
        return Ok(None);
    };
    let handle = live.snapshot.handle;
    // A half or quarter snap floats the window, tiled or not, and keeps the space
    // it lands in. The tiles reflow once it has landed (see `settle`), so they
    // move straight into the space left to them.
    if snaps(action) {
        state.float(&live.workspace, &live.snapshot.id);
        state.mark_snapped(&live.snapshot.id, true);
        state.save(path)?;
        return Ok(None);
    }
    let group_index = state.groups.iter().position(|g| {
        g.workspace == live.workspace && g.area == live.snapshot.area && g.tree.contains(handle)
    });
    if action == Action::ToggleFloat {
        if group_index.is_some() {
            state.float(&live.workspace, &live.snapshot.id);
            for floating in &mut state.floating {
                if floating.id == live.snapshot.id {
                    floating.explicit = true;
                }
            }
        } else {
            ensure!(
                !config
                    .tiling
                    .float_apps
                    .iter()
                    .any(|app| app.eq_ignore_ascii_case(&live.app)),
                "Remove this app from float_apps before retiling"
            );
            // Retiling a centered member leaves its group, as another snap would.
            if centered.contains(&handle) {
                centers.remove(&live.snapshot.id);
                centers.refresh(config.center_layout)?;
                centers.save(path)?;
                centered.retain(|h| *h != handle);
            }
            state.floating.retain(|f| f.id != live.snapshot.id);
        }
    } else if let Some(index) = group_index {
        let before = state.clone();
        let group = &mut state.groups[index];
        match control(group, config, action, handle)? {
            Control::Focus(next) => {
                let snapshot =
                    platform::window_snapshot(next)?.context("Tile is no longer available")?;
                platform::focus_snapshot(&snapshot)?;
                group.focused = Some(next);
                state.save(path)?;
                return Ok(Some(Vec::new()));
            }
            Control::Pass => {
                state.save(path)?;
                return Ok(None);
            }
            Control::Float => {
                state.float(&live.workspace, &live.snapshot.id);
                let desktop = platform::tiling_desktop()?;
                let result = state.reconcile(
                    config,
                    &desktop,
                    Some(handle),
                    &centered,
                    platform::move_tiling_window,
                );
                state.save(path)?;
                result?;
                return Ok(None);
            }
            Control::Reflow => {
                let desktop = platform::tiling_desktop()?;
                let result = reflow(
                    &mut state,
                    before,
                    config,
                    &desktop,
                    handle,
                    &centered,
                    platform::move_tiling_window,
                );
                state.save(path)?;
                result?;
                return Ok(Some(Vec::new()));
            }
        }
    } else {
        ensure!(!action.is_tiling(), "Select a tiled window first");
        return Ok(None);
    }
    // Fresh observations avoid treating our just-completed moves as manual moves.
    let desktop = platform::tiling_desktop()?;
    let result = state.reconcile(
        config,
        &desktop,
        Some(handle),
        &centered,
        platform::move_tiling_window,
    );
    state.save(path)?;
    result?;
    Ok(Some(Vec::new()))
}

/// How tiles are arranged at one moment, to compare around a resize.
pub(crate) struct Arrangement(Vec<Group>);

/// One monitor's tiles before and after a resize that changed their layout, so
/// undoing it can put the split back, and a tile it floated back in its place.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TileChange {
    before: Group,
    after: Option<Group>,
}

impl Arrangement {
    /// As last saved, with the cycle lock held. None while tiling is off.
    pub(crate) fn read(config: &Config, path: &Path) -> Option<Self> {
        if !platform::tiling_supported()
            || !config.tiling.enabled && !sidecar(path, ".tiling.json").exists()
        {
            return None;
        }
        let mut state = State::load(path).ok()?;
        state.configure(&config.tiling);
        state.active.then_some(Self(state.groups))
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = u64> {
        self.0.iter().flat_map(|g| &g.members).map(|m| m.handle)
    }

    pub(crate) fn contains(&self, handle: u64) -> bool {
        self.0.iter().any(|g| g.tree.contains(handle))
    }

    pub(crate) fn changes(&self, after: &Self) -> Vec<TileChange> {
        self.0
            .iter()
            .filter_map(|before| {
                let after = after.0.iter().find(|g| g.same_place(before));
                (!after.is_some_and(|after| after.arranged_like(before))).then(|| TileChange {
                    before: before.clone(),
                    after: after.cloned(),
                })
            })
            .collect()
    }
}

impl TileChange {
    /// Whether undoing this puts the window in a tile.
    pub(crate) fn tiles(&self, handle: u64) -> bool {
        self.before.tree.contains(handle)
    }
}

/// Undo a resize's tile changes and lay the tiles out again, with the cycle
/// lock held. Without changes this only refits the tiles around windows that
/// were just moved back.
pub(crate) fn undo_resize(config: &Config, path: &Path, changes: &[TileChange]) -> Result<()> {
    let mut state = State::load(path)?;
    state.configure(&config.tiling);
    let before = state.clone();
    let desktop = platform::tiling_desktop()?;
    let mut centers = crate::centered::Group::load(path)?;
    centers.prune();
    let result = restore(
        &mut state,
        changes,
        config,
        &desktop,
        platform::foreground_handle(),
        &centers.handles(),
        platform::move_tiling_window,
    );
    if state != before {
        state.save(path)?;
    }
    result
}

/// Put back the trees from before a resize. If the tiles changed since, or a
/// window refuses its old tile, everything stays as it is now.
fn restore(
    state: &mut State,
    changes: &[TileChange],
    config: &Config,
    desktop: &platform::TilingDesktop,
    focused: Option<u64>,
    centered: &[u64],
    mut move_window: impl FnMut(&platform::TilingWindow, Rect) -> Result<Rect>,
) -> Result<()> {
    const CHANGED: &str = "The tiles changed since that resize, so it can't be undone";
    let mut next = state.clone();
    for TileChange { before, after } in changes {
        let index = next.groups.iter().position(|g| g.same_place(before));
        ensure!(
            match (index, after) {
                (Some(index), Some(after)) => next.groups[index].arranged_like(after),
                (None, None) => true,
                _ => false,
            },
            CHANGED
        );
        let mut group = before.clone();
        for member in &mut group.members {
            // Tiles count as moved by hand when they aren't where they were
            // last seen, so start from where each window is now.
            member.last = desktop
                .windows
                .iter()
                .find(|w| {
                    w.snapshot.id == member.id
                        && w.workspace == before.workspace
                        && w.snapshot.area == before.area
                })
                .context(CHANGED)?
                .snapshot
                .bounds;
        }
        next.floating
            .retain(|f| !group.members.iter().any(|m| m.id == f.id));
        match index {
            Some(index) => next.groups[index] = group,
            None => next.groups.push(group),
        }
    }
    let mut moved: Vec<(platform::TilingWindow, Rect)> = Vec::new();
    let result = next.reconcile(config, desktop, focused, centered, |w, target| {
        let actual = move_window(w, target)?;
        let mut now = w.clone();
        now.snapshot.bounds = actual;
        match moved
            .iter_mut()
            .find(|(m, _)| m.snapshot.handle == w.snapshot.handle)
        {
            Some((seen, _)) => *seen = now,
            None => moved.push((now, w.snapshot.bounds)),
        }
        Ok(actual)
    });
    match result {
        Ok(()) => *state = next,
        Err(_) => {
            for (window, original) in moved.iter().rev() {
                let _ = move_window(window, *original);
            }
        }
    }
    result
}

/// Half and quarter snaps: the window floats and keeps the space it lands in.
fn snaps(action: Action) -> bool {
    matches!(
        action,
        Action::Left
            | Action::Right
            | Action::Top
            | Action::Bottom
            | Action::TopLeft
            | Action::TopRight
            | Action::BottomLeft
            | Action::BottomRight
    )
}

/// Apply a resize/swap. If a tile that was already tiled could not be relocated
/// and would be floated, undo the change instead: a layout edit never evicts.
fn reflow(
    state: &mut State,
    before: State,
    config: &Config,
    desktop: &platform::TilingDesktop,
    handle: u64,
    centered: &[u64],
    mut move_window: impl FnMut(&platform::TilingWindow, Rect) -> Result<Rect>,
) -> Result<()> {
    // Native movers revalidate against the snapshot they are given, so the undo
    // below must start from where this reconcile actually left each window.
    let mut moved = std::collections::HashMap::new();
    let result = state.reconcile(config, desktop, Some(handle), centered, |w, target| {
        let actual = move_window(w, target)?;
        moved.insert(w.snapshot.handle, actual);
        Ok(actual)
    });
    let evicted = state
        .floating
        .iter()
        .any(|f| !before.floating.iter().any(|b| b.id == f.id));
    if !evicted {
        return result;
    }
    *state = before;
    // Put the edited group back on the rectangles it accepted before the change.
    // Moving directly avoids re-observing our own moves as manual moves.
    if let Some(group) = state.groups.iter().find(|g| g.tree.contains(handle)) {
        for member in &group.members {
            if let Some(live) = desktop
                .windows
                .iter()
                .find(|w| w.snapshot.handle == member.handle)
            {
                let mut live = live.clone();
                if let Some(bounds) = moved.get(&member.handle) {
                    live.snapshot.bounds = *bounds;
                }
                let _ = move_window(&live, member.last);
            }
        }
    }
    anyhow::bail!("Neighboring tile can't get any smaller")
}

fn swap_direction(action: Action) -> Option<Action> {
    match action {
        Action::SwapLeft => Some(Action::FocusLeft),
        Action::SwapDown => Some(Action::FocusDown),
        Action::SwapUp => Some(Action::FocusUp),
        Action::SwapRight => Some(Action::FocusRight),
        _ => None,
    }
}

/// Trade bounds with the nearest window in `direction` on the same virtual
/// desktop, across monitors too. A failed second move puts the first back.
/// A window landed on its tile: within 2 px, or short of the tile by less than
/// one resize increment (X11 terminals size in whole character cells).
fn fits(window: &platform::TilingWindow, actual: Rect, target: Rect) -> bool {
    let short =
        |actual: i32, target: i32, step: i32| (0..step.max(1) + 2).contains(&(target - actual));
    near(actual, target)
        || (actual.x.abs_diff(target.x) <= 2
            && actual.y.abs_diff(target.y) <= 2
            && short(actual.width, target.width, window.size_step.0)
            && short(actual.height, target.height, window.size_step.1))
}

fn swap_windows(
    desktop: &platform::TilingDesktop,
    handle: u64,
    direction: Action,
    mut move_window: impl FnMut(&platform::TilingWindow, Rect) -> Result<Rect>,
) -> Result<()> {
    let live = desktop
        .windows
        .iter()
        .find(|w| w.snapshot.handle == handle)
        .context("Select a restored application window")?;
    let peers: Vec<_> = desktop
        .windows
        .iter()
        .filter(|w| w.snapshot.handle != handle && w.workspace == live.workspace)
        .collect();
    let rects: Vec<_> = peers.iter().map(|w| w.snapshot.bounds).collect();
    let other = peers[crate::geometry::focus_neighbor(live.snapshot.bounds, &rects, direction)
        .context("No window in that direction")?];
    let (first, second) = (live.snapshot.bounds, other.snapshot.bounds);
    let moved = move_window(live, second)?;
    if let Err(error) = move_window(other, first) {
        let mut back = live.clone();
        back.snapshot.bounds = moved;
        back.snapshot.area = other.snapshot.area;
        let _ = move_window(&back, first);
        return Err(error);
    }
    Ok(())
}

/// Move the vertical edge the selected window shares with its neighbors by 5%
/// of the work area, resizing every window along that edge together. The edge
/// in the key's direction wins; at a screen edge the opposite edge moves.
fn move_shared_edge(
    desktop: &platform::TilingDesktop,
    handle: u64,
    right: bool,
    move_window: impl FnMut(&platform::TilingWindow, Rect) -> Result<Rect>,
) -> Result<Vec<Moved>> {
    // Edges count as shared within this many pixels, which covers gaps.
    const SLACK: i32 = 8;
    const MAX_GAP: i32 = 64;
    let live = desktop
        .windows
        .iter()
        .find(|w| w.snapshot.handle == handle)
        .context("Select a restored application window")?;
    let area = live.snapshot.area;
    let peers: Vec<_> = desktop
        .windows
        .iter()
        .filter(|w| w.workspace == live.workspace && w.snapshot.area == area)
        .collect();
    let end = |r: Rect| r.x + r.width;
    let overlaps = |a: Rect, b: Rect| a.y.max(b.y) < (a.y + a.height).min(b.y + b.height);
    let edges = if right { [true, false] } else { [false, true] };
    for use_right in edges {
        // `before` ends at the edge, `after` starts past it.
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let (mut close, mut open) = (None, None);
        if use_right {
            before.push(live);
            close = Some(end(live.snapshot.bounds));
        } else {
            after.push(live);
            open = Some(live.snapshot.bounds.x);
        }
        loop {
            let mut grew = false;
            for window in &peers {
                let r = window.snapshot.bounds;
                if before
                    .iter()
                    .chain(&after)
                    .any(|w| std::ptr::eq(*w, *window))
                {
                    continue;
                }
                let ends_here = match (close, open) {
                    (Some(close), _) => (end(r) - close).abs() <= SLACK,
                    (None, Some(open)) => (0..=MAX_GAP).contains(&(open - end(r))),
                    _ => false,
                };
                let starts_here = match (open, close) {
                    (Some(open), _) => (r.x - open).abs() <= SLACK,
                    (None, Some(close)) => (0..=MAX_GAP).contains(&(r.x - close)),
                    _ => false,
                };
                if ends_here && after.iter().any(|w| overlaps(w.snapshot.bounds, r)) {
                    close.get_or_insert(end(r));
                    before.push(window);
                    grew = true;
                } else if starts_here && before.iter().any(|w| overlaps(w.snapshot.bounds, r)) {
                    open.get_or_insert(r.x);
                    after.push(window);
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        if before.is_empty() || after.is_empty() {
            continue;
        }
        // Keep every window at least a tenth of the screen wide.
        let minimum = area.width / 10;
        let step = (area.width / 20).max(1);
        let delta = if right {
            step.min(
                after
                    .iter()
                    .map(|w| w.snapshot.bounds.width - minimum)
                    .min()
                    .unwrap_or(0),
            )
        } else {
            -step.min(
                before
                    .iter()
                    .map(|w| w.snapshot.bounds.width - minimum)
                    .min()
                    .unwrap_or(0),
            )
        };
        ensure!(
            if right { delta > 0 } else { delta < 0 },
            "Neighboring window can't get any smaller"
        );
        let plan: Vec<_> = before
            .iter()
            .map(|w| {
                let r = w.snapshot.bounds;
                (
                    (*w).clone(),
                    Rect {
                        width: r.width + delta,
                        ..r
                    },
                )
            })
            .chain(after.iter().map(|w| {
                let r = w.snapshot.bounds;
                (
                    (*w).clone(),
                    Rect {
                        x: r.x + delta,
                        width: r.width - delta,
                        ..r
                    },
                )
            }))
            .collect();
        let moved = crate::undo::move_together(plan, |w| &mut w.snapshot, move_window, fits)?;
        return Ok(moved
            .into_iter()
            .map(|(window, before)| Moved {
                handle: window.snapshot.handle,
                id: window.snapshot.id,
                before,
                after: window.snapshot.bounds,
            })
            .collect());
    }
    anyhow::bail!("No neighboring window shares an edge with this one")
}

#[derive(Debug, PartialEq, Eq)]
enum Control {
    Focus(u64),
    /// Not handled by the tree; continue with regular positioning/focus.
    Pass,
    Float,
    Reflow,
}

/// Interpret tile commands without native calls so deep-tree navigation and
/// split editing can be tested independently of the user's desktop.
fn control(group: &mut Group, config: &Config, action: Action, handle: u64) -> Result<Control> {
    let direction = swap_direction(action).unwrap_or(action);
    let mut tree = group.tree.clone();
    if direction.focuses() {
        let tiles = group
            .layout(&tree, config.gaps)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let current = tiles
            .iter()
            .find(|(id, _)| *id == handle)
            .context("Window is not tiled")?
            .1;
        let peers: Vec<_> = tiles.into_iter().filter(|(id, _)| *id != handle).collect();
        let rects: Vec<_> = peers.iter().map(|(_, r)| *r).collect();
        let Some(neighbor) = crate::geometry::focus_neighbor(current, &rects, direction) else {
            // At the tree's edge, focus falls through to regular spatial navigation,
            // which reaches other monitors. Swaps stay within one tree.
            ensure!(action.focuses(), "No tile in that direction");
            return Ok(Control::Pass);
        };
        let next = peers[neighbor].0;
        if action.focuses() {
            return Ok(Control::Focus(next));
        }
        tree.swap(handle, next)
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    } else if matches!(
        action,
        Action::ToggleSplit
            | Action::SplitGrow
            | Action::SplitShrink
            | Action::ShrinkWidth
            | Action::ExpandWidth
            | Action::ResizeUp
            | Action::ResizeDown
            | Action::ResizeLeft
            | Action::ResizeRight
    ) {
        let result = match action {
            Action::ToggleSplit => {
                ensure!(
                    config.tiling.preserve_split,
                    "Toggle split requires preserve_split = true"
                );
                tree.toggle_split(handle)
            }
            // The divider moves the way the key points, whichever side the window is on.
            Action::ResizeUp | Action::ResizeDown | Action::ResizeLeft | Action::ResizeRight => {
                tree.move_boundary(
                    handle,
                    matches!(action, Action::ResizeUp | Action::ResizeDown),
                    if matches!(action, Action::ResizeUp | Action::ResizeLeft) {
                        -0.05
                    } else {
                        0.05
                    },
                    group.region(),
                )
            }
            _ => tree.grow(
                handle,
                if matches!(action, Action::SplitShrink | Action::ShrinkWidth) {
                    -0.05
                } else {
                    0.05
                },
            ),
        };
        result.map_err(|e| anyhow::anyhow!("Cannot adjust split: {e:?}"))?;
    } else {
        return Ok(Control::Float);
    }
    group
        .layout(&tree, config.gaps)
        .map_err(|e| anyhow::anyhow!("Split cannot fit this work area: {e:?}"))?;
    group.tree = tree;
    Ok(Control::Reflow)
}

#[cfg(test)]
mod tests {
    use super::*;
    const AREA: Rect = Rect {
        x: -1200,
        y: 0,
        width: 1200,
        height: 800,
    };

    fn window(handle: u64) -> platform::TilingWindow {
        platform::TilingWindow {
            snapshot: platform::WindowSnapshot {
                handle,
                id: format!("test:{handle}"),
                area: AREA,
                bounds: Rect {
                    x: -1100,
                    y: 100,
                    width: 400,
                    height: 300,
                },
            },
            workspace: "desktop-a".into(),
            app: "app.exe".into(),
            size_step: (1, 1),
        }
    }

    fn desktop(windows: Vec<platform::TilingWindow>) -> platform::TilingDesktop {
        platform::TilingDesktop {
            identities: windows.iter().map(|w| w.snapshot.id.clone()).collect(),
            windows,
            workspaces: vec!["desktop-a".into()],
            interacting: false,
        }
    }

    fn config() -> Config {
        Config {
            tiling: Tiling {
                enabled: true,
                ..Tiling::default()
            },
            ..Config::default()
        }
    }

    #[test]
    fn free_left_right_moves_the_edge_shared_with_every_neighbor() {
        let at = |handle, x, y, width, height| {
            let mut w = window(handle);
            w.snapshot.bounds = Rect {
                x,
                y,
                width,
                height,
            };
            w
        };
        // Two stacked windows on the left, a terminal on the right, 10 px gaps.
        let desktop = desktop(vec![
            at(1, -1190, 10, 580, 385),
            at(2, -1190, 405, 580, 385),
            at(3, -600, 10, 590, 780),
        ]);
        let run = |handle, right| {
            let mut moves = Vec::new();
            let result = move_shared_edge(&desktop, handle, right, |w, r| {
                moves.push((w.snapshot.handle, r.x, r.width));
                Ok(r)
            });
            result.map(|moved| {
                moves.sort();
                // What undo gets: every window along the edge.
                let mut reported: Vec<_> = moved
                    .iter()
                    .map(|m| (m.handle, m.after.x, m.after.width))
                    .collect();
                reported.sort();
                assert_eq!(reported, moves);
                assert!(moved.iter().all(|m| m.before != m.after));
                moves
            })
        };
        // H on the terminal grows it left and shrinks both left windows.
        assert_eq!(
            run(3, false).unwrap(),
            [(1, -1190, 520), (2, -1190, 520), (3, -660, 650)]
        );
        // L on the terminal has no right neighbor, so its left edge moves right.
        assert_eq!(
            run(3, true).unwrap(),
            [(1, -1190, 640), (2, -1190, 640), (3, -540, 530)]
        );
        // From a left window, L moves the same edge right.
        assert_eq!(run(1, true).unwrap(), run(3, true).unwrap());
        // A lone window has nothing to share an edge with.
        let alone = super::tests::desktop(vec![at(1, -1190, 10, 580, 385)]);
        assert!(move_shared_edge(&alone, 1, true, |_, r| Ok(r)).is_err());
    }

    #[test]
    fn swaps_without_tiling_trade_places_with_the_nearest_window() {
        let at = |handle, x, y| {
            let mut w = window(handle);
            w.snapshot.bounds = Rect {
                x,
                y,
                width: 400,
                height: 300,
            };
            w
        };
        let mut far = at(4, -1100, 0);
        far.workspace = "desktop-b".into();
        let desktop = desktop(vec![at(1, -1100, 0), at(2, -600, 0), at(3, -600, 400), far]);
        let mut moves = Vec::new();
        swap_windows(&desktop, 1, Action::FocusRight, |w, r| {
            moves.push((w.snapshot.handle, r.x, r.y));
            Ok(r)
        })
        .unwrap();
        assert_eq!(moves, [(1, -600, 0), (2, -1100, 0)]);
        // Other virtual desktops and empty directions are never touched.
        assert!(swap_windows(&desktop, 1, Action::FocusLeft, |_, r| Ok(r)).is_err());
        // A refused second move puts the first window back.
        let mut moves = Vec::new();
        let result = swap_windows(&desktop, 2, Action::FocusDown, |w, r| {
            moves.push((w.snapshot.handle, r.y));
            anyhow::ensure!(w.snapshot.handle != 3, "refused");
            Ok(r)
        });
        assert!(result.is_err());
        assert_eq!(moves, [(2, 400), (3, 0), (2, 0)]);
    }

    fn tick(
        state: &mut State,
        desktop: &mut platform::TilingDesktop,
        config: &Config,
        focused: Option<u64>,
        centers: &[u64],
    ) -> usize {
        let mut moves = Vec::new();
        state.configure(&config.tiling);
        state
            .reconcile(config, desktop, focused, centers, |w, target| {
                moves.push((w.snapshot.handle, target));
                Ok(target)
            })
            .unwrap();
        for (id, target) in &moves {
            desktop
                .windows
                .iter_mut()
                .find(|w| w.snapshot.handle == *id)
                .unwrap()
                .snapshot
                .bounds = *target;
        }
        moves.len()
    }

    #[test]
    fn enable_existing_poll_stability_new_window_minimize_and_restore() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[]), 2);
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[]), 0);
        desktop.windows.push(window(3));
        desktop.identities.push("test:3".into());
        tick(&mut state, &mut desktop, &config, Some(3), &[]);
        let tiles = state.groups[0].tree.layout(AREA, config.gaps).unwrap();
        assert_eq!(
            tiles.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![1, 3, 2]
        );
        let minimized = desktop.windows.remove(1);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        assert_eq!(state.groups[0].members.len(), 2);
        assert!(!state.groups[0].tree.contains(minimized.snapshot.handle));
        desktop.windows.push(minimized);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        assert_eq!(state.groups[0].members.len(), 3);
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[]), 0);
    }

    #[test]
    fn manual_moves_centers_and_app_rules_stay_floating() {
        let mut state = State::default();
        let mut config = config();
        config.tiling.float_apps = vec!["FLOAT.EXE".into()];
        let mut desktop = desktop(vec![window(1), window(2), window(3), window(4)]);
        desktop.windows[3].app = "float.exe".into();
        tick(&mut state, &mut desktop, &config, Some(1), &[3]);
        assert_eq!(state.groups[0].members.len(), 2);
        desktop.windows[0].snapshot.bounds.x += 50;
        let manual = desktop.windows[0].snapshot.bounds;
        tick(&mut state, &mut desktop, &config, Some(1), &[3]);
        assert_eq!(desktop.windows[0].snapshot.bounds, manual);
        assert_eq!(state.groups[0].members.len(), 1);
        assert_eq!(state.floating.len(), 3);
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[3]), 0);
    }

    #[test]
    fn tile_commands_navigate_swap_resize_and_float() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2), window(3)]);
        tick(&mut state, &mut desktop, &config, Some(2), &[]);
        let group = &mut state.groups[0];
        let before = group.tree.layout(AREA, config.gaps).unwrap();
        // Tree is [left=1, right=[top=2, bottom=3]], independent of edge-snap visibility.
        assert_eq!(
            control(group, &config, Action::FocusDown, 2).unwrap(),
            Control::Focus(3)
        );
        assert_eq!(
            control(group, &config, Action::FocusUp, 3).unwrap(),
            Control::Focus(2)
        );
        assert_eq!(
            control(group, &config, Action::FocusLeft, 3).unwrap(),
            Control::Focus(1)
        );
        assert_eq!(
            control(group, &config, Action::FocusRight, 1).unwrap(),
            Control::Focus(2)
        );
        assert_eq!(
            control(group, &config, Action::SwapDown, 2).unwrap(),
            Control::Reflow
        );
        assert_eq!(
            group.tree.layout(AREA, config.gaps).unwrap()[1],
            (3, before[1].1)
        );
        control(group, &config, Action::SwapUp, 2).unwrap();
        assert_eq!(group.tree.layout(AREA, config.gaps).unwrap(), before);
        control(group, &config, Action::SplitGrow, 3).unwrap();
        assert!(group.tree.layout(AREA, config.gaps).unwrap()[2].1.height > before[2].1.height);
        control(group, &config, Action::SplitShrink, 3).unwrap();
        assert_eq!(group.tree.layout(AREA, config.gaps).unwrap(), before);
        control(group, &config, Action::ResizeUp, 3).unwrap();
        assert!(group.tree.layout(AREA, config.gaps).unwrap()[2].1.y < before[2].1.y);
        control(group, &config, Action::ResizeDown, 3).unwrap();
        // Left/right move the same divider the way the key points from either side.
        let level = group.tree.layout(AREA, config.gaps).unwrap();
        control(group, &config, Action::ResizeLeft, 3).unwrap();
        let moved = group.tree.layout(AREA, config.gaps).unwrap();
        assert!(moved[0].1.width < level[0].1.width && moved[2].1.x < level[2].1.x);
        control(group, &config, Action::ResizeRight, 1).unwrap();
        assert_eq!(group.tree.layout(AREA, config.gaps).unwrap(), level);
        control(group, &config, Action::ToggleSplit, 3).unwrap();
        assert_eq!(
            group.tree.layout(AREA, config.gaps).unwrap()[2].1.height,
            AREA.height - 40
        );
        for action in Action::POSITIONS.into_iter().chain([Action::FillGap]) {
            assert_eq!(control(group, &config, action, 3).unwrap(), Control::Float);
        }
        let before = group.clone();
        assert!(control(group, &config, Action::SwapLeft, 1).is_err());
        assert_eq!(*group, before);
        // Focus past the tree's edge passes through to regular (cross-monitor) focus.
        assert_eq!(
            control(group, &config, Action::FocusLeft, 1).unwrap(),
            Control::Pass
        );
        assert_eq!(*group, before);
    }

    #[test]
    fn desktops_monitors_and_dragging_are_isolated() {
        let mut state = State::default();
        let config = config();
        let mut a = desktop(vec![window(1), window(2)]);
        a.windows[1].snapshot.area.x = 0;
        tick(&mut state, &mut a, &config, Some(1), &[]);
        assert_eq!(state.groups.len(), 2);
        let mut b = desktop(vec![window(3)]);
        b.windows[0].workspace = "desktop-b".into();
        b.workspaces = vec!["desktop-b".into()];
        tick(&mut state, &mut b, &config, Some(3), &[]);
        assert_eq!(state.groups.len(), 3);
        assert_eq!(tick(&mut state, &mut a, &config, Some(1), &[]), 0);
        a.interacting = true;
        a.windows[0].snapshot.bounds.x += 100;
        let before = state.clone();
        assert_eq!(tick(&mut state, &mut a, &config, Some(1), &[]), 0);
        assert_eq!(state, before);
    }

    #[test]
    fn moving_to_another_desktop_and_handle_reuse_evict_old_membership() {
        let mut state = State::default();
        let config = config();
        let mut a = desktop(vec![window(1), window(2)]);
        tick(&mut state, &mut a, &config, Some(1), &[]);
        let mut b = desktop(vec![a.windows[0].clone()]);
        b.workspaces = vec!["desktop-b".into()];
        b.windows[0].workspace = "desktop-b".into();
        tick(&mut state, &mut b, &config, Some(1), &[]);
        assert_eq!(
            state.groups.iter().filter(|g| g.tree.contains(1)).count(),
            1
        );
        assert_eq!(
            state
                .groups
                .iter()
                .find(|g| g.tree.contains(1))
                .unwrap()
                .workspace,
            "desktop-b"
        );
        assert!(state.groups.iter().any(|g| g.tree.contains(2)));
        b.windows[0].snapshot.id = "new-process:1".into();
        b.identities = vec!["new-process:1".into()];
        tick(&mut state, &mut b, &config, Some(1), &[]);
        assert!(
            state
                .groups
                .iter()
                .flat_map(|g| &g.members)
                .all(|m| m.id != "test:1")
        );
        assert_eq!(
            state.groups.iter().filter(|g| g.tree.contains(1)).count(),
            1
        );
    }

    #[test]
    fn constraints_relocate_once_then_restore_float_and_reflow_without_retries() {
        let mut state = State::default();
        let config = config();
        state.configure(&config.tiling);
        let mut desktop = desktop(vec![window(1), window(2)]);
        let mut moves = Vec::new();
        assert!(
            state
                .reconcile(&config, &desktop, Some(1), &[], |w, target| {
                    moves.push((w.snapshot.handle, target));
                    Ok(if w.snapshot.handle == 1 {
                        w.snapshot.bounds
                    } else {
                        target
                    })
                })
                .is_err()
        );
        assert!(!state.groups[0].tree.contains(1));
        assert_eq!(state.groups[0].members.len(), 1);
        desktop.windows[1].snapshot.bounds = config.gaps.work_area(AREA);
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(2), &[]), 0);
        assert_eq!(moves.iter().filter(|(id, _)| *id == 1).count(), 3); // request + one relocation + restore
    }

    // Returns the window's current rectangle (a rejection) when `refuses` says so.
    fn constrained(
        moves: &mut Vec<(u64, Rect)>,
        refuses: impl Fn(u64, Rect) -> bool + 'static,
    ) -> impl FnMut(&platform::TilingWindow, Rect) -> Result<Rect> + '_ {
        move |w, target| {
            moves.push((w.snapshot.handle, target));
            Ok(if refuses(w.snapshot.handle, target) {
                w.snapshot.bounds
            } else {
                target
            })
        }
    }

    #[test]
    fn squeezed_neighbor_relocates_into_largest_other_tile() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        tick(&mut state, &mut desktop, &config, Some(2), &[]);
        desktop.windows.push(window(3));
        desktop.identities.push("test:3".into());
        tick(&mut state, &mut desktop, &config, Some(2), &[]);
        // Tree is [left=1, right=[top=2, bottom=3]]; growing 2 squeezes 3.
        for _ in 0..3 {
            control(&mut state.groups[0], &config, Action::SplitGrow, 2).unwrap();
        }
        let mut moves = Vec::new();
        state
            .reconcile(
                &config,
                &desktop,
                Some(2),
                &[],
                constrained(&mut moves, |id, r| id == 3 && r.height < 300),
            )
            .unwrap();
        assert!(state.floating.is_empty());
        let tiles = state.groups[0].tree.layout(AREA, config.gaps).unwrap();
        let rect = |id| tiles.iter().find(|(t, _)| *t == id).unwrap().1;
        assert!(rect(3).height >= 300);
        assert_eq!(rect(3).x, rect(1).x); // now shares the left column with 1
        assert!(rect(2).height > rect(1).height); // the grow was kept
    }

    #[test]
    fn windows_sized_in_increments_stay_tiled() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        for w in &mut desktop.windows {
            w.size_step = (6, 13);
        }
        state.configure(&config.tiling);
        // The window manager rounds each size down to whole 6x13 cells.
        let round = |r: Rect| Rect {
            width: r.width - r.width % 6,
            height: r.height - r.height % 13,
            ..r
        };
        state
            .reconcile(&config, &desktop, Some(1), &[], |_, r| Ok(round(r)))
            .unwrap();
        assert!(state.floating.is_empty());
        assert_eq!(state.groups[0].members.len(), 2);
        // Without increments the same shortfall is a rejected tile.
        let mut exact = State::default();
        exact.configure(&config.tiling);
        for w in &mut desktop.windows {
            w.size_step = (1, 1);
        }
        let _ = exact.reconcile(&config, &desktop, Some(1), &[], |_, r| {
            Ok(Rect {
                width: r.width - 5,
                ..r
            })
        });
        assert!(!exact.floating.is_empty());
    }

    #[test]
    fn resize_that_cannot_relocate_is_undone_instead_of_floating() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        let before = state.clone();
        for _ in 0..3 {
            control(&mut state.groups[0], &config, Action::SplitGrow, 1).unwrap();
        }
        let mut moves = Vec::new();
        let error = reflow(
            &mut state,
            before.clone(),
            &config,
            &desktop,
            1,
            &[],
            constrained(&mut moves, |id, r| id == 2 && r.width < 500),
        )
        .unwrap_err();
        assert!(error.to_string().contains("can't get any smaller"));
        assert_eq!(state, before);
        // Both tiles are put back on the rectangles they accepted before the grow.
        // Native movers refuse stale snapshots, so the undo must use the bounds
        // its own moves produced rather than the pre-reflow observation.
        let mut actual: std::collections::HashMap<u64, Rect> = desktop
            .windows
            .iter()
            .map(|w| (w.snapshot.handle, w.snapshot.bounds))
            .collect();
        let mut state = before.clone();
        for _ in 0..3 {
            control(&mut state.groups[0], &config, Action::SplitGrow, 1).unwrap();
        }
        reflow(
            &mut state,
            before.clone(),
            &config,
            &desktop,
            1,
            &[],
            |w, r| {
                let current = actual.get_mut(&w.snapshot.handle).unwrap();
                ensure!(
                    *current == w.snapshot.bounds,
                    "Window changed before the move"
                );
                if !(w.snapshot.handle == 2 && r.width < 500) {
                    *current = r;
                }
                Ok(*current)
            },
        )
        .unwrap_err();
        for member in &before.groups[0].members {
            assert_eq!(actual[&member.handle], member.last);
        }
        for member in &before.groups[0].members {
            assert_eq!(
                moves
                    .iter()
                    .rev()
                    .find(|(id, _)| *id == member.handle)
                    .unwrap()
                    .1,
                member.last
            );
        }
    }

    /// Undo against a fake desktop, which refuses stale snapshots as native movers do.
    fn undo(
        state: &mut State,
        desktop: &mut platform::TilingDesktop,
        config: &Config,
        changes: &[TileChange],
        refuse: impl Fn(u64, Rect) -> bool,
    ) -> Result<()> {
        let seen = self::desktop(desktop.windows.clone());
        let mover = |w: &platform::TilingWindow, target: Rect| {
            let live = desktop
                .windows
                .iter_mut()
                .find(|l| l.snapshot.handle == w.snapshot.handle)
                .unwrap();
            ensure!(live.snapshot.bounds == w.snapshot.bounds, "stale snapshot");
            ensure!(!refuse(w.snapshot.handle, target), "refused");
            live.snapshot.bounds = target;
            Ok(target)
        };
        restore(state, changes, config, &seen, Some(1), &[], mover)
    }

    fn all_bounds(desktop: &platform::TilingDesktop) -> Vec<Rect> {
        desktop.windows.iter().map(|w| w.snapshot.bounds).collect()
    }

    #[test]
    fn undoing_a_tile_resize_restores_the_split_and_every_tile() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2), window(3)]);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        let start = (state.groups.clone(), all_bounds(&desktop));
        let resize = |state: &mut State, desktop: &mut platform::TilingDesktop| {
            let before = Arrangement(state.groups.clone());
            control(&mut state.groups[0], &config, Action::ResizeRight, 1).unwrap();
            tick(state, desktop, &config, Some(1), &[]);
            // As it comes back from the saved undo stack.
            let changes = before.changes(&Arrangement(state.groups.clone()));
            let changes: Vec<TileChange> =
                serde_json::from_slice(&serde_json::to_vec(&changes).unwrap()).unwrap();
            assert_eq!(changes.len(), 1);
            changes
        };
        let changes = resize(&mut state, &mut desktop);
        assert_ne!(all_bounds(&desktop), start.1);
        undo(&mut state, &mut desktop, &config, &changes, |_, _| false).unwrap();
        assert_eq!(all_bounds(&desktop), start.1);
        assert!(state.groups[0].arranged_like(&start.0[0]));
        // Nothing left to correct on the next poll.
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[]), 0);
        assert!(state.floating.is_empty());
        // A window that refuses leaves both the layout and the windows as they are.
        let changes = resize(&mut state, &mut desktop);
        let resized = (state.clone(), all_bounds(&desktop));
        let result = undo(&mut state, &mut desktop, &config, &changes, |id, r| {
            id != 1 && r != resized.1[id as usize - 1]
        });
        assert!(result.is_err());
        assert_eq!((state.clone(), all_bounds(&desktop)), resized);
        // So do tiles that were rearranged since.
        state.groups[0].tree.swap(1, 2).unwrap();
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        let swapped = (state.clone(), all_bounds(&desktop));
        assert!(undo(&mut state, &mut desktop, &config, &changes, |_, _| false).is_err());
        assert_eq!((state, all_bounds(&desktop)), swapped);
    }

    #[test]
    fn undoing_a_trim_puts_the_floated_window_back_in_its_tile() {
        // With a neighbor, and as the only tile.
        for windows in [vec![window(1), window(2)], vec![window(1)]] {
            let mut state = State::default();
            let config = config();
            let mut desktop = desktop(windows);
            tick(&mut state, &mut desktop, &config, Some(1), &[]);
            let start = all_bounds(&desktop);
            let before = Arrangement(state.groups.clone());
            // What `Control::Float` does, then the trim itself.
            state.float("desktop-a", "test:1");
            tick(&mut state, &mut desktop, &config, Some(1), &[]);
            desktop.windows[0].snapshot.bounds =
                Action::TrimRight.sized_alone(AREA, desktop.windows[0].snapshot.bounds);
            tick(&mut state, &mut desktop, &config, Some(1), &[]);
            assert_ne!(all_bounds(&desktop), start);
            let changes = before.changes(&Arrangement(state.groups.clone()));
            assert!(changes[0].tiles(1));
            undo(&mut state, &mut desktop, &config, &changes, |_, _| false).unwrap();
            assert_eq!(all_bounds(&desktop), start);
            assert!(state.floating.is_empty());
            assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[]), 0);
        }
    }

    #[test]
    fn snapped_windows_take_their_space_out_of_the_layout() {
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2), window(3)]);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        let bounds = |desktop: &platform::TilingDesktop, handle: u64| {
            desktop
                .windows
                .iter()
                .find(|w| w.snapshot.handle == handle)
                .unwrap()
                .snapshot
                .bounds
        };
        let snap = |desktop: &mut platform::TilingDesktop, handle: u64, to: Rect| {
            desktop
                .windows
                .iter_mut()
                .find(|w| w.snapshot.handle == handle)
                .unwrap()
                .snapshot
                .bounds = to;
        };
        // Snapping 1 to the left half floats it; 2 and 3 tile the right half.
        snap(&mut desktop, 1, rect(-1180, 20, 575, 760));
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        assert_eq!(state.groups[0].region, Some(rect(-600, 0, 600, 800)));
        for handle in [2, 3] {
            let r = bounds(&desktop, handle);
            assert!(r.x >= -595 && r.x + r.width <= -20, "{r:?}");
        }
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(2), &[]), 0);
        // Narrowing the snapped window frees what it gave up.
        snap(&mut desktop, 1, rect(-1180, 20, 375, 760));
        tick(&mut state, &mut desktop, &config, Some(2), &[]);
        assert_eq!(state.groups[0].region, Some(rect(-800, 0, 800, 800)));
        assert!(bounds(&desktop, 2).x.min(bounds(&desktop, 3).x) == -795);
        // Left half and bottom-right quarter snapped: only the top right tiles.
        snap(&mut desktop, 1, rect(-1180, 20, 575, 760));
        snap(&mut desktop, 2, rect(-595, 405, 575, 375));
        tick(&mut state, &mut desktop, &config, Some(3), &[]);
        assert_eq!(state.groups[0].region, Some(rect(-600, 0, 600, 400)));
        assert_eq!(bounds(&desktop, 3), rect(-595, 20, 575, 375));
        // Re-snapping 1 to the bottom left frees the top left too.
        snap(&mut desktop, 1, rect(-1180, 405, 575, 375));
        tick(&mut state, &mut desktop, &config, Some(3), &[]);
        assert_eq!(state.groups[0].region, Some(rect(-1200, 0, 1200, 400)));
        assert_eq!(bounds(&desktop, 3), rect(-1180, 20, 1160, 375));
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(3), &[]), 0);
        // Snapped windows that leave too little room give the tiles the whole area.
        snap(&mut desktop, 1, rect(-1180, 20, 575, 760));
        snap(&mut desktop, 2, rect(-595, 20, 575, 760));
        tick(&mut state, &mut desktop, &config, Some(3), &[]);
        assert_eq!(state.groups[0].region, None);
        assert_eq!(bounds(&desktop, 3), rect(-1180, 20, 1160, 760));
    }

    #[test]
    fn new_windows_tile_beside_a_snapped_window_instead_of_splitting_it() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        // 1 is snapped to the right half; 2 moves out of its way.
        let right = Rect {
            x: -595,
            y: 20,
            width: 575,
            height: 760,
        };
        desktop.windows[0].snapshot.bounds = right;
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        assert!(!state.groups[0].tree.contains(1));
        // A new window opened while the snapped window has focus shares the left half.
        desktop.windows.push(window(3));
        desktop.identities.push("test:3".into());
        tick(&mut state, &mut desktop, &config, Some(3), &[]);
        assert_eq!(desktop.windows[0].snapshot.bounds, right);
        for w in &desktop.windows[1..] {
            let r = w.snapshot.bounds;
            assert!(r.x + r.width <= -605, "{r:?}");
        }
        assert!(state.groups[0].tree.contains(2) && state.groups[0].tree.contains(3));
    }

    #[test]
    fn tiles_that_float_without_being_snapped_keep_no_space() {
        let mut state = State::default();
        let config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        // The left tile drifts a few pixels: it floats but still sits in its
        // corner, and the remaining tile still gets the whole area.
        desktop.windows[0].snapshot.bounds.width -= 6;
        tick(&mut state, &mut desktop, &config, Some(2), &[]);
        assert!(
            state
                .floating
                .iter()
                .any(|f| f.id == "test:1" && !f.snapped)
        );
        assert_eq!(state.groups[0].region, None);
        // A real move into a corner is a snap and takes the space.
        desktop.windows[1].snapshot.bounds = Rect {
            x: -595,
            y: 405,
            width: 575,
            height: 375,
        };
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        assert!(state.floating.iter().any(|f| f.id == "test:2" && f.snapped));
    }

    #[test]
    fn only_windows_anchored_to_a_corner_count_as_snapped() {
        let gaps = crate::geometry::SnapGaps::default();
        let at = |x, y, width, height| {
            snapped_cell(
                Rect {
                    x,
                    y,
                    width,
                    height,
                },
                AREA,
                gaps,
            )
        };
        // Middle and single-edge windows float freely.
        assert_eq!(at(-1100, 100, 400, 300), None);
        assert_eq!(at(-1180, 100, 400, 300), None);
        // A top-right quarter holds its corner plus the inner gap.
        assert_eq!(
            at(-595, 20, 575, 375),
            Some(Rect {
                x: -600,
                y: 0,
                width: 600,
                height: 400
            })
        );
        // Native snaps without gaps count too.
        assert!(at(-1200, 0, 600, 800).is_some());
        assert_eq!(free_region(AREA, &[]), None);
    }

    #[test]
    fn a_leftover_sidecar_does_not_count_as_tiling() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = Config::default();
        assert!(!active(&config, &path));
        // Tiling was used once and turned off again: the file stays behind.
        State::default().save(&path).unwrap();
        assert!(!active(&config, &path));
        let toggled = State {
            override_enabled: Some(true),
            ..State::default()
        };
        toggled.save(&path).unwrap();
        assert!(active(&config, &path));
        State::default().save(&path).unwrap();
        config.tiling.enabled = true;
        assert!(active(&config, &path));
    }

    #[test]
    fn persistence_disable_and_saved_config_override() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut state = State::default();
        let mut config = config();
        let mut desktop = desktop(vec![window(1), window(2)]);
        tick(&mut state, &mut desktop, &config, Some(1), &[]);
        state.groups[0].tree.grow(2, 0.1).unwrap();
        state.save(&path).unwrap();
        assert_eq!(State::load(&path).unwrap(), state);
        config.tiling.enabled = false;
        assert_eq!(tick(&mut state, &mut desktop, &config, Some(1), &[]), 0);
        assert!(!state.active);
        assert!(state.groups.is_empty());
        state.override_enabled = Some(true);
        state.configure(&config.tiling);
        state.save(&path).unwrap();
        assert!(State::load(&path).unwrap().active);
        saved_settings(&config, &path).unwrap();
        assert!(!State::load(&path).unwrap().active);
        std::fs::write(sidecar(&path, ".tiling.json"), "invalid").unwrap();
        assert_eq!(State::load(&path).unwrap(), State::default());
    }

    #[test]
    fn observer_does_no_work_when_disabled_or_locked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        observe(&Config::default(), &path).unwrap();
        assert!(!sidecar(&path, ".cycle.lock").exists());
        let guard = lock(&path).unwrap();
        guard.lock().unwrap();
        observe(&config(), &path).unwrap();
        assert!(!sidecar(&path, ".tiling.json").exists());
    }

    #[test]
    fn disabled_tiling_actions_error_and_toggle_off_does_not_enumerate() {
        // Linux CI runs outside GNOME, where tiling actions report the missing backend.
        if !platform::tiling_supported() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.toml");
            let error = action(&config(), &path, Action::ToggleTiling, None).unwrap_err();
            assert!(error.to_string().contains("X11 sessions only"));
            assert!(
                action(&config(), &path, Action::Left, None)
                    .unwrap()
                    .is_none()
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        for command in Action::TILING
            .into_iter()
            // Swaps and left/right edges work without tiling, so they enumerate
            // the live desktop.
            .filter(|a| {
                *a != Action::ToggleTiling
                    && swap_direction(*a).is_none()
                    && !matches!(a, Action::ResizeLeft | Action::ResizeRight)
            })
        {
            assert!(
                action(&Config::default(), &path, command, Some(0))
                    .unwrap_err()
                    .to_string()
                    .contains("Enable experimental tiling")
            );
        }
        let mut state = State::default();
        let config = config();
        state.configure(&config.tiling);
        state.save(&path).unwrap();
        assert!(
            action(&config, &path, Action::ToggleTiling, Some(0))
                .unwrap()
                .is_some()
        );
        assert!(!State::load(&path).unwrap().active);
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires interactive Windows desktop; moves only disposable test windows"]
    fn native_reconcile_moves_only_disposable_windows_and_reads_back_bounds() {
        platform::test_support::with_group_windows(|handles| {
            let config = config();
            let mut state = State::default();
            state.configure(&config.tiling);
            let read = || {
                desktop(
                    handles
                        .iter()
                        .map(|handle| platform::TilingWindow {
                            snapshot: platform::window_snapshot(*handle).unwrap().unwrap(),
                            workspace: "desktop-a".into(),
                            app: "fixture.exe".into(),
                            size_step: (1, 1),
                        })
                        .collect(),
                )
            };
            let before = read();
            state
                .reconcile(&config, &before, Some(handles[0]), &[], |w, rect| {
                    platform::move_snapshot(&w.snapshot, rect)
                })
                .unwrap();
            let after = read();
            for group in &state.groups {
                for (id, rect) in group.tree.layout(group.area, config.gaps).unwrap() {
                    assert!(near(
                        after
                            .windows
                            .iter()
                            .find(|w| w.snapshot.handle == id)
                            .unwrap()
                            .snapshot
                            .bounds,
                        rect
                    ));
                }
            }
            state
                .reconcile(&config, &after, Some(handles[0]), &[], |_, _| {
                    panic!("stable poll moved a window")
                })
                .unwrap();
            let selected = &after.windows[0].snapshot;
            platform::move_snapshot(
                selected,
                Rect {
                    x: selected.bounds.x + 30,
                    ..selected.bounds
                },
            )
            .unwrap();
            state
                .reconcile(&config, &read(), Some(handles[0]), &[], |w, rect| {
                    platform::move_snapshot(&w.snapshot, rect)
                })
                .unwrap();
            assert!(state.floating.iter().any(|f| f.id == selected.id));
        });
    }
}
