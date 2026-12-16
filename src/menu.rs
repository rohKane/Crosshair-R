// The tray menu, drawn by us (owner-draw) in the same look as the app: roomy rows,
// rounded hover and corners, following Windows' light/dark app theme.
//
//   let m = menu::Menu::root();
//   m.item(ID, "Text", checked, grayed); m.sub("Crosshair", sub); m.separator();
//   let id = menu::track(hwnd, m);           // runs the menu, returns the chosen id (0 = none)
// The window procedure passes WM_MEASUREITEM / WM_DRAWITEM to `menu::handle`.
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::util::wide;

struct Entry {
    text: Vec<u16>, // empty = separator (or spacer)
    sub: bool,      // opens a submenu
    spacer: bool,   // blank space at the top and bottom of the menu
}

// Sizes at 100% scale (the same as StatsHelper's)
const ROW: i32 = 28;
const SEPARATOR: i32 = 17;
const SPACER: i32 = 11;
const TEXT_X: i32 = 28;
const CHECK_X: i32 = 10;
const RIGHT: i32 = 22;
const SUB_ARROW: i32 = 18;

#[derive(Clone, Copy)]
struct Look {
    dark: bool,
    font: HFONT,
    icons: HFONT,
    dpi: i32,
}

thread_local! {
    static ENTRIES: std::cell::RefCell<Vec<Entry>> = const { std::cell::RefCell::new(Vec::new()) };
    static LOOK: std::cell::Cell<Option<Look>> = const { std::cell::Cell::new(None) };
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

fn px(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}

struct Colors {
    back: u32,
    hover: u32,
    text: u32,
    gray: u32,
    line: u32,
}

fn colors(dark: bool) -> Colors {
    if dark {
        Colors { back: rgb(31, 31, 31), hover: rgb(50, 50, 50), text: rgb(227, 227, 227), gray: rgb(154, 160, 166), line: rgb(62, 62, 62) }
    } else {
        Colors { back: rgb(249, 249, 249), hover: rgb(234, 234, 234), text: rgb(26, 26, 26), gray: rgb(95, 99, 104), line: rgb(218, 218, 218) }
    }
}

pub struct Menu(HMENU);

impl Menu {
    /// The top menu. Starts a new set of entries: make it before its submenus.
    pub fn root() -> Menu {
        ENTRIES.with(|e| e.borrow_mut().clear());
        Menu::submenu()
    }

    pub fn submenu() -> Menu {
        let m = Menu(unsafe { CreatePopupMenu() });
        m.add(MF_SEPARATOR, 0, " ");
        m
    }

    fn add(&self, flags: u32, id: usize, text: &str) {
        let index = ENTRIES.with(|e| {
            let mut e = e.borrow_mut();
            let spacer = text == " ";
            let text = if spacer { Vec::new() } else { text.encode_utf16().collect() };
            e.push(Entry { text, sub: flags & MF_POPUP != 0, spacer });
            e.len() - 1
        });
        unsafe { AppendMenuW(self.0, flags | MF_OWNERDRAW, id, index as *const u16) };
    }

    pub fn item(&self, id: usize, text: &str, checked: bool, grayed: bool) {
        self.add(if checked { MF_CHECKED } else { 0 } | if grayed { MF_GRAYED } else { 0 }, id, text);
    }

    pub fn separator(&self) {
        self.add(MF_SEPARATOR, 0, "");
    }

    #[allow(dead_code)] // for submenus, none at the moment
    pub fn sub(&self, text: &str, sub: Menu) {
        sub.add(MF_SEPARATOR, 0, " ");
        self.add(MF_POPUP, sub.0 as usize, text);
    }
}

/// WM_MEASUREITEM / WM_DRAWITEM for menu items; None for anything else.
pub unsafe fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_MEASUREITEM if wp == 0 => {
            measure_item(hwnd, &mut *(lp as *mut MEASUREITEMSTRUCT));
            Some(1)
        }
        WM_DRAWITEM if wp == 0 => {
            draw_item(&*(lp as *const DRAWITEMSTRUCT));
            Some(1)
        }
        _ => None,
    }
}

