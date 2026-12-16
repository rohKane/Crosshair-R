// The app window (`CrosshairR.exe --app`): library of saved crosshairs, settings, and later the designer,
// per-game rules and keybinds. A separate process from the background one: closing it gives all its memory
// back. It only redraws on input or when a file it shows changes (folder-change notification, no polling).
// Everything it changes is saved to disk; the background process notices and applies it.
//
// The window has no Windows title bar: ours is drawn here (drag area, minimize / maximize / close), with
// Windows 11's rounded corners and resizing from the edges.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2};

use crate::design::Design;
use crate::designer::{self, Designer};
use crate::gamespage::GamesPage;
use crate::keyspage::{self, KeysPage};
use crate::render;
use crate::store::*;
use crate::util::{data_dir, hash, wide};
use crate::widget;

// ---------------------------------------------------------------- look

pub(crate) const ACCENT: Color32 = Color32::from_rgb(56, 205, 196);
pub(crate) const ON_ACCENT: Color32 = Color32::from_rgb(8, 22, 22);
pub(crate) const CHROME: Color32 = Color32::from_rgb(13, 14, 17); // sidebar and title strip
pub(crate) const CONTENT: Color32 = Color32::from_rgb(22, 24, 28);
pub(crate) const CARD: Color32 = Color32::from_rgb(31, 34, 39);
pub(crate) const CARD_HOVER: Color32 = Color32::from_rgb(38, 42, 48);
pub(crate) const WELL: Color32 = Color32::from_rgb(12, 13, 16);
pub(crate) const LINE: Color32 = Color32::from_rgb(37, 40, 46);
pub(crate) const TEXT: Color32 = Color32::from_rgb(232, 234, 237);
pub(crate) const DIM: Color32 = Color32::from_rgb(142, 148, 158);
pub(crate) const STAR: Color32 = Color32::from_rgb(250, 204, 72);
pub(crate) const GOOD: Color32 = Color32::from_rgb(74, 222, 128);
pub(crate) const CLOSE_RED: Color32 = Color32::from_rgb(196, 43, 28);

const SIDEBAR_W: f32 = 228.0;
const TITLE_H: f32 = 40.0;
const CARD_W: f32 = 168.0;
const CARD_H: f32 = 152.0;
const GAP: f32 = 14.0;
const EDGE: f32 = 6.0; // resize border

pub(crate) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub(crate) fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semi".into()))
}

pub(crate) fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

// ---------------------------------------------------------------- state

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Crosshairs,
    Designer,
    Games,
    Keybinds,
    Settings,
}

#[derive(Clone, PartialEq)]
enum Filter {
    All,
    Favorites,
    Category(String),
    /// the built-in catalog: one category, or "" for all of it
    Browse(String),
}

enum Dialog {
    None,
    Rename { from: String, text: String },
    Delete { name: String },
    NewCategory { text: String, add: Option<String> },
    RenameCategory { from: String, text: String },
    DeleteCategory { name: String },
    /// paste a code: ours, Valorant's or CS2's
    Paste { text: String },
    /// the designer has unsaved changes and another crosshair is being opened in it
    Discard { design: Design, file: Option<String> },
    /// installing the widget needs Developer Mode, which is off
    DevMode,
    /// remove the Game Bar widget?
    RemoveWidget,
}

struct Item {
    name: String,
    file_hash: u64,
    design: Design,
    tex: TextureHandle,
    w: u32,
    h: u32,
}

struct CrosshairApp {
    settings: Settings,
    library: Library,
    items: Vec<Item>,
    page: Page,
    filter: Filter,
    /// the built-in catalog, rendered when Browse is first opened
    browse: Option<Vec<(&'static str, Item)>>,
    search: String,
    dialog: Dialog,
    changed: Arc<AtomicBool>,
    status: Option<widget::Status>,
    widget_up: bool,
    /// the installed widget's version (None: not installed)
    widget_version: Option<String>,
    /// installing or removing the widget, on a thread: (installing?, result)
    widget_job: Option<std::sync::mpsc::Receiver<(bool, Result<(), String>)>>,
    ctx_for_jobs: Option<egui::Context>,
    startup: bool,
    message: String,
    focused: bool,
    window_styled: bool,
    designer: Option<Designer>,
    rules: GameRules,
    games_page: GamesPage,
    keys: Keybinds,
    keys_page: KeysPage,
}

fn trim_memory() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

/// Wakes the window when something in `dir` changes. A thread asleep in the kernel until then.
fn watch(dir: PathBuf, subtree: bool, ctx: egui::Context, flag: Arc<AtomicBool>) {
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || unsafe {
        let w = wide(&dir.to_string_lossy());
        let h = FindFirstChangeNotificationW(w.as_ptr(), subtree as i32, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE);
        if h.is_null() || h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return;
        }
        while WaitForSingleObject(h, INFINITE) == 0 {
            flag.store(true, Ordering::Relaxed);
            ctx.request_repaint_after(std::time::Duration::from_millis(120)); // let a save finish
            if FindNextChangeNotification(h) == 0 {
                break;
            }
        }
    });
}

fn style(ctx: &egui::Context) {
    // Segoe UI, like the rest of Windows, if it's there
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (key, file) in [("segoe", "segoeui.ttf"), ("segoe-bold", "segoeuib.ttf"), ("segoe-semi", "seguisb.ttf")] {
        if let Ok(bytes) = std::fs::read(format!(r"C:\Windows\Fonts\{file}")) {
            fonts.font_data.insert(key.into(), Arc::new(egui::FontData::from_owned(bytes)));
        }
    }
    let family = |first: &str| {
        let mut v: Vec<String> = Vec::new();
        if fonts.font_data.contains_key(first) {
            v.push(first.into());
        }
        if fonts.font_data.contains_key("segoe") && first != "segoe" {
            v.push("segoe".into());
        }
        v.extend(fallback.iter().cloned());
        v
    };
    let (regular, b, s) = (family("segoe"), family("segoe-bold"), family("segoe-semi"));
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name("bold".into()), b);
    fonts.families.insert(FontFamily::Name("semi".into()), s);
    ctx.set_fonts(fonts);

    let mut v = egui::Visuals::dark();
    v.panel_fill = CONTENT;
    v.window_fill = CARD;
    v.window_stroke = Stroke::new(1.0_f32, LINE);
    v.extreme_bg_color = WELL;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.linear_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(8);
        w.bg_stroke = Stroke::NONE;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_fill = CARD;
    v.widgets.hovered.weak_bg_fill = CARD_HOVER;
    v.widgets.hovered.bg_fill = CARD_HOVER;
    v.widgets.active.weak_bg_fill = ACCENT.linear_multiply(0.6);
    v.widgets.open.weak_bg_fill = CARD_HOVER;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        // floating scrollbars take no width, so content can't flip between fitting and not (a repaint loop)
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.text_styles.insert(egui::TextStyle::Body, body(14.5));
        s.text_styles.insert(egui::TextStyle::Button, body(14.5));
        s.text_styles.insert(egui::TextStyle::Heading, bold(22.0));
    });
}

// ---------------------------------------------------------------- small drawn widgets and icons

/// An on/off switch
pub(crate) fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(44.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let r = rect.height() / 2.0;
    let fill = if *on { ACCENT } else { Color32::from_rgb(64, 68, 76) };
    ui.painter().rect_filled(rect, r, fill);
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), r - 4.0, if *on { ON_ACCENT } else { Color32::WHITE });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row of options, the chosen one filled with the accent color
pub(crate) fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let font = semi(14.0);
    let pad = Vec2::new(14.0, 0.0);
    let h = 34.0;
    let widths: Vec<f32> = options.iter().map(|(_, l)| ui.fonts(|f| f.layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x) + pad.x * 2.0).collect();
    let total = widths.iter().sum::<f32>() + 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    ui.painter().rect_filled(rect, 9.0, WELL);
    let mut x = rect.left() + 4.0;
    let mut changed = false;
    for ((v, label), w) in options.iter().zip(widths) {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 4.0), Vec2::new(w, h - 8.0));
        let resp = ui.interact(r, ui.id().with(label), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *value == *v;
        if selected {
            ui.painter().rect_filled(r, 7.0, ACCENT);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 7.0, CARD);
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), if selected { ON_ACCENT } else { TEXT });
        if resp.clicked() && !selected {
            *value = *v;
            changed = true;
        }
        x += w;
    }
    changed
}

/// A 5-point star, filled or outlined
fn star(p: &egui::Painter, c: Pos2, r: f32, filled: bool, color: Color32) {
    let pts: Vec<Pos2> = (0..10)
        .map(|i| {
            let a = std::f32::consts::PI * (i as f32) / 5.0 - std::f32::consts::FRAC_PI_2;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            Pos2::new(c.x + rr * a.cos(), c.y + rr * a.sin())
        })
        .collect();
    if filled {
        // a star isn't convex: fill it as triangles from the center
        for i in 0..10 {
            p.add(egui::Shape::convex_polygon(vec![c, pts[i], pts[(i + 1) % 10]], color, Stroke::NONE));
        }
    } else {
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.3_f32, color)));
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Crosshair,
    Designer,
    Games,
    Keybinds,
    Settings,
    Search,
    Plus,
}

