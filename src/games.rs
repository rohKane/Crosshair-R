// Games: which app is in front and whether it's a game, the running apps and the games Windows knows
// (for the Games page's picker), their names and icons, and matching an exe against a rule's pattern.
// Nothing here polls: the background process asks only when Windows says the foreground app changed.
use std::collections::{HashMap, HashSet};

use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::util::{from_wide, wide};

pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        if ok == 0 { None } else { Some(from_wide(&buf)) }
    }
}

pub fn exe_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `pattern` against an exe's file name, ignoring case; `*` matches any text (FiveM_*GTAProcess.exe).
pub fn matches(pattern: &str, exe: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (pattern.trim().to_lowercase().chars().collect(), exe.to_lowercase().chars().collect());
    if p.is_empty() {
        return false;
    }
    // classic wildcard match with backtracking to the last *
    let (mut i, mut j, mut star, mut mark) = (0usize, 0usize, None::<usize>, 0usize);
    while j < s.len() {
        if i < p.len() && (p[i] == s[j] || p[i] == '?') {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(st) = star {
            i = st + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

pub fn window_class(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The desktop or the taskbar
pub fn is_shell(h: HWND) -> bool {
    matches!(window_class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Fullscreen or borderless: covers its whole monitor and has no title bar (a maximized normal window
/// has one).
pub fn is_fullscreen(h: HWND) -> bool {
    unsafe {
        const WS_CAPTION_BITS: u32 = 0x00C0_0000;
        if IsZoomed(h) != 0 || (GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION_BITS) == WS_CAPTION_BITS {
            return false;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 {
            return false;
        }
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
            return false;
        }
        r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom
    }
}

/// The games Windows (and Game Bar) has recognized on this PC: HKCU\System\GameConfigStore\Children.
/// Full exe paths, lowercase.
pub fn known_games() -> HashSet<String> {
    let mut set = HashSet::new();
    unsafe {
        let mut root: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(r"System\GameConfigStore\Children").as_ptr(), 0, KEY_READ, &mut root) != 0 {
            return set;
        }
        let value = wide("MatchedExeFullPath");
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(root, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            i += 1;
            let mut buf = vec![0u16; 1024];
            let mut size = (buf.len() * 2) as u32;
            if RegGetValueW(root, name.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) == 0 {
                let p = from_wide(&buf);
                if !p.is_empty() {
                    set.insert(p.to_lowercase());
                }
            }
        }
        RegCloseKey(root);
    }
    set
}

/// The exe's own description ("Grand Theft Auto V"), from its version info; None if it has none.
pub fn file_description(path: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    unsafe {
        let p = wide(path);
        let size = GetFileVersionInfoSizeW(p.as_ptr(), std::ptr::null_mut());
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if GetFileVersionInfoW(p.as_ptr(), 0, size, data.as_mut_ptr() as *mut _) == 0 {
            return None;
        }
        // the first language / code page it has
        let mut tr: *mut u16 = std::ptr::null_mut();
        let mut len = 0u32;
        let (lang, cp) = if VerQueryValueW(data.as_ptr() as *const _, wide(r"\VarFileInfo\Translation").as_ptr(), &mut tr as *mut _ as *mut _, &mut len) != 0 && len >= 4 {
            (*tr, *tr.add(1))
        } else {
            (0x0409, 0x04B0)
        };
        let key = wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\FileDescription"));
        let mut text: *mut u16 = std::ptr::null_mut();
        if VerQueryValueW(data.as_ptr() as *const _, key.as_ptr(), &mut text as *mut _ as *mut _, &mut len) == 0 || len == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len as usize)).trim_end_matches('\0').trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// A name for a game: its description, else its file name without .exe.
pub fn display_name(path: &str) -> String {
    file_description(path).unwrap_or_else(|| {
        std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
    })
}

/// The exe's icon as premultiplied RGBA, `size` x `size`.
pub fn icon_rgba(path: &str, size: i32) -> Option<Vec<u8>> {
    use windows_sys::Win32::UI::Shell::ExtractIconExW;
    unsafe {
        let mut large: HICON = std::ptr::null_mut();
        if ExtractIconExW(wide(path).as_ptr(), 0, &mut large, std::ptr::null_mut(), 1) == 0 || large.is_null() {
            return None;
        }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = size;
        bi.bmiHeader.biHeight = -size;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let old = SelectObject(dc, bmp);
        DrawIconEx(dc, 0, 0, large, size, size, 0, std::ptr::null_mut(), DI_NORMAL);
        let n = (size * size) as usize;
        let src = std::slice::from_raw_parts(bits as *const u8, n * 4);
        let mut out = vec![0u8; n * 4];
        let has_alpha = src.chunks_exact(4).any(|p| p[3] != 0);
        for (o, p) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            // BGRA, already premultiplied by DrawIconEx; old icons without alpha are opaque
            let a = if has_alpha { p[3] } else if p[0] | p[1] | p[2] != 0 { 255 } else { 0 };
            o.copy_from_slice(&[p[2], p[1], p[0], a]);
        }
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
        DestroyIcon(large);
        Some(out)
    }
}

/// An app with a window, for the picker.
#[derive(Clone)]
pub struct RunningApp {
    pub path: String,
    pub title: String,
    /// on Windows' list of games, or fullscreen right now
    pub game: bool,
}

/// Apps with a normal visible window, one per exe, games first. Leaves out Windows' own apps and us.
pub fn running_apps() -> Vec<RunningApp> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let list = &mut *(l as *mut Vec<HWND>);
        if IsWindowVisible(h) != 0
            && GetWindow(h, GW_OWNER).is_null()
            && (GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW) == 0
            && GetWindowTextLengthW(h) > 0
        {
            let mut cloaked = 0u32;
            use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
            DwmGetWindowAttribute(h, DWMWA_CLOAKED as _, &mut cloaked as *mut _ as *mut _, 4);
            if cloaked == 0 {
                list.push(h);
            }
        }
        1
    }
    let mut wins: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut wins as *mut _ as LPARAM) };
    let known = known_games();
    let me = std::process::id();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<RunningApp> = Vec::new();
    for h in wins {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        if pid == me || pid == 0 {
            continue;
        }
        let Some(path) = process_path(pid) else { continue };
        let lower = path.to_lowercase();
        if lower.starts_with(&windir) || (lower.ends_with("\\crosshair.exe") || lower.ends_with("\\crosshairr.exe")) {
            continue;
        }
        let game = known.contains(&lower) || is_fullscreen(h);
        let mut title = vec![0u16; 256];
        let n = unsafe { GetWindowTextW(h, title.as_mut_ptr(), title.len() as i32) };
        let title = String::from_utf16_lossy(&title[..n.max(0) as usize]);
        match seen.get(&lower) {
            Some(&i) => out[i].game |= game,
            None => {
                seen.insert(lower, out.len());
                out.push(RunningApp { path, title, game });
            }
        }
    }
    out.sort_by_key(|a| (!a.game, a.title.to_lowercase()));
    out
}

/// What's in front, as the background process sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Front {
    /// exe file name, as is
    pub exe: String,
    pub path: String,
    /// on Windows' list of games, or fullscreen / borderless
    pub game: bool,
    pub pid: u32,
}

/// Game Bar and its widgets: in front while you use Win + G over a game, which shouldn't count as leaving it.
pub fn is_game_bar(exe: &str) -> bool {
    let e = exe.to_lowercase();
    e.starts_with("gamebar") || e == "statswidget.exe" || e.starts_with("xboxgamebar") || e == "xboxpcappft.exe"
}

/// The foreground window's app. None when nothing useful is in front (no window, or we can't read it).
pub fn front(known: &HashSet<String>) -> Option<Front> {
    unsafe {
        let h = GetForegroundWindow();
        if h.is_null() {
            return None;
        }
        if is_shell(h) {
            return Some(Front { exe: "explorer.exe".into(), path: String::new(), game: false, pid: 0 });
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        let path = process_path(pid)?;
        let game = known.contains(&path.to_lowercase()) || is_fullscreen(h);
        Some(Front { exe: exe_name(&path), path, game, pid })
    }
}
