//! The dock on macOS: a panel that never takes focus, on every Space, showing
//! live ScreenCaptureKit pictures of the docked windows.
//!
//! macOS keeps every window's title bar on a screen, so a docked window can't
//! leave it. It parks past a bottom corner with a sliver of at most
//! `PARK_SLIVER` pixels left at the side, which also keeps Chrome drawing it.
//! Chrome all but stops drawing a window that others cover completely, so the
//! parked windows form a staircase: each is a pixel narrower on screen and a
//! little higher than the one before, and every one keeps a pixel to itself
//! whatever their stacking order.
//!
//! No application can reserve screen space on macOS. A full panel's strip is
//! taken out of the work area tt-pane itself uses, in every process (see
//! `docked`), and windows zoomed over it are reported for squeezing.
//!
//! Everything here runs on the main thread, which AppKit needs.
use super::{
    CGEventSourceButtonState, ListedWindow, ScreenInfo, activate_window, application_element,
    attribute,
    capture::{Capture, Frame, screen_recording_allowed},
    docked, flag, list_windows, listed_windows, main_thread, move_window, near, onscreen_window,
    read_rect, set_position, set_size, standard_windows, trusted, window_id, window_number,
    window_spaces,
};
pub use crate::dock::{DockLayout, DockRequest};
use crate::{
    dock::{self, DockEdge, DockFill},
    geometry::Rect,
};
use anyhow::{Context, Result, ensure};
use core_foundation::{
    base::{CFType, TCFType},
    string::CFString,
};
use core_graphics::geometry::{CGPoint, CGSize};
use objc2::{
    AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::AnyObject,
};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSPanel, NSRunningApplication, NSScreen,
    NSStrokeColorAttributeName, NSStrokeWidthAttributeName, NSView, NSWindowCollectionBehavior,
    NSWindowStyleMask, NSWorkspace,
};
use objc2_foundation::{
    NSAttributedString, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::{
    CALayer, CATextLayer, CATransaction, kCAAlignmentCenter, kCAGravityResize,
    kCAGravityResizeAspect,
};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

/// Window levels: above ordinary windows, above the panel, and beneath
/// ordinary windows but above the desktop.
const FLOATING: isize = 3;
const GLIDING: isize = 4;
const BENEATH: isize = -1;

/// Time between pictures of a window that is changing.
const LIVE: Duration = Duration::from_millis(33);
/// The same for the window that is out of the dock, which is in plain sight.
const OUT: Duration = Duration::from_secs(1);
/// The same with "Keep previews current" off, to save power.
const SELDOM: Duration = Duration::from_secs(10);

type Color = (u8, u8, u8);
const SLOT: Color = (0x3C, 0x3C, 0x42);
const ACCENT: Color = (0xF2, 0xF0, 0xE8);

/// How far the mouse moves before a press on a preview becomes a drag.
const DRAG_DISTANCE: u32 = 4;

#[derive(Default)]
struct State {
    request: Option<DockRequest>,
    layout: Option<DockLayout>,
    clicks: Vec<u64>,
    moves: Vec<(u64, usize)>,
    /// The window dock pick mode chose last, waiting for the next observation.
    picked: Option<u64>,
    picking: bool,
    panel: Option<Panel>,
    drawn: Option<Drawn>,
    /// The preview pressed with the mouse, and where.
    pressed: Option<(u64, (i32, i32))>,
    /// The place a dragged preview would drop into.
    reorder: Option<usize>,
    /// Zoomed windows over a full panel's strip that were already reported.
    covered: BTreeSet<u32>,
    newly_covered: bool,
    /// Where macOS put windows sent to each park spot.
    parks: HashMap<(i32, i32, i32, i32), Rect>,
    /// The stand-in of a window coming out of the dock, kept until that
    /// window is in front.
    lifting: Option<Glide>,
    drag: Option<Drag>,
    /// The window just activated: AppKit only learns of it once events run.
    activated: Option<(u64, Instant)>,
    /// Whether macOS allows capture, and when that was last checked.
    allowed: Option<(bool, Instant)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// Accessibility elements by window number. A window on another Space can't
    /// be looked up again, but its element keeps working.
    static ELEMENTS: RefCell<HashMap<u32, (i32, CFType)>> = RefCell::new(HashMap::new());
    /// Minimized windows, and since when each is on its way back.
    static MINIMIZED: RefCell<HashMap<u32, Option<Instant>>> = RefCell::new(HashMap::new());
}

/// How long macOS animates a window out of the Dock. It ignores moves meanwhile.
const RESTORING: Duration = Duration::from_millis(600);

fn with<T>(run: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|state| run(&mut state.borrow_mut()))
}

fn window_of(handle: u64) -> Result<u32> {
    u32::try_from(handle).context("Not a window number")
}

/// The Accessibility element of a standard window and the process it belongs to.
fn element(number: u32) -> Option<(i32, CFType)> {
    if let Some(found) = ELEMENTS.with(|e| e.borrow().get(&number).cloned()) {
        return Some(found);
    }
    let pid = match onscreen_window(number) {
        Some(window) => window.pid,
        None => anywhere(number)?.pid,
    };
    let window = standard_windows(pid)
        .into_iter()
        .find(|window| window_number(window) == Some(number))?;
    set_timeout(&window);
    ELEMENTS.with(|e| {
        e.borrow_mut().insert(number, (pid, window.clone()));
    });
    Some((pid, window))
}

fn require(handle: u64) -> Result<(i32, CFType)> {
    trusted()?;
    element(window_of(handle)?).context("Could not reach the window through Accessibility")
}

/// A window on any Space, minimized and hidden ones included.
fn anywhere(number: u32) -> Option<ListedWindow> {
    use core_graphics::window::{kCGNullWindowID, kCGWindowListOptionAll};
    list_windows(kCGWindowListOptionAll, kCGNullWindowID)
        .ok()?
        .into_iter()
        .find(|window| window.number == number)
}

fn frontmost(pid: i32) -> bool {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .is_some_and(|app| app.processIdentifier() == pid)
}

/// Whether the application says this window is gone, rather than nothing.
fn closed(window: &CFType) -> bool {
    const INVALID_ELEMENT: i32 = -25202;
    let mut value = std::ptr::null();
    // SAFETY: Elements kept here are AXUIElements, and the string and output
    // outlive the call. A value returned is owned and released below.
    let result = unsafe {
        super::AXUIElementCopyAttributeValue(
            window.as_CFTypeRef(),
            CFString::from_static_string("AXRole").as_concrete_TypeRef(),
            &mut value,
        )
    };
    if !value.is_null() {
        // SAFETY: Copy returned an owned (+1) object, adopted once.
        drop(unsafe { CFType::wrap_under_create_rule(value) });
    }
    result == INVALID_ELEMENT
}

