//! Undoing resizes, newest first, for every window each one moved. Shared by the
//! tray and the CLI under the cycle lock, like the cycles it puts back.
use crate::{
    config::Config,
    geometry::Rect,
    platform::{self, WindowSnapshot},
    positioning::{near, sidecar},
    tiling::{Arrangement, TileChange, undo_resize},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

const LIMIT: usize = 32;

/// State a resize updates besides the windows: growth, saved gaps and the
/// presses that reverse each other, shared-boundary moves, and centered groups.
const SIDECARS: [&str; 3] = [".cycle.json", ".pair.json", ".centered.json"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Moved {
    pub handle: u64,
    pub id: String,
    pub before: Rect,
    pub after: Rect,
}

/// A sidecar's text around a resize. None where the file didn't exist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Saved {
    suffix: String,
    before: Option<String>,
    after: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    windows: Vec<Moved>,
    files: Vec<Saved>,
    /// Whether tiling was arranging windows, and what the resize did to it.
    tiling: bool,
    tiles: Vec<TileChange>,
}

/// How things were before a resize.
pub(crate) struct Recording {
    windows: Vec<WindowSnapshot>,
    files: [Option<String>; SIDECARS.len()],
    tiles: Option<Arrangement>,
}

impl Recording {
    /// Looks only at windows a resize can move besides the neighbors it finds
    /// and reports itself: listing the whole desktop takes long enough to feel
    /// while a key is held.
    pub(crate) fn start(config: &Config, path: &Path, window: Option<u64>) -> Self {
        let tiles = Arrangement::read(config, path);
        let mut handles: Vec<_> = window
            .or_else(platform::foreground_handle)
            .into_iter()
            .collect();
        handles.extend(tiles.iter().flat_map(Arrangement::handles));
        handles.extend(crate::centered::Group::load(path).map_or(Vec::new(), |g| g.handles()));
        handles.sort_unstable();
        handles.dedup();
        Self {
            windows: handles.into_iter().filter_map(look).collect(),
            files: read_sidecars(path),
            tiles,
        }
    }

    /// Save what the resize changed, if anything. `neighbors` are the moves it
    /// reported.
    pub(crate) fn finish(self, config: &Config, path: &Path, neighbors: Vec<Moved>) -> Result<()> {
        let after: Vec<_> = self.windows.iter().filter_map(|w| look(w.handle)).collect();
        let mut windows = differences(&self.windows, &after);
        for moved in neighbors {
            if moved.before != moved.after && !windows.iter().any(|w| w.handle == moved.handle) {
                windows.push(moved);
            }
        }
        if windows.is_empty() {
            return Ok(());
        }
        let tiles = self
            .tiles
            .as_ref()
            .and_then(|before| Arrangement::read(config, path).map(|after| before.changes(&after)));
        let mut stack = load(path)?;
        push(
            &mut stack,
            Entry {
                windows,
                files: changed_sidecars(self.files, read_sidecars(path)),
                tiling: self.tiles.is_some(),
                tiles: tiles.unwrap_or_default(),
            },
        );
        save(path, &stack)
    }
}

/// Both windows of a shared-boundary move.
pub(crate) fn paired(pair: &platform::PairMove) -> Vec<Moved> {
    [
        (pair.selected, pair.before.0, pair.after.0),
        (pair.neighbor, pair.before.1, pair.after.1),
    ]
    .into_iter()
    .filter_map(|(handle, before, after)| {
        let id = look(handle)?.id;
        Some(Moved {
            handle,
            id,
            before,
            after,
        })
    })
    .collect()
}

/// A window as it is now, unless it is closed, minimized or maximized.
fn look(handle: u64) -> Option<WindowSnapshot> {
    platform::window_snapshot(handle).ok().flatten()
}

fn differences(before: &[WindowSnapshot], after: &[WindowSnapshot]) -> Vec<Moved> {
    before
        .iter()
        .filter_map(|b| {
            let a = after
                .iter()
                .find(|a| a.handle == b.handle && a.id == b.id)?;
            (a.bounds != b.bounds).then(|| Moved {
                handle: b.handle,
                id: b.id.clone(),
                before: b.bounds,
                after: a.bounds,
            })
        })
        .collect()
}

fn read_sidecars(path: &Path) -> [Option<String>; SIDECARS.len()] {
    SIDECARS.map(|suffix| std::fs::read_to_string(sidecar(path, suffix)).ok())
}

fn changed_sidecars(
    before: [Option<String>; SIDECARS.len()],
    after: [Option<String>; SIDECARS.len()],
) -> Vec<Saved> {
    SIDECARS
        .into_iter()
        .zip(before.into_iter().zip(after))
        .filter(|(_, (before, after))| before != after)
        .map(|(suffix, (before, after))| Saved {
            suffix: suffix.to_owned(),
            before,
            after,
        })
        .collect()
}

/// Put sidecars back, except one that something else has updated since.
fn restore_sidecars(path: &Path, files: &[Saved]) -> Result<()> {
    for file in files {
        if !SIDECARS.contains(&file.suffix.as_str()) {
            continue;
        }
        let target = sidecar(path, &file.suffix);
        if std::fs::read_to_string(&target).ok() != file.after {
            continue;
        }
        match &file.before {
            Some(text) => write(path, &file.suffix, text.as_bytes())?,
            None => std::fs::remove_file(&target).context("Reset positioning state")?,
        }
    }
    Ok(())
}

fn write(path: &Path, suffix: &str, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist(sidecar(path, suffix))
        .map_err(|e| e.error)
        .with_context(|| format!("Save {suffix}"))?;
    Ok(())
}

fn load(path: &Path) -> Result<Vec<Entry>> {
    match File::open(sidecar(path, ".undo.json")) {
        Ok(file) => Ok(serde_json::from_reader(file.take(8 * 1024 * 1024)).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e).context("Read resizes to undo"),
    }
}

fn save(path: &Path, stack: &[Entry]) -> Result<()> {
    write(path, ".undo.json", &serde_json::to_vec(stack)?)
}

fn push(stack: &mut Vec<Entry>, entry: Entry) {
    stack.push(entry);
    if stack.len() > LIMIT {
        stack.drain(..stack.len() - LIMIT);
    }
}

/// Put back every window the last resize moved, with the cycle lock held. A
/// resize that can't be undone is forgotten, so the next press reaches the one
/// before it.
pub(crate) fn undo(config: &Config, path: &Path) -> Result<()> {
    ensure!(
        !platform::tiling_desktop().is_ok_and(|desktop| desktop.interacting),
        "Finish moving or resizing the window first"
    );
    let mut stack = load(path)?;
    let entry = stack.pop().context("No resize to undo")?;
    let result = revert(config, path, &entry);
    save(path, &stack)?;
    result
}

fn revert(config: &Config, path: &Path, entry: &Entry) -> Result<()> {
    let tiles = Arrangement::read(config, path);
    ensure!(
        tiles.is_none() || entry.tiling,
        "Tiling was turned on since that resize, so it can't be undone"
    );
    let mut plan = plan(&entry.windows, look)?;
    // Tiles go back with their layout; moved directly, they would float.
    if let Some(tiles) = &tiles {
        plan.retain(|(w, _)| {
            !tiles.contains(w.handle) && !entry.tiles.iter().any(|t| t.tiles(w.handle))
        });
        ensure!(
            !plan.is_empty() || !entry.tiles.is_empty(),
            "The windows were tiled since that resize, so it can't be undone"
        );
    }
    // One window glides like the resize did; several move at once.
    let glide = config.animation.duration().filter(|_| plan.len() == 1);
    let moved = platform::with_snap_animation(glide, || {
        move_together(plan, |w| w, platform::move_snapshot, |_, a, b| near(a, b))
    })?;
    if tiles.is_some()
        && let Err(error) = undo_resize(config, path, &entry.tiles)
    {
        put_back(moved, &mut platform::move_snapshot);
        return Err(error);
    }
    restore_sidecars(path, &entry.files)
}

/// Where each window goes back to. Closed and minimized windows are skipped;
/// one that was moved since stops the undo, as the rest would no longer fit it.
fn plan(
    windows: &[Moved],
    look: impl Fn(u64) -> Option<WindowSnapshot>,
) -> Result<Vec<(WindowSnapshot, Rect)>> {
    let mut plan = Vec::new();
    for window in windows {
        let Some(live) = look(window.handle).filter(|live| live.id == window.id) else {
            continue;
        };
        ensure!(
            near(live.bounds, window.after),
            "A window was moved since that resize, so it can't be undone"
        );
        plan.push((live, window.before));
    }
    ensure!(
        !plan.is_empty(),
        "The windows from that resize are closed or minimized"
    );
    Ok(plan)
}

/// Move several windows or none: when one refuses, those already moved go back.
/// Returns the windows as they are now, each with its original bounds.
pub(crate) fn move_together<W: Clone>(
    mut plan: Vec<(W, Rect)>,
    snapshot: fn(&mut W) -> &mut WindowSnapshot,
    mut move_window: impl FnMut(&W, Rect) -> Result<Rect>,
    landed: impl Fn(&W, Rect, Rect) -> bool,
) -> Result<Vec<(W, Rect)>> {
    let size = |r: Rect| i64::from(r.width) * i64::from(r.height);
    // Shrink first so windows never overlap mid-move.
    plan.sort_by_cached_key(|(w, target)| size(*target) > size(snapshot(&mut w.clone()).bounds));
    let mut moved = Vec::new();
    for (mut window, target) in plan {
        let original = snapshot(&mut window).bounds;
        let result = move_window(&window, target);
        let failed = !matches!(&result, Ok(actual) if landed(&window, *actual, target));
        if let Ok(actual) = result {
            snapshot(&mut window).bounds = actual;
            moved.push((window, original));
        }
        if failed {
            put_back(moved, &mut move_window);
            anyhow::bail!("A window refused that size, so nothing moved");
        }
    }
    Ok(moved)
}

fn put_back<W>(moved: Vec<(W, Rect)>, move_window: &mut impl FnMut(&W, Rect) -> Result<Rect>) {
    for (window, original) in moved.into_iter().rev() {
        let _ = move_window(&window, original);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::BTreeMap};

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// Windows by handle, standing in for the desktop.
    struct Fake(RefCell<BTreeMap<u64, Rect>>);

    impl Fake {
        fn new(windows: &[(u64, Rect)]) -> Self {
            Self(RefCell::new(windows.iter().copied().collect()))
        }
        fn look(&self, handle: u64) -> Option<WindowSnapshot> {
            self.0.borrow().get(&handle).map(|&bounds| WindowSnapshot {
                handle,
                id: format!("win32:1:{handle}"),
                area: rect(0, 0, 1000, 800),
                bounds,
            })
        }
        fn all(&self) -> Vec<WindowSnapshot> {
            let handles: Vec<_> = self.0.borrow().keys().copied().collect();
            handles.into_iter().filter_map(|h| self.look(h)).collect()
        }
        /// Like the native movers, refuses a snapshot that is out of date.
        fn place(&self, window: &WindowSnapshot, target: Rect) -> Result<Rect> {
            let mut windows = self.0.borrow_mut();
            let live = windows.get_mut(&window.handle).context("closed")?;
            ensure!(*live == window.bounds, "stale snapshot");
            *live = target;
            Ok(target)
        }
        /// Resize to `after` and return what was recorded.
        fn resize(&self, after: &[(u64, Rect)]) -> Vec<Moved> {
            let before = self.all();
            self.0.borrow_mut().extend(after.iter().copied());
            differences(&before, &self.all())
        }
        fn undo(&self, windows: &[Moved]) -> Result<()> {
            let plan = plan(windows, |h| self.look(h))?;
            move_together(plan, |w| w, |w, r| self.place(w, r), |_, a, b| near(a, b)).map(drop)
        }
        fn bounds(&self) -> Vec<(u64, Rect)> {
            self.0.borrow().iter().map(|(h, r)| (*h, *r)).collect()
        }
    }

    #[test]
    fn undo_returns_every_window_a_resize_moved_one_resize_at_a_time() {
        // Two stacked windows on the left, one on the right, one elsewhere.
        let start = [
            (1, rect(0, 0, 500, 400)),
            (2, rect(0, 400, 500, 400)),
            (3, rect(500, 0, 500, 800)),
            (4, rect(300, 300, 200, 200)),
        ];
        let desktop = Fake::new(&start);
        // The shared edge pushes both left windows, then a boundary pushes one.
        let edge = desktop.resize(&[
            (1, rect(0, 0, 450, 400)),
            (2, rect(0, 400, 450, 400)),
            (3, rect(450, 0, 550, 800)),
        ]);
        assert_eq!(edge.len(), 3);
        let between = desktop.bounds();
        let pair = desktop.resize(&[(1, rect(0, 0, 450, 500)), (2, rect(0, 500, 450, 300))]);
        assert_eq!(pair.iter().map(|m| m.handle).collect::<Vec<_>>(), [1, 2]);
        desktop.undo(&pair).unwrap();
        assert_eq!(desktop.bounds(), between);
        desktop.undo(&edge).unwrap();
        assert_eq!(desktop.bounds(), start);
    }

    #[test]
    fn a_window_moved_since_stops_the_undo_and_a_closed_one_is_skipped() {
        let start = [(1, rect(0, 0, 500, 800)), (2, rect(500, 0, 500, 800))];
        let after = [(1, rect(0, 0, 450, 800)), (2, rect(450, 0, 550, 800))];
        let desktop = Fake::new(&start);
        let resize = desktop.resize(&after);
        // Dragging the neighbor leaves both where they are.
        desktop.resize(&[(2, rect(600, 50, 300, 300))]);
        let moved = desktop.bounds();
        assert!(desktop.undo(&resize).is_err());
        assert_eq!(desktop.bounds(), moved);
        // A pixel of rounding is not a move.
        desktop.resize(&[(1, rect(0, 0, 451, 799)), after[1]]);
        desktop.undo(&resize).unwrap();
        assert_eq!(desktop.bounds(), start);
        // With one closed, the other still goes back; with both, nothing can.
        desktop.resize(&after);
        desktop.0.borrow_mut().remove(&2);
        desktop.undo(&resize).unwrap();
        assert_eq!(desktop.bounds(), start[..1]);
        desktop.0.borrow_mut().clear();
        assert!(desktop.undo(&resize).is_err());
        // A reused handle is another window.
        let mut reused = resize.clone();
        reused[0].id = "win32:9:1".into();
        let desktop = Fake::new(&after);
        desktop.undo(&reused).unwrap();
        assert_eq!(desktop.bounds(), [after[0], start[1]]);
    }

    #[test]
    fn a_refused_move_puts_the_others_back_and_shrinking_goes_first() {
        let desktop = Fake::new(&[(1, rect(0, 0, 500, 800)), (2, rect(500, 0, 500, 800))]);
        let resize = desktop.resize(&[(1, rect(0, 0, 450, 800)), (2, rect(450, 0, 550, 800))]);
        let after = desktop.bounds();
        let order = RefCell::new(Vec::new());
        let result = move_together(
            plan(&resize, |h| desktop.look(h)).unwrap(),
            |w| w,
            |w, r| {
                order.borrow_mut().push(w.handle);
                // Window 1 can't grow back.
                let target = if w.handle == 1 { w.bounds } else { r };
                desktop.place(w, target)
            },
            |_, a, b| near(a, b),
        );
        assert!(result.is_err());
        assert_eq!(order.borrow()[..2], [2, 1]);
        assert_eq!(desktop.bounds(), after);
    }

    #[test]
    fn the_stack_keeps_the_newest_resizes_and_survives_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(load(&path).unwrap().is_empty());
        let mut stack = Vec::new();
        for handle in 0..40 {
            push(
                &mut stack,
                Entry {
                    windows: vec![Moved {
                        handle,
                        id: String::new(),
                        before: rect(0, 0, 1, 1),
                        after: rect(0, 0, 2, 2),
                    }],
                    files: Vec::new(),
                    tiling: false,
                    tiles: Vec::new(),
                },
            );
        }
        save(&path, &stack).unwrap();
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.len(), LIMIT);
        assert_eq!(loaded[0].windows[0].handle, 8);
        assert_eq!(loaded[31].windows[0].handle, 39);
        std::fs::write(sidecar(&path, ".undo.json"), "not json").unwrap();
        assert!(load(&path).unwrap().is_empty());
    }

    #[test]
    fn sidecars_go_back_unless_something_else_updated_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let set = |suffix, text: &str| std::fs::write(sidecar(&path, suffix), text).unwrap();
        // A paired resize saves its move and clears the cycle.
        set(".cycle.json", "gap");
        let before = read_sidecars(&path);
        std::fs::remove_file(sidecar(&path, ".cycle.json")).unwrap();
        set(".pair.json", "move");
        let files = changed_sidecars(before.clone(), read_sidecars(&path));
        assert_eq!(files.len(), 2);
        restore_sidecars(&path, &files).unwrap();
        assert_eq!(read_sidecars(&path), before);
        // Another window's snap since then keeps its own cycle.
        set(".cycle.json", "newer");
        set(".pair.json", "move");
        restore_sidecars(&path, &files).unwrap();
        assert_eq!(read_sidecars(&path), [Some("newer".to_owned()), None, None]);
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires an interactive Windows desktop; moves only disposable windows"]
    fn native_undo_returns_resized_windows_and_their_reverse_presses() {
        use crate::{geometry::Action, positioning::apply};
        platform::test_support::with_focus_windows::<2>(|handles| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.toml");
            let config = Config::default();
            let bounds = || handles.map(|h| platform::window_snapshot(h).unwrap().unwrap().bounds);
            let act = |action, window| apply(&config, &path, action, Some(window));
            // Stacked at an odd place and width, so no open window pairs with them.
            for (handle, y) in handles.into_iter().zip([113, 413]) {
                let live = platform::window_snapshot(handle).unwrap().unwrap();
                let (x, y) = (live.area.x + 317, live.area.y + y);
                platform::move_snapshot(&live, rect(x, y, 611, 300)).unwrap();
            }
            let start = bounds();
            let cycle = read_sidecars(&path);
            // Presses that move one window, and one that may push the other.
            let presses = [
                Action::TrimRight,
                Action::ExtendRight,
                Action::TrimLeft,
                Action::SizeNarrower,
                Action::ExtendLeft,
                Action::ResizeUp,
            ];
            let mut seen = vec![start];
            for action in presses {
                act(action, handles[1]).unwrap();
                if seen.last() != Some(&bounds()) {
                    seen.push(bounds());
                }
            }
            assert!(seen.len() > 4, "{seen:?}");
            seen.pop();
            // Undo ignores which window is selected.
            while let Some(expected) = seen.pop() {
                act(Action::UndoResize, handles[0]).unwrap();
                assert_eq!(bounds(), expected);
            }
            assert_eq!(read_sidecars(&path), cycle);
            assert!(act(Action::UndoResize, handles[0]).is_err());
            // A shared boundary pushes the neighbor, and both come back.
            act(Action::ResizeUp, handles[1]).unwrap();
            let pushed = bounds();
            assert!(pushed[0] != start[0] && pushed[1] != start[1], "{pushed:?}");
            act(Action::UndoResize, handles[1]).unwrap();
            assert_eq!(bounds(), start);
        });
    }
}
