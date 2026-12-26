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

// ---------------------------------------------------------------- look (Obsidian / Linear Dark UI)

pub(crate) const ACCENT: Color32 = Color32::from_rgb(249, 115, 58); // luminous rust orange
pub(crate) const ON_ACCENT: Color32 = Color32::from_rgb(24, 10, 4);
pub(crate) const CHROME: Color32 = Color32::from_rgb(8, 9, 12); // obsidian base & top bar
pub(crate) const CARD: Color32 = Color32::from_rgb(20, 23, 31);
pub(crate) const CARD_HOVER: Color32 = Color32::from_rgb(28, 33, 45);
pub(crate) const TRACK: Color32 = Color32::from_rgb(14, 16, 22); // dark pill/segmented container
pub(crate) const NAV_ACTIVE: Color32 = Color32::from_rgb(31, 37, 50);
pub(crate) const SELECTED_BG: Color32 = Color32::from_rgb(38, 22, 16); // subtle deep rust tint
pub(crate) const WELL: Color32 = Color32::from_rgb(11, 13, 18);
pub(crate) const LINE: Color32 = Color32::from_rgb(33, 37, 48);
pub(crate) const LINE_STRONG: Color32 = Color32::from_rgb(52, 58, 74);
pub(crate) const TEXT: Color32 = Color32::from_rgb(243, 245, 248);
pub(crate) const DIM: Color32 = Color32::from_rgb(154, 163, 178);
pub(crate) const MUTED: Color32 = Color32::from_rgb(103, 112, 130);
pub(crate) const STAR: Color32 = Color32::from_rgb(251, 191, 36);
pub(crate) const GOOD: Color32 = Color32::from_rgb(62, 224, 130);
pub(crate) const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub(crate) const CLOSE_RED: Color32 = Color32::from_rgb(220, 38, 38);

pub(crate) const TOPBAR_H: f32 = 54.0;
const CARD_W: f32 = 176.0;
const CARD_H: f32 = 156.0;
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
    logo: Option<TextureHandle>,
    startup: bool,
    message: String,
    focused: bool,
    window_styled: bool,
    window_bounds: Option<WindowBounds>,
    saved_window_bounds: Option<WindowBounds>,
    bounds_dirty_at: Option<std::time::Instant>,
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
    v.panel_fill = CHROME;
    v.window_fill = Color32::from_rgb(16, 19, 26);
    v.window_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    v.extreme_bg_color = WELL;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.linear_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.hyperlink_color = ACCENT;
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(12);
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(150),
    };
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(9);
        w.bg_stroke = Stroke::new(1.0_f32, LINE);
    }
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(24, 28, 38);
    v.widgets.inactive.bg_fill = Color32::from_rgb(44, 51, 66);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(33, 39, 52);
    v.widgets.hovered.bg_fill = Color32::from_rgb(66, 76, 98);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(46, 32, 26);
    v.widgets.active.bg_fill = Color32::from_rgb(90, 102, 128);
    v.widgets.open.weak_bg_fill = Color32::from_rgb(33, 39, 52);
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.menu_margin = egui::Margin::same(8);
        s.spacing.menu_spacing = 6.0;
        // Sleek Obsidian floating scrollbars: invisible until hovered/scrolling, dark slate thumb, zero layout shift.
        s.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 6.0,
            handle_min_length: 28.0,
            bar_inner_margin: 4.0,
            bar_outer_margin: 2.0,
            floating_width: 4.0,
            floating_allocated_width: 0.0,
            foreground_color: false,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.0,
            active_handle_opacity: 0.85,
            interact_handle_opacity: 1.0,
        };
        s.text_styles.insert(egui::TextStyle::Body, body(14.0));
        s.text_styles.insert(egui::TextStyle::Button, body(14.0));
        s.text_styles.insert(egui::TextStyle::Heading, bold(22.0));
    });
}

/// Obsidian glass card container with 1px crisp hairline border.
pub(crate) fn glass_panel(ui: &mut egui::Ui, pad: egui::Margin, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(CARD)
        .corner_radius(14)
        .stroke(Stroke::new(1.0_f32, LINE))
        .inner_margin(pad)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn menu_section(ui: &mut egui::Ui, title: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    ui.painter().text(Pos2::new(r.left() + 10.0, r.center().y + 1.0), Align2::LEFT_CENTER, title, semi(10.5), MUTED);
}

fn menu_sep(ui: &mut egui::Ui) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 11.0), Sense::hover());
    ui.painter().hline((r.left() + 6.0)..=(r.right() - 6.0), r.center().y, Stroke::new(1.0_f32, LINE));
}

fn menu_tip(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(TRACK)
        .corner_radius(8)
        .stroke(Stroke::new(1.0_f32, LINE))
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(egui::RichText::new(text).font(body(11.5)).color(DIM));
        });
}