/// The id and bounds of a window that still exists, docked or not.
pub fn docked_window(handle: u64) -> Option<(String, Rect)> {
    let number = window_of(handle).ok()?;
    let known = ELEMENTS.with(|e| e.borrow().get(&number).cloned());
    if let Some(window) = onscreen_window(number) {
        // A window that just closed stays on screen for a moment.
        let closing = frontmost(window.pid) && known.as_ref().is_some_and(|(_, w)| closed(w));
        return (!closing).then(|| (window_id(window.pid, number), window.rect));
    }
    let bounds = known
        .as_ref()
        .and_then(|(_, window)| read_rect(window).ok());
    // An application can keep a closed window around, but it is on no Space.
    let found = if bounds.is_none() && window_spaces(&[number]).is_empty() {
        None
    } else {
        match (known, bounds) {
            (Some((pid, _)), Some(bounds)) => Some((pid, bounds)),
            _ => anywhere(number).map(|window| (window.pid, window.rect)),
        }
    };
    if found.is_none() {
        ELEMENTS.with(|e| e.borrow_mut().remove(&number));
        MINIMIZED.with(|m| m.borrow_mut().remove(&number));
    }
    found.map(|(pid, bounds)| (window_id(pid, number), bounds))
}

/// Whether a window is minimized, from the moment it starts to shrink until
/// it is all the way back.
pub fn is_minimized(handle: u64) -> bool {
    let Ok(number) = window_of(handle) else {
        return false;
    };
    let onscreen = onscreen_window(number);
    // A window still on screen can be on its way out. Only the frontmost
    // application's are asked: others don't minimize, and asking costs time.
    let ask = match &onscreen {
        Some(window) => frontmost(window.pid),
        None => true,
    };
    let flagged = ask && element(number).is_some_and(|(_, window)| flag(&window, "AXMinimized"));
    MINIMIZED.with(|minimized| {
        let mut minimized = minimized.borrow_mut();
        if flagged {
            minimized.insert(number, None);
            return true;
        }
        let Some(restoring) = minimized.get_mut(&number) else {
            return false;
        };
        let back =
            onscreen.is_some() && restoring.get_or_insert_with(Instant::now).elapsed() >= RESTORING;
        if back {
            minimized.remove(&number);
        }
        !back
    })
}

/// Whether a window that still exists is hidden with its application (Cmd+H).
pub fn is_hidden(handle: u64) -> bool {
    window_of(handle).is_ok_and(|number| {
        onscreen_window(number).is_none()
            && element(number).is_some_and(|(pid, _)| {
                NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
                    .is_some_and(|app| app.isHidden())
            })
    })
}

/// Mark or unmark a window as docked. Marked windows are invisible to tiling
/// and directional focus, in every tt-pane process.
pub fn set_docked(handle: u64, docked: bool) -> Result<()> {
    let number = window_of(handle)?;
    if !docked {
        let end = format!(":{number}");
        return docked::update(|record| record.windows.retain(|id| !id.ends_with(&end)));
    }
    let (pid, window) = require(handle)?;
    ensure!(
        pid != std::process::id() as i32,
        "tt-pane's own window can't be docked"
    );
    ensure!(
        attribute(&window, "AXSubrole")
            .ok()
            .and_then(|role| role.downcast::<CFString>())
            .is_some_and(|role| role == "AXStandardWindow"),
        "Only an application's standard windows can be docked"
    );
    let id = window_id(pid, number);
    docked::update(|record| {
        if !record.windows.contains(&id) {
            record.windows.push(id);
        }
    })
}

/// The focused window of the frontmost application.
pub fn foreground_handle() -> Option<u64> {
    if !super::accessibility_trusted(false) {
        return None;
    }
    let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    let pid = front.processIdentifier();
    let now = if pid == std::process::id() as i32 {
        // Asking ourselves through Accessibility would wait on this thread.
        listed_windows()
            .ok()?
            .into_iter()
            .find(|window| window.pid == pid && window.layer == 0)
            .map(|window| u64::from(window.number))
    } else {
        focused_window(pid).map(u64::from)
    };
    with(|state| match state.activated {
        Some((handle, at)) if now != Some(handle) && at.elapsed() < Duration::from_millis(400) => {
            Some(handle)
        }
        _ => {
            state.activated = None;
            now
        }
    })
}

fn focused_window(pid: i32) -> Option<u32> {
    let app = application_element(pid).ok()?;
    set_timeout(&app);
    let window = attribute(&app, "AXFocusedWindow").ok()?;
    let number = window_number(&window)?;
    // Kept so that `docked_window` can tell when it closes.
    ELEMENTS.with(|e| {
        let mut elements = e.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(entry) = elements.entry(number) {
            set_timeout(&window);
            entry.insert((pid, window));
        }
    });
    Some(number)
}

/// An application that hangs must not hang tt-pane for long.
fn set_timeout(element: &CFType) {
    // SAFETY: Only called with live AXUIElements.
    unsafe {
        super::AXUIElementSetMessagingTimeout(element.as_CFTypeRef(), 0.5);
    }
}

