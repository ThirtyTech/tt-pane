//! What every tt-pane process must know about the dock: which windows are
//! docked, and the strip a full panel reserves. Windows and GNOME keep this
//! with the window manager; macOS has nowhere to put it, so it lives in a small
//! file in the user's temporary folder. A lock held by the process that shows
//! the panel tells the others that it is running, and goes away with it even
//! after a crash.
use crate::{dock::DockEdge, geometry::Rect};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
    sync::Mutex,
};

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Ids of the docked windows (`ax:<pid>:<window number>`).
    pub windows: Vec<String>,
    /// The strip a panel that fills its edge keeps for itself.
    pub reserved: Option<(Rect, DockEdge)>,
    /// The panel's window number, so focus doesn't count it as covering windows.
    pub panel: Option<u32>,
}

/// The per-user temporary folder, asked of the system rather than read from
/// `TMPDIR`, which a terminal may set differently than the menu-bar app.
fn directory() -> PathBuf {
    const DARWIN_USER_TEMP_DIR: i32 = 65537;
    // SAFETY: Matches <unistd.h>; writes at most `length` bytes.
    unsafe extern "C" {
        fn confstr(name: i32, buffer: *mut std::ffi::c_char, length: usize) -> usize;
    }
    let mut buffer = [0u8; 1024];
    // SAFETY: The buffer is live and its length is passed with it.
    let length = unsafe {
        confstr(
            DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    match std::ffi::CStr::from_bytes_until_nul(&buffer) {
        Ok(path) if length > 1 => PathBuf::from(path.to_string_lossy().into_owned()),
        _ => std::env::temp_dir(),
    }
}

fn read(path: &Path) -> Record {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(path: &Path, record: &Record) -> Result<()> {
    if *record == Record::default() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(e).context("Clear the dock's shared state")
            }
            _ => Ok(()),
        };
    }
    // Renamed into place, so another process never reads half a file.
    let staged = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&staged, serde_json::to_vec(record)?)
        .and_then(|()| std::fs::rename(&staged, path))
        .context("Save the dock's shared state")
}

fn record_path() -> PathBuf {
    directory().join("net.thirtytech.tt-pane.dock.json")
}

pub fn load() -> Record {
    read(&record_path())
}

pub fn update(change: impl FnOnce(&mut Record)) -> Result<()> {
    let path = record_path();
    let before = read(&path);
    let mut record = before.clone();
    change(&mut record);
    if record == before {
        return Ok(());
    }
    write(&path, &record)
}

/// Held while this process shows the dock.
static OWNER: Mutex<Option<File>> = Mutex::new(None);

fn owner_file() -> Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(directory().join("net.thirtytech.tt-pane.dock.lock"))
        .context("Open the dock's lock")
}

/// Announce that this process shows the dock. Another process that is just
/// checking can hold the lock for an instant, so callers repeat this.
pub fn claim() -> Result<()> {
    let mut owner = OWNER.lock().unwrap_or_else(|e| e.into_inner());
    if owner.is_none() {
        let file = owner_file()?;
        if file.try_lock().is_ok() {
            *owner = Some(file);
        }
    }
    Ok(())
}

pub fn release() {
    OWNER.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// Whether a tt-pane in this session shows the dock.
pub fn running() -> bool {
    if OWNER.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
        return true;
    }
    owner_file().is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

/// The reserved strip, unless the process that reserved it is gone.
pub fn reserved(record: &Record) -> Option<(Rect, DockEdge)> {
    record.reserved.filter(|_| running())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_round_trip_and_an_empty_one_leaves_no_file() {
        // A folder of this test's own: the real one belongs to a running dock.
        let folder = std::env::temp_dir().join(format!("tt-pane-record-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("dock.json");
        assert_eq!(read(&path), Record::default());
        let record = Record {
            windows: vec!["ax:12:345".into()],
            reserved: Some((
                Rect {
                    x: 0,
                    y: 882,
                    width: 1920,
                    height: 108,
                },
                DockEdge::Bottom,
            )),
            panel: Some(7),
        };
        write(&path, &record).unwrap();
        assert_eq!(read(&path), record);
        write(&path, &Record::default()).unwrap();
        assert!(!path.exists());
        write(&path, &Record::default()).unwrap();
        std::fs::write(&path, "half a fi").unwrap();
        assert_eq!(read(&path), Record::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
