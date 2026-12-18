// Crosshair - a crosshair at the exact center of the screen, shown by the "Crosshair" Game Bar widget
// (Game Bar mode, works over exclusive-fullscreen games) or by our own see-through window (Overlay mode).
// Runs from sign-in with a tray icon. Draws once, then waits for Windows events: no timers, no polling.
#![windows_subsystem = "windows"]

mod app;
mod browse;
mod cs2;
mod design;
mod designer;
mod menu;
mod games;
mod gamespage;
mod install;
mod keyspage;
mod overlay;
mod valorant;
mod render;
mod sharecode;
mod store;
mod util;
mod widget;

use std::cell::RefCell;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use design::Design;
use overlay::Overlay;
use store::*;
use util::*;

const WM_TRAY: u32 = WM_APP + 1;
const WM_DATA_CHANGED: u32 = WM_APP + 2;
const WM_WIDGET_CHANGED: u32 = WM_APP + 3;
const WM_WIDGET_EXITED: u32 = WM_APP + 4;
const WM_PREVIEW_EXITED: u32 = WM_APP + 5;
const TIMER_RELOAD: usize = 1;
const TIMER_RECHECK: usize = 2;
static mut RELOAD_PENDING: bool = false;

const ID_EXIT: usize = 17;
const ID_OPEN: usize = 18;

// ---------------------------------------------------------------- the app

struct App {
    hwnd: HWND,
    settings: Settings,
    design: Design,
    overlay: Overlay,
    widget_dir: Option<PathBuf>,
    widget_out: widget::Output,
    status: widget::Status,
    widget_up: bool,
    watched_pid: u32,
    /// showing the designer's live preview, from the app window with this process id
    previewing: bool,
    preview_pid: u32,
    icon: HICON,
    /// per-game rules, and the app in front
    rules: GameRules,
    front: Option<games::Front>,
    known: std::collections::HashSet<String>,
    known_at: Option<std::time::Instant>,
    /// hotkeys, as registered, and the game that last got a random crosshair (exe, pid)
    keys: Keybinds,
    hotkey_ids: Vec<i32>,
    rolled_for: Option<(String, u32)>,
}

const HK_TOGGLE: i32 = 1;
const HK_NEXT: i32 = 2;
const HK_PREVIOUS: i32 = 3;
const HK_RANDOM: i32 = 4;
/// + the index in Keybinds::crosshairs
const HK_CROSSHAIR: i32 = 100;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

// Never nests: the tray menu runs its own message loop, so menu() releases the app while it's open.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn trim_memory() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

impl App {
    /// Re-reads settings and the active crosshair, then shows it the way the settings say.
    fn reload(&mut self) {
        self.settings = load_settings();
        self.rules = load_rules();
        let keys = load_keys();
        if keys != self.keys || self.hotkey_ids.is_empty() {
            self.keys = keys;
            self.register_keys();
        }
        let names = design_names();
        if !names.contains(&self.settings.active) {
            if let Some(first) = names.first() {
                self.settings.active = first.clone();
                save_settings(&self.settings);
            }
        }
        self.design = load_design(&self.settings.active).unwrap_or_default();
        // the designer's live preview, while its window is open
        self.previewing = false;
        if let Some(p) = load_preview() {
            if widget::process_alive(p.pid, "\\crosshairr.exe") {
                self.design = p.design;
                self.previewing = true;
                if p.pid != self.preview_pid {
                    self.preview_pid = p.pid;
                    widget::notify_on_exit(p.pid, self.hwnd, WM_PREVIEW_EXITED);
                }
            } else {
                clear_preview();
            }
        }
        if self.widget_dir.is_none() {
            self.widget_dir = widget::folder();
            if let Some(dir) = &self.widget_dir {
                self.widget_out = widget::Output::load(dir);
                watch_folder(dir.clone(), false, self.hwnd, WM_WIDGET_CHANGED);
                self.status = widget::read_status(dir);
            }
        }
        self.update_widget_up();
        self.apply();
    }