/// Bring a window to the front and wait until its application says it is.
pub fn activate_handle(handle: u64) -> Result<()> {
    let (pid, window) = require(handle)?;
    let result = activate_window(pid, &window);
    let app = application_element(pid)?;
    let start = Instant::now();
    let mut focused = false;
    while result.is_ok() && !focused && start.elapsed() < Duration::from_millis(500) {
        focused = flag(&app, "AXFrontmost") && focused_window(pid).map(u64::from) == Some(handle);
        if !focused {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let lifting = with(|state| {
        if focused {
            state.activated = Some((handle, Instant::now()));
        }
        state.lifting.take()
    });
    if lifting.is_some() {
        // Let the window itself draw at its new size before the stand-in goes.
        std::thread::sleep(Duration::from_millis(34));
    }
    drop(lifting);
    result?;
    ensure!(
        focused,
        "macOS did not bring the docked window to the front"
    );
    Ok(())
}

/// Move a window, gliding there when `with_snap_animation` asks for it.
pub fn place_window(handle: u64, target: Rect) -> Result<Rect> {
    let (_, window) = require(handle)?;
    let placed = move_window(&window, read_rect(&window)?, target)?;
    // The window list, which `docked_window` reads, follows a moment later.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(100)
        && onscreen_window(window_of(handle)?).is_some_and(|w| !near(w.rect, placed))
    {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(placed)
}

/// The primary screen's bounds and work area, which excludes the strip a full
/// panel reserves.
pub fn dock_monitor() -> Result<(Rect, Rect)> {
    let screens = ScreenInfo::read(main_thread()?)?;
    Ok((screens.frames[0], screens.work_areas[0]))
}

/// The primary screen's work area as other applications see it, with the
/// strip a full panel reserves.
pub fn dock_full_work_area() -> Result<Rect> {
    Ok(ScreenInfo::read(main_thread()?)?.full_areas[0])
}

/// The work area of the screen at `point`.
pub fn work_area_at(point: (i32, i32)) -> Option<Rect> {
    let screens = ScreenInfo::read(main_thread().ok()?).ok()?;
    let index = screens
        .frames
        .iter()
        .position(|frame| dock::contains(*frame, point))?;
    Some(screens.work_areas[index])
}

/// How much of a window's top macOS keeps above the bottom of the work area
/// (32 points), and a little more so a parked window lands where it is sent.
const TITLE_BAR: i32 = 34;

/// Where a docked window of `size` parks: past a bottom corner of a screen,
/// with a sliver at the side. The panel's screen and fill side come first;
/// a corner where the window would show on another screen gives way to the
/// next, and if they all do, to the one that shows least.
fn park_spot(
    frames: &[Rect],
    works: &[Rect],
    edge: DockEdge,
    fill: DockFill,
    (width, height): (i32, i32),
    step: usize,
) -> Option<Rect> {
    let right_first = match edge {
        DockEdge::Right => true,
        DockEdge::Left => false,
        DockEdge::Top | DockEdge::Bottom => fill == DockFill::End,
    };
    let step = step.min(dock::PARK_STEPS - 1) as i32;
    let sliver = (dock::PARK_SLIVER - step).max(1);
    let shown_elsewhere = |rect: &Rect, screen: usize| -> i64 {
        frames
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != screen)
            .map(|(_, f)| {
                let across = (rect.x + rect.width).min(f.x + f.width) - rect.x.max(f.x);
                let down = (rect.y + rect.height).min(f.y + f.height) - rect.y.max(f.y);
                i64::from(across.max(0)) * i64::from(down.max(0))
            })
            .sum()
    };
    frames
        .iter()
        .zip(works)
        .enumerate()
        .flat_map(|(screen, (frame, work))| {
            [right_first, !right_first].map(|right| {
                let rect = Rect {
                    x: if right {
                        frame.x + frame.width - sliver
                    } else {
                        frame.x + sliver - width
                    },
                    y: work.y + work.height - TITLE_BAR - dock::PARK_STEP * step,
                    width,
                    height,
                };
                (shown_elsewhere(&rect, screen), rect)
            })
        })
        .min_by_key(|(shown, _)| *shown)
        .map(|(_, rect)| rect)
}

fn park_target(edge: DockEdge, fill: DockFill, bounds: Rect, step: usize) -> Result<Rect> {
    let screens = ScreenInfo::read(main_thread()?)?;
    park_spot(
        &screens.frames,
        &screens.full_areas,
        edge,
        fill,
        (bounds.width, bounds.height),
        step,
    )
    .context("No screens found")
}

fn key(rect: Rect) -> (i32, i32, i32, i32) {
    (rect.x, rect.y, rect.width, rect.height)
}

/// Whether a docked window at `bounds` is parked for `step`: at its spot, or
/// where macOS put a window sent there. Neighbouring spots are a pixel apart,
/// so this is exact.
pub fn dock_parked(edge: DockEdge, fill: DockFill, bounds: Rect, _live: bool, step: usize) -> bool {
    park_target(edge, fill, bounds, step).is_ok_and(|spot| {
        spot == bounds || with(|state| state.parks.get(&key(spot)) == Some(&bounds))
    })
}

/// Send a window to its park spot at the size it has.
fn send_to_park(window: &CFType, edge: DockEdge, fill: DockFill, step: usize) -> Result<Rect> {
    let spot = park_target(edge, fill, read_rect(window)?, step)?;
    set_position(window, &CGPoint::new(spot.x.into(), spot.y.into()))?;
    let landed = read_rect(window)?;
    with(|state| state.parks.insert(key(spot), landed));
    Ok(landed)
}

/// The largest size of the previews' shape, up to 1080p, that fits `work`:
/// macOS makes no window taller than that.
fn preview_size(work: Rect) -> (i32, i32) {
    let (width, height) = dock::PREVIEW_SOURCE;
    let scale = (f64::from(work.width) / f64::from(width))
        .min(f64::from(work.height) / f64::from(height))
        .min(1.0);
    (
        (f64::from(width) * scale).floor() as i32,
        (f64::from(height) * scale).floor() as i32,
    )
}

/// Park a docked window at up to 1080p. It takes that size once out of sight,
/// where applications on macOS still lay themselves out.
pub fn park_window(
    handle: u64,
    edge: DockEdge,
    fill: DockFill,
    _live: bool,
    step: usize,
) -> Result<Rect> {
    let (_, window) = require(handle)?;
    let (width, height) = preview_size(dock_full_work_area()?);
    send_to_park(&window, edge, fill, step)?;
    // A window that can't be resized keeps its size.
    let _ = set_size(&window, &CGSize::new(width.into(), height.into()));
    send_to_park(&window, edge, fill, step)
}

/// Send a window in the arena back to the dock at its current size. With
/// animation on and a `slot`, its picture glides into the slot.
pub fn stow_window(
    handle: u64,
    slot: Option<Rect>,
    edge: DockEdge,
    fill: DockFill,
    _live: bool,
    step: usize,
) -> Result<Rect> {
    let (_, window) = require(handle)?;
    let glide = match (slot, crate::snap_animation()) {
        (Some(slot), Some(duration)) => {
            let bounds = read_rect(&window)?;
            with(|state| {
                if let Some(panel) = &state.panel {
                    panel.refresh(handle, bounds);
                }
            });
            Glide::new(handle, bounds, slot).map(|glide| (glide, bounds, slot, duration))
        }
        _ => None,
    };
    let result = send_to_park(&window, edge, fill, step);
    if let Some((glide, from, to, duration)) = glide {
        glide.run(from, to, duration);
    }
    result
}

/// Bring a docked window from its preview `slot` to `target`. With animation
/// on, its picture grows out of the slot and the window takes its place once,
/// at the end, so it lays itself out a single time.
pub fn lift_window(handle: u64, slot: Rect, target: Rect) -> Result<Rect> {
    if let Some(duration) = crate::snap_animation()
        && let Some(glide) = Glide::new(handle, slot, target)
    {
        glide.run(slot, target, duration);
        with(|state| state.lifting = Some(glide));
    }
    crate::with_snap_animation(None, || place_window(handle, target))
}

/// A window being dragged by its title bar.
struct Drag {
    handle: u64,
    start: Rect,
    moving: bool,
}

/// The window being moved with the mouse right now, if any: the focused one,
/// once it has moved without changing size while the button is down.
pub fn moving_window() -> Option<u64> {
    // SAFETY: Reads the combined session's left mouse button; no pointers.
    if !unsafe { CGEventSourceButtonState(0, 0) } {
        with(|state| state.drag = None);
        return None;
    }
    let known = with(|state| state.drag.as_ref().map(|d| (d.handle, d.moving)));
    let handle = match known {
        Some((handle, true)) => return Some(handle),
        Some((handle, false)) => handle,
        None => foreground_handle()?,
    };
    let bounds = onscreen_window(window_of(handle).ok()?)?.rect;
    with(|state| {
        let drag = state.drag.get_or_insert(Drag {
            handle,
            start: bounds,
            moving: false,
        });
        let resized = (bounds.width, bounds.height) != (drag.start.width, drag.start.height);
        if resized {
            // Resizing from the left or top moves the origin too. Start over.
            drag.start = bounds;
        } else {
            drag.moving = (bounds.x, bounds.y) != (drag.start.x, drag.start.y);
        }
        drag.moving.then_some(handle)
    })
}

/// Where the window being dragged was when the mouse button went down.
pub fn moving_from(handle: u64) -> Option<Rect> {
    with(|state| {
        state
            .drag
            .as_ref()
            .filter(|drag| drag.handle == handle)
            .map(|drag| drag.start)
    })
}

/// The mouse position, from the primary screen's top left.
pub fn cursor_position() -> Option<(i32, i32)> {
    let primary = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    let point = NSEvent::mouseLocation();
    Some((
        point.x.floor() as i32,
        (primary.frame().size.height - point.y).floor() as i32,
    ))
}

/// Show the panel, or update what it shows.
pub fn show_dock(request: DockRequest) -> Result<()> {
    docked::claim()?;
    with(|state| state.request = Some(request));
    render()
}

/// Remove the panel and give its space back to the work area.
pub fn hide_dock() {
    let gone = with(|state| {
        state.request = None;
        state.layout = None;
        state.clicks.clear();
        state.moves.clear();
        state.picked = None;
        state.pressed = None;
        state.reorder = None;
        state.covered.clear();
        state.newly_covered = false;
        state.drawn = None;
        (state.panel.take(), state.lifting.take())
    });
    let shown = gone.0.is_some();
    drop(gone);
    if shown {
        let _ = docked::update(|record| {
            record.reserved = None;
            record.panel = None;
        });
    }
    docked::release();
}

/// The panel and slot rectangles last laid out, while the panel is shown.
pub fn dock_layout() -> Option<DockLayout> {
    with(|state| state.layout.clone())
}

/// Windows whose previews were clicked since the last call, then the one dock
/// pick mode chose, which counts as the latest click.
pub fn take_dock_clicks() -> Vec<u64> {
    with(|state| {
        let mut clicks = std::mem::take(&mut state.clicks);
        clicks.extend(state.picked.take());
        clicks
    })
}

/// Previews dragged to a new place since the last call: each window and its
/// new place in the dock.
pub fn take_dock_moves() -> Vec<(u64, usize)> {
    with(|state| std::mem::take(&mut state.moves))
}

/// Previews dropped off the panel. Not supported on macOS yet: letting go off
/// the panel changes nothing, so there are never any.
pub fn take_dock_undocks() -> Vec<(u64, (i32, i32))> {
    Vec::new()
}

/// Whether a window was zoomed over a full panel's strip since the last call.
/// Each is reported once, so one that refuses to shrink isn't asked forever.
pub fn take_dock_covered() -> bool {
    with(|state| std::mem::take(&mut state.newly_covered))
}

/// Bring `handle` out of the dock at the next observation, as if its preview
/// were clicked. A newer pick replaces one still waiting.
pub fn pick_dock(handle: u64) {
    with(|state| state.picked = Some(handle));
}

/// The pick still waiting for the next observation.
pub fn pending_dock_pick() -> Option<u64> {
    with(|state| state.picked)
}

/// Turn the numbered previews of dock pick mode on or off, right away.
pub fn set_dock_picking(on: bool) {
    let changed = with(|state| {
        if let Some(request) = &mut state.request {
            request.numbered = on;
        }
        std::mem::replace(&mut state.picking, on) != on
    });
    if changed {
        let _ = render();
    }
}

/// Whether dock pick mode is on.
pub fn dock_picking() -> bool {
    with(|state| state.picking)
}

/// Whether a tt-pane shows the dock in this session.
pub fn dock_running() -> bool {
    docked::running()
}

/// Windows covering the panel's screen.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Covering {
    /// Windows that fill the work area, the closest macOS has to maximized.
    maximized: BTreeSet<u32>,
    fullscreen: bool,
}

fn covering(windows: &[ListedWindow], docked: &[u64], monitor: Rect, work: Rect) -> Covering {
    let own = std::process::id() as i32;
    let mut found = Covering::default();
    for window in windows {
        if window.layer != 0 || window.pid == own || docked.contains(&u64::from(window.number)) {
            continue;
        }
        if near(window.rect, monitor) {
            found.fullscreen = true;
        } else if near(window.rect, work) {
            found.maximized.insert(window.number);
        }
    }
    found
}

/// What the panel shows and where.
#[derive(Debug, Clone, PartialEq)]
struct Laid {
    layout: DockLayout,
    drop: Option<Rect>,
    /// The strip a full panel keeps for itself.
    reserve: Option<Rect>,
    on_top: bool,
}

/// Lay the panel out on a screen with this `work` area. `None` with nothing
/// docked or dragged.
fn lay_out(request: &DockRequest, monitor: Rect, work: Rect, covering: &Covering) -> Option<Laid> {
    let docked = request.members.len();
    let count = docked + usize::from(request.dragging);
    if count == 0 {
        return None;
    }
    let spacing = dock::Spacing::from_gaps(request.gaps);
    let strip = dock::strip_within(monitor, work, request.edge, request.percent);
    let full = dock::reserves(strip, request.edge, docked, spacing);
    let panel = dock::occupied(strip, request.edge, request.fill, count, spacing);
    let rects = dock::slots_from(panel, request.edge, request.fill, count, spacing);
    let slots: Vec<(u64, Rect)> = request.members.iter().copied().zip(rects.clone()).collect();
    let area = (docked > 0).then(|| {
        if full {
            strip
        } else {
            let used = dock::occupied(strip, request.edge, request.fill, docked, spacing);
            let shown: Vec<Rect> = slots.iter().map(|&(_, rect)| rect).collect();
            dock::shrink_to(used, request.edge, &shown)
        }
    });
    Some(Laid {
        drop: request
            .dragging
            .then(|| rects.get(docked).copied())
            .flatten(),
        reserve: full.then_some(strip),
        on_top: dock::above_windows(
            request,
            full,
            !covering.maximized.is_empty(),
            covering.fullscreen,
        ),
        layout: DockLayout { panel, slots, area },
    })
}

/// Everything the panel was last drawn from, so an unchanged one isn't redrawn.
#[derive(PartialEq)]
struct Drawn {
    laid: Laid,
    request: DockRequest,
    reordering: Option<u64>,
    screen_height: i32,
}

fn render() -> Result<()> {
    let mtm = main_thread()?;
    let screens = ScreenInfo::read(mtm)?;
    let (monitor, work) = (screens.frames[0], screens.full_areas[0]);
    let windows = listed_windows()?;
    let changed = with(|state| {
        let mut request = state.request.clone()?;
        let covering = covering(&windows, &request.members, monitor, work);
        // A preview being dragged shows where it would drop.
        let reordering = state.pressed.zip(state.reorder).map(|((handle, _), to)| {
            dock::reorder(&mut request.members, &handle, to);
            handle
        });
        let Some(laid) = lay_out(&request, monitor, work, &covering) else {
            state.layout = None;
            state.drawn = None;
            state.covered.clear();
            return state.panel.take().map(|_| (None, None));
        };
        if laid.reserve.is_some() {
            state.newly_covered |= !covering.maximized.is_subset(&state.covered);
            state.covered = covering.maximized;
        } else {
            state.covered.clear();
        }
        let allowed = match state.allowed {
            Some((allowed, at)) if at.elapsed() < Duration::from_secs(2) => allowed,
            _ => {
                let allowed = screen_recording_allowed(false);
                state.allowed = Some((allowed, Instant::now()));
                allowed
            }
        };
        let panel = state.panel.get_or_insert_with(|| Panel::new(mtm));
        let drawn = Drawn {
            laid,
            request,
            reordering,
            screen_height: monitor.height,
        };
        if state.drawn.as_ref() != Some(&drawn) {
            panel.draw(&drawn);
        }
        if allowed {
            let interval = if drawn.request.live { LIVE } else { SELDOM };
            panel.keep_capturing(&windows, drawn.request.active, interval);
        }
        let shared = (
            drawn.laid.reserve.map(|strip| (strip, drawn.request.edge)),
            Some(panel.number()),
        );
        state.layout = Some(drawn.laid.layout.clone());
        let same = state.drawn.replace(drawn).is_some_and(|before| {
            before
                .laid
                .reserve
                .map(|strip| (strip, before.request.edge))
                == shared.0
        });
        (!same).then_some(shared)
    });
    if let Some((reserved, panel)) = changed {
        docked::update(|record| {
            record.reserved = reserved;
            record.panel = panel;
        })?;
    }
    Ok(())
}

/// Show pictures that arrived since the last call.
pub(super) fn show_frames() {
    STATE.with(|state| {
        // Pictures also arrive while a glide runs, which shows them itself.
        if let Ok(mut state) = state.try_borrow_mut()
            && let Some(panel) = &mut state.panel
        {
            without_animation(|| panel.previews.values_mut().for_each(Preview::refresh));
        }
    });
}

/// Change layers at once instead of over Core Animation's quarter second.
fn without_animation<T>(run: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let result = run();
    CATransaction::commit();
    result
}

fn color((red, green, blue): Color) -> Retained<NSColor> {
    let part = |value: u8| f64::from(value) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(red), part(green), part(blue), 1.0)
}

