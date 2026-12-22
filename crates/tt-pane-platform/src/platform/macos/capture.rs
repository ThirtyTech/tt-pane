//! Live pictures of single windows from ScreenCaptureKit, for the dock's
//! previews. The framework is loaded at run time, because it needs macOS 12.3
//! and tt-pane itself runs on older versions.
use block2::RcBlock;
use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{CFType, CFTypeRef, TCFType},
    dictionary::{CFDictionary, CFDictionaryRef},
    number::CFNumber,
    string::CFString,
};
use core_graphics::geometry::CGRect;
use dispatch2::DispatchQueue;
use objc2::{
    AllocAnyThread, DefinedClass, Encode, Encoding, define_class, msg_send,
    rc::{Allocated, Retained},
    runtime::{AnyClass, AnyObject, Bool, NSObject},
    sel,
};
use objc2_foundation::{NSArray, NSError, NSPoint, NSRect, NSSize};
use std::{
    ffi::{c_char, c_int, c_void},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

// SAFETY: Matches <dlfcn.h>; only reads the NUL-terminated path.
unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
}

#[link(name = "CoreGraphics", kind = "framework")]
// SAFETY: Match CGWindow.h: no arguments, C bool results.
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

#[link(name = "CoreMedia", kind = "framework")]
// SAFETY: Match CMSampleBuffer.h. Both return borrowed references.
unsafe extern "C" {
    fn CMSampleBufferGetImageBuffer(sample: CFTypeRef) -> CFTypeRef;
    fn CMSampleBufferGetSampleAttachmentsArray(sample: CFTypeRef, create: u8) -> CFArrayRef;
}

#[link(name = "CoreVideo", kind = "framework")]
// SAFETY: Match CVPixelBuffer.h and CVPixelBufferIOSurface.h. The surface is borrowed.
unsafe extern "C" {
    fn CVPixelBufferGetWidth(buffer: CFTypeRef) -> usize;
    fn CVPixelBufferGetHeight(buffer: CFTypeRef) -> usize;
    fn CVPixelBufferGetIOSurface(buffer: CFTypeRef) -> CFTypeRef;
}

/// Whether macOS lets tt-pane capture other applications' windows. With
/// `prompt`, macOS shows its Screen Recording dialog the first time and lists
/// tt-pane in System Settings.
pub fn screen_recording_allowed(prompt: bool) -> bool {
    // SAFETY: Process-level queries without arguments.
    unsafe { CGPreflightScreenCaptureAccess() || (prompt && CGRequestScreenCaptureAccess()) }
}

/// Load ScreenCaptureKit. False before macOS 12.3, which doesn't have it.
pub fn available() -> bool {
    static LOADED: OnceLock<bool> = OnceLock::new();
    *LOADED.get_or_init(|| {
        const LAZY: c_int = 1;
        // SAFETY: The path is a static C string; the framework stays loaded.
        let library = unsafe {
            dlopen(
                c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit".as_ptr(),
                LAZY,
            )
        };
        !library.is_null() && AnyClass::get(c"SCStream").is_some()
    })
}

/// CMTime from CMTime.h.
#[repr(C)]
#[derive(Clone, Copy)]
struct Time {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

// SAFETY: The layout and encoding are those of CMTime, an unnamed C struct.
unsafe impl Encode for Time {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
    );
}

/// One captured picture. The window fills `content`, as fractions of the
/// surface; the rest of the surface is empty.
pub struct Frame {
    surface: CFType,
    /// Keeps the surface from being drawn over while it is shown.
    _sample: CFType,
    content: NSRect,
    /// The window's size in the picture, in pixels.
    pub size: (i32, i32),
}

// SAFETY: IOSurface and CMSampleBuffer are immutable here and their reference
// counts are atomic; neither is tied to a thread.
unsafe impl Send for Frame {}
// SAFETY: As above.
unsafe impl Sync for Frame {}

impl Frame {
    /// The surface as a layer's contents.
    pub fn contents(&self) -> &AnyObject {
        // SAFETY: IOSurfaceRef is toll-free bridged to the IOSurface class and
        // lives as long as this frame.
        unsafe { &*self.surface.as_CFTypeRef().cast::<AnyObject>() }
    }

