// The Games page: where the crosshair shows (everywhere, only in games, ...), your games with a rule each
// (its own crosshair, hidden, its own display mode, offset), and a picker to add one from the apps running
// now or the games Windows knows. The background process applies the rules when the app in front changes.
use std::collections::HashMap;

use eframe::egui::{self, Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2};

use crate::app::*;
use crate::games::{self, RunningApp};
use crate::store::*;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Running,
    Installed,
    ByName,
}

struct Picker {
    tab: Tab,
    running: Vec<RunningApp>,
    /// (path, name), loaded when first shown
    installed: Option<Vec<(String, String)>>,
    search: String,
    by_name: String,
}

#[derive(Default)]
pub struct GamesPage {
    selected: Option<usize>,
    picker: Option<Picker>,
    icons: HashMap<String, Option<TextureHandle>>,
}

/// A pattern for an exe: FiveM's game process has its build number in its name, so match any build.
fn suggest_pattern(exe: &str) -> String {
    let l = exe.to_lowercase();
    if l.starts_with("fivem_") && l.ends_with("gtaprocess.exe") {
        "FiveM_*GTAProcess.exe".into()
    } else {
        exe.to_string()
    }
}

fn caption(ui: &mut egui::Ui, t: &str) {
    ui.label(egui::RichText::new(t).font(semi(11.5)).color(DIM));
}

impl GamesPage {
    pub fn open_picker(&mut self) {
        self.picker = Some(Picker { tab: Tab::Running, running: games::running_apps(), installed: None, search: String::new(), by_name: String::new() });
    }

    pub fn has_picker(&self) -> bool {
        self.picker.is_some()
    }

    pub fn close_picker(&mut self) {
        self.picker = None;
    }

