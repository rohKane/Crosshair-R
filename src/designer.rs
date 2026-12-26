// The Designer page: make a crosshair from layers (lines, dot, circle, shapes), with a zoomable pixel canvas,
// a layers list, a properties panel, undo / redo, and a live preview on the real screen.
//
// The canvas shows exactly what the overlay and the widget will show: it uses the same render module, drawn
// at whole screen pixels per crosshair pixel. Nothing here runs unless the window is drawing.
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2};

use crate::app::*;
use crate::design::*;
use crate::render;
use crate::store::*;

const PREVIEW_EVERY: Duration = Duration::from_millis(80);
const UNDO_LIMIT: usize = 200;

#[derive(Clone, Copy, PartialEq)]
enum Backdrop {
    Dark,
    Gray,
    Light,
    Checker,
}

/// What the designer asks the app to do.
pub enum Action {
    /// save under the design's name (renaming the file it came from), then maybe make it the one in use
    Save { and_use: bool },
    /// save as a new crosshair
    SaveCopy,
}

pub struct Designer {
    pub design: Design,
    /// the crosshair file it was opened from; None = not saved yet
    pub file: Option<String>,
    saved: Design,
    /// as it was opened: what Discard goes back to for a crosshair that was never saved
    original: Design,
    selected: usize,
    undo: Vec<Design>,
    redo: Vec<Design>,
    committed: Design,
    zoom: u32,
    zoom_set: bool,
    backdrop: Backdrop,
    tex: Option<TextureHandle>,
    /// the canvas draws the shapes (true) or the screen's pixels (false)
    smooth: bool,
    /// how many times bigger the texture was drawn
    tex_k: u32,
    rendered: Option<Design>,
    img: (u32, u32, i32, i32),
    bounds: Option<(i32, i32, i32, i32)>,
    selection: Option<(i32, i32, i32, i32)>,
    pub preview: bool,
    preview_sent: Option<Design>,
    last_preview: Option<Instant>,
    rename: Option<(usize, String)>,
    drag_from: Option<(i32, i32)>,
}

/// The pixels with something in them: (left, top, right, bottom), inclusive.
fn alpha_bounds(img: &render::Image) -> Option<(i32, i32, i32, i32)> {
    let (w, h) = (img.w as i32, img.h as i32);
    let (mut l, mut t, mut r, mut b) = (w, h, -1, -1);
    for y in 0..h {
        for x in 0..w {
            if img.rgba[((y * w + x) * 4 + 3) as usize] > 0 {
                l = l.min(x);
                r = r.max(x);
                t = t.min(y);
                b = b.max(y);
            }
        }
    }
    (r >= l).then_some((l, t, r, b))
}

fn hex_to_color(s: &str) -> Color32 {
    let (r, g, b, a) = parse_color(s);
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn color_to_hex(c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") }
}

/// A small square button with one of our drawn glyphs.
fn glyph_button(ui: &mut egui::Ui, glyph: &str, tip: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let hot = enabled && resp.hovered();
    p.rect_filled(rect, 7.0, if hot { CARD_HOVER } else { TRACK });
    p.rect_stroke(rect, 7.0, Stroke::new(1.0_f32, if hot { LINE_STRONG } else { LINE }), StrokeKind::Inside);
    let col = if !enabled { DIM.gamma_multiply(0.4) } else if hot { TEXT } else { DIM };
    let s = Stroke::new(1.6_f32, col);
    let c = rect.center();
    let at = |x: f32, y: f32| c + Vec2::new(x, y);
    match glyph {
        "up" => {
            p.line_segment([at(-5.0, 2.5), at(0.0, -2.5)], s);
            p.line_segment([at(0.0, -2.5), at(5.0, 2.5)], s);
        }
        "down" => {
            p.line_segment([at(-5.0, -2.5), at(0.0, 2.5)], s);
            p.line_segment([at(0.0, 2.5), at(5.0, -2.5)], s);
        }
        "copy" => {
            p.rect_stroke(Rect::from_min_max(at(-6.0, -3.0), at(3.0, 6.0)), 1.5, s, StrokeKind::Middle);
            p.line_segment([at(-3.0, -6.0), at(6.0, -6.0)], s);
            p.line_segment([at(6.0, -6.0), at(6.0, 3.0)], s);
        }
        "delete" => {
            p.line_segment([at(-6.0, -4.0), at(6.0, -4.0)], s);
            p.line_segment([at(-2.0, -6.5), at(2.0, -6.5)], s);
            p.rect_stroke(Rect::from_min_max(at(-4.5, -4.0), at(4.5, 6.5)), 1.5, s, StrokeKind::Middle);
        }
        "undo" | "redo" => {
            // a curved arrow: over the top, ending in a head on the left (undo) or right (redo)
            let k = if glyph == "undo" { 1.0 } else { -1.0 };
            let pts: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 10.0; // 0 = right, PI = left, over the top
                    at(k * 5.5 * a.cos(), 2.5 - 5.5 * a.sin())
                })
                .collect();
            p.add(egui::Shape::line(pts, s));
            let end = at(-k * 5.5, 2.5);
            p.line_segment([end, end + Vec2::new(-k * 3.0, -3.0)], s);
            p.line_segment([end, end + Vec2::new(k * 3.0, -3.0)], s);
        }
        "minus" => {
            p.line_segment([at(-5.0, 0.0), at(5.0, 0.0)], s);
        }
        "plus" => {
            p.line_segment([at(-5.0, 0.0), at(5.0, 0.0)], s);
            p.line_segment([at(0.0, -5.0), at(0.0, 5.0)], s);
        }
        _ => {}
    }
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    enabled && resp.clicked()
}