fn fill(layer: &CALayer, with: Option<Color>) {
    let color = with.map(color);
    layer.setBackgroundColor(color.as_ref().map(|c| c.CGColor()).as_deref());
}

fn border(layer: &CALayer, width: f64, with: Color) {
    layer.setBorderWidth(width);
    layer.setBorderColor(Some(&color(with).CGColor()));
}

/// `rect` in a window covering `area`, whose layers count from the bottom left.
fn within(rect: Rect, area: Rect) -> NSRect {
    NSRect::new(
        NSPoint::new(
            (rect.x - area.x).into(),
            (area.y + area.height - rect.y - rect.height).into(),
        ),
        NSSize::new(rect.width.into(), rect.height.into()),
    )
}

/// `rect` as AppKit places windows, from the primary screen's bottom left.
fn cocoa(rect: Rect, screen_height: i32) -> NSRect {
    within(
        rect,
        Rect {
            x: 0,
            y: 0,
            width: 0,
            height: screen_height,
        },
    )
}

/// Show a picture in `layer`, cropped around the middle to the layer's shape.
fn show_picture(layer: &CALayer, frame: &Frame, (width, height): (i32, i32)) {
    let whole = Rect {
        x: 0,
        y: 0,
        width: frame.size.0,
        height: frame.size.1,
    };
    layer.setContentsRect(frame.contents_rect(dock::crop_to_aspect(whole, width, height)));
    // SAFETY: An IOSurface is valid layer contents; the caller keeps the frame.
    unsafe {
        layer.setContents(Some(frame.contents()));
    }
}