fn menu_item(ui: &mut egui::Ui, title: &str, hint: &str, danger: bool, enabled: bool) -> egui::Response {
    let w = ui.available_width();
    let h = if hint.is_empty() { 32.0 } else { 44.0 };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    let hot = enabled && resp.hovered();
    let p = ui.painter();
    if hot {
        let fill = if danger { Color32::from_rgb(48, 22, 26) } else { CARD_HOVER };
        p.rect_filled(r, 8.0, fill);
    }
    let tc = if !enabled {
        MUTED
    } else if danger {
        DANGER
    } else if hot {
        Color32::WHITE
    } else {
        TEXT
    };
    if hint.is_empty() {
        p.text(Pos2::new(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, title, semi(13.0), tc);
    } else {
        p.text(Pos2::new(r.left() + 10.0, r.center().y - 7.5), Align2::LEFT_CENTER, title, semi(13.0), tc);
        p.text(Pos2::new(r.left() + 10.0, r.center().y + 8.5), Align2::LEFT_CENTER, hint, body(11.5), if hot { DIM } else { MUTED });
    }
    resp
}

/// Smooth premultiplied radial glow (no outer fringe/seam in egui GL shaders).
fn paint_radial_glow(p: &egui::Painter, center: Pos2, rx: f32, ry: f32, premul_center: Color32) {
    let segs = 32usize;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, premul_center);
    for i in 0..=segs {
        let a = std::f32::consts::TAU * (i as f32) / (segs as f32);
        mesh.colored_vertex(Pos2::new(center.x + rx * a.cos(), center.y + ry * a.sin()), Color32::TRANSPARENT);
    }
    for i in 0..segs {
        mesh.add_triangle(0, (i + 1) as u32, (i + 2) as u32);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn paint_ambient_bg(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, 0.0, CHROME);
    paint_radial_glow(
        p,
        Pos2::new(rect.left() + rect.width() * 0.16, rect.top() - 20.0),
        rect.width() * 0.50,
        320.0,
        Color32::from_rgba_premultiplied(36, 16, 8, 36),
    );
    paint_radial_glow(
        p,
        Pos2::new(rect.left() + rect.width() * 0.86, rect.top() - 30.0),
        rect.width() * 0.44,
        300.0,
        Color32::from_rgba_premultiplied(10, 18, 34, 34),
    );
}

// ---------------------------------------------------------------- small drawn widgets and icons

/// An on/off switch
pub(crate) fn toggle(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(42.0, 23.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let r = rect.height() / 2.0;
    let fill = if *on { ACCENT } else { Color32::from_rgb(44, 50, 64) };
    ui.painter().rect_filled(rect, r, fill);
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), r - 3.5, if *on { ON_ACCENT } else { Color32::WHITE });
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A row of options, the chosen one filled with the accent color
pub(crate) fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let font = semi(13.5);
    let pad = Vec2::new(13.0, 0.0);
    let h = 34.0;
    let widths: Vec<f32> = options.iter().map(|(_, l)| ui.fonts(|f| f.layout_no_wrap(l.to_string(), font.clone(), TEXT).size().x) + pad.x * 2.0).collect();
    let total = widths.iter().sum::<f32>() + 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, h), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, TRACK);
    ui.painter().rect_stroke(rect, 10.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
    let mut x = rect.left() + 4.0;
    let mut changed = false;
    for ((v, label), w) in options.iter().zip(widths) {
        let r = Rect::from_min_size(Pos2::new(x, rect.top() + 4.0), Vec2::new(w, h - 8.0));
        let resp = ui.interact(r, ui.id().with(label), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let selected = *value == *v;
        if selected {
            ui.painter().rect_filled(r, 7.0, ACCENT);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, 7.0, CARD_HOVER);
        }
        let col = if selected { ON_ACCENT } else if resp.hovered() { TEXT } else { DIM };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *label, font.clone(), col);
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
    let area_px = area.width().min(area.height()) * ppp;
    let max_dim = item.w.max(item.h).max(1) as f32;
    let scale = if max_dim > area_px {
        (area_px / max_dim).max(0.1)
    } else {
        (area_px / max_dim).floor().clamp(1.0, max_scale as f32)
    };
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
        let border: u32 = 0x002E241E; // COLORREF (BGR) of obsidian rgb(30, 36, 46)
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
            logo: None,
            startup: startup_enabled(),
            message: String::new(),
            focused: true,
            window_styled: false,
            window_bounds: load_window_bounds(),
            saved_window_bounds: load_window_bounds(),
            bounds_dirty_at: None,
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

    /// Remembers the window's position, size, and maximized state (debounced, 0% idle CPU).
    fn track_window_bounds(&mut self, ctx: &egui::Context) {
        let vp = ctx.input(|i| i.viewport().clone());
        if vp.minimized.unwrap_or(false) {
            return;
        }
        let maximized = vp.maximized.unwrap_or(false);
        let mut next = self.window_bounds.unwrap_or(WindowBounds {
            x: 120.0,
            y: 80.0,
            width: 1260.0,
            height: 800.0,
            maximized: false,
        });
        if maximized {
            next.maximized = true;
        } else {
            let Some(outer) = vp.outer_rect else { return };
            let size = vp.inner_rect.map(|r| r.size()).unwrap_or_else(|| outer.size());
            if size.x < 980.0
                || size.y < 600.0
                || !outer.min.x.is_finite()
                || !outer.min.y.is_finite()
                || outer.min.x < -10000.0
                || outer.min.y < -10000.0
            {
                return;
            }
            next = WindowBounds {
                x: outer.min.x.round(),
                y: outer.min.y.round(),
                width: size.x.round(),
                height: size.y.round(),
                maximized: false,
            };
        }
        if self.window_bounds != Some(next) {
            self.window_bounds = Some(next);
            self.bounds_dirty_at = Some(std::time::Instant::now());
        }
        if let (Some(at), Some(b)) = (self.bounds_dirty_at, self.window_bounds) {
            if self.saved_window_bounds == Some(b) {
                self.bounds_dirty_at = None;
            } else {
                let delay = std::time::Duration::from_millis(450);
                let dragging = ctx.input(|i| i.pointer.any_down());
                if !dragging && at.elapsed() >= delay {
                    save_window_bounds(&b);
                    self.saved_window_bounds = Some(b);
                    self.bounds_dirty_at = None;
                } else {
                    ctx.request_repaint_after(delay.saturating_sub(at.elapsed()).max(std::time::Duration::from_millis(60)));
                }
            }
        }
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
    fn drag_area(ui: &egui::Ui, mut rect: Rect) {
        let max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        if !max {
            let screen = ui.ctx().screen_rect();
            rect = Rect::from_min_max(
                Pos2::new(rect.left().max(screen.left() + EDGE), rect.top().max(screen.top() + EDGE)),
                Pos2::new(rect.right().min(screen.right() - EDGE), rect.bottom()),
            );
        }
        if rect.width() <= 1.0 || rect.height() <= 1.0 {
            return;
        }
        let resp = ui.interact(rect, ui.id().with("drag").with(rect.min.x as i32), Sense::click_and_drag());
        if resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if resp.double_clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        }
    }

    /// Minimize, maximize / restore, close: our own, drawn as thin lines.
    fn window_buttons(ui: &mut egui::Ui, strip: Rect) -> f32 {
        let ctx = ui.ctx().clone();
        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let w = 44.0;
        let mut x = strip.right();
        for which in [2, 1, 0] {
            x -= w;
            let r = Rect::from_min_size(Pos2::new(x, strip.top()), Vec2::new(w, strip.height()));
            let hit = if max {
                r
            } else {
                Rect::from_min_max(
                    Pos2::new(r.left(), r.top() + EDGE),
                    Pos2::new(if which == 2 { r.right() - EDGE } else { r.right() }, r.bottom()),
                )
            };
            let resp = ui.interact(hit, ui.id().with(("winbtn", which)), Sense::click());
            let hot = resp.hovered();
            let p = ui.painter();
            if hot {
                p.rect_filled(r, 0.0, if which == 2 { CLOSE_RED } else { CARD_HOVER });
            }
            let c = r.center();
            let col = if hot { Color32::WHITE } else { DIM };
            let s = Stroke::new(1.1_f32, col);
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
                        p.rect_stroke(Rect::from_center_size(c, Vec2::splat(9.5)), 1.5, s, StrokeKind::Middle);
                    }
                }
                _ => {
                    p.line_segment([c + Vec2::new(-4.5, -4.5), c + Vec2::new(4.5, 4.5)], s);
                    p.line_segment([c + Vec2::new(4.5, -4.5), c + Vec2::new(-4.5, 4.5)], s);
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

    // ------------------------------------------------------------ unified frameless top bar (Switchblade style)

    fn topbar(&mut self, ui: &mut egui::Ui, modal_open: bool) {
        let strip = ui.max_rect();
        let p = ui.painter();
        p.rect_filled(strip, 0.0, Color32::from_rgb(10, 11, 15));
        p.hline(strip.x_range(), strip.bottom() - 0.5, Stroke::new(1.0_f32, LINE));

        // Right-aligned window controls first so we know remaining space
        let win_w = Self::window_buttons(ui, strip);
        let right_edge = strip.right() - win_w - 10.0;

        // Left: brand lockup (logo + title), draggable
        let logo = self
            .logo
            .get_or_insert_with(|| {
                ui.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([64, 64], LOGO), egui::TextureOptions::LINEAR)
            })
            .id();
        let brand_r = Rect::from_min_size(strip.min, Vec2::new(148.0, strip.height()));
        Self::drag_area(ui, brand_r);
        let p = ui.painter();
        let mark = Pos2::new(strip.left() + 30.0, strip.center().y);
        p.image(logo, Rect::from_center_size(mark, Vec2::splat(28.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        p.text(Pos2::new(mark.x + 22.0, strip.center().y - 1.0), Align2::LEFT_CENTER, "Crosshair R", bold(15.5), TEXT);

        // Segmented top navigation pill container
        let nav_x = brand_r.right() + 10.0;
        let pages: [(Page, Icon, &str, Option<usize>); 5] = [
            (Page::Crosshairs, Icon::Crosshair, "Crosshairs", Some(self.items.len())),
            (Page::Designer, Icon::Designer, "Designer", None),
            (Page::Games, Icon::Games, "Games", Some(self.rules.rules.len())),
            (Page::Keybinds, Icon::Keybinds, "Keybinds", None),
            (Page::Settings, Icon::Settings, "Settings", None),
        ];
        let nav_h = 36.0;
        let nav_top = strip.center().y - nav_h / 2.0;
        let mut widths = Vec::with_capacity(pages.len());
        for (_, _, label, count) in &pages {
            let lw = ui.fonts(|f| f.layout_no_wrap((*label).to_string(), semi(13.0), TEXT).size().x);
            let cw = count.map_or(0.0, |n| ui.fonts(|f| f.layout_no_wrap(n.to_string(), semi(11.0), MUTED).size().x) + 7.0);
            widths.push(32.0 + lw + cw + 10.0);
        }
        let nav_total_w = widths.iter().sum::<f32>() + (pages.len() as f32 - 1.0) * 2.0 + 6.0;
        let nav_rect = Rect::from_min_size(Pos2::new(nav_x, nav_top), Vec2::new(nav_total_w, nav_h));
        let p = ui.painter();
        p.rect_filled(nav_rect, 10.0, TRACK);
        p.rect_stroke(nav_rect, 10.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);

        let mut x = nav_rect.left() + 3.0;
        for ((page, ic, label, count), w) in pages.into_iter().zip(widths) {
            let r = Rect::from_min_size(Pos2::new(x, nav_rect.top() + 3.0), Vec2::new(w, nav_h - 6.0));
            let sense = if modal_open { Sense::hover() } else { Sense::click() };
            let resp = ui.interact(r, ui.id().with(("topnav", label)), sense);
            let resp = if modal_open { resp } else { resp.on_hover_cursor(egui::CursorIcon::PointingHand) };
            let selected = self.page == page;
            let hovered = !modal_open && resp.hovered();
            let p = ui.painter();
            if selected {
                p.rect_filled(r, 7.0, NAV_ACTIVE);
                p.rect_stroke(r, 7.0, Stroke::new(1.0_f32, LINE_STRONG), StrokeKind::Inside);
            } else if hovered {
                p.rect_filled(r, 7.0, CARD_HOVER);
            }
            let ic_col = if selected { ACCENT } else if hovered { TEXT } else { DIM };
            let txt_col = if selected { Color32::WHITE } else if hovered { TEXT } else { DIM };
            icon(p, Pos2::new(r.left() + 16.0, r.center().y), ic, ic_col);
            let galley = p.layout_no_wrap(label.to_string(), if selected { semi(13.0) } else { body(13.0) }, txt_col);
            let text_x = r.left() + 30.0;
            let text_w = galley.size().x;
            p.galley(Pos2::new(text_x, r.center().y - galley.size().y / 2.0), galley, txt_col);
            if let Some(n) = count {
                p.text(
                    Pos2::new(text_x + text_w + 6.0, r.center().y),
                    Align2::LEFT_CENTER,
                    n.to_string(),
                    semi(11.0),
                    if selected { ACCENT } else { MUTED },
                );
            }
            if !modal_open && resp.clicked() {
                self.keys_page.cancel_capture();
                self.games_page.close_picker();
                if page == Page::Designer && self.designer.is_none() {
                    self.edit(&self.settings.active.clone());
                } else {
                    self.page = page;
                }
            }
            x += w + 2.0;
        }

        // Right side: always keep quick On/Off toggle visible; show active crosshair pill when space allows
        let toggle_w = 42.0;
        let tog_x = right_edge - toggle_w;
        let active_name = shorten(&self.settings.active, 16);
        let name_w = ui.fonts(|f| f.layout_no_wrap(active_name.clone(), semi(12.5), TEXT).size().x);
        let pill_w = (47.0 + name_w + 14.0).clamp(116.0, 210.0);
        let pill_x = tog_x - 10.0 - pill_w;
        let show_pill = pill_x >= nav_rect.right() + 14.0;

        // Draggable spacer between nav and leftmost right-side control
        let right_start = if show_pill { pill_x } else { tog_x };
        if right_start > nav_rect.right() + 10.0 {
            Self::drag_area(ui, Rect::from_min_max(Pos2::new(nav_rect.right() + 4.0, strip.top()), Pos2::new(right_start - 6.0, strip.bottom())));
        }

        if show_pill {
            let pill_r = Rect::from_min_size(Pos2::new(pill_x, strip.center().y - 16.0), Vec2::new(pill_w, 32.0));
            let pill_sense = if modal_open { Sense::hover() } else { Sense::click() };
            let pill_resp = ui.interact(pill_r, ui.id().with("active-pill"), pill_sense);
            let pill_resp = if modal_open { pill_resp } else { pill_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Current active crosshair") };
            let hot = !modal_open && pill_resp.hovered();
            let p = ui.painter();
            p.rect_filled(pill_r, 16.0, if hot { CARD_HOVER } else { CARD });
            p.rect_stroke(pill_r, 16.0, Stroke::new(1.0_f32, if hot { LINE_STRONG } else { LINE }), StrokeKind::Inside);

            let thumb = Rect::from_center_size(Pos2::new(pill_r.left() + 17.0, pill_r.center().y), Vec2::splat(22.0));
            p.rect_filled(thumb, 11.0, WELL);
            if let Some(it) = self.items.iter().find(|i| i.name == self.settings.active) {
                let tp = ui.painter_at(thumb);
                draw_preview(ui, &tp, thumb.shrink(2.0), it, 1);
            }
            let dot_col = if self.settings.enabled { GOOD } else { MUTED };
            let dot_c = Pos2::new(thumb.right() + 10.0, pill_r.center().y);
            if self.settings.enabled {
                p.circle_filled(dot_c, 5.5, Color32::from_rgba_premultiplied(12, 44, 26, 48));
            }
            p.circle_filled(dot_c, 3.3, dot_col);
            let text_clip = Rect::from_min_max(Pos2::new(dot_c.x + 7.0, pill_r.top()), Pos2::new(pill_r.right() - 8.0, pill_r.bottom()));
            ui.painter_at(text_clip).text(Pos2::new(dot_c.x + 9.0, pill_r.center().y), Align2::LEFT_CENTER, active_name, semi(12.5), TEXT);
            if !modal_open && pill_resp.clicked() {
                self.keys_page.cancel_capture();
                self.games_page.close_picker();
                self.page = Page::Crosshairs;
            }
        }

        // Quick global On/Off toggle right beside the window buttons
        if tog_x > nav_rect.right() + 6.0 {
            let tog_r = Rect::from_min_size(Pos2::new(tog_x, strip.center().y - 11.5), Vec2::new(toggle_w, 23.0));
            let mut s = self.settings.clone();
            let mut tu = ui.new_child(egui::UiBuilder::new().max_rect(tog_r).layout(egui::Layout::left_to_right(egui::Align::Center)));
            tu.add_enabled_ui(!modal_open, |ui| {
                toggle(ui, &mut s.enabled).on_hover_text("Toggle crosshair visibility on/off");
            });
            self.set_settings(s);
        }
    }

    // ------------------------------------------------------------ page header & status pills

    fn status_pills(&self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(7.0, 4.0);
            for (good, text) in self.status_line() {
                let font = semi(11.5);
                let tw = ui.fonts(|f| f.layout_no_wrap(text.clone(), font.clone(), TEXT).size().x);
                let (r, _) = ui.allocate_exact_size(Vec2::new(tw + 24.0, 23.0), Sense::hover());
                let p = ui.painter();
                let (bg, stroke, tc) = if good {
                    (Color32::from_rgb(16, 40, 28), Color32::from_rgb(32, 92, 58), Color32::from_rgb(134, 239, 172))
                } else {
                    (Color32::from_rgb(20, 24, 33), LINE, DIM)
                };
                p.rect_filled(r, 11.5, bg);
                p.rect_stroke(r, 11.5, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
                let dc = Pos2::new(r.left() + 10.0, r.center().y);
                if good {
                    p.circle_filled(dc, 3.0, GOOD);
                } else {
                    p.circle_stroke(dc, 2.8, Stroke::new(1.1_f32, MUTED));
                }
                p.text(Pos2::new(dc.x + 7.0, r.center().y), Align2::LEFT_CENTER, text, font, tc);
            }
        });
    }

    /// Compact Obsidian page header: display title, live status pills, and optional display mode selector.
    fn header(&mut self, ui: &mut egui::Ui, title: &str, show_mode_switch: bool) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(title).font(bold(26.0)).color(TEXT));
            if show_mode_switch {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut s = self.settings.clone();
                    segmented(ui, &mut s.mode, &[(Mode::GameBar, "Game Bar"), (Mode::Overlay, "Overlay")]);
                    self.set_settings(s);
                });
            }
        });
        ui.add_space(6.0);
        self.status_pills(ui);
        if self.settings.mode == Mode::GameBar && (self.widget_needed() || self.widget_job.is_some()) && crate::install::packed() {
            ui.add_space(8.0);
            self.widget_button(ui);
        }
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
        // Spotlight hero card for the currently active crosshair (Switchblade style)
        egui::Frame::NONE
            .fill(CARD)
            .corner_radius(16)
            .stroke(Stroke::new(1.0_f32, LINE_STRONG))
            .inner_margin(egui::Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    // Active crosshair preview well
                    let (well, well_resp) = ui.allocate_exact_size(Vec2::splat(60.0), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(well, 12.0, WELL);
                    p.rect_stroke(well, 12.0, Stroke::new(1.0_f32, if well_resp.hovered() { ACCENT } else { LINE_STRONG }), StrokeKind::Inside);
                    if let Some(it) = self.items.iter().find(|i| i.name == self.settings.active) {
                        let wp = ui.painter_at(well);
                        draw_preview(ui, &wp, well.shrink(6.0), it, 4);
                    }
                    if well_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Edit active crosshair in Designer").clicked() {
                        let name = self.settings.active.clone();
                        self.edit(&name);
                    }
                    ui.add_space(12.0);

                    // Active crosshair name + ACTIVE / HIDDEN pill
                    ui.vertical(|ui| {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(shorten(&self.settings.active, 24)).font(bold(22.0)).color(Color32::WHITE));
                            ui.add_space(6.0);
                            let badge = if self.settings.enabled { "ACTIVE" } else { "HIDDEN" };
                            let (bg, stroke, tc) = if self.settings.enabled {
                                (SELECTED_BG, ACCENT, ACCENT)
                            } else {
                                (TRACK, LINE, DIM)
                            };
                            let g = ui.fonts(|f| f.layout_no_wrap(badge.into(), semi(10.5), tc));
                            let (br, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 14.0, 20.0), Sense::hover());
                            ui.painter().rect_filled(br, 6.0, bg);
                            ui.painter().rect_stroke(br, 6.0, Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
                            ui.painter().galley(br.center() - g.size() / 2.0, g, tc);
                        });
                        ui.add_space(3.0);
                        ui.label(egui::RichText::new("Click any card below to switch instantly, or double-click to edit.").color(DIM).size(12.5));
                    });

                    // Right-aligned primary actions
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let popup_id = ui.make_persistent_id("more-menu-popup");
                        let menu_open = ui.memory(|m| m.is_popup_open(popup_id));
                        let mut more = egui::Button::new(egui::RichText::new("More    ").font(semi(13.5)))
                            .min_size(Vec2::new(78.0, 36.0))
                            .corner_radius(10);
                        if menu_open {
                            more = more.fill(CARD_HOVER).stroke(Stroke::new(1.0_f32, LINE_STRONG));
                        }
                        let more_resp = ui.add(more).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if more_resp.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(popup_id));
                        }
                        // Draw crisp vector chevron inside the More button
                        let ch = Pos2::new(more_resp.rect.right() - 16.0, more_resp.rect.center().y + 1.0);
                        let cs = Stroke::new(1.4_f32, if more_resp.hovered() || menu_open { TEXT } else { DIM });
                        ui.painter().line_segment([ch + Vec2::new(-3.5, -2.0), ch + Vec2::new(0.0, 2.0)], cs);
                        ui.painter().line_segment([ch + Vec2::new(0.0, 2.0), ch + Vec2::new(3.5, -2.0)], cs);

                        if ui.memory(|m| m.is_popup_open(popup_id)) {
                            let mut close_now = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            let area = egui::Area::new(popup_id)
                                .order(egui::Order::Foreground)
                                .pivot(Align2::RIGHT_TOP)
                                .fixed_pos(Pos2::new(more_resp.rect.right(), more_resp.rect.bottom() + 6.0))
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style())
                                        .fill(Color32::from_rgb(16, 19, 26))
                                        .stroke(Stroke::new(1.0_f32, LINE_STRONG))
                                        .corner_radius(12)
                                        .inner_margin(egui::Margin::same(8))
                                        .show(ui, |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.set_width(262.0);
                                            menu_section(ui, "IMPORT & EXPORT");
                                            if menu_item(ui, "Paste a code…", "Share, Valorant, or CS2 code", false, true).clicked() {
                                                self.dialog = Dialog::Paste { text: String::new() };
                                                close_now = true;
                                            }
                                            if menu_item(ui, "Export all crosshairs", "Save .json files to Documents", false, true).clicked() {
                                                self.export_all();
                                                close_now = true;
                                            }
                                            menu_tip(ui, "Tip: drag & drop .json files anywhere on the window to import.");
                                            menu_sep(ui);
                                            menu_section(ui, "LIBRARY");
                                            if menu_item(ui, "Restore starter crosshairs", "", false, true).clicked() {
                                                let n = restore_presets();
                                                self.message = if n == 0 { "All starter crosshairs are already there.".into() } else { format!("Restored {n}.") };
                                                close_now = true;
                                            }
                                            if menu_item(ui, "Open crosshairs folder", "", false, true).clicked() {
                                                open_path(&designs_dir(), false);
                                                close_now = true;
                                            }
                                            menu_sep(ui);
                                            menu_section(ui, "GAME BAR WIDGET");
                                            let label = if self.widget_version.is_some() && !self.widget_needed() {
                                                "Reinstall Game Bar widget"
                                            } else if self.widget_version.is_some() {
                                                "Update Game Bar widget"
                                            } else {
                                                "Install Game Bar widget"
                                            };
                                            let can_install = self.widget_job.is_none() && crate::install::packed();
                                            if menu_item(ui, label, "", false, can_install).clicked() {
                                                let ctx = ui.ctx().clone();
                                                self.start_widget_job(&ctx, true);
                                                close_now = true;
                                            }
                                            let can_remove = self.widget_job.is_none() && self.widget_version.is_some();
                                            if menu_item(ui, "Remove Game Bar widget", "", true, can_remove).clicked() {
                                                self.dialog = Dialog::RemoveWidget;
                                                close_now = true;
                                            }
                                        });
                                });
                            if !close_now && ui.input(|i| i.pointer.any_pressed()) {
                                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                                    if !area.response.rect.contains(pos) && !more_resp.rect.contains(pos) {
                                        close_now = true;
                                    }
                                }
                            }
                            if close_now {
                                ui.memory_mut(|m| m.close_popup());
                            }
                        }

                        let new = egui::Button::new(egui::RichText::new("+  New crosshair").font(semi(13.5)).color(ON_ACCENT)).fill(ACCENT).stroke(Stroke::NONE).min_size(Vec2::new(0.0, 36.0)).corner_radius(10);
                        if ui.add(new).on_hover_text("Opens the designer with a new crosshair").clicked() {
                            let d = Design { name: unique_name("New crosshair"), layers: vec![crate::design::Layer::Lines(Default::default())], ..Design::default() };
                            self.open_designer(d, None);
                        }

                        ui.add_space(4.0);
                        let mut s = self.settings.clone();
                        segmented(ui, &mut s.mode, &[(Mode::GameBar, "Game Bar"), (Mode::Overlay, "Overlay")]);
                        self.set_settings(s);
                    });
                });

                // Full-width status pill bar underneath so pills never collide with action buttons at 980px
                ui.add_space(10.0);
                self.status_pills(ui);
                if self.settings.mode == Mode::GameBar && (self.widget_needed() || self.widget_job.is_some()) && crate::install::packed() {
                    ui.add_space(8.0);
                    self.widget_button(ui);
                }
            });

        ui.add_space(14.0);

        // Category rail (obsidian card) | Search & Crosshair card grid
        let area = ui.available_rect_before_wrap();
        let rail_w = 204.0;
        let rail_r = Rect::from_min_size(area.min, Vec2::new(rail_w, area.height()));
        let main_r = Rect::from_min_max(Pos2::new(rail_r.right() + 16.0, area.top()), area.max);
        ui.allocate_rect(area, Sense::hover());

        let mut ru = ui.new_child(egui::UiBuilder::new().id_salt("cat-rail").max_rect(rail_r).layout(egui::Layout::top_down(egui::Align::Min)));
        egui::Frame::NONE
            .fill(CARD)
            .corner_radius(14)
            .stroke(Stroke::new(1.0_f32, LINE))
            .inner_margin(egui::Margin { left: 10, right: 3, top: 12, bottom: 12 })
            .show(&mut ru, |ui| {
                ui.set_height(ui.available_height());
                egui::ScrollArea::vertical().id_salt("side-list").auto_shrink([false, false]).show(ui, |ui| {
                    egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 11, top: 0, bottom: 0 }).show(ui, |ui| {
                        self.categories(ui);
                        ui.add_space(8.0);
                    });
                });
            });

        let mut mu = ui.new_child(egui::UiBuilder::new().id_salt("grid-main").max_rect(main_r).layout(egui::Layout::top_down(egui::Align::Min)));
        // Sleek search bar above the grid
        let sw = mu.available_width().min(340.0);
        let (r, _) = mu.allocate_exact_size(Vec2::new(sw, 36.0), Sense::hover());
        mu.painter().rect_filled(r, 10.0, TRACK);
        mu.painter().rect_stroke(r, 10.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        icon(mu.painter(), r.left_center() + Vec2::new(18.0, 0.0), Icon::Search, MUTED);
        let edit = egui::TextEdit::singleline(&mut self.search)
            .hint_text(egui::RichText::new("Filter crosshairs...").color(MUTED))
            .frame(false)
            .font(body(13.5))
            .desired_width(sw - 46.0);
        mu.put(Rect::from_min_max(r.min + Vec2::new(34.0, 7.0), r.max - Vec2::new(10.0, 7.0)), edit);
        mu.add_space(12.0);
        self.grid(&mut mu);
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
                p.rect_filled(rect, 9.0, SELECTED_BG);
                p.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(rect, 9.0, CARD_HOVER);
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
                p.rect_filled(rect, 9.0, SELECTED_BG);
                p.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
            } else if resp.hovered() {
                p.rect_filled(rect, 9.0, CARD_HOVER);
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
        p.rect_filled(rect, 14.0, if resp.hovered() { CARD_HOVER } else { CARD });
        if active {
            p.rect_stroke(rect, 14.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
        } else {
            p.rect_stroke(rect, 14.0, Stroke::new(1.0_f32, if resp.hovered() { LINE_STRONG } else { LINE }), StrokeKind::Inside);
        }
        let well = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(CARD_W - 16.0, 102.0));
        p.rect_filled(well, 10.0, WELL);
        p.rect_stroke(well, 10.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
        draw_preview(ui, &p, well.shrink(8.0), item, 6);
        let y = well.bottom() + 23.0;
        p.text(Pos2::new(rect.left() + 12.0, y), Align2::LEFT_CENTER, shorten(&item.name, 22), semi(12.5), TEXT);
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
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.set_width(214.0);
            if menu_item(ui, "Use this crosshair", "", false, true).clicked() {
                if let Some(n) = self.add_from_browse(&design) {
                    self.activate(&n);
                }
                ui.close_menu();
            }
            if menu_item(ui, "Add to my crosshairs", "", false, added.is_none()).clicked() {
                if let Some(n) = self.add_from_browse(&design) {
                    self.message = format!("Added {n}.");
                }
                ui.close_menu();
            }
            if menu_item(ui, "Open in designer", "", false, true).clicked() {
                let mut d = design.clone();
                d.name = unique_name(&d.name);
                self.open_designer(d, None);
                ui.close_menu();
            }
            menu_sep(ui);
            if menu_item(ui, "Copy share code", "", false, true).clicked() {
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
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_width(216.0);
        let fav = self.library.favorites.iter().any(|n| n == name);
        if menu_item(ui, "Use this crosshair", "", false, true).clicked() {
            self.activate(name);
            ui.close_menu();
        }
        if menu_item(ui, "Edit in designer", "", false, true).clicked() {
            self.edit(name);
            ui.close_menu();
        }
        if menu_item(ui, if fav { "Remove from favorites" } else { "Add to favorites" }, "", false, true).clicked() {
            self.toggle_favorite(name);
            ui.close_menu();
        }
        ui.menu_button(egui::RichText::new("  Add to category").font(semi(13.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.set_min_width(185.0);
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
            if menu_item(ui, "+  New category…", "", false, true).clicked() {
                self.dialog = Dialog::NewCategory { text: String::new(), add: Some(name.to_string()) };
                ui.close_menu();
            }
        });
        menu_sep(ui);
        if menu_item(ui, "Rename…", "", false, true).clicked() {
            self.dialog = Dialog::Rename { from: name.to_string(), text: name.to_string() };
            ui.close_menu();
        }
        if menu_item(ui, "Duplicate", "", false, true).clicked() {
            self.duplicate(name);
            ui.close_menu();
        }
        menu_sep(ui);
        let design = self.items.iter().find(|i| i.name == name).map(|i| i.design.clone());
        if let Some(d) = design {
            if menu_item(ui, "Copy share code", "", false, true).on_hover_text("One line of text with the whole crosshair, to paste in Crosshair R on another PC").clicked() {
                ui.ctx().copy_text(crate::sharecode::encode(&d));
                self.message = "Share code copied.".into();
                ui.close_menu();
            }
            match crate::valorant::encode(&d) {
                Ok(code) => {
                    if menu_item(ui, "Copy Valorant code", "", false, true).clicked() {
                        ui.ctx().copy_text(code);
                        self.message = "Valorant code copied. In Valorant: Settings › Crosshair › Import.".into();
                        ui.close_menu();
                    }
                }
                Err(why) => {
                    menu_item(ui, "Copy Valorant code", "", false, false).on_hover_text(why);
                }
            }
            if menu_item(ui, "Export file", "", false, true).on_hover_text("A .json file in Documents\\Crosshair exports").clicked() {
                self.export(&[d]);
                ui.close_menu();
            }
        }
        if menu_item(ui, "Show file in folder", "", false, true).clicked() {
            open_path(&design_file(name), true);
            ui.close_menu();
        }
        menu_sep(ui);
        if menu_item(ui, "Delete…", "", true, true).clicked() {
            self.dialog = Dialog::Delete { name: name.to_string() };
            ui.close_menu();
        }
    }

    fn card(&mut self, ui: &mut egui::Ui, i: usize) {
        let name = self.items[i].name.clone();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(CARD_W, CARD_H), Sense::click());
        let active = self.settings.active == name;
        let fav = self.library.favorites.contains(&name);
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 14.0, if resp.hovered() { CARD_HOVER } else { CARD });
        if active {
            p.rect_stroke(rect, 14.0, Stroke::new(1.5_f32, ACCENT), StrokeKind::Inside);
        } else {
            p.rect_stroke(rect, 14.0, Stroke::new(1.0_f32, if resp.hovered() { LINE_STRONG } else { LINE }), StrokeKind::Inside);
        }
        let well = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::new(CARD_W - 16.0, 102.0));
        p.rect_filled(well, 10.0, WELL);
        p.rect_stroke(well, 10.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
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

        let y = well.bottom() + 23.0;
        p.text(Pos2::new(rect.left() + 12.0, y), Align2::LEFT_CENTER, shorten(&name, if active { 11 } else { 16 }), semi(13.5), TEXT);
        if active {
            let g = p.layout_no_wrap("ACTIVE".into(), semi(10.0), ON_ACCENT);
            let br = Rect::from_min_size(Pos2::new(rect.right() - 12.0 - g.size().x - 12.0, y - 9.0), Vec2::new(g.size().x + 12.0, 18.0));
            p.rect_filled(br, 6.0, ACCENT);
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
        let max_w = ui.available_width().min(832.0);
        let pad_x = ((ui.available_width() - max_w) / 2.0).max(0.0);
        let area = ui.available_rect_before_wrap();
        let col_r = Rect::from_min_size(Pos2::new(area.left() + pad_x, area.top()), Vec2::new(max_w, area.height()));
        ui.allocate_rect(area, Sense::hover());
        let mut cu = ui.new_child(egui::UiBuilder::new().id_salt("settings-col").max_rect(col_r).layout(egui::Layout::top_down(egui::Align::Min)));

        egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }).show(&mut cu, |ui| {
            self.header(ui, "Settings", false);
        });
        cu.add_space(16.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut cu, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }).show(ui, |ui| {
                let mut s = self.settings.clone();

            glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                ui.label(egui::RichText::new("DISPLAY").font(semi(11.5)).color(MUTED));
                ui.add_space(4.0);
                row(ui, "Display mode", "Game Bar works over every game, exclusive fullscreen too. Overlay needs no Game Bar.", |ui| {
                    segmented(ui, &mut s.mode, &[(Mode::GameBar, "Game Bar"), (Mode::Overlay, "Overlay")]);
                });
                row_last(ui, "Use the overlay until the widget is up", "After a restart Game Bar's widgets only come back once you press Win + G.", |ui| {
                    if s.mode == Mode::GameBar {
                        toggle(ui, &mut s.overlay_until_game_bar);
                    } else {
                        ui.label(egui::RichText::new("Game Bar mode only").color(DIM));
                    }
                });
            });

            ui.add_space(14.0);
            glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                ui.label(egui::RichText::new("GAME BAR WIDGET").font(semi(11.5)).color(MUTED));
                ui.add_space(4.0);
                let st = self.status.clone();
                let check = |ui: &mut egui::Ui, title: &str, ok: bool, good: &str, fix: &str, last: bool| {
                    let f = |ui: &mut egui::Ui| {
                        ui.label(egui::RichText::new(if ok { good } else { "No" }).color(if ok { TEXT } else { DIM }));
                        let (r, _) = ui.allocate_exact_size(Vec2::new(10.0, 18.0), Sense::hover());
                        if ok {
                            ui.painter().circle_filled(r.center(), 4.0, GOOD);
                        } else {
                            ui.painter().circle_stroke(r.center(), 3.5, Stroke::new(1.2_f32, DIM));
                        }
                    };
                    if last {
                        row_last(ui, title, if ok { "" } else { fix }, f);
                    } else {
                        row(ui, title, if ok { "" } else { fix }, f);
                    }
                };
                let installed = self.widget_version.clone();
                let installed_is_last = installed.is_none();
                let installed_ctrl = |ui: &mut egui::Ui| {
                    if self.widget_job.is_some() {
                        ui.spinner();
                    } else if installed.is_none() || self.widget_needed() {
                        let ctx = ui.ctx().clone();
                        if ui.add_enabled(crate::install::packed(), egui::Button::new(egui::RichText::new(if installed.is_none() { "Install" } else { "Update" }).font(semi(13.5)).color(ON_ACCENT)).fill(ACCENT).stroke(Stroke::NONE)).clicked() {
                            self.start_widget_job(&ctx, true);
                        }
                    } else {
                        if ui.add(egui::Button::new(egui::RichText::new("Remove").color(DANGER))).clicked() {
                            self.dialog = Dialog::RemoveWidget;
                        }
                        ui.label(egui::RichText::new(format!("Yes · v{}", installed.as_deref().unwrap_or(""))).color(TEXT));
                    }
                };
                let installed_desc = match &installed { None => "Adds the Crosshair R widget to Xbox Game Bar. Needs Developer Mode.", Some(_) => "" };
                if installed_is_last {
                    row_last(ui, "Installed", installed_desc, installed_ctrl);
                } else {
                    row(ui, "Installed", installed_desc, installed_ctrl);
                }
                match st {
                    _ if installed.is_none() => {}
                    None => check(ui, "Showing", false, "", "Press Win + G, then Widgets > Crosshair R.", true),
                    Some(st) => {
                        check(ui, "Showing", self.widget_up, "Yes", "Press Win + G, then Widgets > Crosshair R.", false);
                        check(ui, "Pinned", st.pinned, "Yes", "Click the widget's pin icon in Win + G, so it stays when Game Bar closes.", false);
                        check(ui, "Click-through", st.click_through, "On", "Click the widget's click-through icon in Win + G, so it never takes your clicks.", true);
                    }
                }
            });

            ui.add_space(14.0);
            glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                ui.label(egui::RichText::new("GENERAL").font(semi(11.5)).color(MUTED));
                ui.add_space(4.0);
                row(ui, "Start with Windows", "Shows the crosshair from sign-in.", |ui| {
                    let mut on = self.startup;
                    if toggle(ui, &mut on).changed() {
                        set_startup(on);
                        self.startup = startup_enabled();
                    }
                });
                row_last(ui, "Crosshair files", "One .json per crosshair. Edits show up here at once.", |ui| {
                    if ui.button("Open folder").clicked() {
                        open_path(&designs_dir(), false);
                    }
                    if ui.button("Restore starters").clicked() {
                        let n = restore_presets();
                        self.message = if n == 0 { "All starter crosshairs are already there.".into() } else { format!("Restored {n}.") };
                    }
                });
            });

            ui.add_space(14.0);
            ui.label(egui::RichText::new(format!("Crosshair R v{}", env!("CARGO_PKG_VERSION"))).color(MUTED).size(12.0));
            ui.add_space(12.0);
            self.set_settings(s);
            });
        });
    }

    /// A floating pill toast at the bottom center of the window, matching Switchblade.
    fn toast(&mut self, ctx: &egui::Context) {
        egui::Area::new("toast".into()).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -20.0)).show(ctx, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_rgb(20, 23, 31))
                .corner_radius(20)
                .inner_margin(egui::Margin::symmetric(18, 9))
                .stroke(Stroke::new(1.0_f32, LINE_STRONG))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(&self.message).color(TEXT).size(13.5));
                        if ui.add(egui::Button::new(egui::RichText::new("Dismiss").font(semi(13.0)).color(ACCENT)).frame(false)).clicked() {
                            self.message.clear();
                        }
                    });
                });
        });
    }

    #[allow(dead_code)]
    fn soon_page(&mut self, ui: &mut egui::Ui, title: &str, text: &str) {
        self.header(ui, title, true);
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
        let window_w = |title: &str, width: f32| {
            egui::Window::new(egui::RichText::new(title).font(semi(16.0)))
                // above the dimmed page, which is in the Middle layer
                .order(egui::Order::Foreground)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .fixed_size(Vec2::new(width, 0.0))
                .frame(egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::same(18)))
        };
        let window = |title: &str| window_w(title, 380.0);
        let primary = |ui: &mut egui::Ui, text: &str| ui.add(egui::Button::new(egui::RichText::new(text).font(semi(14.0)).color(ON_ACCENT)).fill(ACCENT)).clicked();
        let enter = ctx.input(|i| i.key_pressed(egui::Key::Enter));
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if !matches!(self.dialog, Dialog::None) {
            // dim the content area below the top bar; click backdrop to dismiss
            egui::Area::new("dim".into()).order(egui::Order::Middle).fixed_pos(Pos2::new(0.0, TOPBAR_H)).show(ctx, |ui| {
                let screen = ctx.screen_rect();
                let r = Rect::from_min_max(Pos2::new(screen.left(), TOPBAR_H), screen.max);
                ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
                if ui.allocate_rect(r, Sense::click()).clicked() {
                    close = true;
                }
            });
        }
        match &mut self.dialog {
            Dialog::None => return,
            Dialog::Rename { from, text } => {
                let from = from.clone();
                window("Rename crosshair").show(ctx, |ui| {
                    let resp = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                    if ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                    }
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
                window_w("Paste a code", 430.0).show(ctx, |ui| {
                    ui.label(egui::RichText::new("A Crosshair R share code (XC1-…), a Valorant code (0;P;…) or a CS2 code (CSGO-… or CS…). In Valorant: Settings › Crosshair › the copy icon. In CS2: Settings › Game › Crosshair › Share or import.").color(DIM).size(13.0));
                    ui.add_space(6.0);
                    let resp = ui.add(egui::TextEdit::multiline(text).hint_text("Paste here (Ctrl+V)").desired_rows(3).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                    if ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                    }
                    ui.add_space(6.0);
                    let parsed = if text.trim().is_empty() { None } else { Some(read_code(text)) };
                    match &parsed {
                        Some(Ok((kind, d))) => {
                            let what: Vec<String> = d.layers.iter().map(|l| l.label()).collect();
                            ui.label(egui::RichText::new(format!("{kind}: {}", what.join(", "))).color(GOOD).size(13.0));
                        }
                        Some(Err(e)) => {
                            ui.label(egui::RichText::new(e).color(DANGER).size(13.0));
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
                window_w("Turn on Developer Mode?", 500.0).show(ctx, |ui| {
                    ui.label("Windows only installs Game Bar widgets that aren't from the Microsoft Store when Developer Mode is on, and it's off on this PC.");
                    ui.add_space(6.0);
                    ui.label("Crosshair R can turn it on for you. Windows will ask for admin permission once.");
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("What it changes: this PC can install apps from outside the Microsoft Store (like this widget), and a few developer options open up. You can turn it off any time in Settings › System › For developers; the widget then stops working until it's on again.").color(DIM).size(13.0));
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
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
                    let resp = ui.add(egui::TextEdit::singleline(text).hint_text("Name, e.g. Shooters").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                    if ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                    }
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
                    let resp = ui.add(egui::TextEdit::singleline(text).desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                    if ui.memory(|m| m.focused().is_none()) {
                        resp.request_focus();
                    }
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

/// A settings row: title and description on the left, the control on the right, optional divider under it.
fn row_impl(ui: &mut egui::Ui, title: &str, desc: &str, divider: bool, control: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    let h = if desc.is_empty() { 48.0 } else { 62.0 };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let ctrl_left = (rect.right() - 260.0).max(rect.left() + (rect.width() * 0.45).min(220.0));
    let ctrl = Rect::from_min_max(Pos2::new(ctrl_left.min(rect.right()), rect.top()), Pos2::new(rect.right() - 2.0, rect.bottom()));
    let text_r = Rect::from_min_max(rect.min, Pos2::new((ctrl.left() - 12.0).max(rect.left()), rect.bottom()));
    let tp = ui.painter_at(text_r);
    if desc.is_empty() {
        tp.text(rect.left_center(), Align2::LEFT_CENTER, title, semi(15.0), TEXT);
    } else {
        tp.text(Pos2::new(rect.left(), rect.center().y - 10.0), Align2::LEFT_CENTER, title, semi(15.0), TEXT);
        tp.text(Pos2::new(rect.left(), rect.center().y + 10.0), Align2::LEFT_CENTER, desc, body(13.0), DIM);
    }
    if divider {
        ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, LINE));
    }
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ctrl).layout(egui::Layout::right_to_left(egui::Align::Center)));
    control(&mut c);
}

pub(crate) fn row(ui: &mut egui::Ui, title: &str, desc: &str, control: impl FnOnce(&mut egui::Ui)) {
    row_impl(ui, title, desc, true, control);
}

pub(crate) fn row_last(ui: &mut egui::Ui, title: &str, desc: &str, control: impl FnOnce(&mut egui::Ui)) {
    row_impl(ui, title, desc, false, control);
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

        let modal_open = !matches!(self.dialog, Dialog::None) || self.games_page.has_picker();

        egui::TopBottomPanel::top("topbar")
            .exact_height(TOPBAR_H)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(10, 11, 15)))
            .show(ctx, |ui| self.topbar(ui, modal_open));

        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(CHROME)).show(ctx, |ui| {
            let sheet = ui.max_rect();
            paint_ambient_bg(ui.painter(), sheet);
            let inner = sheet.shrink2(Vec2::new(26.0, 20.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
            match self.page {
                Page::Crosshairs => self.crosshairs_page(&mut child),
                Page::Settings => self.settings_page(&mut child),
                Page::Designer => {
                    if self.designer.is_none() {
                        let active = self.settings.active.clone();
                        self.edit(&active);
                    }
                    let act = self.designer.as_mut().and_then(|d| d.ui(&mut child, modal_open));
                    match act {
                        Some(designer::Action::Save { and_use }) => self.designer_save(and_use, false),
                        Some(designer::Action::SaveCopy) => self.designer_save(false, true),
                        None => {}
                    }
                }
                Page::Games => {
                    self.header(&mut child, "Games", true);
                    child.add_space(14.0);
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
                    let max_w = child.available_width().min(832.0);
                    let pad_x = ((child.available_width() - max_w) / 2.0).max(0.0);
                    let area = child.available_rect_before_wrap();
                    let col_r = Rect::from_min_size(Pos2::new(area.left() + pad_x, area.top()), Vec2::new(max_w, area.height()));
                    child.allocate_rect(area, Sense::hover());
                    let mut kc = child.new_child(egui::UiBuilder::new().id_salt("keys-col").max_rect(col_r).layout(egui::Layout::top_down(egui::Align::Min)));
                    egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }).show(&mut kc, |ui| {
                        self.header(ui, "Keybinds", true);
                    });
                    kc.add_space(14.0);
                    let names: Vec<String> = self.items.iter().map(|i| i.name.clone()).collect();
                    let mut keys = self.keys.clone();
                    let (changed, act) = self.keys_page.ui(&mut kc, &mut keys, &names, &self.library);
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
                }
            }
        });
        if !self.message.is_empty() && !modal_open {
            self.toast(ctx);
        }
        let on_designer = self.page == Page::Designer;
        if let Some(d) = &mut self.designer {
            d.sync_preview(ctx, on_designer);
        }
        self.dialogs(ctx);
        self.resize_edges(ctx);
        self.track_window_bounds(ctx);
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

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(b) = self.window_bounds {
            if self.saved_window_bounds != Some(b) {
                save_window_bounds(&b);
                self.saved_window_bounds = Some(b);
            }
        }
    }
}

/// Checks whether a saved logical window rect overlaps the active Windows virtual desktop
/// with a grabbable top bar (guards against unplugged secondary monitors).
fn bounds_visible_on_screen(b: &WindowBounds) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSX};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        let dpi = if !hdc.is_null() {
            let d = GetDeviceCaps(hdc, LOGPIXELSX as i32);
            ReleaseDC(std::ptr::null_mut(), hdc);
            if d > 0 { d as f32 } else { 96.0 }
        } else {
            96.0
        };
        let scale = dpi / 96.0;
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN) as f32;
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN) as f32;
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f32;
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f32;
        if vw <= 0.0 || vh <= 0.0 {
            return false;
        }
        let px = b.x * scale;
        let py = b.y * scale;
        let pw = b.width * scale;
        let ph = b.height * scale;
        let overlap_w = (px + pw).min(vx + vw) - px.max(vx);
        let overlap_h = (py + ph).min(vy + vh) - py.max(vy);
        overlap_w >= 120.0 && overlap_h >= 80.0 && py >= vy - 20.0 && py <= vy + vh - 60.0
    }
}

/// The logo, 64 x 64 straight RGBA (build.rs, from assets/logo-64.png).
static LOGO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/logo64.rgba"));

/// The window's icon: the logo.
fn window_icon() -> egui::IconData {
    egui::IconData { rgba: LOGO.to_vec(), width: 64, height: 64 }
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
    let saved = load_window_bounds();
    let (w, h) = saved.map(|b| (b.width.clamp(980.0, 4096.0), b.height.clamp(600.0, 2160.0))).unwrap_or((1260.0, 800.0));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size([w, h])
        .with_min_inner_size([980.0, 600.0])
        .with_drag_and_drop(true)
        .with_icon(window_icon());
    if let Some(b) = saved {
        if bounds_visible_on_screen(&b) {
            viewport = viewport.with_position([b.x, b.y]);
        }
        if b.maximized {
            viewport = viewport.with_maximized(true);
        }
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let _ = eframe::run_native(WINDOW_TITLE, options, Box::new(|cc| Ok(Box::new(CrosshairApp::new(cc)))));
}