    /// The part of the surface that shows `part` of the window (in pixels of
    /// `size`), as a layer's contents rectangle.
    pub fn contents_rect(&self, part: crate::geometry::Rect) -> NSRect {
        let (width, height) = (f64::from(self.size.0), f64::from(self.size.1));
        let c = self.content;
        NSRect::new(
            NSPoint::new(
                c.origin.x + c.size.width * f64::from(part.x) / width,
                c.origin.y + c.size.height * f64::from(part.y) / height,
            ),
            NSSize::new(
                c.size.width * f64::from(part.width) / width,
                c.size.height * f64::from(part.height) / height,
            ),
        )
    }

    /// Read a sample. `None` for one without a new picture, such as an idle one.
    ///
    /// # Safety
    /// `sample` is a live CMSampleBuffer from a screen stream or a screenshot.
    unsafe fn read(sample: CFTypeRef) -> Option<Self> {
        // SAFETY: The caller guarantees the sample; everything borrowed from
        // it is retained here or read before returning. The attachments are an
        // array of dictionaries with CFString keys.
        unsafe {
            let array = CMSampleBufferGetSampleAttachmentsArray(sample, 0);
            let info: CFDictionary<CFString, CFType> = if array.is_null() {
                CFDictionary::from_CFType_pairs(&[])
            } else {
                let array: CFArray = CFArray::wrap_under_get_rule(array);
                let info = *array.get(0)?;
                CFDictionary::wrap_under_get_rule(info as CFDictionaryRef)
            };
            let number = |key: &'static str| {
                info.find(CFString::from_static_string(key))
                    .and_then(|v| v.downcast::<CFNumber>())
                    .and_then(|v| v.to_f64())
            };
            // Zero is SCFrameStatusComplete; a screenshot has no status.
            if number("SCStreamUpdateFrameStatus").is_some_and(|status| status != 0.0) {
                return None;
            }
            let image = CMSampleBufferGetImageBuffer(sample);
            if image.is_null() {
                return None;
            }
            let surface = CVPixelBufferGetIOSurface(image);
            if surface.is_null() {
                return None;
            }
            let (width, height) = (
                CVPixelBufferGetWidth(image) as f64,
                CVPixelBufferGetHeight(image) as f64,
            );
            // In points of the picture; pixels are that times the resolution.
            let scale = number("SCStreamUpdateFrameDisplayResolution").unwrap_or(1.0);
            let content = info
                .find(CFString::from_static_string(
                    "SCStreamUpdateFrameContentRect",
                ))
                .and_then(|v| v.downcast::<CFDictionary>())
                .and_then(|v| CGRect::from_dict_representation(&v))
                .filter(|r| r.size.width > 0.0 && r.size.height > 0.0);
            let (x, y, w, h) = content.map_or((0.0, 0.0, width, height), |r| {
                (
                    r.origin.x * scale,
                    r.origin.y * scale,
                    (r.size.width * scale).min(width),
                    (r.size.height * scale).min(height),
                )
            });
            Some(Self {
                surface: CFType::wrap_under_get_rule(surface),
                _sample: CFType::wrap_under_get_rule(sample),
                content: NSRect::new(
                    NSPoint::new(x / width, y / height),
                    NSSize::new(w / width, h / height),
                ),
                size: ((w.round() as i32).max(1), (h.round() as i32).max(1)),
            })
        }
    }
}

/// An SCStream, or an object it needs, usable from any thread.
struct Shareable<T>(Retained<T>);
// SAFETY: Only wraps SCStream, whose methods may be called from any thread,
// and `Output`, whose only state is an `Arc` of a mutex.
unsafe impl<T> Send for Shareable<T> {}

/// How a stream that isn't running came to stop.
#[derive(Clone, Copy, PartialEq)]
enum Ended {
    /// The display slept, the window was hidden, or the start failed.
    Failed(Instant),
    /// The user stopped it from the menu bar, which tt-pane respects.
    ByUser,
}

#[derive(Default)]
struct State {
    latest: Option<Arc<Frame>>,
    stream: Option<(Shareable<AnyObject>, Shareable<Output>)>,
    /// What to capture, once ScreenCaptureKit was asked for the window.
    filter: Option<Shareable<AnyObject>>,
    /// Single pictures instead of a stream, and when the last was asked for.
    paused: bool,
    still: Option<Instant>,
    ended: Option<Ended>,
    /// The picture's size and the time between pictures.
    wanted: (usize, usize, Duration),
    dropped: bool,
}