define_class!(
    // SAFETY: NSView allows subclassing, and `DockView` doesn't implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TTPaneDockView"]
    struct DockView;

    impl DockView {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            if let Some(point) = cursor_position() {
                press(point);
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, _event: &NSEvent) {
            if let Some(point) = cursor_position() {
                drag(point);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            if let Some(point) = cursor_position() {
                let_go(point);
            }
        }
    }
);

fn slot_rects(state: &State) -> Vec<Rect> {
    state
        .layout
        .iter()
        .flat_map(|layout| layout.slots.iter().map(|(_, rect)| *rect))
        .collect()
}

fn slot_window(state: &State, index: usize) -> Option<u64> {
    Some(state.layout.as_ref()?.slots.get(index)?.0)
}

fn press(point: (i32, i32)) {
    with(|state| {
        state.reorder = None;
        state.pressed = dock::hit_test(&slot_rects(state), point)
            .and_then(|index| Some((slot_window(state, index)?, point)));
    });
}

/// Past the drag distance, a pressed preview follows the mouse along the
/// panel, the others making room for it.
fn drag(point: (i32, i32)) {
    let changed = with(|state| {
        let Some((_, start)) = state.pressed else {
            return false;
        };
        if state.reorder.is_none()
            && point.0.abs_diff(start.0) <= DRAG_DISTANCE
            && point.1.abs_diff(start.1) <= DRAG_DISTANCE
        {
            return false;
        }
        let Some(edge) = state.request.as_ref().map(|request| request.edge) else {
            return false;
        };
        let to = dock::nearest_slot(&slot_rects(state), edge, point);
        let changed = to.is_some() && state.reorder != to;
        state.reorder = to.or(state.reorder);
        changed
    });
    if changed {
        let _ = render();
    }
}

fn let_go(point: (i32, i32)) {
    let reordered = with(|state| {
        let Some((handle, _)) = state.pressed.take() else {
            return false;
        };
        let Some(to) = state.reorder.take() else {
            if let Some(index) = dock::hit_test(&slot_rects(state), point) {
                state.clicks.extend(slot_window(state, index));
            }
            return false;
        };
        // Dropped on the panel, the dock takes the new order, shown until the
        // next observation confirms it. Anywhere else, nothing changes.
        if state
            .layout
            .as_ref()
            .is_some_and(|layout| dock::contains(layout.panel, point))
        {
            state.moves.push((handle, to));
            if let Some(request) = &mut state.request {
                dock::reorder(&mut request.members, &handle, to);
            }
        }
        true
    });
    if reordered {
        let _ = render();
    }
}

/// A borderless window of layers that never takes focus and shows on every Space.
fn overlay(mtm: MainThreadMarker, level: isize) -> Retained<NSPanel> {
    let window = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0)),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: Retained owns the window, so closing must not release it as well.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window.setHasShadow(false);
    window.setHidesOnDeactivate(false);
    window.setLevel(level);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window
}