    /// Asks Windows for our hotkeys (RegisterHotKey: nothing runs until one is pressed) and writes the ones
    /// another app already has to hotkeys.txt for the Keybinds page.
    fn register_keys(&mut self) {
        unsafe {
            for id in self.hotkey_ids.drain(..) {
                UnregisterHotKey(self.hwnd, id);
            }
            let k = &self.keys;
            let mut want: Vec<(i32, String, Hotkey)> = Vec::new();
            for (id, name, key) in [(HK_TOGGLE, "toggle", k.toggle), (HK_NEXT, "next", k.next), (HK_PREVIOUS, "previous", k.previous), (HK_RANDOM, "random", k.random)] {
                if let Some(key) = key {
                    want.push((id, name.into(), key));
                }
            }
            for (i, c) in k.crosshairs.iter().enumerate() {
                if let Some(key) = c.key {
                    want.push((HK_CROSSHAIR + i as i32, format!("crosshair:{}", c.name), key));
                }
            }
            let mut failed = String::new();
            for (id, name, key) in want {
                if RegisterHotKey(self.hwnd, id, key.mods | MOD_NOREPEAT, key.vk) != 0 {
                    self.hotkey_ids.push(id);
                } else {
                    failed.push_str(&name);
                    failed.push('\n');
                }
            }
            if self.hotkey_ids.is_empty() {
                self.hotkey_ids.push(0); // registered, even if none: don't retry on every reload
            }
            if std::fs::read_to_string(hotkey_status_file()).unwrap_or_default() != failed {
                write_replace(&hotkey_status_file(), failed.as_bytes());
            }
        }
    }

    /// Switches the crosshair in use (saved, so the window sees it too).
    fn use_crosshair(&mut self, name: String) {
        if name == self.settings.active {
            return;
        }
        if let Some(d) = load_design(&name) {
            self.settings.active = name;
            save_settings(&self.settings);
            if !self.previewing {
                self.design = d;
            }
            self.apply();
        }
    }

    fn hotkey(&mut self, id: i32) {
        let pool = self.keys.pool.clone();
        match id {
            HK_TOGGLE => {
                self.settings.enabled = !self.settings.enabled;
                save_settings(&self.settings);
                self.apply();
            }
            HK_NEXT | HK_PREVIOUS => {
                let v = pool_names(&pool);
                if v.is_empty() {
                    return;
                }
                let i = v.iter().position(|n| *n == self.settings.active);
                let n = v.len();
                let j = match (i, id == HK_NEXT) {
                    (Some(i), true) => (i + 1) % n,
                    (Some(i), false) => (i + n - 1) % n,
                    (None, _) => 0,
                };
                self.use_crosshair(v[j].clone());
            }
            HK_RANDOM => {
                if let Some(n) = random_pick(&pool, &self.settings.active) {
                    self.use_crosshair(n);
                }
            }
            _ => {
                if let Some(c) = self.keys.crosshairs.get((id - HK_CROSSHAIR) as usize) {
                    let name = c.name.clone();
                    self.use_crosshair(name);
                }
            }
        }
    }

    fn update_widget_up(&mut self) {
        let alive = self.status.showing && widget::widget_alive(self.status.pid);
        self.widget_up = alive;
        if alive && self.status.pid != self.watched_pid {
            self.watched_pid = self.status.pid;
            widget::notify_on_exit(self.status.pid, self.hwnd, WM_WIDGET_EXITED);
        }
    }

    /// Windows' list of games, re-read every 2 minutes at most (it changes when you install one).
    fn known_games(&mut self) -> &std::collections::HashSet<String> {
        if self.known_at.map_or(true, |t| t.elapsed().as_secs() > 120) {
            self.known = games::known_games();
            self.known_at = Some(std::time::Instant::now());
        }
        &self.known
    }