unsafe fn fill(dc: HDC, r: &RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, r, b);
    DeleteObject(b);
}

unsafe fn measure_item(hwnd: HWND, mi: &mut MEASUREITEMSTRUCT) {
    let Some(look) = LOOK.get() else { return };
    ENTRIES.with(|e| {
        let e = e.borrow();
        let Some(entry) = e.get(mi.itemData) else { return };
        if entry.text.is_empty() {
            mi.itemWidth = 0;
            mi.itemHeight = px(if entry.spacer { SPACER } else { SEPARATOR }, look.dpi) as u32;
            return;
        }
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, look.font);
        let mut size = SIZE { cx: 0, cy: 0 };
        GetTextExtentPoint32W(dc, entry.text.as_ptr(), entry.text.len() as i32, &mut size);
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);
        // Windows adds a check mark's width to owner-drawn items by itself; take it back off.
        let extra = TEXT_X + RIGHT + if entry.sub { SUB_ARROW } else { 0 };
        let windows_adds = GetSystemMetrics(SM_CXMENUCHECK) - 1;
        mi.itemWidth = (size.cx + px(extra, look.dpi) - windows_adds).max(0) as u32;
        mi.itemHeight = px(ROW, look.dpi) as u32;
    });
}

unsafe fn draw_item(di: &DRAWITEMSTRUCT) {
    use windows_sys::Win32::UI::Controls::{ODS_CHECKED, ODS_DISABLED, ODS_GRAYED, ODS_SELECTED};
    let Some(look) = LOOK.get() else { return };
    let c = colors(look.dark);
    let (dc, r, dpi) = (di.hDC, di.rcItem, look.dpi);
    ENTRIES.with(|e| {
        let e = e.borrow();
        let Some(entry) = e.get(di.itemData) else { return };
        fill(dc, &r, c.back);
        if entry.spacer {
        } else if entry.text.is_empty() {
            let y = (r.top + r.bottom) / 2;
            fill(dc, &RECT { left: r.left, top: y, right: r.right, bottom: y + px(1, dpi).max(1) }, c.line);
        } else {
            let grayed = di.itemState & (ODS_GRAYED | ODS_DISABLED) != 0;
            if di.itemState & ODS_SELECTED != 0 && !grayed {
                let brush = CreateSolidBrush(c.hover);
                let pen = CreatePen(PS_SOLID, 1, c.hover);
                let (ob, op) = (SelectObject(dc, brush), SelectObject(dc, pen));
                let round = px(8, dpi);
                RoundRect(dc, r.left + px(5, dpi), r.top + px(1, dpi), r.right - px(5, dpi), r.bottom - px(1, dpi), round, round);
                SelectObject(dc, ob);
                SelectObject(dc, op);
                DeleteObject(brush);
                DeleteObject(pen);
            }
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, if grayed { c.gray } else { c.text });
            let old = SelectObject(dc, look.font);
            let mut tr = RECT { left: r.left + px(TEXT_X, dpi), ..r };
            let mut text = entry.text.clone();
            DrawTextW(dc, text.as_mut_ptr(), text.len() as i32, &mut tr, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(dc, look.icons);
            if di.itemState & ODS_CHECKED != 0 {
                let mut check: Vec<u16> = vec![0xE73E]; // CheckMark in Segoe MDL2 Assets
                let mut cr = RECT { left: r.left + px(CHECK_X, dpi), right: r.left + px(TEXT_X, dpi), ..r };
                DrawTextW(dc, check.as_mut_ptr(), 1, &mut cr, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX);
            }
            if entry.sub {
                let mut chevron: Vec<u16> = vec![0xE76C]; // ChevronRight
                let mut cr = RECT { right: r.right - px(RIGHT - 6, dpi), ..r };
                DrawTextW(dc, chevron.as_mut_ptr(), 1, &mut cr, DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX);
            }
            SelectObject(dc, old);
        }
    });
    // Keeps Windows from drawing its own submenu arrow over ours.
    ExcludeClipRect(dc, r.left, r.top, r.right, r.bottom);
}