fn root_layer(view: &NSView) -> Retained<CALayer> {
    let root = CALayer::new();
    view.setLayer(Some(&root));
    view.setWantsLayer(true);
    root
}

struct Preview {
    /// Holds the picture, and the application's icon until there is one.
    layer: Retained<CALayer>,
    icon: Retained<CALayer>,
    number: Retained<CATextLayer>,
    capture: Capture,
    shown: Option<Arc<Frame>>,
    slot: Rect,
}

impl Preview {
    fn new(root: &CALayer, handle: u64) -> Self {
        let layer = CALayer::new();
        fill(&layer, Some(SLOT));
        layer.setMasksToBounds(true);
        // SAFETY: Constant strings of QuartzCore.
        unsafe { layer.setContentsGravity(kCAGravityResize) };
        let icon = CALayer::new();
        // SAFETY: As above.
        unsafe { icon.setContentsGravity(kCAGravityResizeAspect) };
        let image = element(handle as u32)
            .and_then(|(pid, _)| NSRunningApplication::runningApplicationWithProcessIdentifier(pid))
            .and_then(|app| app.icon());
        if let Some(image) = image {
            // SAFETY: An NSImage is valid layer contents, and the layer retains it.
            unsafe { icon.setContents(Some(&image)) };
        }
        let number = CATextLayer::new();
        // SAFETY: As above.
        unsafe { number.setAlignmentMode(kCAAlignmentCenter) };
        number.setHidden(true);
        layer.addSublayer(&icon);
        root.addSublayer(&layer);
        root.addSublayer(&number);
        Self {
            layer,
            icon,
            number,
            capture: Capture::new(handle as u32),
            shown: None,
            slot: Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            },
        }
    }

    /// Show the newest picture, if it isn't shown yet.
    fn refresh(&mut self) {
        let Some(latest) = self.capture.latest() else {
            return;
        };
        if self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &latest)) {
            return;
        }
        show_picture(&self.layer, &latest, (self.slot.width, self.slot.height));
        self.icon.setHidden(true);
        self.shown = Some(latest);
    }

    fn place(&mut self, slot: Rect, panel: Rect) {
        self.slot = slot;
        self.layer.setFrame(within(slot, panel));
        let side = (slot.height * 3 / 5).min(slot.width);
        self.icon.setFrame(NSRect::new(
            NSPoint::new(
                ((slot.width - side) / 2).into(),
                ((slot.height - side) / 2).into(),
            ),
            NSSize::new(side.into(), side.into()),
        ));
        if let Some(frame) = &self.shown {
            show_picture(&self.layer, frame, (slot.width, slot.height));
        }
    }

    /// Draw `number` in the middle: white, outlined in black.
    fn set_number(&self, number: Option<usize>, panel: Rect, scale: f64) {
        self.number.setHidden(number.is_none());
        let Some(number) = number else {
            return;
        };
        let size = f64::from((self.slot.height / 2).clamp(18, 120));
        let font = NSFont::boldSystemFontOfSize(size);
        let (white, black) = (NSColor::whiteColor(), NSColor::blackColor());
        // Negative: outline the figure and fill it too. A percentage of its size.
        let width = NSNumber::new_f64(-6.0);
        // SAFETY: Each attribute has the value type AppKit documents for it.
        let text = unsafe {
            let values: [&AnyObject; 4] = [&font, &white, &black, &width];
            let attributes = NSDictionary::from_slices(
                &[
                    NSFontAttributeName,
                    NSForegroundColorAttributeName,
                    NSStrokeColorAttributeName,
                    NSStrokeWidthAttributeName,
                ],
                &values,
            );
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &NSString::from_str(&number.to_string()),
                Some(&attributes),
            )
        };
        // SAFETY: A text layer takes an attributed string.
        unsafe { self.number.setString(Some(&text)) };
        self.number.setContentsScale(scale);
        let height = (size * 1.2).ceil() as i32;
        self.number.setFrame(within(
            Rect {
                y: self.slot.y + (self.slot.height - height) / 2,
                height,
                ..self.slot
            },
            panel,
        ));
    }
}