struct Shared {
    window: u32,
    state: Mutex<State>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The capture stopped, or didn't start. With a `stream`, only if that is
    /// still the one in use: an older one can report its end late.
    fn end(&self, stream: Option<*const AnyObject>, ended: Ended) {
        // Dropped after unlocking: releasing a stream can call back.
        let _stream = {
            let mut state = self.lock();
            let current = state.stream.as_ref().map(|(s, _)| Retained::as_ptr(&s.0));
            if stream.is_some() && stream != current {
                return;
            }
            state.ended = Some(ended);
            // The window may need looking up again.
            state.filter = None;
            state.stream.take()
        };
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Output` doesn't
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "TTPaneCaptureOutput"]
    #[ivars = Arc<Shared>]
    struct Output;

    /// SCStreamOutput and SCStreamDelegate, which are only known at run time.
    impl Output {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: *mut AnyObject, sample: *const c_void, _kind: isize) {
            // SAFETY: ScreenCaptureKit passes a live sample buffer.
            let Some(frame) = (unsafe { Frame::read(sample) }) else {
                return;
            };
            self.ivars().lock().latest = Some(Arc::new(frame));
            announce();
        }

        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, stream: *mut AnyObject, error: *mut NSError) {
            // SCStreamErrorUserStopped.
            const USER_STOPPED: isize = -3817;
            // SAFETY: The error is null or live for this call.
            let by_user = unsafe { error.as_ref() }.is_some_and(|e| e.code() == USER_STOPPED);
            self.ivars().end(
                Some(stream),
                if by_user {
                    Ended::ByUser
                } else {
                    Ended::Failed(Instant::now())
                },
            );
        }
    }
);

impl Output {
    fn new(shared: Arc<Shared>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(shared);
        // SAFETY: NSObject's init on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// Have the main thread show the new pictures, once for all that arrive meanwhile.
fn announce() {
    static PENDING: AtomicBool = AtomicBool::new(false);
    if !PENDING.swap(true, Ordering::AcqRel) {
        DispatchQueue::main().exec_async(|| {
            PENDING.store(false, Ordering::Release);
            super::dock::show_frames();
        });
    }
}

fn new_object(class: &AnyClass) -> Retained<AnyObject> {
    // SAFETY: Used with SCStreamConfiguration, which has a plain `new`.
    unsafe { msg_send![class, new] }
}

fn configuration(
    (width, height, interval): (usize, usize, Duration),
) -> Option<Retained<AnyObject>> {
    let configuration = new_object(AnyClass::get(c"SCStreamConfiguration")?);
    const VALID: u32 = 1;
    let time = Time {
        value: interval.as_millis() as i64,
        timescale: 1000,
        flags: VALID,
        epoch: 0,
    };
    // SAFETY: These setters exist since macOS 12.3 with these argument types;
    // the last, from macOS 14, is checked for first.
    unsafe {
        let _: () = msg_send![&*configuration, setWidth: width];
        let _: () = msg_send![&*configuration, setHeight: height];
        let _: () = msg_send![&*configuration, setMinimumFrameInterval: time];
        let _: () = msg_send![&*configuration, setShowsCursor: false];
        // The preview, a glide and the newest picture can each hold one.
        let _: () = msg_send![&*configuration, setQueueDepth: 5isize];
        let shadows = sel!(setIgnoreShadowsSingleWindow:);
        let known: Bool = msg_send![&*configuration, respondsToSelector: shadows];
        if known.as_bool() {
            let _: () = msg_send![&*configuration, setIgnoreShadowsSingleWindow: true];
        }
    }
    Some(configuration)
}

/// Find the window of `shared` in what can be captured.
///
/// # Safety
/// `content` is a live SCShareableContent.
unsafe fn find(shared: &Shared, content: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: The selectors and types are ScreenCaptureKit's, and objects
    // returned are retained.
    unsafe {
        let windows: Retained<NSArray<AnyObject>> = msg_send![content, windows];
        let window = windows.iter().find(|window| {
            let id: u32 = msg_send![&**window, windowID];
            id == shared.window
        })?;
        let filter: Allocated<AnyObject> = msg_send![AnyClass::get(c"SCContentFilter")?, alloc];
        Some(msg_send![filter, initWithDesktopIndependentWindow: &*window])
    }
}

/// Create and start a stream for `shared`, unless it no longer wants one.
fn begin(shared: &Arc<Shared>) -> Option<()> {
    let output = Output::new(shared.clone());
    let mut state = shared.lock();
    if state.dropped || state.paused || state.stream.is_some() {
        return Some(());
    }
    let filter = state.filter.as_ref()?.0.clone();
    let configuration = configuration(state.wanted)?;
    // SAFETY: The selectors and types below are ScreenCaptureKit's. Objects
    // returned are retained, and the blocks and errors outlive their calls.
    unsafe {
        let stream: Allocated<AnyObject> = msg_send![AnyClass::get(c"SCStream")?, alloc];
        let stream: Retained<AnyObject> = msg_send![
            stream,
            initWithFilter: &*filter,
            configuration: &*configuration,
            delegate: &*output
        ];
        const SCREEN: isize = 0;
        let no_queue: *const NSObject = std::ptr::null();
        let mut error: *mut NSError = std::ptr::null_mut();
        let added: Bool = msg_send![
            &*stream,
            addStreamOutput: &*output,
            type: SCREEN,
            sampleHandlerQueue: no_queue,
            error: &mut error
        ];
        if !added.as_bool() {
            return None;
        }
        state.stream = Some((Shareable(stream.clone()), Shareable(output)));
        drop(state);
        let started = shared.clone();
        let this = Retained::as_ptr(&stream) as usize;
        let handler = RcBlock::new(move |error: *mut NSError| {
            if !error.is_null() {
                let stream = this as *const AnyObject;
                started.end(Some(stream), Ended::Failed(Instant::now()));
            }
        });
        let _: () = msg_send![&*stream, startCaptureWithCompletionHandler: &*handler];
    }
    Some(())
}

fn stop(stream: Option<(Shareable<AnyObject>, Shareable<Output>)>) {
    if let Some((stream, _output)) = stream {
        let no_handler: Option<&block2::Block<dyn Fn(*mut NSError)>> = None;
        // SAFETY: The handler may be null; the stream is live.
        let _: () = unsafe { msg_send![&*stream.0, stopCaptureWithCompletionHandler: no_handler] };
    }
}

/// macOS 14 and later mark a window that is being streamed with a badge over
/// its close and minimize buttons. They also take single pictures without it.
fn takes_stills() -> bool {
    available() && AnyClass::get(c"SCScreenshotManager").is_some()
}

/// Live capture of one window, stopped when dropped.
pub struct Capture(Arc<Shared>);

/// How long to wait before starting again a capture that stopped on its own.
const RETRY: Duration = Duration::from_secs(2);

impl Capture {
    pub fn new(window: u32) -> Self {
        Self(Arc::new(Shared {
            window,
            state: Mutex::new(State {
                // Not started yet.
                ended: Instant::now().checked_sub(RETRY).map(Ended::Failed),
                ..State::default()
            }),
        }))
    }

    /// Keep capturing at this size in pixels with at least `interval` between
    /// pictures: starts, adjusts or restarts the stream as needed.
    pub fn keep(&self, width: usize, height: usize, interval: Duration) {
        let wanted = (width.max(2), height.max(2), interval);
        let mut state = self.0.lock();
        let changed = state.wanted != wanted;
        state.wanted = wanted;
        let resumed = std::mem::take(&mut state.paused);
        match state.ended {
            Some(Ended::Failed(at)) if at.elapsed() >= RETRY => {
                state.ended = None;
                drop(state);
                self.look_up();
            }
            None if resumed && state.filter.is_some() => {
                drop(state);
                if begin(&self.0).is_none() {
                    self.0.end(None, Ended::Failed(Instant::now()));
                }
            }
            None if changed => {
                let stream = state.stream.as_ref().map(|(stream, _)| stream.0.clone());
                drop(state);
                if let (Some(stream), Some(configuration)) = (stream, configuration(wanted)) {
                    let no_handler: Option<&block2::Block<dyn Fn(*mut NSError)>> = None;
                    // SAFETY: The handler may be null; the objects are live.
                    let _: () = unsafe {
                        msg_send![
                            &*stream,
                            updateConfiguration: &*configuration,
                            completionHandler: no_handler
                        ]
                    };
                }
            }
            _ => {}
        }
    }

    /// Stop streaming a window that is in use, whose buttons macOS would
    /// cover, and take a picture of it at least `interval` apart instead.
    pub fn pause(&self, width: usize, height: usize, interval: Duration) {
        if !takes_stills() {
            return self.keep(width, height, interval);
        }
        let stream = {
            let mut state = self.0.lock();
            state.wanted = (width.max(2), height.max(2), interval);
            state.paused = true;
            state.stream.take()
        };
        stop(stream);
        let (look_up, due) = {
            let mut state = self.0.lock();
            let look_up = matches!(state.ended, Some(Ended::Failed(at)) if at.elapsed() >= RETRY);
            if look_up {
                state.ended = None;
            }
            (
                look_up,
                state.still.is_none_or(|at| at.elapsed() >= interval),
            )
        };
        if look_up {
            self.look_up();
        } else if due {
            self.take_still(|| {});
        }
    }

    /// Take a picture of a paused window now, waiting for it at most `limit`.
    pub fn refresh(&self, width: usize, height: usize, limit: Duration) {
        {
            let mut state = self.0.lock();
            if !state.paused {
                return;
            }
            state.wanted = (width.max(2), height.max(2), state.wanted.2);
        }
        let (done, wait) = std::sync::mpsc::channel();
        self.take_still(move || {
            let _ = done.send(());
        });
        let _ = wait.recv_timeout(limit);
    }

    /// Take one picture, then call `done`, also when it failed. Dropping
    /// `done` uncalled means there was nothing to take it with.
    fn take_still(&self, done: impl Fn() + 'static) {
        let shared = self.0.clone();
        let (filter, configuration) = {
            let mut state = shared.lock();
            state.still = Some(Instant::now());
            let Some(filter) = state.filter.as_ref().map(|filter| filter.0.clone()) else {
                return;
            };
            let Some(configuration) = configuration(state.wanted) else {
                return;
            };
            (filter, configuration)
        };
        let Some(class) = AnyClass::get(c"SCScreenshotManager") else {
            return;
        };
        let handler = RcBlock::new(move |sample: *const c_void, _error: *mut NSError| {
            if !sample.is_null()
                // SAFETY: A live sample buffer for this call.
                && let Some(frame) = unsafe { Frame::read(sample) }
            {
                shared.lock().latest = Some(Arc::new(frame));
                announce();
            }
            done();
        });
        // SAFETY: The class method exists since macOS 14, as the class does,
        // and copies the block.
        let _: () = unsafe {
            msg_send![
                class,
                captureSampleBufferWithFilter: &*filter,
                configuration: &*configuration,
                completionHandler: &*handler
            ]
        };
    }

    /// Ask what can be captured, then start streaming unless paused.
    fn look_up(&self) {
        let shared = self.0.clone();
        let Some(class) = available()
            .then(|| AnyClass::get(c"SCShareableContent"))
            .flatten()
        else {
            return shared.end(None, Ended::Failed(Instant::now()));
        };
        let handler = RcBlock::new(move |content: *mut AnyObject, _error: *mut NSError| {
            // SAFETY: The content is null, on failure, or live for this call.
            let filter = unsafe { content.as_ref().and_then(|c| find(&shared, c)) };
            let found = filter.is_some();
            shared.lock().filter = filter.map(Shareable);
            if !found || begin(&shared).is_none() {
                shared.end(None, Ended::Failed(Instant::now()));
            }
        });
        // SAFETY: The class method exists since macOS 12.3 and copies the block.
        let _: () = unsafe {
            msg_send![
                class,
                getShareableContentExcludingDesktopWindows: false,
                onScreenWindowsOnly: false,
                completionHandler: &*handler
            ]
        };
    }

    /// The newest picture, if one came yet.
    pub fn latest(&self) -> Option<Arc<Frame>> {
        self.0.lock().latest.clone()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let stream = {
            let mut state = self.0.lock();
            state.dropped = true;
            state.latest = None;
            state.stream.take()
        };
        stop(stream);
    }
}