    /// The app in front changed (or may have gone fullscreen since): apply its game's rule.
    fn foreground_changed(&mut self) {
        let known = self.known_games().clone();
        let Some(f) = games::front(&known) else { return };
        // Game Bar over a game is still that game
        if games::is_game_bar(&f.exe) {
            return;
        }
        if Some(&f) == self.front.as_ref() {
            return;
        }
        if !f.exe.eq_ignore_ascii_case("crosshairr.exe") {
            let line = format!("{}|{}|{}", f.exe, f.path, f.game as u8);
            if std::fs::read_to_string(front_file()).ok().as_deref() != Some(line.as_str()) {
                write_replace(&front_file(), line.as_bytes());
            }
        }
        // Randomizer: a new crosshair for each game that comes to the front (another game, or a restart)
        let in_game = f.game || self.rules.find(&f.exe).is_some();
        let roll = self.keys.random_on_game && in_game && self.rolled_for.as_ref() != Some(&(f.exe.clone(), f.pid));
        if in_game {
            self.rolled_for = Some((f.exe.clone(), f.pid));
        }
        self.front = Some(f);
        if roll {
            if let Some(n) = random_pick(&self.keys.pool.clone(), &self.settings.active) {
                if n != self.settings.active {
                    self.use_crosshair(n);
                    return; // use_crosshair applied it
                }
            }
        }
        self.apply();
    }

    fn apply(&mut self) {
        let mut s = self.settings.clone();
        // the rule for the game in front, if any
        let rule = self.front.as_ref().and_then(|f| self.rules.find(&f.exe)).cloned();
        let in_game = self.front.as_ref().is_some_and(|f| f.game) || rule.is_some();
        let allowed = match s.show_when {
            ShowWhen::Always => true,
            ShowWhen::Games => in_game,
            ShowWhen::Selected => rule.is_some(),
            ShowWhen::Except => rule.is_none(),
        } && !rule.as_ref().is_some_and(|r| r.hide);
        // a preview shows even while the crosshair is switched off or hidden here
        s.enabled = (s.enabled && allowed) || self.previewing;
        if let Some(m) = rule.as_ref().and_then(|r| r.mode) {
            s.mode = m;
        }
        let own = rule.as_ref().filter(|r| !self.previewing && !r.crosshair.is_empty()).and_then(|r| load_design(&r.crosshair));
        let design = own.as_ref().unwrap_or(&self.design);
        let img = render::render(design);
        let (ox, oy) = (design.offset_x + rule.as_ref().map_or(0, |r| r.offset_x), design.offset_y + rule.as_ref().map_or(0, |r| r.offset_y));
        let in_game_bar = s.enabled && s.mode == Mode::GameBar;
        let s = &s;
        if let Some(dir) = &self.widget_dir {
            self.widget_out.write(dir, &img, ox, oy, in_game_bar);
        }
        let overlay = s.enabled && (s.mode == Mode::Overlay || (s.overlay_until_game_bar && (self.widget_dir.is_none() || !self.widget_up)));
        if overlay { self.overlay.show(&img, ox, oy) } else { self.overlay.hide() }
        drop(img);
        trim_memory();
    }

    fn widget_changed(&mut self) {
        let Some(dir) = &self.widget_dir else { return };
        let st = widget::read_status(dir);
        if st == self.status {
            return;
        }
        self.status = st;
        let was = self.widget_up;
        self.update_widget_up();
        if was != self.widget_up {
            self.apply();
        }
    }

    /// Builds the tray menu; menu_command() acts on the choice. The menu's own message loop runs in between,
    /// without the app borrowed, so events that arrive meanwhile are handled normally.
    /// Everything else is in the Crosshair window.
    fn build_menu(&mut self) -> menu::Menu {
        let m = menu::Menu::root();
        m.item(ID_OPEN, "Open Crosshair R", false, false);
        m.separator();
        m.item(ID_EXIT, "Exit", false, false);
        m
    }

    unsafe fn menu_command(&mut self, id: usize) {
        match id {
            ID_OPEN => open_app(),
            ID_EXIT => {
                self.overlay.hide();
                remove_icon(self.hwnd);
                PostQuitMessage(0);
            }
            _ => {}
        }
        trim_memory();
    }
}

/// The library / settings window, as its own process (it exits, and frees its memory, when closed).
fn open_app() {
    let _ = std::process::Command::new(exe_path()).arg("--app").spawn();
}

