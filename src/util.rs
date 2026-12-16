// Small helpers: UTF-16 strings, folders, files the widget can read while we replace them, folder watching.
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// %LOCALAPPDATA%\Crosshair: settings.json and crosshairs\*.json
pub fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Crosshair")
}

/// Before Crosshair was its own app its data was in %LOCALAPPDATA%\GameBarStats\Crosshair: moves it over once.
pub fn move_old_data() {
    let new = data_dir();
    let old = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("GameBarStats").join("Crosshair");
    if !new.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, &new);
    }
}

/// Replaces a file in one step (write a temp file, then rename over), so the widget never reads half a file.
pub fn write_replace(p: &Path, bytes: &[u8]) -> bool {
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    let (from, to) = (wide(&tmp.to_string_lossy()), wide(&p.to_string_lossy()));
    for _ in 0..20 {
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_REPLACE_EXISTING) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(15)); // the widget is reading it right now
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

/// Posts `msg` to `hwnd` whenever something in `dir` changes. A thread that sleeps in the kernel until then.
pub fn watch_folder(dir: PathBuf, subtree: bool, hwnd: HWND, msg: u32) {
    let hwnd = hwnd as isize;
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || unsafe {
        let w = wide(&dir.to_string_lossy());
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let h = FindFirstChangeNotificationW(w.as_ptr(), subtree as i32, filter);
        if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return;
        }
        loop {
            if WaitForSingleObject(h, INFINITE) != 0 {
                break;
            }
            PostMessageW(hwnd as HWND, msg, 0 as WPARAM, 0 as LPARAM);
            if FindNextChangeNotification(h) == 0 {
                break;
            }
        }
        FindCloseChangeNotification(h);
    });
}

/// FNV-1a, to tell whether a file's content changed
pub fn hash(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}