struct Panel {
    window: Retained<NSPanel>,
    root: Retained<CALayer>,
    previews: HashMap<u64, Preview>,
    /// The empty slot a dragged window can drop into.
    drop: Retained<CALayer>,
    /// Around the preview of the window that's out, or one being dragged.
    outline: Retained<CALayer>,
}

impl Panel {
    fn new(mtm: MainThreadMarker) -> Self {
        let window = overlay(mtm, FLOATING);
        let view: Allocated<DockView> = DockView::alloc(mtm);
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        // SAFETY: NSView's designated initializer.
        let view: Retained<DockView> = unsafe { msg_send![view, initWithFrame: frame] };
        let root = root_layer(&view);
        window.setContentView(Some(&view));
        let drop = CALayer::new();
        let outline = CALayer::new();
        border(&outline, 3.0, ACCENT);
        outline.setZPosition(1.0);
        root.addSublayer(&drop);
        root.addSublayer(&outline);
        Self {
            window,
            root,
            previews: HashMap::new(),
            drop,
            outline,
        }
    }

    fn number(&self) -> u32 {
        self.window.windowNumber() as u32
    }

    fn draw(&mut self, drawn: &Drawn) {
        let Laid {
            layout,
            drop,
            on_top,
            ..
        } = &drawn.laid;
        let request = &drawn.request;
        self.window
            .setLevel(if *on_top { FLOATING } else { BENEATH });
        self.window
            .setFrame_display(cocoa(layout.panel, drawn.screen_height), false);
        let scale = self.window.backingScaleFactor();
        without_animation(|| {
            self.previews.retain(|handle, preview| {
                let keep = request.members.contains(handle);
                if !keep {
                    preview.layer.removeFromSuperlayer();
                    preview.number.removeFromSuperlayer();
                }
                keep
            });
            for (index, &(handle, slot)) in layout.slots.iter().enumerate() {
                let preview = self
                    .previews
                    .entry(handle)
                    .or_insert_with(|| Preview::new(&self.root, handle));
                preview.place(slot, layout.panel);
                preview.number.setZPosition(2.0);
                let numbered = request.numbered && index < 9;
                preview.set_number(numbered.then_some(index + 1), layout.panel, scale);
            }
            self.drop.setHidden(drop.is_none());
            if let Some(slot) = drop {
                self.drop.setFrame(within(*slot, layout.panel));
                border(
                    &self.drop,
                    2.0,
                    if request.highlight { ACCENT } else { SLOT },
                );
            }
            self.root
                .setBorderWidth(if request.highlight { 4.0 } else { 0.0 });
            self.root.setBorderColor(Some(&color(ACCENT).CGColor()));
            let outlined = drawn.reordering.or(request.active).and_then(|active| {
                layout
                    .slots
                    .iter()
                    .find(|(handle, _)| *handle == active)
                    .map(|&(_, slot)| slot)
            });
            self.outline.setHidden(outlined.is_none());
            if let Some(slot) = outlined {
                self.outline.setFrame(within(slot, layout.panel));
            }
        });
        self.window.orderFrontRegardless();
    }

    /// Keep the previews current: streams of the parked windows, and single
    /// pictures of the `active` one, which is in use.
    fn keep_capturing(&self, windows: &[ListedWindow], active: Option<u64>, interval: Duration) {
        for (&handle, preview) in &self.previews {
            // Off screen, there is nothing to capture until it is back.
            let Some(window) = windows.iter().find(|w| u64::from(w.number) == handle) else {
                continue;
            };
            let (width, height) = self.picture_size(preview, window.rect);
            if active == Some(handle) {
                preview.capture.pause(width, height, interval.max(OUT));
            } else {
                preview.capture.keep(width, height, interval);
            }
        }
    }

    /// Take a new picture of the window that is out, before it glides back.
    fn refresh(&self, handle: u64, bounds: Rect) {
        if let Some(preview) = self.previews.get(&handle) {
            let (width, height) = self.picture_size(preview, bounds);
            let limit = Duration::from_millis(150);
            preview.capture.refresh(width, height, limit);
        }
    }

    /// In pixels, half its window's size, which a glide into the arena ends
    /// at, but never below what its slot shows.
    fn picture_size(&self, preview: &Preview, window: Rect) -> (usize, usize) {
        let scale = self.window.backingScaleFactor();
        let (width, height) = (
            f64::from(window.width.max(1)),
            f64::from(window.height.max(1)),
        );
        let part = (f64::from(preview.slot.width) / width)
            .max(f64::from(preview.slot.height) / height)
            .clamp(0.5, 1.0);
        let pixels = |length: f64| (length * part * scale).round() as usize;
        (pixels(width), pixels(height))
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.window.orderOut(None);
    }
}

/// A short-lived window over everything, showing a docked window's picture
/// while it moves between its preview and the arena.
struct Glide {
    window: Retained<NSPanel>,
    layer: Retained<CALayer>,
    area: Rect,
    handle: u64,
}

impl Glide {
    /// `None` without a picture to show, such as before capture is allowed.
    fn new(handle: u64, from: Rect, to: Rect) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        latest(handle)?;
        let screens = ScreenInfo::read(mtm).ok()?;
        // Large enough for the whole way, so only a layer moves.
        let (x, y) = (from.x.min(to.x), from.y.min(to.y));
        let area = Rect {
            x,
            y,
            width: (from.x + from.width).max(to.x + to.width) - x,
            height: (from.y + from.height).max(to.y + to.height) - y,
        };
        let window = overlay(mtm, GLIDING);
        window.setIgnoresMouseEvents(true);
        window.setFrame_display(cocoa(area, screens.frames[0].height), false);
        let view = window.contentView()?;
        let root = root_layer(&view);
        let layer = CALayer::new();
        // SAFETY: A constant string of QuartzCore.
        unsafe { layer.setContentsGravity(kCAGravityResize) };
        layer.setMasksToBounds(true);
        root.addSublayer(&layer);
        let glide = Self {
            window,
            layer,
            area,
            handle,
        };
        glide.show(from);
        glide.window.orderFrontRegardless();
        CATransaction::flush();
        Some(glide)
    }

    fn show(&self, rect: Rect) {
        without_animation(|| {
            self.layer.setFrame(within(rect, self.area));
            if let Some(frame) = latest(self.handle) {
                show_picture(&self.layer, &frame, (rect.width, rect.height));
            }
        });
        // The main thread stays here, so nothing else sends the change on.
        CATransaction::flush();
    }

    fn run(&self, from: Rect, to: Rect, duration: Duration) {
        crate::animation::run(
            from,
            to,
            duration,
            &mut |frame| {
                self.show(frame);
                Ok(())
            },
            &mut crate::animation::pause,
        );
        self.show(to);
    }
}