// Windows 11 rounds its own menus but not owner-drawn ones: round ours (and the submenu) as they're created.
unsafe extern "system" fn menu_window_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
    if code >= 0 {
        let cw = &*(lp as *const CWPSTRUCT);
        if cw.message == WM_CREATE {
            let mut class = [0u16; 16];
            let n = GetClassNameW(cw.hwnd, class.as_mut_ptr(), class.len() as i32) as usize;
            if class[..n] == *"#32768".encode_utf16().collect::<Vec<u16>>() {
                let corner = DWMWCP_ROUND;
                DwmSetWindowAttribute(cw.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as _, &corner as *const _ as *const _, 4);
                if let Some(look) = LOOK.get() {
                    let border: u32 = if look.dark { rgb(46, 46, 46) } else { rgb(222, 222, 222) };
                    DwmSetWindowAttribute(cw.hwnd, DWMWA_BORDER_COLOR as _, &border as *const _ as *const _, 4);
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
}

/// Dark or light like Windows' app theme; also themes the menu's frame and shadow (uxtheme 135/136).
unsafe fn apply_menu_theme() -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut light: u32 = 1;
    let mut size = 4u32;
    RegGetValueW(
        HKEY_CURRENT_USER,
        wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
        wide("AppsUseLightTheme").as_ptr(),
        RRF_RT_REG_DWORD,
        std::ptr::null_mut(),
        &mut light as *mut u32 as *mut _,
        &mut size,
    );
    let dark = light == 0;
    let ux = LoadLibraryW(wide("uxtheme.dll").as_ptr());
    if ux.is_null() {
        return dark;
    }
    if let Some(f) = GetProcAddress(ux, 135usize as *const u8) {
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
        set_mode(if dark { 2 } else { 3 });
    }
    if let Some(f) = GetProcAddress(ux, 136usize as *const u8) {
        let flush: unsafe extern "system" fn() = std::mem::transmute(f);
        flush();
    }
    dark
}

/// Shows the menu at `at` (None = the mouse) and returns the chosen id, 0 if none. Destroys the menu.
pub unsafe fn track(hwnd: HWND, m: Menu, at: Option<POINT>) -> usize {
    m.add(MF_SEPARATOR, 0, " ");
    let dark = apply_menu_theme();
    let screen = GetDC(std::ptr::null_mut());
    let dpi = GetDeviceCaps(screen, LOGPIXELSY as _);
    ReleaseDC(std::ptr::null_mut(), screen);
    let font = CreateFontW(-px(12, dpi), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let icons = CreateFontW(-px(10, dpi), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe MDL2 Assets").as_ptr());
    LOOK.set(Some(Look { dark, font, icons, dpi }));

    let back = CreateSolidBrush(colors(dark).back);
    let mut info: MENUINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MENUINFO>() as u32;
    info.fMask = MIM_BACKGROUND | MIM_APPLYTOSUBMENUS;
    info.hbrBack = back;
    SetMenuInfo(m.0, &info);

    let mut pt = POINT { x: 0, y: 0 };
    match at {
        Some(p) => pt = p,
        None => {
            GetCursorPos(&mut pt);
        }
    }
    SetForegroundWindow(hwnd);
    let hook = SetWindowsHookExW(WH_CALLWNDPROC, Some(menu_window_hook), std::ptr::null_mut(), windows_sys::Win32::System::Threading::GetCurrentThreadId());
    let cmd = TrackPopupMenu(m.0, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, std::ptr::null()) as usize;
    if !hook.is_null() {
        UnhookWindowsHookEx(hook);
    }
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(m.0); // also destroys submenus
    LOOK.set(None);
    ENTRIES.with(|e| e.borrow_mut().clear());
    DeleteObject(back);
    DeleteObject(font);
    DeleteObject(icons);
    cmd
}
