//! Corner snaps beside another window, through the real CLI and real windows.
use crate::geometry::{Action, Rect, SnapGaps};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

struct TestWindow(HWND);

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: This guard uniquely owns the window on its creating thread.
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

impl TestWindow {
    fn new() -> Self {
        // SAFETY: Creates a hidden window owned by this thread and its guard.
        Self(unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("tt-pane corner fill test"),
                WS_POPUP,
                0,
                0,
                320,
                240,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        })
    }

    /// Move it, and with `show` put it in front of every other window, without
    /// activating it.
    fn place(&self, rect: Rect, show: bool) {
        let flags = if show { SWP_SHOWWINDOW } else { SWP_NOZORDER };
        // SAFETY: The window is live and owned by this thread.
        unsafe {
            SetWindowPos(
                self.0,
                Some(HWND_TOPMOST),
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | flags,
            )
            .unwrap();
        }
    }

    fn snap(&self, binary: &str, config: &str, action: Action) -> Rect {
        let mut child = Command::new(binary)
            .args(["--config", config, "apply", action.name(), "--window"])
            .arg((self.0.0 as usize).to_string())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        // SAFETY: Dispatches this thread's own messages, which SetWindowPos in
        // the child waits on, and reads a live window into a live buffer.
        unsafe {
            let status = loop {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
                if let Some(status) = child.try_wait().unwrap() {
                    break status;
                }
                if Instant::now() > deadline {
                    let _ = child.kill();
                    panic!("CLI positioning timed out");
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            assert!(status.success());
            let mut actual = RECT::default();
            GetWindowRect(self.0, &mut actual).unwrap();
            Rect {
                x: actual.left,
                y: actual.top,
                width: actual.right - actual.left,
                height: actual.bottom - actual.top,
            }
        }
    }
}

/// Shows two windows over each corner of the primary monitor for a few seconds.
pub fn corner_snaps_fill_beside_a_shown_window(binary: &str, config: &str, gaps: SnapGaps) {
    // SAFETY: Changes only this thread, and reads into a live buffer.
    let area = unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut work = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .unwrap();
        Rect {
            x: work.left,
            y: work.top,
            width: work.right - work.left,
            height: work.bottom - work.top,
        }
    };
    let (backdrop, neighbor, snapped) = (TestWindow::new(), TestWindow::new(), TestWindow::new());
    let away = Rect {
        x: area.x + area.width / 2 - 160,
        y: area.y + area.height / 2 - 120,
        width: 320,
        height: 240,
    };
    for action in [
        Action::TopLeft,
        Action::TopRight,
        Action::BottomLeft,
        Action::BottomRight,
    ] {
        let corner = action.target(area, area);
        let (w, h) = (corner.width / 2, corner.height / 2);
        let left = Rect { width: w, ..corner };
        let right = Rect {
            x: corner.x + w,
            width: corner.width - w,
            ..corner
        };
        let top = Rect {
            height: h,
            ..corner
        };
        let bottom = Rect {
            y: corner.y + h,
            height: corner.height - h,
            ..corner
        };
        for (taken, free) in [(left, right), (right, left), (top, bottom), (bottom, top)] {
            // The backdrop hides whatever the desktop has in this corner.
            backdrop.place(gaps.inset(area, corner), true);
            neighbor.place(gaps.inset(area, taken), true);
            snapped.place(away, false);
            let press = || snapped.snap(binary, config, action);
            let near = |a: Rect, b: Rect| {
                [a.x - b.x, a.y - b.y, a.width - b.width, a.height - b.height]
                    .iter()
                    .all(|d| d.abs() <= 1)
            };
            let filled = press();
            assert!(
                near(filled, gaps.inset(area, free)),
                "{action:?} beside {taken:?}: {filled:?}, expected {free:?}"
            );
            let whole = gaps.inset(area, corner);
            assert_eq!(press(), whole, "{action:?}: second press");
            assert!(press().width > whole.width, "{action:?}: growth");
            snapped.place(away, false);
            assert_eq!(press(), filled, "{action:?}: moved away and back");
        }
    }
}