    fn icon(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureId> {
        if path.is_empty() {
            return None;
        }
        self.icons
            .entry(path.to_lowercase())
            .or_insert_with(|| {
                games::icon_rgba(path, 32).map(|px| ctx.load_texture(format!("icon:{path}"), egui::ColorImage::from_rgba_premultiplied([32, 32], &px), egui::TextureOptions::LINEAR))
            })
            .as_ref()
            .map(|t| t.id())
    }

    /// An app's icon in a 32 x 32 box, or a gamepad when it has none.
    fn draw_icon(&mut self, ui: &egui::Ui, r: Rect, path: &str) {
        match self.icon(ui.ctx(), path) {
            Some(id) => {
                ui.painter().image(id, r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                ui.painter().rect_filled(r, 8.0, WELL);
                icon(ui.painter(), r.center(), Icon::Games, DIM);
            }
        }
    }

    fn add(&mut self, rules: &mut GameRules, path: &str, name: String, pattern: String) -> bool {
        if let Some(i) = rules.rules.iter().position(|r| r.pattern.eq_ignore_ascii_case(&pattern)) {
            self.selected = Some(i); // already there
            return false;
        }
        rules.rules.push(GameRule { name, pattern, path: path.to_string(), ..GameRule::default() });
        self.selected = Some(rules.rules.len() - 1);
        true
    }

    /// Returns true when the rules or settings changed (the app saves them).
    pub fn ui(&mut self, ui: &mut egui::Ui, rules: &mut GameRules, settings: &mut Settings, crosshairs: &[String]) -> bool {
        let mut changed = false;

        // where it shows (wrapped in an obsidian glass card)
        glass_panel(ui, egui::Margin::symmetric(18, 14), |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Show the crosshair").font(semi(15.0)));
                ui.add_space(10.0);
                changed |= segmented(
                    ui,
                    &mut settings.show_when,
                    &[(ShowWhen::Always, "Everywhere"), (ShowWhen::Games, "In games"), (ShowWhen::Selected, "Only in my games"), (ShowWhen::Except, "Not in my games")],
                );
            });
            ui.add_space(4.0);
            let explain = match settings.show_when {
                ShowWhen::Always => "Everywhere, except in games you set to hide it.",
                ShowWhen::Games => "While a game is in front: one of yours, one Windows knows as a game, or anything fullscreen.",
                ShowWhen::Selected => "Only while one of the games below is in front.",
                ShowWhen::Except => "Everywhere except while one of the games below is in front.",
            };
            ui.label(egui::RichText::new(explain).color(DIM).size(13.0));

            // what's been in front lately
            if let Ok(line) = std::fs::read_to_string(front_file()) {
                let mut parts = line.splitn(3, '|');
                let (exe, path, game) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next() == Some("1"));
                if !exe.is_empty() && exe != "explorer.exe" {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Last app in front:").color(DIM).size(13.0));
                        ui.label(egui::RichText::new(exe).font(semi(13.0)));
                        if game {
                            ui.label(egui::RichText::new("· seen as a game").color(GOOD).size(13.0));
                        }
                        let ruled = rules.find(exe).is_some();
                        if !ruled && ui.add(egui::Button::new(egui::RichText::new("Add it").font(semi(13.0)).color(ACCENT)).frame(false)).clicked() {
                            let name = games::display_name(path);
                            changed |= self.add(rules, path, name, suggest_pattern(exe));
                        }
                    });
                }
            }
        });
        ui.add_space(14.0);

        // my games | the selected game's rule
        let area = ui.available_rect_before_wrap();
        let list_r = Rect::from_min_size(area.min, Vec2::new(340.0, area.height()));
        let edit_r = Rect::from_min_max(Pos2::new(list_r.right() + 18.0, area.top()), area.max);
        ui.allocate_rect(area, Sense::hover());
        let mut lu = ui.new_child(egui::UiBuilder::new().id_salt("game-list").max_rect(list_r).layout(egui::Layout::top_down(egui::Align::Min)));
        self.list(&mut lu, rules, crosshairs);
        let mut eu = ui.new_child(egui::UiBuilder::new().id_salt("game-edit").max_rect(edit_r).layout(egui::Layout::top_down(egui::Align::Min)));
        changed |= self.editor(&mut eu, rules, crosshairs);

        changed |= self.picker(ui.ctx(), rules);
        changed
    }

    fn list(&mut self, ui: &mut egui::Ui, rules: &mut GameRules, crosshairs: &[String]) {
        ui.horizontal(|ui| {
            caption(ui, "MY GAMES");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let add = egui::Button::new(egui::RichText::new("+  Add game").font(semi(14.0)).color(ON_ACCENT)).fill(ACCENT).min_size(Vec2::new(0.0, 32.0)).corner_radius(8);
                if ui.add(add).clicked() {
                    self.open_picker();
                }
            });
        });
        ui.add_space(6.0);
        if rules.rules.is_empty() {
            ui.add_space(20.0);
            ui.label(egui::RichText::new("No games yet. Add one to give it its own crosshair, hide the crosshair in it, or show it with Game Bar there.").color(DIM));
            return;
        }
        if self.selected.map_or(true, |i| i >= rules.rules.len()) {
            self.selected = Some(0);
        }
        egui::ScrollArea::vertical().id_salt("games-scroll").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 10, top: 0, bottom: 0 }).show(ui, |ui| {
            for i in 0..rules.rules.len() {
                let r = rules.rules[i].clone();
                let selected = self.selected == Some(i);
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 58.0), Sense::click());
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let p = ui.painter();
                if selected {
                    p.rect_filled(rect, 11.0, SELECTED_BG);
                    p.rect_stroke(rect, 11.0, Stroke::new(1.2_f32, ACCENT), StrokeKind::Inside);
                } else {
                    p.rect_filled(rect, 11.0, if resp.hovered() { CARD_HOVER } else { CARD });
                    p.rect_stroke(rect, 11.0, Stroke::new(1.0_f32, if resp.hovered() { LINE_STRONG } else { LINE }), StrokeKind::Inside);
                }
                let ic = Rect::from_center_size(rect.left_center() + Vec2::new(28.0, 0.0), Vec2::splat(32.0));
                self.draw_icon(ui, ic, &r.path);
                let col = if r.enabled { TEXT } else { DIM };
                let name = if r.name.is_empty() { r.pattern.clone() } else { r.name.clone() };
                ui.painter().text(Pos2::new(rect.left() + 54.0, rect.center().y - 9.0), Align2::LEFT_CENTER, shorten_to(&name, 30), semi(14.5), col);
                let mut what = Vec::new();
                if !r.enabled {
                    what.push("Off".to_string());
                }
                if r.hide {
                    what.push("No crosshair".to_string());
                } else {
                    let ch = if r.crosshair.is_empty() || !crosshairs.contains(&r.crosshair) { "Crosshair in use".to_string() } else { r.crosshair.clone() };
                    what.push(ch);
                    if let Some(m) = r.mode {
                        what.push(if m == Mode::GameBar { "Game Bar".into() } else { "Overlay".into() });
                    }
                }
                ui.painter().text(Pos2::new(rect.left() + 54.0, rect.center().y + 11.0), Align2::LEFT_CENTER, shorten_to(&what.join(" · "), 38), body(12.5), DIM);
                if resp.clicked() {
                    self.selected = Some(i);
                }
                ui.add_space(2.0);
            }
            });
        });
    }

    fn editor(&mut self, ui: &mut egui::Ui, rules: &mut GameRules, crosshairs: &[String]) -> bool {
        let Some(i) = self.selected.filter(|&i| i < rules.rules.len()) else { return false };
        let before = rules.rules[i].clone();
        let mut remove = false;
        {
            let r = &mut rules.rules[i];
            egui::ScrollArea::vertical().id_salt("game-editor-scroll").auto_shrink([false, false]).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 10, top: 0, bottom: 0 }).show(ui, |ui| {
                glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                    ui.horizontal(|ui| {
                        let (ic, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                        let path = r.path.clone();
                        self.draw_icon(ui, ic, &path);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            let col_w = (ui.available_width() - 56.0).max(80.0);
                            ui.set_max_width(col_w);
                            ui.add(egui::TextEdit::singleline(&mut r.name).font(semi(18.0)).frame(false).hint_text("Name").desired_width(col_w));
                            ui.add(egui::Label::new(egui::RichText::new(if r.path.is_empty() { "Added by name".to_string() } else { r.path.clone() }).color(DIM).size(12.0)).truncate());
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            toggle(ui, &mut r.enabled).on_hover_text("Use this game's rule");
                        });
                    });
                    ui.add_space(6.0);

                    row(ui, "Matches", "The exe's file name. * matches any text.", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut r.pattern).desired_width(220.0).font(body(14.0)));
                    });
                    let mut show = !r.hide;
                    if r.hide {
                        row_last(ui, "Crosshair in this game", "", |ui| {
                            segmented(ui, &mut show, &[(true, "Show"), (false, "Hide")]);
                        });
                    } else {
                        row(ui, "Crosshair in this game", "", |ui| {
                            segmented(ui, &mut show, &[(true, "Show"), (false, "Hide")]);
                        });
                    }
                    r.hide = !show;
                    if !r.hide {
                        row(ui, "Which crosshair", "Its own, or the one in use everywhere else.", |ui| {
                            let text = if r.crosshair.is_empty() { "The one in use".to_string() } else { r.crosshair.clone() };
                            egui::ComboBox::from_id_salt("rule-crosshair").width(200.0).selected_text(text).show_ui(ui, |ui| {
                                ui.selectable_value(&mut r.crosshair, String::new(), "The one in use");
                                for n in crosshairs {
                                    ui.selectable_value(&mut r.crosshair, n.clone(), n);
                                }
                            });
                        });
                        row(ui, "Display mode", "Use Game Bar for exclusive fullscreen.", |ui| {
                            let text = match r.mode {
                                None => "Same as everywhere",
                                Some(Mode::GameBar) => "Game Bar",
                                Some(Mode::Overlay) => "Overlay",
                            };
                            egui::ComboBox::from_id_salt("rule-mode").width(200.0).selected_text(text).show_ui(ui, |ui| {
                                ui.selectable_value(&mut r.mode, None, "Same as everywhere");
                                ui.selectable_value(&mut r.mode, Some(Mode::GameBar), "Game Bar");
                                ui.selectable_value(&mut r.mode, Some(Mode::Overlay), "Overlay");
                            });
                        });
                        row_last(ui, "Offset", "For a game whose aim point isn't the screen's center, in pixels.", |ui| {
                            ui.add(egui::DragValue::new(&mut r.offset_y).range(-200..=200).speed(0.25).prefix("Y  "));
                            ui.add(egui::DragValue::new(&mut r.offset_x).range(-200..=200).speed(0.25).prefix("X  "));
                        });
                    }
                    ui.add_space(10.0);
                    if ui.add(egui::Button::new(egui::RichText::new("Remove this game").color(DANGER))).clicked() {
                        remove = true;
                    }
                });
                ui.add_space(12.0);
                });
            });
        }
        if remove {
            rules.rules.remove(i);
            self.selected = if rules.rules.is_empty() { None } else { Some(i.min(rules.rules.len() - 1)) };
            return true;
        }
        rules.rules[i] != before
    }

    fn picker(&mut self, ctx: &egui::Context, rules: &mut GameRules) -> bool {
        let Some(mut pk) = self.picker.take() else { return false };
        let mut changed = false;
        let mut open = true;
        let mut close = false;
        // dim the page below the top bar
        egui::Area::new("picker-dim".into()).order(egui::Order::Middle).fixed_pos(Pos2::new(0.0, TOPBAR_H)).show(ctx, |ui| {
            let screen = ctx.screen_rect();
            let r = Rect::from_min_max(Pos2::new(screen.left(), TOPBAR_H), screen.max);
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(150));
            if ui.allocate_rect(r, Sense::click()).clicked() {
                close = true;
            }
        });
        egui::Window::new(egui::RichText::new("Add a game").font(semi(17.0)))
                // above the dimmed page, which is in the Middle layer
                .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(600.0, 470.0))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    segmented(ui, &mut pk.tab, &[(Tab::Running, "Running now"), (Tab::Installed, "Games on this PC"), (Tab::ByName, "By name")]);
                    if pk.tab == Tab::Running {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Refresh").clicked() {
                                pk.running = games::running_apps();
                            }
                        });
                    }
                });
                ui.add_space(8.0);
                if pk.tab == Tab::ByName {
                    ui.label("The game's exe file name, e.g. FortniteClient-Win64-Shipping.exe. Use * for any text.");
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut pk.by_name).desired_width(400.0).hint_text("game.exe").margin(egui::Margin::symmetric(10, 7)));
                        let ok = !pk.by_name.trim().is_empty();
                        let submit = ok && (ui.add_enabled(ok, egui::Button::new(egui::RichText::new("Add").color(ON_ACCENT)).fill(ACCENT)).clicked() || ctx.input(|i| i.key_pressed(egui::Key::Enter)));
                        if submit {
                            let p = pk.by_name.trim().to_string();
                            let name = p.trim_end_matches(".exe").trim_end_matches(".EXE").replace('*', "").to_string();
                            changed |= self.add(rules, "", name, p);
                            close = true;
                        }
                    });
                    return;
                }
                ui.add(egui::TextEdit::singleline(&mut pk.search).hint_text("Search").desired_width(f32::INFINITY).margin(egui::Margin::symmetric(10, 7)));
                ui.add_space(6.0);
                let q = pk.search.trim().to_lowercase();
                // (path, name, detail, game)
                let entries: Vec<(String, String, String, bool)> = match pk.tab {
                    Tab::Running => pk.running.iter().map(|a| (a.path.clone(), a.title.clone(), games::exe_name(&a.path), a.game)).collect(),
                    _ => {
                        if pk.installed.is_none() {
                            let mut v: Vec<(String, String)> = games::known_games().into_iter().filter(|p| std::path::Path::new(p).exists()).map(|p| {
                                let n = games::display_name(&p);
                                (p, n)
                            }).collect();
                            v.sort_by_key(|(_, n)| n.to_lowercase());
                            pk.installed = Some(v);
                        }
                        pk.installed.as_ref().unwrap().iter().map(|(p, n)| (p.clone(), n.clone(), games::exe_name(p), true)).collect()
                    }
                };
                let entries: Vec<_> = entries.into_iter().filter(|e| q.is_empty() || e.1.to_lowercase().contains(&q) || e.2.to_lowercase().contains(&q)).collect();
                if entries.is_empty() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| ui.label(egui::RichText::new("Nothing here. Try another tab, or By name.").color(DIM)));
                    return;
                }
                egui::ScrollArea::vertical().id_salt("picker-scroll").auto_shrink([false, false]).show(ui, |ui| {
                    for (path, name, exe, game) in entries {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 50.0), Sense::click());
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect_filled(rect, 9.0, if resp.hovered() { CARD_HOVER } else { Color32::TRANSPARENT });
                        let ic = Rect::from_center_size(rect.left_center() + Vec2::new(24.0, 0.0), Vec2::splat(30.0));
                        self.draw_icon(ui, ic, &path);
                        let p = ui.painter();
                        p.text(Pos2::new(rect.left() + 48.0, rect.center().y - 9.0), Align2::LEFT_CENTER, shorten_to(&name, 48), semi(14.0), TEXT);
                        p.text(Pos2::new(rect.left() + 48.0, rect.center().y + 10.0), Align2::LEFT_CENTER, shorten_to(&exe, 60), body(12.0), DIM);
                        let mut right = rect.right() - 12.0;
                        let already = rules.find(&exe).is_some();
                        let tag = if already { Some(("ADDED", DIM)) } else if game { Some(("GAME", GOOD)) } else { None };
                        if let Some((t, c)) = tag {
                            let g = p.layout_no_wrap(t.into(), semi(10.5), c);
                            let br = Rect::from_min_size(Pos2::new(right - g.size().x - 12.0, rect.center().y - 9.0), Vec2::new(g.size().x + 12.0, 18.0));
                            p.rect_stroke(br, 9.0, Stroke::new(1.0_f32, c), StrokeKind::Inside);
                            p.galley(br.center() - g.size() / 2.0, g, c);
                            right = br.left() - 8.0;
                        }
                        let _ = right;
                        if resp.clicked() {
                            changed |= self.add(rules, &path, name.clone(), suggest_pattern(&exe));
                            close = true;
                        }
                    }
                });
            });
        if open && !close && !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.picker = Some(pk);
        }
        changed
    }
}

fn shorten_to(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max - 1).collect::<String>() + "…" }
}