// ---------------------------------------------------------------- tray icon

static mut TASKBAR_CREATED: u32 = 0;

unsafe fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

unsafe fn add_icon(hwnd: HWND, icon: HICON) {
    let mut nid = notify_data(hwnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    for (i, c) in "Crosshair R".encode_utf16().enumerate() {
        nid.szTip[i] = c;
    }
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_icon(hwnd: HWND) {
    let nid = notify_data(hwnd);
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

/// A small crosshair, drawn at the tray's icon size.
unsafe fn make_icon() -> HICON {
    let n = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
    let mut px = vec![0u32; n * n];
    let c = (n / 2) as i32;
    let t = (n as i32 / 8).max(2);
    let arm = n as i32 * 5 / 16;
    let gap = n as i32 / 8;
    let mut rect = |x: i32, y: i32, w: i32, h: i32, grow: i32, v: u32| {
        for yy in (y - grow).max(0)..(y + h + grow).min(n as i32) {
            for xx in (x - grow).max(0)..(x + w + grow).min(n as i32) {
                px[yy as usize * n + xx as usize] = v;
            }
        }
    };
    let a = -(t / 2);
    let arms = [(c + gap, c + a, arm, t), (c - gap - arm, c + a, arm, t), (c + a, c + gap, t, arm), (c + a, c - gap - arm, t, arm)];
    for (grow, col) in [(1, 0xFF20_2020u32), (0, 0xFFFF_FFFFu32)] {
        for &(x, y, w, h) in &arms {
            rect(x, y, w, h, grow, col);
        }
    }
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = n as i32;
    bi.bmiHeader.biHeight = -(n as i32);
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let color = CreateDIBSection(std::ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
    std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
    let mask_bits = vec![0u8; n * n / 8];
    let mask = CreateBitmap(n as i32, n as i32, 1, 1, mask_bits.as_ptr() as *const _);
    let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&info);
    DeleteObject(color);
    DeleteObject(mask);
    icon
}

// ---------------------------------------------------------------- window and events

/// The tray menu; `at` = where (tests), None = at the mouse.
unsafe fn show_menu(h: HWND, at: Option<POINT>) {
    if let Some(m) = with_app(|a| a.build_menu()) {
        // runs outside the app's borrow: the menu's own message loop can call back into wnd_proc
        let id = menu::track(h, m, at);
        with_app(|a| a.menu_command(id));
    }
}

unsafe extern "system" fn wnd_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = menu::handle(h, m, w, l) {
        return r;
    }
    match m {
        WM_TRAY => {
            let ev = (l & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                open_app();
            } else if ev == WM_RBUTTONUP {
                show_menu(h, None);
            }
            0
        }
        // Several change notifications arrive per save: reload once, a moment after the first. Not reset by
        // later ones, so a live preview that changes all the time still updates ~12 times a second.
        WM_DATA_CHANGED => {
            if !RELOAD_PENDING {
                RELOAD_PENDING = true;
                SetTimer(h, TIMER_RELOAD, 80, None);
            }
            0
        }
        WM_TIMER if w == TIMER_RECHECK => {
            KillTimer(h, TIMER_RECHECK);
            with_app(|a| a.foreground_changed());
            0
        }
        WM_TIMER if w == TIMER_RELOAD => {
            KillTimer(h, TIMER_RELOAD);
            RELOAD_PENDING = false;
            with_app(|a| a.reload());
            0
        }
        WM_HOTKEY => {
            with_app(|a| a.hotkey(w as i32));
            0
        }
        WM_WIDGET_CHANGED => {
            with_app(|a| a.widget_changed());
            0
        }
        // the app window closed while previewing: back to the saved crosshair
        WM_PREVIEW_EXITED => {
            with_app(|a| {
                if a.preview_pid == w as u32 {
                    a.preview_pid = 0;
                    if load_preview().map(|p| p.pid) == Some(w as u32) {
                        clear_preview();
                    }
                    a.reload();
                }
            });
            0
        }
        WM_WIDGET_EXITED => {
            with_app(|a| {
                if a.watched_pid == w as u32 {
                    a.watched_pid = 0;
                    a.widget_up = false;
                    a.apply();
                }
            });
            0
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with_app(|a| a.apply());
            0
        }
        _ if m == TASKBAR_CREATED && m != 0 => {
            with_app(|a| add_icon(a.hwnd, a.icon));
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Another app came to the front: put the overlay back on top (some games make themselves topmost).
unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with_app(|a| {
        if a.overlay.shown() {
            a.overlay.raise();
        }
        a.foreground_changed();
        // a game often goes fullscreen a moment after it comes to the front: look once more
        SetTimer(a.hwnd, TIMER_RECHECK, 2500, None);
    });
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    crate::util::move_old_data();
    if args.iter().any(|a| a == "--enable-startup") {
        set_startup(true);
        return;
    }
    if args.iter().any(|a| a == "--app") {
        app::run();
        return;
    }
    // --install-widget / --remove-widget: the Game Bar widget packed in this exe, without the window
    if args.iter().any(|a| a == "--install-widget" || a == "--remove-widget") {
        let r = if args.iter().any(|a| a == "--install-widget") { install::install() } else { install::uninstall() };
        let _ = std::fs::create_dir_all(crate::util::data_dir());
        let _ = std::fs::write(crate::util::data_dir().join("widget.txt"), match &r { Ok(()) => install::installed_version().unwrap_or_default(), Err(e) => format!("error: {e}") });
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    if args.iter().any(|a| a == "--disable-startup") {
        set_startup(false);
        return;
    }
    // --menu-test X Y: only opens the tray menu at (X, Y), to check how it looks; chooses nothing
    let menu_test = args.iter().position(|a| a == "--menu-test").map(|i| {
        let n = |k: usize| args.get(i + k).and_then(|v| v.parse().ok()).unwrap_or(400);
        POINT { x: n(1), y: n(2) }
    });
    unsafe {
        CreateMutexW(std::ptr::null(), 1, wide("Local\\CrosshairBackground").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS && menu_test.is_none() {
            if !args.iter().any(|a| a == "--background") {
                open_app();
            }
            return; // already running
        }
        let _ = std::fs::create_dir_all(designs_dir());
        crate::store::move_old_startup();
        TASKBAR_CREATED = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());

        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide("CrosshairBackground");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Crosshair R background").as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());

        // the logo from the exe's resources (build.rs), else a drawn cross
        let mut icon = LoadImageW(inst, 1 as _, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR) as HICON;
        if icon.is_null() {
            icon = make_icon();
        }
        let app = App {
            hwnd,
            settings: Settings::default(),
            design: Design::default(),
            overlay: Overlay::new(),
            widget_dir: None,
            widget_out: widget::Output::default(),
            status: widget::Status::default(),
            widget_up: false,
            watched_pid: 0,
            previewing: false,
            preview_pid: 0,
            rules: GameRules::default(),
            front: None,
            known: Default::default(),
            known_at: None,
            keys: Keybinds::default(),
            hotkey_ids: Vec::new(),
            rolled_for: None,
            icon,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        if let Some(pt) = menu_test {
            use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
            with_app(|a| a.settings = load_settings());
            // a background program can't take focus, and a menu without focus closes at once: borrow it
            let other = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
            AttachThreadInput(GetCurrentThreadId(), other, 1);
            SetForegroundWindow(hwnd);
            AttachThreadInput(GetCurrentThreadId(), other, 0);
            if let Some(m) = with_app(|a| a.build_menu()) {
                menu::track(hwnd, m, Some(pt));
            }
            return;
        }
        add_icon(hwnd, icon);
        watch_folder(data_dir(), true, hwnd, WM_DATA_CHANGED);
        with_app(|a| a.reload());
        with_app(|a| a.foreground_changed());
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, std::ptr::null_mut(), Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        if !args.iter().any(|a| a == "--background") {
            open_app();
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        remove_icon(hwnd);
    }
}