/// An eye: open = visible
fn eye(p: &egui::Painter, c: Pos2, open: bool, col: Color32) {
    let s = Stroke::new(1.4_f32, col);
    let top: Vec<Pos2> = (0..=10).map(|i| {
        let t = i as f32 / 10.0;
        Pos2::new(c.x - 7.0 + 14.0 * t, c.y - 4.5 * (std::f32::consts::PI * t).sin())
    }).collect();
    let bottom: Vec<Pos2> = top.iter().map(|q| Pos2::new(q.x, 2.0 * c.y - q.y)).collect();
    p.add(egui::Shape::line(top, s));
    p.add(egui::Shape::line(bottom, s));
    if open {
        p.circle_filled(c, 2.2, col);
    } else {
        p.line_segment([c + Vec2::new(-7.0, 6.0), c + Vec2::new(7.0, -6.0)], s);
    }
}

/// A labelled control row in the properties panel.
fn prop(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(78.0, 26.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, body(13.5), DIM);
        add(ui);
    });
}

fn slider_u32(ui: &mut egui::Ui, v: &mut u32, range: std::ops::RangeInclusive<u32>) {
    ui.spacing_mut().slider_width = 120.0;
    ui.add(egui::Slider::new(v, range).clamping(egui::SliderClamping::Never));
}

fn slider_i32(ui: &mut egui::Ui, v: &mut i32, range: std::ops::RangeInclusive<i32>) {
    ui.spacing_mut().slider_width = 120.0;
    ui.add(egui::Slider::new(v, range).clamping(egui::SliderClamping::Never));
}

fn slider_f32(ui: &mut egui::Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64) {
    ui.spacing_mut().slider_width = 120.0;
    ui.add(egui::Slider::new(v, range).step_by(step).clamping(egui::SliderClamping::Never));
}

/// Color: a swatch that opens a picker (with opacity), the hex code, and a few quick colors.
fn color_field(ui: &mut egui::Ui, hex: &mut String) {
    let mut c = hex_to_color(hex);
    ui.horizontal(|ui| {
        if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::OnlyBlend).changed() {
            *hex = color_to_hex(c);
        }
        let mut text = hex.clone();
        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(84.0).font(body(13.5)));
        if r.changed() {
            let t = text.trim().to_uppercase();
            let t = if t.starts_with('#') { t } else { format!("#{t}") };
            if (t.len() == 7 || t.len() == 9) && t[1..].chars().all(|ch| ch.is_ascii_hexdigit()) {
                *hex = t;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for q in ["#FFFFFF", "#000000", "#FF3B3B", "#2BFF88", "#3DE8FF", "#FFE13D", "#FF4FD8"] {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
            let col = hex_to_color(q);
            ui.painter().rect_filled(r, 5.0, col);
            let same = hex.eq_ignore_ascii_case(q);
            ui.painter().rect_stroke(r, 5.0, Stroke::new(if same { 2.0_f32 } else { 1.0_f32 }, if same { ACCENT } else { LINE }), StrokeKind::Outside);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *hex = q.to_string();
            }
        }
    });
}

/// 0..1 as a percent slider
fn percent(ui: &mut egui::Ui, v: &mut f32) {
    let mut pct = (*v * 100.0).round() as u32;
    ui.spacing_mut().slider_width = 120.0;
    if ui.add(egui::Slider::new(&mut pct, 0..=100).suffix("%")).changed() {
        *v = pct as f32 / 100.0;
    }
}

fn outline_fields(ui: &mut egui::Ui, o: &mut Outline) {
    prop(ui, "Outline", |ui| {
        toggle(ui, &mut o.enabled);
    });
    if o.enabled {
        prop(ui, "Thickness", |ui| slider_u32(ui, &mut o.thickness, 1..=4));
        prop(ui, "Opacity", |ui| percent(ui, &mut o.opacity));
        prop(ui, "Color", |ui| {
            ui.vertical(|ui| color_field(ui, &mut o.color));
        });
    }
}