impl Drop for Glide {
    fn drop(&mut self) {
        self.window.orderOut(None);
    }
}

/// The newest picture of a docked window.
fn latest(handle: u64) -> Option<Arc<Frame>> {
    with(|state| {
        state
            .panel
            .as_ref()?
            .previews
            .get(&handle)?
            .capture
            .latest()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Rect = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    /// Below the menu bar and above the Dock.
    const WORK: Rect = Rect {
        x: 0,
        y: 30,
        width: 1920,
        height: 960,
    };
    const SIZE: (i32, i32) = (1706, 960);

    fn request(members: Vec<u64>) -> DockRequest {
        DockRequest {
            edge: DockEdge::Bottom,
            fill: DockFill::Start,
            percent: 10,
            members,
            active: None,
            dragging: false,
            highlight: false,
            numbered: false,
            gaps: crate::geometry::SnapGaps { inner: 4, outer: 8 },
            on_top: true,
            live: true,
        }
    }

    fn on_screen(rect: Rect) -> Rect {
        let x = rect.x.max(0);
        let y = rect.y.max(0);
        Rect {
            x,
            y,
            width: (rect.x + rect.width).min(MONITOR.width) - x,
            height: (rect.y + rect.height).min(MONITOR.height) - y,
        }
    }

    #[test]
    fn parked_windows_each_keep_a_pixel_no_other_covers() {
        for (edge, fill) in [
            (DockEdge::Bottom, DockFill::Start),
            (DockEdge::Bottom, DockFill::End),
            (DockEdge::Right, DockFill::Start),
        ] {
            let parked: Vec<Rect> = (0..8)
                .map(|step| {
                    on_screen(park_spot(&[MONITOR], &[WORK], edge, fill, SIZE, step).unwrap())
                })
                .collect();
            for (index, window) in parked.iter().enumerate() {
                assert!((1..=dock::PARK_SLIVER).contains(&window.width));
                let mut free = false;
                for x in window.x..window.x + window.width {
                    for y in window.y..window.y + window.height {
                        free |= !parked
                            .iter()
                            .enumerate()
                            .any(|(other, r)| other != index && dock::contains(*r, (x, y)));
                    }
                }
                assert!(free, "step {index} on {edge:?} is covered");
            }
        }
    }

    #[test]
    fn windows_park_past_a_corner_that_shows_on_no_other_screen() {
        let left = park_spot(&[MONITOR], &[WORK], DockEdge::Top, DockFill::Start, SIZE, 0).unwrap();
        assert_eq!(left.x + left.width, dock::PARK_SLIVER);
        // Room for the title bar above the Dock.
        assert_eq!(left.y, 990 - TITLE_BAR);
        // A screen on the left takes the other corner.
        let beside = Rect {
            x: -1920,
            ..MONITOR
        };
        let both = [MONITOR, beside];
        let works = [WORK, Rect { x: -1920, ..WORK }];
        let away = park_spot(&both, &works, DockEdge::Bottom, DockFill::Start, SIZE, 0).unwrap();
        assert_eq!(away.x, 1920 - dock::PARK_SLIVER);
        // Between two screens, the outer corner of one of them does.
        let right = Rect { x: 1920, ..MONITOR };
        let three = [MONITOR, beside, right];
        let works = [works[0], works[1], Rect { x: 1920, ..WORK }];
        let outer = park_spot(&three, &works, DockEdge::Bottom, DockFill::Start, SIZE, 0).unwrap();
        assert_eq!(outer.x + outer.width, -1920 + dock::PARK_SLIVER);
    }

    #[test]
    fn docked_windows_take_the_largest_16_by_9_that_fits() {
        assert_eq!(preview_size(WORK), (1706, 960));
        let large = Rect {
            width: 3840,
            height: 2100,
            ..WORK
        };
        assert_eq!(preview_size(large), dock::PREVIEW_SOURCE);
    }

    #[test]
    fn a_full_panel_reserves_its_strip_and_a_zoomed_window_covers_a_short_one() {
        let none = Covering::default();
        assert!(lay_out(&request(vec![]), MONITOR, WORK, &none).is_none());
        let short = lay_out(&request(vec![1, 2]), MONITOR, WORK, &none).unwrap();
        assert_eq!(short.reserve, None);
        assert!(short.on_top);
        // The panel sits on top of the Dock, not under it.
        assert_eq!(short.layout.panel.y + short.layout.panel.height, 990);
        let zoomed = Covering {
            maximized: BTreeSet::from([9]),
            fullscreen: false,
        };
        assert!(
            !lay_out(&request(vec![1, 2]), MONITOR, WORK, &zoomed)
                .unwrap()
                .on_top
        );
        let full = lay_out(&request((1..=20).collect()), MONITOR, WORK, &zoomed).unwrap();
        assert!(full.on_top);
        assert_eq!(full.reserve, full.layout.area);
        let dragging = DockRequest {
            dragging: true,
            ..request(vec![])
        };
        let laid = lay_out(&dragging, MONITOR, WORK, &zoomed).unwrap();
        assert!(laid.drop.is_some() && laid.on_top && laid.layout.area.is_none());
    }

    #[test]
    fn only_other_windows_that_fill_the_screen_cover_the_panel() {
        let window = |number, rect, layer| ListedWindow {
            number,
            pid: 1,
            layer,
            rect,
            onscreen: true,
        };
        let half = Rect { width: 960, ..WORK };
        let windows = [
            window(1, WORK, 0),
            window(2, WORK, 0),
            window(3, half, 0),
            window(4, MONITOR, 20),
        ];
        let found = covering(&windows, &[2], MONITOR, WORK);
        assert_eq!(found.maximized, BTreeSet::from([1]));
        assert!(!found.fullscreen);
        assert!(covering(&[window(5, MONITOR, 0)], &[], MONITOR, WORK).fullscreen);
    }

    #[test]
    fn layers_and_windows_count_from_the_bottom_left() {
        let slot = Rect {
            x: 110,
            y: 890,
            width: 100,
            height: 50,
        };
        let panel = Rect {
            x: 100,
            y: 880,
            width: 400,
            height: 110,
        };
        let local = within(slot, panel);
        assert_eq!((local.origin.x, local.origin.y), (10.0, 50.0));
        assert_eq!(cocoa(panel, 1080).origin.y, 90.0);
    }
}