/// Our own line icons, drawn in an 18x18 box around `c`.
pub(crate) fn icon(p: &egui::Painter, c: Pos2, which: Icon, color: Color32) {
    let s = Stroke::new(1.6_f32, color);
    let at = |x: f32, y: f32| Pos2::new(c.x + x, c.y + y);
    match which {
        Icon::Crosshair => {
            p.circle_stroke(c, 6.5, s);
            for (a, b) in [((0.0, -9.0), (0.0, -3.5)), ((0.0, 3.5), (0.0, 9.0)), ((-9.0, 0.0), (-3.5, 0.0)), ((3.5, 0.0), (9.0, 0.0))] {
                p.line_segment([at(a.0, a.1), at(b.0, b.1)], s);
            }
            p.circle_filled(c, 1.3, color);
        }
        Icon::Designer => {
            // a pen over a square of layers
            p.rect_stroke(Rect::from_min_max(at(-8.0, -3.0), at(3.0, 8.0)), 2.0, s, StrokeKind::Middle);
            p.line_segment([at(-2.0, 2.0), at(7.0, -7.0)], Stroke::new(2.4_f32, color));
            p.line_segment([at(5.5, -8.5), at(8.5, -5.5)], s);
        }
        Icon::Games => {
            p.rect_stroke(Rect::from_min_max(at(-9.0, -5.0), at(9.0, 6.0)), 5.0, s, StrokeKind::Middle);
            p.line_segment([at(-6.0, 0.5), at(-2.0, 0.5)], s);
            p.line_segment([at(-4.0, -1.5), at(-4.0, 2.5)], s);
            p.circle_filled(at(3.5, -0.5), 1.2, color);
            p.circle_filled(at(6.0, 1.8), 1.2, color);
        }
        Icon::Keybinds => {
            p.rect_stroke(Rect::from_min_max(at(-9.0, -6.0), at(9.0, 6.0)), 3.0, s, StrokeKind::Middle);
            for (x, y) in [(-5.0, -2.5), (-1.7, -2.5), (1.7, -2.5), (5.0, -2.5), (-5.0, 0.6), (5.0, 0.6)] {
                p.circle_filled(at(x, y), 0.95, color);
            }
            p.line_segment([at(-2.5, 3.2), at(2.5, 3.2)], s);
        }
        Icon::Settings => {
            p.circle_stroke(c, 3.0, s);
            for i in 0..8 {
                let a = std::f32::consts::PI * i as f32 / 4.0;
                p.line_segment([at(6.0 * a.cos(), 6.0 * a.sin()), at(8.6 * a.cos(), 8.6 * a.sin())], Stroke::new(2.6_f32, color));
            }
            p.circle_stroke(c, 6.2, s);
        }
        Icon::Search => {
            p.circle_stroke(at(-1.5, -1.5), 5.0, s);
            p.line_segment([at(2.2, 2.2), at(6.5, 6.5)], s);
        }
        Icon::Plus => {
            p.line_segment([at(-5.5, 0.0), at(5.5, 0.0)], s);
            p.line_segment([at(0.0, -5.5), at(0.0, 5.5)], s);
        }
    }
}

/// Draws a crosshair texture crisp: whole screen pixels per crosshair pixel, centered in `area`.
/// A card's preview: drawn `k` times bigger so round shapes look round (like the designer's Smooth view).
/// Returns the texture and the crosshair's size in its own pixels.
fn preview_texture(ctx: &egui::Context, id: &str, d: &Design, k: u32) -> (TextureHandle, u32, u32) {
    let small = render::render(d);
    let (w, h) = (small.w, small.h);
    let k = k.min(600 / w.max(1)).max(1);
    let img = if k > 1 { render::render_scaled(d, k) } else { small };
    let ci = egui::ColorImage::from_rgba_premultiplied([img.w as usize, img.h as usize], &img.rgba);
    let filter = if k > 1 { egui::TextureOptions::LINEAR } else { egui::TextureOptions::NEAREST };
    (ctx.load_texture(id, ci, filter), w, h)
}

fn draw_preview(ui: &egui::Ui, p: &egui::Painter, area: Rect, item: &Item, max_scale: u32) {
    let ppp = ui.ctx().pixels_per_point();
    let fit = ((area.width().min(area.height()) * ppp) / item.w.max(item.h) as f32).floor() as u32;
    let scale = fit.clamp(1, max_scale) as f32;
    let size = Vec2::new(item.w as f32 * scale / ppp, item.h as f32 * scale / ppp);
    let min = area.center() - size / 2.0;
    let min = Pos2::new((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
    p.image(item.tex.id(), Rect::from_min_size(min, size), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max - 1).collect::<String>() + "…" }
}

/// Any code we can read: ours, Valorant's or CS2's. (kind, design)
pub(crate) fn read_code(text: &str) -> Result<(&'static str, Design), String> {
    let t = text.trim();
    if crate::sharecode::is_code(t) {
        crate::sharecode::decode(t).map(|d| ("Share code", d))
    } else if crate::cs2::is_code(t) {
        let h = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows_sys::Win32::UI::WindowsAndMessaging::SM_CYSCREEN) };
        crate::cs2::parse(t, if h > 0 { h as f32 } else { 1080.0 }).map(|d| ("CS2 code", d))
    } else if t.starts_with("0;") {
        crate::valorant::parse(t).map(|d| ("Valorant code", d))
    } else {
        Err("That isn't a code this app knows: a share code starts with XC1-, a Valorant code with 0;, a CS2 code with CSGO- or CS.".into())
    }
}

/// Documents\Crosshair exports (Documents wherever Windows keeps it, OneDrive included)
fn exports_dir() -> std::path::PathBuf {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};
    let mut docs = None;
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null() {
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            docs = Some(std::path::PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n))));
            windows_sys::Win32::System::Com::CoTaskMemFree(p as *const _);
        }
    }
    docs.unwrap_or_else(|| std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Documents")).join("Crosshair exports")
}

fn open_path(path: &std::path::Path, select: bool) {
    use std::os::windows::process::CommandExt;
    let arg = if select { format!("/select,\"{}\"", path.display()) } else { format!("\"{}\"", path.display()) };
    let _ = std::process::Command::new("explorer.exe").raw_arg(arg).spawn();
}

/// To the Recycle Bin, so a mistake can be undone.
fn recycle(path: &std::path::Path) -> bool {
    use windows_sys::Win32::UI::Shell::*;
    let mut from: Vec<u16> = path.to_string_lossy().encode_utf16().collect();
    from.extend([0, 0]);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
    unsafe { SHFileOperationW(&mut op) == 0 }
}

/// Windows 11 look for our frameless window: rounded corners, dark border, dark system menus.
fn style_window(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::*;
    let Ok(h) = frame.window_handle() else { return };
    let RawWindowHandle::Win32(h) = h.as_raw() else { return };
    let hwnd = h.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as _, &corner as *const _ as *const _, 4);
        let border: u32 = 0x002E2A26; // COLORREF (BGR) of rgb(38, 42, 46)
        DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as _, &border as *const _ as *const _, 4);
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as _, &dark as *const _ as *const _, 4);
    }
}

// ---------------------------------------------------------------- the app

impl CrosshairApp {
    fn new(cc: &eframe::CreationContext) -> Self {
        style(&cc.egui_ctx);
        let changed = Arc::new(AtomicBool::new(false));
        let _ = std::fs::create_dir_all(designs_dir());
        watch(data_dir(), true, cc.egui_ctx.clone(), changed.clone());
        if let Some(dir) = widget::folder() {
            watch(dir, false, cc.egui_ctx.clone(), changed.clone());
        }
        let mut app = CrosshairApp {
            settings: load_settings(),
            library: load_library(),
            items: Vec::new(),
            // CROSSHAIR_PAGE=settings opens on Settings (for screenshots)
            page: match std::env::var("CROSSHAIR_PAGE").as_deref() {
                Ok("settings") => Page::Settings,
                Ok("designer") => Page::Designer,
                Ok("games") => Page::Games,
                Ok("keybinds") => Page::Keybinds,
                _ => Page::Crosshairs,
            },
            filter: Filter::All,
            browse: None,
            search: String::new(),
            dialog: Dialog::None,
            changed,
            status: None,
            widget_up: false,
            widget_version: crate::install::installed_version(),
            widget_job: None,
            ctx_for_jobs: None,
            startup: startup_enabled(),
            message: String::new(),
            focused: true,
            window_styled: false,
            designer: None,
            rules: load_rules(),
            games_page: GamesPage::default(),
            keys: load_keys(),
            keys_page: KeysPage::default(),
        };
        app.refresh(&cc.egui_ctx);
        // for screenshots: a code opens in the designer, "dialog:<code>" shows the paste dialog
        if let Ok(c) = std::env::var("CROSSHAIR_VALORANT") {
            if let Some(t) = c.strip_prefix("dialog:") {
                app.dialog = Dialog::Paste { text: t.to_string() };
            } else if let Ok(d) = serde_json::from_str::<Design>(&c) {
                app.open_designer(d, None);
            } else if let Ok(d) = crate::valorant::parse(&c) {
                app.open_designer(d, None);
            }
        }
        if let Ok(c) = std::env::var("CROSSHAIR_BROWSE") {
            app.filter = Filter::Browse(if c == "all" { String::new() } else { c }); // for screenshots
        }
        if std::env::var("CROSSHAIR_PICKER").is_ok() {
            app.games_page.open_picker(); // for screenshots
        }
        app
    }

    /// Re-reads everything from disk; re-renders only crosshairs whose file changed.
    fn refresh(&mut self, ctx: &egui::Context) {
        self.settings = load_settings();
        self.library = load_library();
        self.rules = load_rules();
        self.keys = load_keys();
        let names = design_names();
        let mut old: HashMap<String, Item> = self.items.drain(..).map(|i| (i.name.clone(), i)).collect();
        for name in names {
            let text = std::fs::read(design_file(&name)).unwrap_or_default();
            let h = hash(&text);
            if let Some(it) = old.remove(&name) {
                if it.file_hash == h {
                    self.items.push(it);
                    continue;
                }
            }
            let design: Design = serde_json::from_slice(&text).unwrap_or_default();
            let (tex, w, h2) = preview_texture(ctx, &format!("x:{name}"), &design, 4);
            self.items.push(Item { name, file_hash: h, design, tex, w, h: h2 });
        }
        if let Some(dir) = widget::folder() {
            let st = widget::read_status(&dir);
            self.widget_up = st.showing && widget::widget_alive(st.pid);
            self.status = Some(st);
        } else {
            self.status = None;
        }
        self.startup = startup_enabled();
        self.widget_version = crate::install::installed_version();
    }

    // ------------------------------------------------------------ the Game Bar widget (packed in this exe)