impl Designer {
    pub fn new(design: Design, file: Option<String>) -> Designer {
        Designer {
            saved: if file.is_some() { design.clone() } else { Design { layers: vec![], ..Design::default() } },
            committed: design.clone(),
            original: design.clone(),
            design,
            file,
            selected: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            zoom: 8,
            zoom_set: false,
            backdrop: Backdrop::Dark,
            tex: None,
            smooth: true,
            tex_k: 0,
            rendered: None,
            img: (1, 1, 0, 0),
            bounds: None,
            selection: None,
            preview: true,
            preview_sent: None,
            last_preview: None,
            rename: None,
            drag_from: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.design != self.saved
    }

    /// What Discard changes goes back to: the saved crosshair, or how a new one was opened.
    fn discard_target(&self) -> &Design {
        if self.file.is_some() { &self.saved } else { &self.original }
    }

    /// Back to the saved version. Undo brings the changes back.
    fn discard(&mut self) {
        let target = self.discard_target().clone();
        if target == self.design {
            return;
        }
        self.undo.push(std::mem::replace(&mut self.design, target.clone()));
        self.redo.clear();
        self.committed = target;
        self.selected = self.selected.min(self.design.layers.len().saturating_sub(1));
        self.rendered = None;
    }

    /// The app saved it under `name`.
    pub fn saved_as(&mut self, name: &str) {
        self.design.name = name.to_string();
        self.file = Some(name.to_string());
        self.saved = self.design.clone();
        self.committed = self.design.clone();
    }

    /// Keeps the live preview on the screen in step (at most every 80 ms), or ends it.
    pub fn sync_preview(&mut self, ctx: &egui::Context, on_page: bool) {
        if !(self.preview && on_page) {
            if self.preview_sent.take().is_some() {
                clear_preview();
            }
            return;
        }
        if self.preview_sent.as_ref() == Some(&self.design) {
            return;
        }
        let since = self.last_preview.map(|t| t.elapsed()).unwrap_or(PREVIEW_EVERY);
        if since >= PREVIEW_EVERY {
            save_preview(&Preview { pid: std::process::id(), design: self.design.clone() });
            self.preview_sent = Some(self.design.clone());
            self.last_preview = Some(Instant::now());
        } else {
            ctx.request_repaint_after(PREVIEW_EVERY - since);
        }
    }

    fn render_if_changed(&mut self, ctx: &egui::Context) {
        // Smooth: drawn at the canvas' zoom (one texel per screen pixel), up to 1536 across
        let want = |w: u32| if self.smooth { self.zoom.min(1536 / w.max(1)).max(1) } else { 1 };
        if self.rendered.as_ref() == Some(&self.design) && self.tex.is_some() && self.tex_k == want(self.img.0) {
            return;
        }
        let img = render::render(&self.design);
        self.bounds = alpha_bounds(&img);
        self.img = (img.w, img.h, img.cx, img.cy);
        let k = want(img.w);
        let (ci, filter) = if k > 1 {
            let big = render::render_scaled(&self.design, k);
            (egui::ColorImage::from_rgba_premultiplied([big.w as usize, big.h as usize], &big.rgba), egui::TextureOptions::LINEAR)
        } else {
            (egui::ColorImage::from_rgba_premultiplied([img.w as usize, img.h as usize], &img.rgba), egui::TextureOptions::NEAREST)
        };
        self.tex_k = k;
        match &mut self.tex {
            Some(t) => t.set(ci, filter),
            None => self.tex = Some(ctx.load_texture("designer", ci, filter)),
        }
        // the selected layer alone, for its selection box (in the same image coordinates: same size)
        self.selection = None;
        if let Some(layer) = self.design.layers.get(self.selected) {
            if layer.visible() {
                let alone = Design { layers: vec![layer.clone()], opacity: 1.0, ..self.design.clone() };
                let one = render::render(&alone);
                if let Some((l, t, r, b)) = alpha_bounds(&one) {
                    // re-center: both images put their center pixel at (cx, cy)
                    let (dx, dy) = (img.cx - one.cx, img.cy - one.cy);
                    self.selection = Some((l + dx, t + dy, r + dx, b + dy));
                }
            }
        }
        if !self.zoom_set {
            // fit the crosshair in about half the canvas, at most 16x
            let span = self.bounds.map(|(l, t, r, b)| (r - l + 1).max(b - t + 1)).unwrap_or(10).max(5) as f32;
            self.zoom = ((280.0 / span) as u32).clamp(2, 16);
        }
        self.rendered = Some(self.design.clone());
    }

    /// Undo history: one step per finished change (a whole slider drag is one step).
    fn commit(&mut self, ctx: &egui::Context) {
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.wants_keyboard_input();
        if !busy && self.design != self.committed {
            self.undo.push(std::mem::replace(&mut self.committed, self.design.clone()));
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }

    fn undo(&mut self) {
        if let Some(d) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.design, d.clone()));
            self.committed = d;
            self.selected = self.selected.min(self.design.layers.len().saturating_sub(1));
        }
    }

    fn redo(&mut self) {
        if let Some(d) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.design, d.clone()));
            self.committed = d;
            self.selected = self.selected.min(self.design.layers.len().saturating_sub(1));
        }
    }

    // ------------------------------------------------------------ page

    pub fn ui(&mut self, ui: &mut egui::Ui, modal_open: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let mut action = None;

        // keyboard: undo / redo, arrows nudge the selected layer
        if !modal_open && !ctx.wants_keyboard_input() {
            let (z, y, shift) = ctx.input(|i| (i.modifiers.command && i.key_pressed(egui::Key::Z), i.modifiers.command && i.key_pressed(egui::Key::Y), i.modifiers.shift));
            if z && shift || y {
                self.redo();
            } else if z {
                self.undo();
            }
            let step = if shift { 5 } else { 1 };
            let (dx, dy) = ctx.input(|i| {
                let mut d = (0, 0);
                if i.key_pressed(egui::Key::ArrowLeft) { d.0 -= step }
                if i.key_pressed(egui::Key::ArrowRight) { d.0 += step }
                if i.key_pressed(egui::Key::ArrowUp) { d.1 -= step }
                if i.key_pressed(egui::Key::ArrowDown) { d.1 += step }
                d
            });
            if (dx, dy) != (0, 0) {
                if let Some(l) = self.design.layers.get_mut(self.selected) {
                    let (x, y) = l.pos_mut();
                    *x += dx;
                    *y += dy;
                }
            }
        }

        // Compact obsidian toolbar card: name, status, undo/redo, preview toggle, and save actions
        glass_panel(ui, egui::Margin::symmetric(16, 11), |ui| {
            ui.horizontal(|ui| {
                let name_w = (ui.available_width() - 560.0).clamp(130.0, 230.0);
                let (r, _) = ui.allocate_exact_size(Vec2::new(name_w, 34.0), Sense::hover());
                ui.painter().rect_filled(r, 9.0, WELL);
                ui.painter().rect_stroke(r, 9.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                ui.put(r.shrink2(Vec2::new(11.0, 6.0)), egui::TextEdit::singleline(&mut self.design.name).frame(false).font(semi(14.5)).hint_text("Crosshair name"));
                ui.add_space(4.0);
                let dirty_or_new = self.dirty() || self.file.is_none();
                let state = if self.file.is_none() { "Unsaved" } else if self.dirty() { "Modified" } else { "Saved" };
                let (bg, tc) = if dirty_or_new {
                    (Color32::from_rgb(44, 35, 16), STAR)
                } else {
                    (TRACK, DIM)
                };
                let g = ui.fonts(|f| f.layout_no_wrap(state.into(), semi(11.0), tc));
                let (br, _) = ui.allocate_exact_size(Vec2::new(g.size().x + 14.0, 22.0), Sense::hover());
                ui.painter().rect_filled(br, 6.0, bg);
                ui.painter().rect_stroke(br, 6.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);
                ui.painter().galley(br.center() - g.size() / 2.0, g, tc);

                ui.add_space(6.0);
                if glyph_button(ui, "undo", "Undo (Ctrl+Z)", !self.undo.is_empty()) {
                    self.undo();
                }
                if glyph_button(ui, "redo", "Redo (Ctrl+Y)", !self.redo.is_empty()) {
                    self.redo();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let use_btn = egui::Button::new(egui::RichText::new("Save & Use").font(semi(13.5)).color(ON_ACCENT)).fill(ACCENT).stroke(Stroke::NONE).min_size(Vec2::new(0.0, 34.0)).corner_radius(9);
                    if ui.add(use_btn).clicked() {
                        action = Some(Action::Save { and_use: true });
                    }
                    let save = egui::Button::new(egui::RichText::new("Save").font(semi(13.5))).min_size(Vec2::new(0.0, 34.0)).corner_radius(9);
                    if ui.add_enabled(dirty_or_new, save).clicked() {
                        action = Some(Action::Save { and_use: false });
                    }
                    let copy = egui::Button::new(egui::RichText::new("Copy").font(semi(13.5))).min_size(Vec2::new(0.0, 34.0)).corner_radius(9);
                    if ui.add(copy).on_hover_text("Save as a new copy").clicked() {
                        action = Some(Action::SaveCopy);
                    }
                    let changed = self.design != *self.discard_target();
                    let discard = egui::Button::new(egui::RichText::new("Discard").font(semi(13.5))).min_size(Vec2::new(0.0, 34.0)).corner_radius(9);
                    let tip = if self.file.is_some() { "Back to the saved version (Ctrl+Z brings the changes back)" } else { "Back to how it was opened (Ctrl+Z brings the changes back)" };
                    if ui.add_enabled(changed, discard).on_hover_text(tip).clicked() {
                        self.discard();
                    }
                    ui.add_space(8.0);
                    toggle(ui, &mut self.preview).on_hover_text("Show the crosshair you're editing on the screen while this page is open");
                    ui.label(egui::RichText::new("Preview").font(semi(13.0)).color(DIM));
                });
            });
        });
        ui.add_space(14.0);

        // layers card | canvas | properties card
        let area = ui.available_rect_before_wrap();
        let layers_r = Rect::from_min_size(area.min, Vec2::new(212.0, area.height()));
        let props_r = Rect::from_min_max(Pos2::new(area.right() - 314.0, area.top()), area.max);
        let canvas_r = Rect::from_min_max(Pos2::new(layers_r.right() + 14.0, area.top()), Pos2::new(props_r.left() - 14.0, area.bottom()));
        ui.allocate_rect(area, Sense::hover());

        let mut lu = ui.new_child(egui::UiBuilder::new().id_salt("layers").max_rect(layers_r).layout(egui::Layout::top_down(egui::Align::Min)));
        egui::Frame::NONE
            .fill(CARD)
            .corner_radius(14)
            .stroke(Stroke::new(1.0_f32, LINE))
            .inner_margin(egui::Margin { left: 12, right: 4, top: 12, bottom: 12 })
            .show(&mut lu, |ui| {
                ui.set_height(ui.available_height());
                self.layers_panel(ui);
            });
        self.render_if_changed(&ctx);
        self.canvas(ui, canvas_r);
        let mut pu = ui.new_child(egui::UiBuilder::new().id_salt("props").max_rect(props_r).layout(egui::Layout::top_down(egui::Align::Min)));
        egui::Frame::NONE
            .fill(CARD)
            .corner_radius(14)
            .stroke(Stroke::new(1.0_f32, LINE))
            .inner_margin(egui::Margin { left: 14, right: 4, top: 14, bottom: 14 })
            .show(&mut pu, |ui| {
                ui.set_height(ui.available_height());
                self.properties(ui);
            });

        self.commit(&ctx);
        action
    }

    fn layers_panel(&mut self, ui: &mut egui::Ui) {
        ui.label(egui::RichText::new("LAYERS").font(semi(11.5)).color(DIM));
        ui.add_space(2.0);
        let n = self.design.layers.len();
        let list_h = (ui.available_height() - 90.0).max(80.0);
        egui::ScrollArea::vertical().id_salt("layer-list").max_height(list_h).min_scrolled_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 10, top: 0, bottom: 0 }).show(ui, |ui| {
            // top of the list = drawn last = on top
            for i in (0..n).rev() {
                let selected = i == self.selected;
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, 9.0, SELECTED_BG);
                    p.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
                } else if resp.hovered() {
                    p.rect_filled(rect, 9.0, CARD_HOVER);
                }
                // visibility
                let eye_r = Rect::from_center_size(rect.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(26.0));
                let eye_resp = ui.interact(eye_r, resp.id.with("eye"), Sense::click()).on_hover_text("Show or hide this layer");
                let vis = self.design.layers[i].visible();
                eye(ui.painter(), eye_r.center(), vis, if eye_resp.hovered() { TEXT } else { DIM });
                // color chip
                let chip = Rect::from_center_size(rect.left_center() + Vec2::new(42.0, 0.0), Vec2::splat(12.0));
                let col = hex_to_color(self.design.layers[i].color_mut());
                ui.painter().rect_filled(chip, 3.0, col);
                ui.painter().rect_stroke(chip, 3.0, Stroke::new(1.0_f32, LINE), StrokeKind::Outside);

                let text_r = Rect::from_min_max(rect.min + Vec2::new(56.0, 6.0), rect.max - Vec2::new(8.0, 6.0));
                if self.rename.as_ref().map(|r| r.0) == Some(i) {
                    let (_, text) = self.rename.as_mut().unwrap();
                    let r = ui.put(text_r, egui::TextEdit::singleline(text).font(body(14.0)));
                    r.request_focus();
                    if r.lost_focus() {
                        let (_, t) = self.rename.take().unwrap();
                        *self.design.layers[i].name_mut() = t.trim().to_string();
                    }
                } else {
                    let label = self.design.layers[i].label();
                    let c = if vis { TEXT } else { DIM };
                    ui.painter().text(text_r.left_center(), Align2::LEFT_CENTER, label, if selected { semi(14.0) } else { body(14.0) }, c);
                }
                if eye_resp.clicked() {
                    let v = self.design.layers[i].visible_mut();
                    *v = !*v;
                } else if resp.double_clicked() {
                    self.rename = Some((i, self.design.layers[i].label()));
                } else if resp.clicked() {
                    self.selected = i;
                    self.rendered = None;
                }
                resp.on_hover_text("Click to select, double-click to rename");
            }
            });
        });
        ui.add_space(8.0);
        egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 8, top: 0, bottom: 0 }).show(ui, |ui| {
            let add = egui::Button::new(egui::RichText::new("+  Add layer").font(semi(14.0)).color(ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(ui.available_width(), 32.0)).corner_radius(8);
            egui::menu::menu_custom_button(ui, add, |ui| {
                ui.set_min_width(170.0);
                let mut new: Option<Layer> = None;
                if ui.button("Lines").clicked() { new = Some(Layer::Lines(Lines::default())) }
                if ui.button("Dot").clicked() { new = Some(Layer::Dot(Dot::default())) }
                if ui.button("Circle").clicked() { new = Some(Layer::Circle(Circle::default())) }
                ui.separator();
                for (label, kind) in [("Rectangle", ShapeKind::Rect), ("Box", ShapeKind::Box), ("Triangle", ShapeKind::Triangle), ("Chevron", ShapeKind::Chevron)] {
                    if ui.button(label).clicked() {
                        let (w, h, t) = match kind {
                            ShapeKind::Rect => (4, 4, 1),
                            ShapeKind::Box => (9, 9, 1),
                            ShapeKind::Triangle => (7, 6, 1),
                            ShapeKind::Chevron => (10, 5, 2),
                        };
                        new = Some(Layer::Shape(Shape { kind, width: w, height: h, thickness: t, ..Shape::default() }));
                    }
                }
                if let Some(l) = new {
                    // above the selected layer
                    let at = if self.design.layers.is_empty() { 0 } else { self.selected + 1 };
                    self.design.layers.insert(at, l);
                    self.selected = at;
                    self.rendered = None;
                    ui.close_menu();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let n = self.design.layers.len();
            let has = n > 0;
            if glyph_button(ui, "up", "Move up", has && self.selected + 1 < n) {
                self.design.layers.swap(self.selected, self.selected + 1);
                self.selected += 1;
            }
            if glyph_button(ui, "down", "Move down", has && self.selected > 0) {
                self.design.layers.swap(self.selected, self.selected - 1);
                self.selected -= 1;
            }
            if glyph_button(ui, "copy", "Duplicate", has) {
                let l = self.design.layers[self.selected].clone();
                self.design.layers.insert(self.selected + 1, l);
                self.selected += 1;
            }
            if glyph_button(ui, "delete", "Delete layer", has) {
                self.design.layers.remove(self.selected);
                self.selected = self.selected.min(self.design.layers.len().saturating_sub(1));
                self.rendered = None;
            }
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let resp = ui.interact(rect, ui.id().with("canvas"), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        let ppp = ui.ctx().pixels_per_point();
        // backdrop
        match self.backdrop {
            Backdrop::Dark => { p.rect_filled(rect, 14.0, Color32::from_rgb(9, 10, 14)); }
            Backdrop::Gray => { p.rect_filled(rect, 14.0, Color32::from_rgb(110, 114, 120)); }
            Backdrop::Light => { p.rect_filled(rect, 14.0, Color32::from_rgb(232, 233, 235)); }
            Backdrop::Checker => {
                p.rect_filled(rect, 14.0, Color32::from_rgb(60, 62, 66));
                let s = 12.0;
                let mut y = rect.top();
                let mut row = 0;
                while y < rect.bottom() {
                    let mut x = rect.left() + if row % 2 == 0 { 0.0 } else { s };
                    while x < rect.right() {
                        p.rect_filled(Rect::from_min_size(Pos2::new(x, y), Vec2::splat(s)), 0.0, Color32::from_rgb(84, 86, 90));
                        x += 2.0 * s;
                    }
                    y += s;
                    row += 1;
                }
            }
        }
        p.rect_stroke(rect, 14.0, Stroke::new(1.0_f32, LINE_STRONG), StrokeKind::Inside);
        let light = self.backdrop == Backdrop::Light;
        let z = self.zoom as f32 / ppp; // points per crosshair pixel
        // the center pixel's top-left corner, on whole screen pixels
        let c = rect.center();
        let corner = Pos2::new(((c.x * ppp).round() - (self.zoom as f32 / 2.0).floor()) / ppp, ((c.y * ppp).round() - (self.zoom as f32 / 2.0).floor()) / ppp);
        let (w, h, cx, cy) = self.img;
        let origin = corner - Vec2::new(cx as f32 * z, cy as f32 * z); // the image's top-left

        // pixel grid, when pixels are big enough to see
        if self.zoom >= 8 {
            let grid = if light { Color32::from_black_alpha(18) } else { Color32::from_white_alpha(7) };
            let mut x = corner.x - ((corner.x - rect.left()) / z).floor() * z;
            while x < rect.right() {
                p.vline(x, rect.y_range(), Stroke::new(1.0_f32, grid));
                x += z;
            }
            let mut y = corner.y - ((corner.y - rect.top()) / z).floor() * z;
            while y < rect.bottom() {
                p.hline(rect.x_range(), y, Stroke::new(1.0_f32, grid));
                y += z;
            }
        }
        // center guides, under the crosshair
        let guide = ACCENT.gamma_multiply(0.35);
        p.vline(corner.x + z / 2.0, rect.y_range(), Stroke::new(1.0_f32, guide));
        p.hline(rect.x_range(), corner.y + z / 2.0, Stroke::new(1.0_f32, guide));

        if let Some(t) = &self.tex {
            p.image(t.id(), Rect::from_min_size(origin, Vec2::new(w as f32 * z, h as f32 * z)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        // the selected layer's box
        if let Some((l, t, r, b)) = self.selection {
            let sel = Rect::from_min_max(origin + Vec2::new(l as f32 * z, t as f32 * z), origin + Vec2::new((r + 1) as f32 * z, (b + 1) as f32 * z)).expand(3.0);
            let s = Stroke::new(1.0_f32, ACCENT);
            for (a, b) in [(sel.left_top(), sel.right_top()), (sel.right_top(), sel.right_bottom()), (sel.right_bottom(), sel.left_bottom()), (sel.left_bottom(), sel.left_top())] {
                p.extend(egui::Shape::dashed_line(&[a, b], s, 4.0, 3.0));
            }
            for q in [sel.left_top(), sel.right_top(), sel.left_bottom(), sel.right_bottom()] {
                p.rect_filled(Rect::from_center_size(q, Vec2::splat(5.0)), 1.0, ACCENT);
            }
        }

        // drag moves the selected layer, in whole pixels
        if resp.drag_started() {
            self.drag_from = self.design.layers.get_mut(self.selected).map(|l| {
                let (x, y) = l.pos_mut();
                (*x, *y)
            });
        }
        if let (Some((x0, y0)), true) = (self.drag_from, resp.dragged()) {
            if let (Some(a), Some(b)) = (ui.ctx().input(|i| i.pointer.press_origin()), resp.interact_pointer_pos()) {
                let d = (b - a) / z;
                if let Some(l) = self.design.layers.get_mut(self.selected) {
                    let (x, y) = l.pos_mut();
                    *x = x0 + d.x.round() as i32;
                    *y = y0 + d.y.round() as i32;
                }
            }
        }
        if resp.drag_stopped() {
            self.drag_from = None;
        }
        if resp.hovered() {
            let scroll = ui.ctx().input(|i| i.raw_scroll_delta.y);
            if scroll != 0.0 {
                self.zoom = if scroll > 0.0 { self.zoom + 1 } else { self.zoom.saturating_sub(1) }.clamp(1, 40);
                self.zoom_set = true;
            }
        }
        let resp = resp.on_hover_cursor(if self.drag_from.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        let _ = resp;

        // bottom bar: size, backdrop, zoom
        let bar = Rect::from_min_max(Pos2::new(rect.left() + 10.0, rect.bottom() - 46.0), Pos2::new(rect.right() - 10.0, rect.bottom() - 10.0));
        let text_col = if light { Color32::from_rgb(40, 42, 46) } else { DIM };
        let size = self.bounds.map(|(l, t, r, b)| format!("{} × {} px", r - l + 1, b - t + 1)).unwrap_or_else(|| "Empty".into());
        p.text(bar.left_center(), Align2::LEFT_CENTER, size, semi(13.5), text_col);
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)));
        bu.spacing_mut().item_spacing.x = 6.0;
        if glyph_button(&mut bu, "plus", "Zoom in", self.zoom < 40) {
            self.zoom += 1;
            self.zoom_set = true;
        }
        bu.label(egui::RichText::new(format!("{}x", self.zoom)).font(semi(13.5)).color(text_col));
        if glyph_button(&mut bu, "minus", "Zoom out", self.zoom > 1) {
            self.zoom -= 1;
            self.zoom_set = true;
        }
        bu.add_space(14.0);
        // right to left: this segmented control ends up left of the zoom
        segmented(&mut bu, &mut self.smooth, &[(true, "Smooth"), (false, "Pixels")]);
        if bar.width() >= 420.0 {
            bu.label(egui::RichText::new("Canvas").font(semi(13.0)).color(text_col))
                .on_hover_text("Zoomed-in editor preview only (the widget always draws 1:1)");
        }
        bu.add_space(14.0);
        let roomy = bar.width() > 480.0; // no room for the backdrops on a narrow canvas
        for (b, col, tip) in if roomy { vec![
            (Backdrop::Checker, Color32::from_rgb(84, 86, 90), "Checkered"),
            (Backdrop::Light, Color32::from_rgb(232, 233, 235), "Light"),
            (Backdrop::Gray, Color32::from_rgb(110, 114, 120), "Gray"),
            (Backdrop::Dark, Color32::from_rgb(9, 10, 12), "Dark"),
        ] } else { vec![] } {
            let (r, resp) = bu.allocate_exact_size(Vec2::splat(22.0), Sense::click());
            bu.painter().rect_filled(r, 6.0, col);
            let on = self.backdrop == b;
            bu.painter().rect_stroke(r, 6.0, Stroke::new(if on { 2.0_f32 } else { 1.0_f32 }, if on { ACCENT } else { LINE }), StrokeKind::Outside);
            if resp.on_hover_text(tip).clicked() {
                self.backdrop = b;
            }
        }
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        // its own id: two scroll areas sharing one overwrite each other's state every frame (a repaint loop)
        egui::ScrollArea::vertical().id_salt("properties").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if let Some(layer) = self.design.layers.get_mut(self.selected) {
                ui.label(egui::RichText::new(layer.type_name().to_uppercase()).font(semi(11.5)).color(DIM));
                match layer {
                    Layer::Lines(l) => {
                        prop(ui, "Length", |ui| slider_u32(ui, &mut l.length, 0..=40));
                        let mut own_v = l.length_v.is_some();
                        prop(ui, "Vertical", |ui| {
                            if ui.checkbox(&mut own_v, "Own length").on_hover_text("Top and bottom arms a different length").changed() {
                                l.length_v = if own_v { Some(l.length) } else { None };
                            }
                        });
                        if let Some(v) = l.length_v.as_mut() {
                            prop(ui, "V. length", |ui| slider_u32(ui, v, 0..=40));
                        }
                        prop(ui, "Thickness", |ui| slider_u32(ui, &mut l.thickness, 1..=12));
                        prop(ui, "Gap", |ui| slider_u32(ui, &mut l.gap, 0..=30));
                        prop(ui, "Arms", |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (on, label) in [(&mut l.top, "Top"), (&mut l.right, "Right"), (&mut l.bottom, "Bottom"), (&mut l.left, "Left")] {
                                if ui.selectable_label(*on, label).clicked() {
                                    *on = !*on;
                                }
                            }
                        });
                        prop(ui, "Rotation", |ui| slider_f32(ui, &mut l.rotation, 0.0..=360.0, 1.0));
                        prop(ui, "", |ui| {
                            for (a, label) in [(0.0, "+"), (45.0, "X")] {
                                if ui.selectable_label(l.rotation == a, label).clicked() {
                                    l.rotation = a;
                                }
                            }
                        });
                    }
                    Layer::Dot(d) => {
                        prop(ui, "Size", |ui| slider_f32(ui, &mut d.size, 0.5..=20.0, 0.5));
                        prop(ui, "Shape", |ui| {
                            segmented(ui, &mut d.round, &[(false, "Square"), (true, "Round")]);
                        });
                    }
                    Layer::Circle(c) => {
                        prop(ui, "Radius", |ui| slider_f32(ui, &mut c.radius, 1.0..=60.0, 0.5));
                        prop(ui, "Thickness", |ui| slider_f32(ui, &mut c.thickness, 0.5..=10.0, 0.5));
                    }
                    Layer::Shape(s) => {
                        prop(ui, "Shape", |ui| {
                            egui::ComboBox::from_id_salt("shape-kind")
                                .width(150.0)
                                .selected_text(match s.kind {
                                    ShapeKind::Rect => "Rectangle",
                                    ShapeKind::Box => "Box",
                                    ShapeKind::Triangle => "Triangle",
                                    ShapeKind::Chevron => "Chevron",
                                })
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut s.kind, ShapeKind::Rect, "Rectangle");
                                    ui.selectable_value(&mut s.kind, ShapeKind::Box, "Box");
                                    ui.selectable_value(&mut s.kind, ShapeKind::Triangle, "Triangle");
                                    ui.selectable_value(&mut s.kind, ShapeKind::Chevron, "Chevron");
                                });
                        });
                        prop(ui, "Width", |ui| slider_u32(ui, &mut s.width, 1..=60));
                        prop(ui, "Height", |ui| slider_u32(ui, &mut s.height, 1..=60));
                        if matches!(s.kind, ShapeKind::Box | ShapeKind::Chevron) {
                            prop(ui, "Thickness", |ui| slider_u32(ui, &mut s.thickness, 1..=10));
                        }
                        prop(ui, "Rotation", |ui| slider_f32(ui, &mut s.rotation, 0.0..=360.0, 1.0));
                    }
                }
                prop(ui, "Color", |ui| {
                    ui.vertical(|ui| color_field(ui, layer.color_mut()));
                });
                prop(ui, "Opacity", |ui| percent(ui, layer.opacity_mut()));
                outline_fields(ui, layer.outline_mut());
                let (x, y) = layer.pos_mut();
                prop(ui, "X", |ui| slider_i32(ui, x, -40..=40));
                prop(ui, "Y", |ui| slider_i32(ui, y, -40..=40));
                ui.label(egui::RichText::new("Drag on the canvas or use the arrow keys to move it (Shift: 5 px).").size(12.5).color(DIM));
            } else {
                ui.label(egui::RichText::new("No layers. Click + Add.").color(DIM));
            }
            ui.add_space(10.0);
            ui.separator();
            ui.label(egui::RichText::new("WHOLE CROSSHAIR").font(semi(11.5)).color(DIM));
            let mut pct = (self.design.opacity * 100.0).round() as u32;
            prop(ui, "Opacity", |ui| {
                ui.spacing_mut().slider_width = 120.0;
                if ui.add(egui::Slider::new(&mut pct, 5..=100).suffix("%")).changed() {
                    self.design.opacity = pct as f32 / 100.0;
                }
            });
            prop(ui, "Edges", |ui| {
                segmented(ui, &mut self.design.smooth, &[(true, "Smooth"), (false, "Pixels")]);
            });
            prop(ui, "Offset X", |ui| slider_i32(ui, &mut self.design.offset_x, -100..=100));
            prop(ui, "Offset Y", |ui| slider_i32(ui, &mut self.design.offset_y, -100..=100));
            ui.label(egui::RichText::new("Offset moves it off the screen's center, for games whose aim point isn't centered.").size(12.5).color(DIM));
            });
        });
    }
}
