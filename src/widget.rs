// Game Bar mode: talks to the "Crosshair" Game Bar widget through files in its data folder
// (%LOCALAPPDATA%\Packages\Crosshair.Widget_*\LocalState\crosshair):
//   image.png  - from us: the crosshair, 1 image pixel = 1 screen pixel
//   state.txt  - from us: v=<version> cx= cy= (the center pixel) ox= oy= (offset) show=0/1
//   status.txt - from the widget: pid= showing=0/1 pinned= clickthrough= gamebar=open/closed ...
// Both sides wait for folder-change notifications; nobody polls.
use std::collections::HashMap;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::render::Image;
use crate::util::{from_wide, hash, write_replace};

pub const PACKAGE_PREFIX: &str = "Crosshair.Widget_";

/// The widget's crosshair folder, if the widget package is installed. Created if needed.
pub fn folder() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").ok()?).join("Packages");
    for e in std::fs::read_dir(base).ok()?.flatten() {
        if e.file_name().to_string_lossy().starts_with(PACKAGE_PREFIX) {
            let dir = e.path().join("LocalState").join("crosshair");
            std::fs::create_dir_all(&dir).ok()?;
            return Some(dir);
        }
    }
    None
}

#[derive(Default, Clone, PartialEq)]
pub struct Status {
    pub pid: u32,
    pub showing: bool,
    pub pinned: bool,
    pub click_through: bool,
    pub game_bar_open: bool,
    pub raw: HashMap<String, String>,
}

pub fn read_status(dir: &PathBuf) -> Status {
    let mut s = Status::default();
    let Ok(text) = std::fs::read_to_string(dir.join("status.txt")) else { return s };
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            s.raw.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let flag = |k: &str| s.raw.get(k).map(|v| v == "1").unwrap_or(false);
    s.pid = s.raw.get("pid").and_then(|v| v.parse().ok()).unwrap_or(0);
    s.showing = flag("showing");
    s.pinned = flag("pinned");
    s.click_through = flag("clickthrough");
    s.game_bar_open = s.raw.get("gamebar").map(|v| v == "open").unwrap_or(false);
    s
}

/// Is `pid` still the widget's process (CrosshairWidget.exe)? A status file can outlive it (reboot, crash).
pub fn widget_alive(pid: u32) -> bool {
    process_alive(pid, "\\crosshairwidget.exe")
}

/// Whether process `pid` is running and its file name ends with `suffix` (lowercase, e.g. "\\crosshairr.exe").
pub fn process_alive(pid: u32, suffix: &str) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == 259 /* STILL_ACTIVE */
            && QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size) != 0;
        CloseHandle(h);
        ok && from_wide(&buf).to_ascii_lowercase().ends_with(suffix)
    }
}

/// Posts `msg` to `hwnd` when process `pid` exits.
pub fn notify_on_exit(pid: u32, hwnd: HWND, msg: u32) {
    let hwnd = hwnd as isize;
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            PostMessageW(hwnd as HWND, msg, pid as usize, 0);
            return;
        }
        if WaitForSingleObject(h, INFINITE) == WAIT_OBJECT_0 {
            PostMessageW(hwnd as HWND, msg, pid as usize, 0);
        }
        CloseHandle(h);
    });
}

/// What we last gave the widget, to skip writes that change nothing.
#[derive(Default)]
pub struct Output {
    image_hash: u64,
    state: String,
}

impl Output {
    pub fn write(&mut self, dir: &PathBuf, img: &Image, offset_x: i32, offset_y: i32, show: bool) {
        let png = img.png();
        let h = hash(&png);
        if h != self.image_hash && write_replace(&dir.join("image.png"), &png) {
            self.image_hash = h;
        }
        let state = format!(
            "v={:016x}\r\nw={}\r\nh={}\r\ncx={}\r\ncy={}\r\nox={}\r\noy={}\r\nshow={}\r\n",
            self.image_hash, img.w, img.h, img.cx, img.cy, offset_x, offset_y, show as u8
        );
        if state != self.state && write_replace(&dir.join("state.txt"), state.as_bytes()) {
            self.state = state;
        }
    }

    /// Picks up what's already there (from before a restart), so nothing is rewritten for no reason.
    pub fn load(dir: &PathBuf) -> Output {
        let image_hash = std::fs::read(dir.join("image.png")).map(|b| hash(&b)).unwrap_or(0);
        let state = std::fs::read_to_string(dir.join("state.txt")).unwrap_or_default();
        Output { image_hash, state }
    }
}