    /// Whether the widget needs installing or updating.
    fn widget_needed(&self) -> bool {
        match &self.widget_version {
            None => true,
            Some(v) => crate::install::outdated(v),
        }
    }

    fn start_widget_job(&mut self, ctx: &egui::Context, install: bool) {
        self.widget_job_with(ctx, install, false);
    }

    /// `turn_on_dev_mode`: the user agreed to turn Developer Mode on first (one admin prompt).
    fn widget_job_with(&mut self, ctx: &egui::Context, install: bool, turn_on_dev_mode: bool) {
        if self.widget_job.is_some() {
            return;
        }
        if install && !turn_on_dev_mode && !crate::install::developer_mode() {
            self.dialog = Dialog::DevMode;
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            let r = if !install {
                crate::install::uninstall()
            } else if turn_on_dev_mode && !crate::install::developer_mode() {
                crate::install::enable_developer_mode().and_then(|_| crate::install::install())
            } else {
                crate::install::install()
            };
            let _ = tx.send((install, r));
            ctx.request_repaint();
        });
        self.widget_job = Some(rx);
    }

    fn poll_widget_job(&mut self) {
        let Some(rx) = &self.widget_job else { return };
        let Ok((install, r)) = rx.try_recv() else { return };
        self.widget_job = None;
        self.widget_version = crate::install::installed_version();
        // tells the background process to look for the widget's folder again
        let _ = std::fs::write(data_dir().join("widget.txt"), self.widget_version.clone().unwrap_or_default());
        self.message = match (install, r) {
            (true, Ok(())) => "Widget installed. Press Win + G, open Widgets and pick Crosshair R, then click its pin and click-through icons.".into(),
            (false, Ok(())) => "Widget removed.".into(),
            (true, Err(e)) => format!("Couldn't install the widget: {e}"),
            (false, Err(e)) => format!("Couldn't remove the widget: {e}"),
        };
    }

    /// "Install the Game Bar widget" (or update, or "Installing…"), for the header.
    fn widget_button(&mut self, ui: &mut egui::Ui) {
        if self.widget_job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(egui::RichText::new("Installing the Game Bar widget…").color(DIM).size(13.5));
            });
            return;
        }
        let text = if self.widget_version.is_none() { "Install the Game Bar widget" } else { "Update the Game Bar widget" };
        let b = egui::Button::new(egui::RichText::new(text).font(semi(13.5)).color(ON_ACCENT)).fill(ACCENT).corner_radius(8);
        if ui.add(b).on_hover_text("Adds the Crosshair R widget to Xbox Game Bar (Win + G)").clicked() {
            let ctx = ui.ctx().clone();
            self.start_widget_job(&ctx, true);
        }
    }

    fn set_settings(&mut self, s: Settings) {
        if s != self.settings {
            save_settings(&s);
            self.settings = s;
        }
    }

    /// Writes the designs as .json files into the exports folder and shows them in Explorer.
    fn export(&mut self, designs: &[Design]) {
        let dir = exports_dir();
        if std::fs::create_dir_all(&dir).is_err() {
            self.message = format!("Couldn't make {}.", dir.display());
            return;
        }
        let mut last = None;
        for d in designs {
            let path = dir.join(format!("{}.json", clean_name(&d.name)));
            if let Ok(t) = serde_json::to_string_pretty(d) {
                if std::fs::write(&path, t).is_ok() {
                    last = Some(path);
                }
            }
        }
        match (designs.len(), last) {
            (1, Some(p)) => {
                open_path(&p, true);
                self.message = format!("Exported to {}.", dir.display());
            }
            (n, Some(_)) => {
                open_path(&dir, false);
                self.message = format!("Exported {n} crosshairs to {}.", dir.display());
            }
            _ => self.message = "Couldn't export.".into(),
        }
    }

    fn export_all(&mut self) {
        let all: Vec<Design> = self.items.iter().map(|i| Design { name: i.name.clone(), ..i.design.clone() }).collect();
        self.export(&all);
    }

    /// .json files dropped on the window: each one a crosshair (ours, exported or from the crosshairs folder).
    fn import_dropped(&mut self, files: Vec<egui::DroppedFile>) {
        let (mut ok, mut bad) = (0, 0);
        for f in files {
            let Some(path) = f.path else { continue };
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let design = serde_json::from_str::<Design>(&text).ok().filter(|d| !d.layers.is_empty()).or_else(|| read_code(&text).ok().map(|(_, d)| d));
            match design {
                Some(mut d) => {
                    let base = if d.name.trim().is_empty() { path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Imported".into()) } else { d.name.clone() };
                    d.name = unique_name(&base);
                    if save_design(&d.name, &d) {
                        ok += 1;
                    } else {
                        bad += 1;
                    }
                }
                None => bad += 1,
            }
        }
        self.message = match (ok, bad) {
            (0, _) => "Those files aren't crosshairs.".into(),
            (n, 0) => format!("Imported {n} crosshair{}.", if n == 1 { "" } else { "s" }),
            (n, b) => format!("Imported {n}; {b} file{} weren't crosshairs.", if b == 1 { "" } else { "s" }),
        };
    }

    fn set_library(&mut self, l: Library) {
        if l != self.library {
            save_library(&l);
            self.library = l;
        }
    }

    fn activate(&mut self, name: &str) {
        let mut s = self.settings.clone();
        s.active = name.to_string();
        s.enabled = true;
        self.set_settings(s);
    }

    fn duplicate(&mut self, name: &str) {
        if let Some(it) = self.items.iter().find(|i| i.name == name) {
            let new = unique_name(&format!("{name} copy"));
            let mut d = it.design.clone();
            d.name = new.clone();
            save_design(&new, &d);
            self.message = format!("Made \"{new}\".");
        }
    }

    fn rename(&mut self, from: &str, to: &str) {
        let to = clean_name(to);
        if to == from {
            return;
        }
        if design_file(&to).exists() {
            self.message = format!("There's already a crosshair called \"{to}\".");
            return;
        }
        if let Some(it) = self.items.iter().find(|i| i.name == from) {
            let mut d = it.design.clone();
            d.name = to.clone();
            if save_design(&to, &d) {
                let _ = std::fs::remove_file(design_file(from));
                let mut l = self.library.clone();
                l.rename(from, &to);
                self.set_library(l);
                if self.settings.active == from {
                    let mut s = self.settings.clone();
                    s.active = to.clone();
                    self.set_settings(s);
                }
            }
        }
    }

    fn delete(&mut self, name: &str) {
        if self.items.len() <= 1 {
            self.message = "Your last crosshair can't be deleted.".into();
            return;
        }
        if recycle(&design_file(name)) {
            let mut l = self.library.clone();
            l.forget(name);
            self.set_library(l);
            self.message = format!("\"{name}\" is in the Recycle Bin.");
        }
    }

    fn toggle_favorite(&mut self, name: &str) {
        let mut l = self.library.clone();
        if let Some(i) = l.favorites.iter().position(|n| n == name) {
            l.favorites.remove(i);
        } else {
            l.favorites.push(name.to_string());
        }
        self.set_library(l);
    }

    // ------------------------------------------------------------ designer

    /// Opens a saved crosshair in the designer.
    fn edit(&mut self, name: &str) {
        let design = self.items.iter().find(|i| i.name == name).map(|i| i.design.clone()).or_else(|| load_design(name));
        if let Some(mut d) = design {
            d.name = name.to_string();
            self.open_designer(d, Some(name.to_string()));
        }
    }

    fn open_designer(&mut self, design: Design, file: Option<String>) {
        if let Some(d) = &self.designer {
            if d.file.is_some() && d.file == file {
                self.page = Page::Designer; // already open: keep its edits
                return;
            }
            if d.dirty() {
                self.dialog = Dialog::Discard { design, file };
                return;
            }
        }
        self.designer = Some(Designer::new(design, file));
        self.page = Page::Designer;
    }

    /// Saves what the designer has. `copy`: as a new crosshair.
    fn designer_save(&mut self, and_use: bool, copy: bool) {
        let Some(d) = &self.designer else { return };
        let name = clean_name(&d.design.name);
        let old = d.file.clone();
        let target = if copy || old.is_none() {
            unique_name(&name)
        } else if old.as_deref() == Some(name.as_str()) || !design_file(&name).exists() {
            name
        } else {
            self.message = format!("There's already a crosshair called \"{name}\". Pick another name or save as a copy.");
            return;
        };
        let mut design = d.design.clone();
        design.name = target.clone();
        if !save_design(&target, &design) {
            self.message = "Couldn't save the crosshair.".into();
            return;
        }
        if let (false, Some(old)) = (copy, old) {
            if old != target {
                // renamed: the old file goes, favorites and categories follow
                let _ = std::fs::remove_file(design_file(&old));
                let mut l = self.library.clone();
                l.rename(&old, &target);
                self.set_library(l);
                if self.settings.active == old {
                    let mut s = self.settings.clone();
                    s.active = target.clone();
                    self.set_settings(s);
                }
            }
        }
        if let Some(d) = &mut self.designer {
            d.saved_as(&target);
        }
        if and_use {
            self.activate(&target);
        }
        self.message = if and_use { format!("Saved \"{target}\" and using it.") } else { format!("Saved \"{target}\".") };
    }

    // ------------------------------------------------------------ window frame

    /// Resizing from the window's edges (it has no Windows frame to grab).
    fn resize_edges(&self, ctx: &egui::Context) {
        use egui::viewport::ResizeDirection as D;
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let screen = ctx.screen_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
        let (l, r) = (pos.x - screen.left() < EDGE, screen.right() - pos.x < EDGE);
        let (t, b) = (pos.y - screen.top() < EDGE, screen.bottom() - pos.y < EDGE);
        let dir = match (l, r, t, b) {
            (true, _, true, _) => Some(D::NorthWest),
            (_, true, true, _) => Some(D::NorthEast),
            (true, _, _, true) => Some(D::SouthWest),
            (_, true, _, true) => Some(D::SouthEast),
            (true, ..) => Some(D::West),
            (_, true, ..) => Some(D::East),
            (_, _, true, _) => Some(D::North),
            (_, _, _, true) => Some(D::South),
            _ => None,
        };
        let Some(dir) = dir else { return };
        ctx.set_cursor_icon(match dir {
            D::North | D::South => egui::CursorIcon::ResizeVertical,
            D::East | D::West => egui::CursorIcon::ResizeHorizontal,
            D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe,
            D::NorthEast | D::SouthWest => egui::CursorIcon::ResizeNeSw,
        });
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }

    /// A drag area that moves the window; double-click maximizes.
    fn drag_area(ui: &egui::Ui, rect: Rect) {
        let resp = ui.interact(rect, ui.id().with("drag").with(rect.min.x as i32), Sense::click_and_drag());
        if resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if resp.double_clicked() {
            let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
    }

    /// Minimize, maximize / restore, close: our own, drawn as thin lines.
    fn window_buttons(ui: &mut egui::Ui, strip: Rect) -> f32 {
        let ctx = ui.ctx().clone();
        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let w = 48.0;
        let mut x = strip.right();
        for which in [2, 1, 0] {
            x -= w;
            let r = Rect::from_min_size(Pos2::new(x, strip.top()), Vec2::new(w, TITLE_H));
            let resp = ui.interact(r, ui.id().with(("winbtn", which)), Sense::click());
            let hot = resp.hovered();
            let p = ui.painter();
            if hot {
                p.rect_filled(r, 0.0, if which == 2 { CLOSE_RED } else { CARD });
            }
            let c = r.center();
            let col = if hot { Color32::WHITE } else { DIM };
            let s = Stroke::new(1.0_f32, col);
            match which {
                0 => {
                    p.line_segment([Pos2::new(c.x - 5.0, c.y + 0.5), Pos2::new(c.x + 5.0, c.y + 0.5)], s);
                }
                1 => {
                    if max {
                        p.rect_stroke(Rect::from_center_size(c + Vec2::new(-1.0, 1.0), Vec2::splat(8.0)), 1.5, s, StrokeKind::Middle);
                        p.line_segment([Pos2::new(c.x - 2.0, c.y - 4.5), Pos2::new(c.x + 4.5, c.y - 4.5)], s);
                        p.line_segment([Pos2::new(c.x + 4.5, c.y - 4.5), Pos2::new(c.x + 4.5, c.y + 2.0)], s);
                    } else {
                        p.rect_stroke(Rect::from_center_size(c, Vec2::splat(10.0)), 1.5, s, StrokeKind::Middle);
                    }
                }
                _ => {
                    p.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], s);
                    p.line_segment([c + Vec2::new(5.0, -5.0), c + Vec2::new(-5.0, 5.0)], s);
                }
            }
            if resp.clicked() {
                ctx.send_viewport_cmd(match which {
                    0 => egui::ViewportCommand::Minimized(true),
                    1 => egui::ViewportCommand::Maximized(!max),
                    _ => egui::ViewportCommand::Close,
                });
            }
        }
        w * 3.0
    }

    // ------------------------------------------------------------ sidebar

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        Self::drag_area(ui, Rect::from_min_size(full.min, Vec2::new(full.width(), 92.0)));
        // brand: our mark and name
        let p = ui.painter();
        let mark = full.min + Vec2::new(36.0, 46.0);
        p.circle_filled(mark, 15.0, ACCENT);
        icon(p, mark, Icon::Crosshair, ON_ACCENT);
        p.text(mark + Vec2::new(26.0, -9.0), Align2::LEFT_CENTER, "Crosshair R", bold(21.0), TEXT);
        p.text(mark + Vec2::new(27.0, 11.0), Align2::LEFT_CENTER, "for Xbox Game Bar", body(12.0), DIM);

        ui.add_space(100.0);
        let pages = [
            (Page::Crosshairs, Icon::Crosshair, "Crosshairs", ""),
            (Page::Designer, Icon::Designer, "Designer", ""),
            (Page::Games, Icon::Games, "Games", ""),
            (Page::Keybinds, Icon::Keybinds, "Keybinds", ""),
            (Page::Settings, Icon::Settings, "Settings", ""),
        ];
        for (page, ic, label, tag) in pages {
            let selected = self.page == page;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 46.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            if selected {
                p.rect_filled(rect, 10.0, CONTENT);
                p.rect_filled(Rect::from_min_size(rect.min + Vec2::new(0.0, 13.0), Vec2::new(3.0, 20.0)), 2.0, ACCENT);
            } else if resp.hovered() {
                p.rect_filled(rect, 10.0, Color32::from_rgb(19, 21, 25));
            }
            let color = if selected { TEXT } else { DIM };
            icon(p, rect.left_center() + Vec2::new(26.0, 0.0), ic, if selected { ACCENT } else { color });
            p.text(rect.left_center() + Vec2::new(48.0, 0.0), Align2::LEFT_CENTER, label, if selected { semi(15.5) } else { body(15.5) }, color);
            if !tag.is_empty() {
                let g = p.layout_no_wrap(tag.to_string(), body(11.0), DIM);
                let tr = Rect::from_min_size(Pos2::new(rect.right() - 12.0 - g.size().x - 14.0, rect.center().y - 10.0), Vec2::new(g.size().x + 14.0, 20.0));
                p.rect_filled(tr, 10.0, CARD);
                p.galley(tr.center() - g.size() / 2.0, g, DIM);
            }
            if resp.clicked() {
                if page == Page::Designer && self.designer.is_none() {
                    self.edit(&self.settings.active.clone());
                } else {
                    self.page = page;
                }
            }
            ui.add_space(2.0);
        }

        // bottom: the crosshair in use, and the version
        let card = Rect::from_min_max(Pos2::new(full.left(), full.bottom() - 84.0), Pos2::new(full.right(), full.bottom() - 16.0));
        let p = ui.painter();
        p.rect_filled(card, 12.0, CONTENT);
        let well = Rect::from_min_size(card.min + Vec2::new(12.0, 12.0), Vec2::splat(44.0));
        p.rect_filled(well, 8.0, WELL);
        if let Some(it) = self.items.iter().find(|i| i.name == self.settings.active) {
            draw_preview(ui, ui.painter(), well.shrink(4.0), it, 2);
            p.text(Pos2::new(well.right() + 12.0, well.top() + 12.0), Align2::LEFT_CENTER, shorten(&it.name, 16), semi(14.0), TEXT);
        }
        let (dot, line) = if !self.settings.enabled { (DIM, "Hidden") } else { (GOOD, "Showing") };
        p.circle_filled(Pos2::new(well.right() + 16.0, well.bottom() - 11.0), 3.5, dot);
        p.text(Pos2::new(well.right() + 25.0, well.bottom() - 11.0), Align2::LEFT_CENTER, format!("{line} · v{}", env!("CARGO_PKG_VERSION")), body(12.5), DIM);
    }

    // ------------------------------------------------------------ page header

    /// The page's big title, a status line, and the display controls on the right.
    fn header(&mut self, ui: &mut egui::Ui, title: &str) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).font(bold(30.0)).color(TEXT));
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    for (good, text) in self.status_line() {
                        let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
                        if good {
                            ui.painter().circle_filled(r.center(), 4.0, GOOD);
                        } else {
                            ui.painter().circle_stroke(r.center(), 3.5, Stroke::new(1.2_f32, DIM));
                        }
                        ui.add_space(-12.0);
                        ui.label(egui::RichText::new(text).color(DIM).size(14.0));
                    }
                });
                if self.settings.mode == Mode::GameBar && (self.widget_needed() || self.widget_job.is_some()) && crate::install::packed() {
                    ui.add_space(6.0);
                    self.widget_button(ui);
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut s = self.settings.clone();
                toggle(ui, &mut s.enabled).on_hover_text("Show or hide the crosshair");
                ui.label(egui::RichText::new(if s.enabled { "On" } else { "Off" }).font(semi(14.5)));
                ui.add_space(14.0);
                segmented(ui, &mut s.mode, &[(Mode::GameBar, "Game Bar"), (Mode::Overlay, "Overlay")]);
                self.set_settings(s);
            });
        });
    }

    fn status_line(&self) -> Vec<(bool, String)> {
        let mut v = Vec::new();
        match self.settings.mode {
            Mode::Overlay => v.push((self.settings.enabled, "Overlay window".to_string())),
            Mode::GameBar => match &self.status {
                _ if self.widget_version.is_none() => v.push((false, "Game Bar widget not installed".into())),
                None => v.push((false, "Widget not open yet: Win + G".into())),
                Some(st) => {
                    v.push((self.widget_up, if self.widget_up { "Widget showing".into() } else { "Widget not open: Win + G".into() }));
                    v.push((st.pinned, if st.pinned { "Pinned".into() } else { "Not pinned".into() }));
                    v.push((st.click_through, if st.click_through { "Click-through".into() } else { "Click-through off".into() }));
                }
            },
        }
        v.push((self.startup, if self.startup { "Starts with Windows".into() } else { "Doesn't start with Windows".into() }));
        v
    }

    // ------------------------------------------------------------ crosshairs page

    fn crosshairs_page(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Crosshairs");
        ui.add_space(18.0);

        // search row
        ui.horizontal(|ui| {
            let w = ui.available_width() - 270.0;
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 40.0), Sense::hover());
            ui.painter().rect_filled(r, 10.0, WELL);
            icon(ui.painter(), r.left_center() + Vec2::new(20.0, 0.0), Icon::Search, DIM);
            let edit = egui::TextEdit::singleline(&mut self.search)
                .hint_text(egui::RichText::new("Search crosshairs").color(DIM))
                .frame(false)
                .font(body(15.0))
                .desired_width(w - 50.0);
            ui.put(Rect::from_min_max(r.min + Vec2::new(38.0, 9.0), r.max - Vec2::new(10.0, 9.0)), edit);
            ui.add_space(4.0);
            let new = egui::Button::new(egui::RichText::new("New crosshair").font(semi(14.5)).color(ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(0.0, 40.0)).corner_radius(10);
            if ui.add(new).on_hover_text("Opens the designer with a new crosshair").clicked() {
                let d = Design { name: unique_name("New crosshair"), layers: vec![crate::design::Layer::Lines(Default::default())], ..Design::default() };
                self.open_designer(d, None);
            }
            let more = egui::Button::new(egui::RichText::new("More").font(semi(14.5))).min_size(Vec2::new(0.0, 40.0)).corner_radius(10);
            egui::menu::menu_custom_button(ui, more, |ui| {
                ui.set_min_width(220.0);
                if ui.button("Paste a code…").on_hover_text("A share code, a Valorant code or a CS2 code").clicked() {
                    self.dialog = Dialog::Paste { text: String::new() };
                    ui.close_menu();
                }
                if ui.button("Export all crosshairs").on_hover_text("As .json files, into Documents\\Crosshair exports").clicked() {
                    self.export_all();
                    ui.close_menu();
                }
                ui.label(egui::RichText::new("To import .json files, drop them on this window.").color(DIM).size(12.5));
                ui.separator();
                if ui.button("Restore starter crosshairs").clicked() {
                    let n = restore_presets();
                    self.message = if n == 0 { "All starter crosshairs are already there.".into() } else { format!("Restored {n}.") };
                }
                if ui.button("Open crosshairs folder").clicked() {
                    open_path(&designs_dir(), false);
                }
                ui.separator();
                let label = if self.widget_version.is_some() && !self.widget_needed() { "Reinstall the Game Bar widget" } else if self.widget_version.is_some() { "Update the Game Bar widget" } else { "Install the Game Bar widget" };
                if ui.add_enabled(self.widget_job.is_none() && crate::install::packed(), egui::Button::new(label)).clicked() {
                    let ctx = ui.ctx().clone();
                    self.start_widget_job(&ctx, true);
                    ui.close_menu();
                }
                if ui.add_enabled(self.widget_job.is_none() && self.widget_version.is_some(), egui::Button::new("Remove the Game Bar widget")).clicked() {
                    self.dialog = Dialog::RemoveWidget;
                    ui.close_menu();
                }
            });
        });
        if !self.message.is_empty() {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&self.message).color(DIM));
                if ui.add(egui::Button::new(egui::RichText::new("Dismiss").color(ACCENT).size(13.0)).frame(false)).clicked() {
                    self.message.clear();
                }
            });
        }
        ui.add_space(14.0);

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(190.0);
                egui::ScrollArea::vertical().id_salt("side-list").auto_shrink([false, false]).show(ui, |ui| {
                    self.categories(ui);
                    ui.add_space(10.0);
                });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| self.grid(ui));
        });
    }

    fn categories(&mut self, ui: &mut egui::Ui) {
        let caption = |ui: &mut egui::Ui, t: &str| {
            ui.label(egui::RichText::new(t).font(semi(11.5)).color(DIM));
        };
        caption(ui, "LIBRARY");
        let favs = self.library.favorites.iter().filter(|f| self.items.iter().any(|i| &i.name == *f)).count();
        let mut entries = vec![(Filter::All, "All".to_string(), self.items.len()), (Filter::Favorites, "Favorites".into(), favs)];
        for c in &self.library.categories {
            let n = c.items.iter().filter(|f| self.items.iter().any(|i| &i.name == *f)).count();
            entries.push((Filter::Category(c.name.clone()), c.name.clone(), n));
        }
        for (i, (f, label, n)) in entries.into_iter().enumerate() {
            if i == 2 {
                ui.add_space(10.0);
                caption(ui, "CATEGORIES");
            }
            let selected = self.filter == f;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            if selected {
                p.rect_filled(rect, 9.0, ACCENT.linear_multiply(0.14));
                p.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, ACCENT.linear_multiply(0.8)), StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(rect, 9.0, CARD);
            }
            let mut x = rect.left() + 12.0;
            if f == Filter::Favorites {
                star(p, Pos2::new(x + 6.0, rect.center().y), 6.5, true, STAR);
                x += 20.0;
            } else if f == Filter::All {
                icon(p, Pos2::new(x + 6.0, rect.center().y), Icon::Crosshair, if selected { ACCENT } else { DIM });
                x += 20.0;
            }
            p.text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, shorten(&label, 17), if selected { semi(14.5) } else { body(14.5) }, TEXT);
            p.text(rect.right_center() - Vec2::new(12.0, 0.0), Align2::RIGHT_CENTER, n.to_string(), body(12.5), DIM);
            if resp.clicked() {
                self.filter = f.clone();
            }
            if let Filter::Category(name) = &f {
                resp.context_menu(|ui| {
                    if ui.button("Rename…").clicked() {
                        self.dialog = Dialog::RenameCategory { from: name.clone(), text: name.clone() };
                    }
                    if ui.button("Delete category").clicked() {
                        self.dialog = Dialog::DeleteCategory { name: name.clone() };
                    }
                });
            }
            if i == 1 && self.library.categories.is_empty() {
                ui.add_space(10.0);
                caption(ui, "CATEGORIES");
            }
        }
        // "+ New category", dashed like an empty slot
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        let col = if resp.hovered() { TEXT } else { DIM };
        let r = rect.shrink(0.5);
        for (a, b) in [(r.left_top(), r.right_top()), (r.right_top(), r.right_bottom()), (r.right_bottom(), r.left_bottom()), (r.left_bottom(), r.left_top())] {
            p.extend(egui::Shape::dashed_line(&[a, b], Stroke::new(1.0_f32, LINE.gamma_multiply(1.6)), 4.0, 3.0));
        }
        icon(p, Pos2::new(rect.left() + 18.0, rect.center().y), Icon::Plus, col);
        p.text(Pos2::new(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, "New category", body(14.0), col);
        if resp.clicked() {
            self.dialog = Dialog::NewCategory { text: String::new(), add: None };
        }

        // the built-in catalog
        ui.add_space(16.0);
        caption(ui, "BROWSE");
        let cat = crate::browse::catalog();
        let mut entries = vec![(String::new(), "All".to_string(), cat.len())];
        for c in crate::browse::CATEGORIES {
            entries.push((c.to_string(), c.to_string(), cat.iter().filter(|(k, _)| *k == c).count()));
        }
        for (key, label, n) in entries {
            let f = Filter::Browse(key);
            let selected = self.filter == f;
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            if selected {
                p.rect_filled(rect, 9.0, ACCENT.linear_multiply(0.14));
                p.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, ACCENT.linear_multiply(0.8)), StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(rect, 9.0, CARD);
            }
            p.text(Pos2::new(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, shorten(&label, 18), if selected { semi(14.0) } else { body(14.0) }, TEXT);
            p.text(rect.right_center() - Vec2::new(12.0, 0.0), Align2::RIGHT_CENTER, n.to_string(), body(12.5), DIM);
            if resp.clicked() {
                self.filter = f;
            }
        }
    }

    /// The catalog's crosshairs, rendered once.
    fn browse_items(&mut self, ctx: &egui::Context) {
        if self.browse.is_some() {
            return;
        }
        let items = crate::browse::catalog()
            .into_iter()
            .map(|(cat, design)| {
                let (tex, w, h) = preview_texture(ctx, &format!("browse:{}", design.name), &design, 6);
                (cat, Item { name: design.name.clone(), file_hash: 0, design, tex, w, h })
            })
            .collect();
        self.browse = Some(items);
    }

    /// The name of your crosshair that's the same as this catalog one, if you added it.
    fn added_as(&self, d: &Design) -> Option<String> {
        self.items.iter().find(|i| i.design.layers == d.layers && i.design.opacity == d.opacity).map(|i| i.name.clone())
    }

    /// Copies a catalog crosshair into yours (once) and returns its name there.
    fn add_from_browse(&mut self, d: &Design) -> Option<String> {
        if let Some(n) = self.added_as(d) {
            return Some(n);
        }
        let name = unique_name(&d.name);
        let mut d = d.clone();
        d.name = name.clone();
        if save_design(&name, &d) {
            Some(name)
        } else {
            self.message = "Couldn't save it.".into();
            None
        }
    }

    fn browse_grid(&mut self, ui: &mut egui::Ui, cat: &str) {
        self.browse_items(ui.ctx());
        let q = self.search.trim().to_lowercase();
        let shown: Vec<usize> = self.browse.as_ref().unwrap().iter().enumerate()
            .filter(|(_, (c, it))| (cat.is_empty() || *c == cat) && (q.is_empty() || it.name.to_lowercase().contains(&q)))
            .map(|(i, _)| i)
            .collect();
        ui.label(egui::RichText::new("Our own crosshairs, built in. Click one to use it (it's copied into your crosshairs), double-click to open it in the designer.").color(DIM).size(13.5));
        ui.add_space(8.0);
        if shown.is_empty() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No crosshairs match.").color(DIM)));
            return;
        }
        egui::ScrollArea::vertical().id_salt("browse-scroll").auto_shrink([false, false]).show(ui, |ui| {
            let cols = (((ui.available_width() + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
            for row in shown.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for &i in row {
                        self.browse_card(ui, i);
                    }
                });
                ui.add_space(GAP - 8.0);
            }
            ui.add_space(20.0);
        });
    }

    fn browse_card(&mut self, ui: &mut egui::Ui, i: usize) {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H), Sense::click());
        let Some(items) = self.browse.as_ref() else { return };
        let item = &items[i].1;
        let design = item.design.clone();
        let added = self.added_as(&design);
        let active = added.as_deref() == Some(self.settings.active.as_str());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 12.0, if resp.hovered() { CARD_HOVER } else { CARD });
        if active {
            p.rect_stroke(rect, 12.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Inside);
        }
        let well = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(CARD_W - 16.0, 100.0));
        p.rect_filled(well, 9.0, WELL);
        draw_preview(ui, &p, well.shrink(8.0), item, 6);
        let y = well.bottom() + 22.0;
        p.text(Pos2::new(rect.left() + 12.0, y), Align2::LEFT_CENTER, shorten(&item.name, 22), semi(12.0), TEXT);
        let tag = if active { Some(("IN USE", ACCENT)) } else if added.is_some() { Some(("ADDED", DIM)) } else { None };
        if let Some((t, c)) = tag {
            let g = p.layout_no_wrap(t.into(), semi(10.0), c);
            let br = Rect::from_min_size(Pos2::new(well.right() - g.size().x - 14.0, well.top() + 6.0), Vec2::new(g.size().x + 10.0, 17.0));
            p.rect_stroke(br, 8.5, Stroke::new(1.0_f32, c), StrokeKind::Inside);
            p.galley(br.center() - g.size() / 2.0, g, c);
        }
        if resp.double_clicked() {
            let mut d = design.clone();
            d.name = unique_name(&d.name);
            self.open_designer(d, None);
        } else if resp.clicked() {
            if let Some(n) = self.add_from_browse(&design) {
                self.activate(&n);
                self.message = format!("Now using {n}.");
            }
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).context_menu(|ui| {
            ui.set_min_width(200.0);
            if ui.button("Use this crosshair").clicked() {
                if let Some(n) = self.add_from_browse(&design) {
                    self.activate(&n);
                }
                ui.close_menu();
            }
            if ui.add_enabled(added.is_none(), egui::Button::new("Add to my crosshairs")).clicked() {
                if let Some(n) = self.add_from_browse(&design) {
                    self.message = format!("Added {n}.");
                }
                ui.close_menu();
            }
            if ui.button("Open in designer").clicked() {
                let mut d = design.clone();
                d.name = unique_name(&d.name);
                self.open_designer(d, None);
                ui.close_menu();
            }
            if ui.button("Copy share code").clicked() {
                ui.ctx().copy_text(crate::sharecode::encode(&design));
                self.message = "Share code copied.".into();
                ui.close_menu();
            }
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        if let Filter::Browse(cat) = &self.filter {
            let cat = cat.clone();
            self.browse_grid(ui, &cat);
            return;
        }
        let q = self.search.trim().to_lowercase();
        let shown: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| q.is_empty() || it.name.to_lowercase().contains(&q))
            .filter(|(_, it)| match &self.filter {
                Filter::All => true,
                Filter::Favorites => self.library.favorites.contains(&it.name),
                Filter::Category(c) => self.library.categories.iter().any(|k| &k.name == c && k.items.contains(&it.name)),
                Filter::Browse(_) => false,
            })
            .map(|(i, _)| i)
            .collect();
        if shown.is_empty() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(match &self.filter {
                        Filter::Favorites if q.is_empty() => "No favorites yet. Click the star on a crosshair.",
                        Filter::Category(_) if q.is_empty() => "Nothing here yet. Right-click a crosshair > Add to category.",
                        _ => "No crosshairs match.",
                    })
                    .color(DIM),
                );
            });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let cols = (((ui.available_width() + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
            for row in shown.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for &i in row {
                        self.card(ui, i);
                    }
                });
                ui.add_space(GAP - 8.0);
            }
            ui.add_space(20.0);
        });
    }

    fn card_menu(&mut self, ui: &mut egui::Ui, name: &str) {
        ui.set_min_width(200.0);
        let fav = self.library.favorites.iter().any(|n| n == name);
        if ui.button("Use this crosshair").clicked() {
            self.activate(name);
        }
        if ui.button("Edit in designer").clicked() {
            self.edit(name);
        }
        if ui.button(if fav { "Remove from favorites" } else { "Add to favorites" }).clicked() {
            self.toggle_favorite(name);
        }
        ui.menu_button("Add to category", |ui| {
            ui.set_min_width(180.0);
            let mut l = self.library.clone();
            for c in &mut l.categories {
                let mut inside = c.items.iter().any(|n| n == name);
                if ui.checkbox(&mut inside, &c.name).changed() {
                    if inside {
                        c.items.push(name.to_string())
                    } else {
                        c.items.retain(|n| n != name)
                    }
                }
            }
            self.set_library(l);
            if ui.button("New category…").clicked() {
                self.dialog = Dialog::NewCategory { text: String::new(), add: Some(name.to_string()) };
            }
        });
        ui.separator();
        if ui.button("Rename…").clicked() {
            self.dialog = Dialog::Rename { from: name.to_string(), text: name.to_string() };
        }
        if ui.button("Duplicate").clicked() {
            self.duplicate(name);
        }
        ui.separator();
        let design = self.items.iter().find(|i| i.name == name).map(|i| i.design.clone());
        if let Some(d) = design {
            if ui.button("Copy share code").on_hover_text("One line of text with the whole crosshair, to paste in Crosshair R on another PC").clicked() {
                ui.ctx().copy_text(crate::sharecode::encode(&d));
                self.message = "Share code copied.".into();
                ui.close_menu();
            }
            match crate::valorant::encode(&d) {
                Ok(code) => {
                    if ui.button("Copy Valorant code").clicked() {
                        ui.ctx().copy_text(code);
                        self.message = "Valorant code copied. In Valorant: Settings › Crosshair › Import.".into();
                        ui.close_menu();
                    }
                }
                Err(why) => {
                    ui.add_enabled(false, egui::Button::new("Copy Valorant code")).on_disabled_hover_text(why);
                }
            }
            if ui.button("Export file").on_hover_text("A .json file in Documents\\Crosshair exports").clicked() {
                self.export(&[d]);
                ui.close_menu();
            }
        }
        if ui.button("Show file in folder").clicked() {
            open_path(&design_file(name), true);
        }
        ui.separator();
        if ui.button(egui::RichText::new("Delete…").color(Color32::from_rgb(248, 113, 113))).clicked() {
            self.dialog = Dialog::Delete { name: name.to_string() };
        }
    }

    fn card(&mut self, ui: &mut egui::Ui, i: usize) {
        let name = self.items[i].name.clone();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H), Sense::click());
        let active = self.settings.active == name;
        let fav = self.library.favorites.contains(&name);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 12.0, if resp.hovered() { CARD_HOVER } else { CARD });
        if active {
            p.rect_stroke(rect, 12.0, Stroke::new(2.0_f32, ACCENT), StrokeKind::Inside);
        }
        let well = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(CARD_W - 16.0, 100.0));
        p.rect_filled(well, 9.0, WELL);
        draw_preview(ui, &p, well.shrink(8.0), &self.items[i], 4);

        // star, top left; menu, top right
        let star_rect = Rect::from_center_size(Pos2::new(well.left() + 16.0, well.top() + 16.0), Vec2::splat(24.0));
        let star_resp = ui.interact(star_rect, resp.id.with("star"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let more_rect = Rect::from_center_size(Pos2::new(well.right() - 16.0, well.top() + 16.0), Vec2::new(28.0, 24.0));
        let show_tools = resp.hovered() || star_resp.hovered() || ui.rect_contains_pointer(more_rect);
        if fav || show_tools {
            let c = if fav { STAR } else if star_resp.hovered() { TEXT } else { DIM };
            star(&p, star_rect.center(), 7.5, fav, c);
        }
        let mut more_ui = ui.new_child(egui::UiBuilder::new().max_rect(more_rect));
        let more = egui::Button::new("").frame(false).min_size(more_rect.size());
        let r = egui::menu::menu_custom_button(&mut more_ui, more, |ui| self.card_menu(ui, &name)).response;
        if r.hovered() {
            ui.painter().rect_filled(more_rect, 6.0, CARD_HOVER);
        }
        for dx in [-5.0, 0.0, 5.0] {
            ui.painter().circle_filled(more_rect.center() + Vec2::new(dx, 0.0), 1.5, if show_tools { TEXT } else { DIM });
        }

        let y = well.bottom() + 22.0;
        p.text(Pos2::new(rect.left() + 12.0, y), Align2::LEFT_CENTER, shorten(&name, 16), semi(14.0), TEXT);
        if active {
            let g = p.layout_no_wrap("IN USE".into(), semi(10.5), ON_ACCENT);
            let br = Rect::from_min_size(Pos2::new(rect.right() - 12.0 - g.size().x - 12.0, y - 9.0), Vec2::new(g.size().x + 12.0, 18.0));
            p.rect_filled(br, 9.0, ACCENT);
            p.galley(br.center() - g.size() / 2.0, g, ON_ACCENT);
        }

        if star_resp.clicked() {
            self.toggle_favorite(&name);
        } else if resp.double_clicked() {
            self.edit(&name);
        } else if resp.clicked() {
            self.activate(&name);
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).context_menu(|ui| self.card_menu(ui, &name));
    }

    // ------------------------------------------------------------ settings page

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        self.header(ui, "Settings");
        ui.add_space(14.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(860.0) - 14.0);
            let mut s = self.settings.clone();

            section_title(ui, "DISPLAY");
            row(ui, "Display mode", "Game Bar works over every game, exclusive fullscreen too. Overlay needs no Game Bar.", |ui| {
                segmented(ui, &mut s.mode, &[(Mode::GameBar, "Game Bar"), (Mode::Overlay, "Overlay")]);
            });
            row(ui, "Use the overlay until the widget is up", "After a restart Game Bar's widgets only come back once you press Win + G.", |ui| {
                if s.mode == Mode::GameBar {
                    toggle(ui, &mut s.overlay_until_game_bar);
                } else {
                    ui.label(egui::RichText::new("Game Bar mode only").color(DIM));
                }
            });

            section_title(ui, "GAME BAR WIDGET");
            let st = self.status.clone();
            let check = |ui: &mut egui::Ui, title: &str, ok: bool, good: &str, fix: &str| {
                row(ui, title, if ok { "" } else { fix }, |ui| {
                    // right to left: the word, then its dot
                    ui.label(egui::RichText::new(if ok { good } else { "No" }).color(if ok { TEXT } else { DIM }));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 18.0), Sense::hover());
                    if ok {
                        ui.painter().circle_filled(r.center(), 4.0, GOOD);
                    } else {
                        ui.painter().circle_stroke(r.center(), 3.5, Stroke::new(1.2_f32, DIM));
                    }
                });
            };
            let installed = self.widget_version.clone();
            row(ui, "Installed", match &installed { None => "Adds the Crosshair R widget to Xbox Game Bar. Needs Developer Mode.", Some(_) => "" }, |ui| {
                if self.widget_job.is_some() {
                    ui.spinner();
                } else if installed.is_none() || self.widget_needed() {
                    let ctx = ui.ctx().clone();
                    if ui.add_enabled(crate::install::packed(), egui::Button::new(if installed.is_none() { "Install" } else { "Update" })).clicked() {
                        self.start_widget_job(&ctx, true);
                    }
                } else {
                    if ui.button("Remove").clicked() {
                        self.dialog = Dialog::RemoveWidget;
                    }
                    ui.label(egui::RichText::new(format!("Yes · v{}", installed.as_deref().unwrap_or(""))).color(TEXT));
                }
            });
            match st {
                _ if installed.is_none() => {}
                None => check(ui, "Showing", false, "", "Press Win + G, then Widgets > Crosshair R."),
                Some(st) => {
                    check(ui, "Showing", self.widget_up, "Yes", "Press Win + G, then Widgets > Crosshair R.");
                    check(ui, "Pinned", st.pinned, "Yes", "Click the widget's pin icon in Win + G, so it stays when Game Bar closes.");
                    check(ui, "Click-through", st.click_through, "On", "Click the widget's click-through icon in Win + G, so it never takes your clicks.");
                }
            }

            section_title(ui, "GENERAL");
            row(ui, "Start with Windows", "Shows the crosshair from sign-in.", |ui| {
                let mut on = self.startup;
                if toggle(ui, &mut on).changed() {
                    set_startup(on);
                    self.startup = startup_enabled();
                }
            });
            row(ui, "Crosshair files", "One .json per crosshair. Edits show up here at once.", |ui| {
                if ui.button("Open folder").clicked() {
                    open_path(&designs_dir(), false);
                }
                if ui.button("Restore starters").clicked() {
                    let n = restore_presets();
                    self.message = if n == 0 { "All starter crosshairs are already there.".into() } else { format!("Restored {n}.") };
                }
            });
            ui.add_space(18.0);
            ui.label(egui::RichText::new(format!("Crosshair R v{}", env!("CARGO_PKG_VERSION"))).color(DIM).size(12.5));
            self.set_settings(s);
        });
    }

    /// A message at the bottom of the window, with a way to dismiss it.
    fn toast(&mut self, ctx: &egui::Context) {
        egui::Area::new("toast".into()).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, Vec2::new(SIDEBAR_W / 2.0, -22.0)).show(ctx, |ui| {
            egui::Frame::NONE.fill(CARD_HOVER).corner_radius(10).inner_margin(egui::Margin::symmetric(16, 10)).stroke(Stroke::new(1.0_f32, LINE)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(&self.message);
                    if ui.add(egui::Button::new(egui::RichText::new("Dismiss").color(ACCENT).size(13.0)).frame(false)).clicked() {
                        self.message.clear();
                    }
                });
            });
        });
    }

    #[allow(dead_code)]
    fn soon_page(&mut self, ui: &mut egui::Ui, title: &str, text: &str) {
        self.header(ui, title);
        ui.add_space(40.0);
        egui::Frame::NONE.fill(CARD).corner_radius(14).inner_margin(egui::Margin::same(24)).show(ui, |ui| {
            ui.set_max_width(560.0);
            ui.label(egui::RichText::new("Coming soon").font(semi(16.0)).color(ACCENT));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(text).color(DIM));
        });
    }

    // ------------------------------------------------------------ dialogs

    fn dialogs(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut action: Option<Box<dyn FnOnce(&mut CrosshairApp)>> = None;
        let window = |title: &str| {
            egui::Window::new(egui::RichText::new(title).font(semi(16.0)))
                // above the dimmed page, which is in the Middle layer
                .order(egui::Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(360.0, 0.0))
                .frame(egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::same(18)))
        };
        let primary = |ui: &mut egui::Ui, text: &str| ui.add(egui::Button::new(egui::RichText::new(text).font(semi(14.0)).color(ON_ACCENT)).fill(ACCENT)).clicked();
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !matches!(self.dialog, Dialog::None) {
            // dim the page behind
            egui::Area::new("dim".into()).order(egui::Order::Middle).fixed_pos(Pos2::ZERO).show(ctx, |ui| {
                let r = ctx.screen_rect();
                ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(120));
                ui.allocate_rect(r, Sense::click());
            });
        }
        match &mut self.dialog {
            Dialog::None => return,
            Dialog::Rename { from, text } => {
                let from = from.clone();
                window("Rename crosshair").show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7))).request_focus();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary(ui, "Rename") || enter {
                            let t = text.clone();
                            action = Some(Box::new(move |a| a.rename(&from, &t)));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::Paste { text } => {
                window("Paste a code").show(ctx, |ui| {
                    ui.label(egui::RichText::new("A Crosshair R share code (XC1-…), a Valorant code (0;P;…) or a CS2 code (CSGO-… or CS…). In Valorant: Settings › Crosshair › the copy icon. In CS2: Settings › Game › Crosshair › Share or import.").color(DIM).size(13.0));
                    ui.add_space(6.0);
                    ui.add(egui::TextEdit::multiline(text).hint_text("Paste here (Ctrl+V)").desired_rows(3).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7))).request_focus();
                    ui.add_space(6.0);
                    let parsed = if text.trim().is_empty() { None } else { Some(read_code(text)) };
                    match &parsed {
                        Some(Ok((kind, d))) => {
                            let what: Vec<String> = d.layers.iter().map(|l| l.label()).collect();
                            ui.label(egui::RichText::new(format!("{kind}: {}", what.join(", "))).color(GOOD).size(13.0));
                        }
                        Some(Err(e)) => {
                            ui.label(egui::RichText::new(e).color(Color32::from_rgb(248, 113, 113)).size(13.0));
                        }
                        None => {}
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let ok = matches!(parsed, Some(Ok(_)));
                        let open = ui.add_enabled(ok, egui::Button::new(egui::RichText::new("Open in designer").font(semi(14.0)).color(ON_ACCENT)).fill(ACCENT)).clicked();
                        if ok && open {
                            if let Some(Ok((_, mut d))) = parsed {
                                d.name = unique_name(&d.name);
                                action = Some(Box::new(move |a| a.open_designer(d, None)));
                                close = true;
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::DevMode => {
                window("Turn on Developer Mode?").show(ctx, |ui| {
                    ui.set_max_width(460.0);
                    ui.label("Windows only installs Game Bar widgets that aren't from the Microsoft Store when Developer Mode is on, and it's off on this PC.");
                    ui.add_space(6.0);
                    ui.label("Crosshair R can turn it on for you. Windows will ask for admin permission once.");
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("What it changes: this PC can install apps from outside the Microsoft Store (like this widget), and a few developer options open up. You can turn it off any time in Settings › System › For developers; the widget then stops working until it's on again.").color(DIM).size(13.0));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if primary(ui, "Yes, turn it on and install") {
                            close = true;
                            action = Some(Box::new(|a| {
                                if let Some(ctx) = a.ctx_for_jobs.clone() {
                                    a.widget_job_with(&ctx, true, true);
                                }
                            }));
                        }
                        if ui.button("I'll do it in Settings").on_hover_text("Opens Settings › System › For developers. Turn on Developer Mode there, then come back and click Try again.").clicked() {
                            crate::install::open_developer_settings();
                        }
                        if ui.button("Try again").clicked() {
                            close = true;
                            action = Some(Box::new(|a| {
                                let ctx = a.ctx_for_jobs.clone();
                                if let Some(ctx) = ctx {
                                    a.start_widget_job(&ctx, true);
                                }
                            }));
                        }
                        if ui.button("No thanks").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::RemoveWidget => {
                window("Remove the Game Bar widget").show(ctx, |ui| {
                    ui.label("Removes the Crosshair R widget from Game Bar. Your crosshairs and settings stay; Overlay mode still works.");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary(ui, "Remove") {
                            close = true;
                            action = Some(Box::new(|a| {
                                if let Some(ctx) = a.ctx_for_jobs.clone() {
                                    a.start_widget_job(&ctx, false);
                                }
                            }));
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::Delete { name } => {
                let name = name.clone();
                window("Delete crosshair").show(ctx, |ui| {
                    ui.label(format!("Move \"{name}\" to the Recycle Bin?"));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary(ui, "Delete") {
                            action = Some(Box::new(move |a| a.delete(&name)));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::NewCategory { text, add } => {
                let add = add.clone();
                window("New category").show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(text).hint_text("Name, e.g. Shooters").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7))).request_focus();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if (primary(ui, "Create") || enter) && !text.trim().is_empty() {
                            let t = text.trim().to_string();
                            action = Some(Box::new(move |a| {
                                let mut l = a.library.clone();
                                if !l.categories.iter().any(|c| c.name == t) {
                                    l.categories.push(Category { name: t.clone(), items: add.into_iter().collect() });
                                }
                                a.set_library(l);
                                a.filter = Filter::Category(t);
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::RenameCategory { from, text } => {
                let from = from.clone();
                window("Rename category").show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7))).request_focus();
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if (primary(ui, "Rename") || enter) && !text.trim().is_empty() {
                            let t = text.trim().to_string();
                            action = Some(Box::new(move |a| {
                                let mut l = a.library.clone();
                                for c in &mut l.categories {
                                    if c.name == from {
                                        c.name = t.clone();
                                    }
                                }
                                a.set_library(l);
                                if a.filter == Filter::Category(from) {
                                    a.filter = Filter::Category(t);
                                }
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Dialog::Discard { design, file } => {
                let (design, file) = (design.clone(), file.clone());
                window("Unsaved changes").show(ctx, |ui| {
                    ui.label("The crosshair in the designer has changes that aren't saved. Discard them?");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary(ui, "Discard") {
                            action = Some(Box::new(move |a| {
                                a.designer = Some(Designer::new(design, file));
                                a.page = Page::Designer;
                            }));
                            close = true;
                        }
                        if ui.button("Keep editing").clicked() {
                            action = Some(Box::new(|a| a.page = Page::Designer));
                            close = true;
                        }
                    });
                });
            }
            Dialog::DeleteCategory { name } => {
                let name = name.clone();
                window("Delete category").show(ctx, |ui| {
                    ui.label(format!("Delete the category \"{name}\"? Its crosshairs stay in your library."));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if primary(ui, "Delete") {
                            action = Some(Box::new(move |a| {
                                let mut l = a.library.clone();
                                l.categories.retain(|c| c.name != name);
                                a.set_library(l);
                                a.filter = Filter::All;
                            }));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
        }
        if esc {
            close = true;
        }
        if close {
            self.dialog = Dialog::None;
        }
        if let Some(f) = action {
            f(self);
        }
    }
}

pub(crate) fn section_title(ui: &mut egui::Ui, t: &str) {
    ui.add_space(14.0);
    ui.label(egui::RichText::new(t).font(semi(12.0)).color(DIM));
    ui.add_space(2.0);
}

/// A settings row: title and description on the left, the control on the right, a line under it.
pub(crate) fn row(ui: &mut egui::Ui, title: &str, desc: &str, control: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let h = if desc.is_empty() { 50.0 } else { 64.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    if desc.is_empty() {
        p.text(rect.left_center(), Align2::LEFT_CENTER, title, semi(15.5), TEXT);
    } else {
        p.text(Pos2::new(rect.left(), rect.center().y - 10.0), Align2::LEFT_CENTER, title, semi(15.5), TEXT);
        p.text(Pos2::new(rect.left(), rect.center().y + 11.0), Align2::LEFT_CENTER, desc, body(13.5), DIM);
    }
    p.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
    let ctrl = Rect::from_min_max(Pos2::new(rect.right() - 380.0, rect.top()), Pos2::new(rect.right() - 2.0, rect.bottom()));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ctrl).layout(egui::Layout::right_to_left(egui::Align::Center)));
    control(&mut c);
}

impl eframe::App for CrosshairApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // CROSSHAIR_POINTER=x,y: a pointer at (x, y) once, to test hover (debugging)
        // CROSSHAIR_CLICK=x,y: a click there once the window has settled (debugging)
        if let Ok(v) = std::env::var("CROSSHAIR_CLICK") {
            let n = ctx.cumulative_pass_nr();
            let mut it = v.split(',').filter_map(|n| n.trim().parse::<f32>().ok());
            if let (Some(x), Some(y), true) = (it.next(), it.next(), (20..=22).contains(&n)) {
                let pos = Pos2::new(x, y);
                raw.events.push(egui::Event::PointerMoved(pos));
                if n > 20 {
                    raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: n == 21, modifiers: Default::default() });
                }
            }
            if n <= 22 {
                ctx.request_repaint();
            }
        }
        if ctx.cumulative_pass_nr() == 2 {
            if let Ok(v) = std::env::var("CROSSHAIR_POINTER") {
                let mut it = v.split(',').filter_map(|n| n.trim().parse::<f32>().ok());
                if let (Some(x), Some(y)) = (it.next(), it.next()) {
                    raw.events.push(egui::Event::PointerMoved(Pos2::new(x, y)));
                }
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        CHROME.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if !self.window_styled {
            self.window_styled = true;
            if std::env::var("CROSSHAIR_NOSTYLE").is_err() {
                style_window(frame);
            }
        }
        if std::env::var("CROSSHAIR_DEBUG").is_ok() {
            let n = ctx.cumulative_pass_nr();
            if n % 10 == 0 {
                let why = ctx.repaint_causes().iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ");
                let _ = std::fs::write(data_dir().join("app.log"), format!("pass {n}: {why}\r\n"));
            }
        }
        if self.changed.swap(false, Ordering::Relaxed) {
            self.refresh(ctx);
        }
        if self.ctx_for_jobs.is_none() {
            self.ctx_for_jobs = Some(ctx.clone());
        }
        self.poll_widget_job();
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if !dropped.is_empty() {
            self.import_dropped(dropped);
        }
        let focused = ctx.input(|i| i.viewport().focused.unwrap_or(true));
        if focused != self.focused {
            self.focused = focused;
            if !focused {
                trim_memory();
            }
        }

        egui::SidePanel::left("nav")
            .exact_width(SIDEBAR_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(CHROME).inner_margin(egui::Margin { left: 14, right: 14, top: 0, bottom: 0 }))
            .show(ctx, |ui| self.sidebar(ui));

        egui::TopBottomPanel::top("titlebar").exact_height(TITLE_H).show_separator_line(false).frame(egui::Frame::NONE.fill(CHROME)).show(ctx, |ui| {
            let strip = ui.max_rect();
            let buttons = Self::window_buttons(ui, strip);
            Self::drag_area(ui, Rect::from_min_max(strip.min, Pos2::new(strip.right() - buttons, strip.bottom())));
        });

        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(CHROME)).show(ctx, |ui| {
            // the content sheet, rounded at its top-left corner
            let sheet = ui.max_rect();
            ui.painter().rect_filled(sheet, CornerRadius { nw: 16, ne: 0, sw: 0, se: 0 }, CONTENT);
            let inner = sheet.shrink2(Vec2::new(32.0, 26.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            match self.page {
                Page::Crosshairs => self.crosshairs_page(&mut child),
                Page::Settings => self.settings_page(&mut child),
                Page::Designer => {
                    if self.designer.is_none() {
                        let active = self.settings.active.clone();
                        self.edit(&active);
                    }
                    let act = self.designer.as_mut().and_then(|d| d.ui(&mut child));
                    match act {
                        Some(designer::Action::Save { and_use }) => self.designer_save(and_use, false),
                        Some(designer::Action::SaveCopy) => self.designer_save(false, true),
                        None => {}
                    }
                    if !self.message.is_empty() {
                        self.toast(ctx);
                    }
                }
                Page::Games => {
                    self.header(&mut child, "Games");
                    child.add_space(16.0);
                    let names: Vec<String> = self.items.iter().map(|i| i.name.clone()).collect();
                    let (mut rules, mut settings) = (self.rules.clone(), self.settings.clone());
                    if self.games_page.ui(&mut child, &mut rules, &mut settings, &names) {
                        if rules != self.rules {
                            save_rules(&rules);
                            self.rules = rules;
                        }
                        self.set_settings(settings);
                    }
                }
                Page::Keybinds => {
                    self.header(&mut child, "Keybinds");
                    child.add_space(6.0);
                    let names: Vec<String> = self.items.iter().map(|i| i.name.clone()).collect();
                    let mut keys = self.keys.clone();
                    let (changed, act) = self.keys_page.ui(&mut child, &mut keys, &names, &self.library);
                    if changed && keys != self.keys {
                        save_keys(&keys);
                        self.keys = keys;
                    }
                    match act {
                        Some(keyspage::Action::RandomNow) => {
                            if let Some(n) = random_pick(&self.keys.pool, &self.settings.active) {
                                let mut s = self.settings.clone();
                                s.active = n.clone();
                                self.set_settings(s);
                                self.message = format!("Now using {n}.");
                            }
                        }
                        Some(keyspage::Action::Generate(d)) => self.open_designer(d, None),
                        None => {}
                    }
                    if !self.message.is_empty() {
                        self.toast(ctx);
                    }
                }
            }
        });
        let on_designer = self.page == Page::Designer;
        if let Some(d) = &mut self.designer {
            d.sync_preview(ctx, on_designer);
        }
        self.dialogs(ctx);
        self.resize_edges(ctx);
        if std::env::var("CROSSHAIR_DEBUG").is_ok() && ctx.cumulative_pass_nr() == 60 {
            let diff = ctx.viewport(|v| {
                let mut out = String::new();
                for (layer, ws) in v.this_pass.widgets.layers() {
                    for w in ws {
                        match v.prev_pass.widgets.get(w.id) {
                            None => out += &format!("new {:?} {:?} {:?}\r\n", layer, w.id, w.rect),
                            Some(o) if o != w => out += &format!("moved {:?} {:?} -> {:?} sense {:?}/{:?}\r\n", w.id, o.rect, w.rect, o.sense, w.sense),
                            _ => {}
                        }
                    }
                }
                out
            });
            let _ = std::fs::write(data_dir().join("diff.log"), diff);
        }
    }
}

/// The window's icon: our mark, a crosshair in the accent color.
fn window_icon() -> egui::IconData {
    let d = Design {
        layers: vec![crate::design::Layer::Lines(crate::design::Lines { length: 9, thickness: 3, gap: 3, color: "#38CDC4".into(), ..Default::default() })],
        ..Design::default()
    };
    let img = render::render(&d);
    // straight alpha for the window icon
    let mut rgba = img.rgba.clone();
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    egui::IconData { rgba, width: img.w, height: img.h }
}

/// Brings an already open app window to the front. True if there was one.
fn focus_existing() -> bool {
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        CreateMutexW(std::ptr::null(), 1, wide("Local\\CrosshairApp").as_ptr());
        if GetLastError() != windows_sys::Win32::Foundation::ERROR_ALREADY_EXISTS {
            return false;
        }
        let h = FindWindowW(std::ptr::null(), wide(WINDOW_TITLE).as_ptr());
        if !h.is_null() {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
        true
    }
}

pub const WINDOW_TITLE: &str = "Crosshair R";

pub fn run() {
    if focus_existing() {
        return;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_decorations(false)
            .with_resizable(true)
            .with_inner_size([1260.0, 800.0])
            .with_min_inner_size([980.0, 600.0])
            .with_drag_and_drop(true)
            .with_icon(window_icon()),
        ..Default::default()
    };
    let _ = eframe::run_native(WINDOW_TITLE, options, Box::new(|cc| Ok(Box::new(CrosshairApp::new(cc)))));
}
