// The Keybinds page: global hotkeys (on/off, next, previous, random, one per crosshair) and the randomizer.
// The background process registers the keys with RegisterHotKey, so nothing runs until one is pressed,
// and they work over games, exclusive fullscreen included.
use eframe::egui::{self, Vec2};

use crate::app::*;
use crate::design::{Circle, Design, Dot, Layer, Lines, Outline};
use crate::store::*;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    Toggle,
    Next,
    Previous,
    Random,
    Crosshair(usize),
}

pub enum Action {
    /// switch to a random crosshair from the pool now
    RandomNow,
    /// open a newly made-up crosshair in the designer
    Generate(Design),
}

#[derive(Default)]
pub struct KeysPage {
    /// waiting for a key for this
    capturing: Option<Target>,
    hint: String,
    hint_in_crosshairs: bool,
}

/// egui's key -> a Windows virtual-key code.
fn vk(key: egui::Key) -> Option<u32> {
    use egui::Key::*;
    let name = key.name();
    if name.len() == 1 {
        let c = name.chars().next()?;
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    Some(match key {
        Space => 0x20,
        Insert => 0x2D,
        Delete => 0x2E,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        ArrowLeft => 0x25,
        ArrowUp => 0x26,
        ArrowRight => 0x27,
        ArrowDown => 0x28,
        Minus => 0xBD,
        Equals => 0xBB,
        Comma => 0xBC,
        Period => 0xBE,
        Semicolon => 0xBA,
        Slash => 0xBF,
        Backslash => 0xDC,
        OpenBracket => 0xDB,
        CloseBracket => 0xDD,
        Backtick => 0xC0,
        Quote => 0xDE,
        _ => return None,
    })
}

/// Keys that are fine on their own: they don't type anything in a game's chat or a text box.
fn fine_alone(vk: u32) -> bool {
    matches!(vk, 0x70..=0x87 | 0x2D | 0x2E | 0x24 | 0x23 | 0x21 | 0x22)
}

/// A random crosshair of lines, a dot and maybe a circle, within sizes that look like a crosshair.
pub fn generate() -> Design {
    let r = |n: usize| random_below(n);
    let colors = ["#FFFFFF", "#2BFF88", "#3DE8FF", "#FF3B3B", "#FFE13D", "#FF4FD8", "#00FF00", "#00FFFF"];
    let color = colors[r(colors.len())].to_string();
    let outline = Outline { enabled: r(3) != 0, opacity: [1.0, 0.8, 0.5][r(3)], ..Outline::default() };
    let mut layers = Vec::new();
    let style = r(5);
    if style != 4 {
        // lines: a cross, a T or an X
        let t = 1 + r(3) as u32;
        layers.push(Layer::Lines(Lines {
            color: color.clone(),
            outline: outline.clone(),
            length: 3 + r(8) as u32,
            thickness: t,
            gap: r(7) as u32,
            top: r(4) != 0,
            rotation: if r(6) == 0 { 45.0 } else { 0.0 },
            ..Lines::default()
        }));
    }
    if style == 4 || r(2) == 0 {
        layers.push(Layer::Dot(Dot { color: color.clone(), outline: outline.clone(), size: [2.0, 3.0, 3.5, 4.0][r(4)], round: r(2) == 0, ..Dot::default() }));
    }
    if r(4) == 0 {
        layers.push(Layer::Circle(Circle { color: color.clone(), outline: outline.clone(), radius: 8.0 + r(10) as f32, thickness: [1.0, 1.5, 2.0][r(3)], ..Circle::default() }));
    }
    Design { name: unique_name("Random crosshair"), layers, ..Design::default() }
}

impl KeysPage {
    pub fn cancel_capture(&mut self) {
        self.capturing = None;
        self.hint.clear();
    }

    /// One key: its text, or a button that waits for a key. Returns true when it changed.
    fn key_button(&mut self, ui: &mut egui::Ui, target: Target, key: &mut Option<Hotkey>, failed: bool, rtl: bool) -> bool {
        let mut changed = false;
        let waiting = self.capturing == Some(target);
        let text = if waiting {
            "Press a key…".to_string()
        } else {
            key.map(|k| k.text()).unwrap_or_else(|| "Set key".into())
        };
        let color = if waiting { ACCENT } else if key.is_some() { TEXT } else { DIM };
        let mut b = egui::Button::new(egui::RichText::new(text).font(semi(14.0)).color(color)).min_size(Vec2::new(150.0, 34.0)).corner_radius(8);
        if waiting {
            b = b.stroke(egui::Stroke::new(1.5_f32, ACCENT));
        }

        let draw_main = |ui: &mut egui::Ui| {
            let resp = ui.add(b);
            if resp.clicked() {
                self.capturing = if waiting { None } else { Some(target) };
                self.hint.clear();
                if self.capturing.is_some() {
                    resp.surrender_focus();
                }
            }
        };

        if rtl {
            draw_main(ui);
            if key.is_some() && !waiting {
                if ui.add(egui::Button::new("×").frame(false)).on_hover_text("Remove this key").clicked() {
                    *key = None;
                    changed = true;
                }
            }
            if failed && !waiting {
                ui.label(egui::RichText::new("Another app has this key").color(DANGER).size(12.5));
            }
        } else {
            ui.horizontal(|ui| {
                if key.is_some() && !waiting {
                    if ui.add(egui::Button::new("×").frame(false)).on_hover_text("Remove this key").clicked() {
                        *key = None;
                        changed = true;
                    }
                }
                draw_main(ui);
                if failed && !waiting {
                    ui.label(egui::RichText::new("Another app has this key").color(DANGER).size(12.5));
                }
            });
        }

        // the key press, while waiting (no continuous request_repaint: egui wakes on input events)
        if self.capturing == Some(target) {
            let mut got = None;
            ui.input(|i| {
                for e in &i.events {
                    if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                        got = Some((*key, *modifiers));
                    }
                }
            });
            if let Some((k, m)) = got {
                if k == egui::Key::Escape {
                    self.capturing = None;
                    self.hint.clear();
                } else if let Some(code) = vk(k) {
                    let mods = (m.alt as u32) | ((m.ctrl as u32) << 1) | ((m.shift as u32) << 2);
                    if mods == 0 && !fine_alone(code) {
                        self.hint = "Add Ctrl, Alt or Shift: on its own that key would stop typing it in games.".into();
                        self.hint_in_crosshairs = matches!(target, Target::Crosshair(_));
                    } else {
                        *key = Some(Hotkey { mods, vk: code });
                        self.capturing = None;
                        self.hint.clear();
                        changed = true;
                    }
                }
            }
        }
        changed
    }

    /// Returns whether the keybinds changed (the app saves them), and a button's action.
    pub fn ui(&mut self, ui: &mut egui::Ui, keys: &mut Keybinds, names: &[String], library: &Library) -> (bool, Option<Action>) {
        let mut changed = false;
        let mut action = None;
        let failed: Vec<String> = std::fs::read_to_string(hotkey_status_file()).unwrap_or_default().lines().map(str::to_string).collect();
        egui::ScrollArea::vertical().id_salt("keys-scroll").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 }).show(ui, |ui| {
            glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                ui.label(egui::RichText::new("HOTKEYS").font(semi(11.5)).color(MUTED));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("They work everywhere, in games too (exclusive fullscreen included). Esc cancels a key you're setting.").color(DIM).size(13.0));
                ui.add_space(4.0);
                let items = [
                    (Target::Toggle, "Crosshair on / off", "", "toggle"),
                    (Target::Next, "Next crosshair", "In the order of the list Randomizer picks from.", "next"),
                    (Target::Previous, "Previous crosshair", "", "previous"),
                    (Target::Random, "Random crosshair", "From the list Randomizer picks from.", "random"),
                ];
                for (idx, (target, title, desc, id)) in items.into_iter().enumerate() {
                    let mut k = match target {
                        Target::Toggle => keys.toggle,
                        Target::Next => keys.next,
                        Target::Previous => keys.previous,
                        _ => keys.random,
                    };
                    let is_failed = failed.iter().any(|f| f == id);
                    let last = idx == 3;
                    if last {
                        row_last(ui, title, desc, |ui| {
                            if self.key_button(ui, target, &mut k, is_failed, true) {
                                changed = true;
                            }
                        });
                    } else {
                        row(ui, title, desc, |ui| {
                            if self.key_button(ui, target, &mut k, is_failed, true) {
                                changed = true;
                            }
                        });
                    }
                    match target {
                        Target::Toggle => keys.toggle = k,
                        Target::Next => keys.next = k,
                        Target::Previous => keys.previous = k,
                        _ => keys.random = k,
                    }
                }
                if !self.hint.is_empty() && !self.hint_in_crosshairs {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&self.hint).color(STAR).size(13.0));
                }
            });

            ui.add_space(14.0);
            glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                ui.label(egui::RichText::new("CROSSHAIR KEYS").font(semi(11.5)).color(MUTED));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("A key that switches straight to one crosshair.").color(DIM).size(13.0));
                ui.add_space(8.0);
                let mut remove = None;
                for i in 0..keys.crosshairs.len() {
                    let mut ck = keys.crosshairs[i].clone();
                    let is_failed = failed.iter().any(|f| *f == format!("crosshair:{}", ck.name));
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt(("ck", i)).width(220.0).selected_text(if ck.name.is_empty() { "Choose a crosshair" } else { ck.name.as_str() }).show_ui(ui, |ui| {
                            for n in names {
                                ui.selectable_value(&mut ck.name, n.clone(), n);
                            }
                        });
                        ui.add_space(8.0);
                        if self.key_button(ui, Target::Crosshair(i), &mut ck.key, is_failed, false) {
                            changed = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(egui::RichText::new("Remove").color(DANGER))).clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                    if ck != keys.crosshairs[i] {
                        keys.crosshairs[i] = ck;
                        changed = true;
                    }
                    ui.add_space(4.0);
                }
                if let Some(i) = remove {
                    keys.crosshairs.remove(i);
                    self.capturing = None;
                    changed = true;
                }
                if ui.button("+  Add a crosshair key").clicked() {
                    keys.crosshairs.push(CrosshairKey { name: names.first().cloned().unwrap_or_default(), key: None });
                    self.capturing = Some(Target::Crosshair(keys.crosshairs.len() - 1));
                    self.hint.clear();
                    changed = true;
                }
                if !self.hint.is_empty() && self.hint_in_crosshairs {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(&self.hint).color(STAR).size(13.0));
                }
            });

            ui.add_space(14.0);
            glass_panel(ui, egui::Margin::symmetric(20, 16), |ui| {
                ui.label(egui::RichText::new("RANDOMIZER").font(semi(11.5)).color(MUTED));
                ui.add_space(4.0);
                row(ui, "Pick from", "Random, next and previous use this list.", |ui| {
                    let text = if keys.pool == "favorites" {
                        "Favorites".to_string()
                    } else if let Some(c) = keys.pool.strip_prefix("category:") {
                        c.to_string()
                    } else {
                        "All crosshairs".to_string()
                    };
                    let before = keys.pool.clone();
                    egui::ComboBox::from_id_salt("pool").width(200.0).selected_text(text).show_ui(ui, |ui| {
                        ui.selectable_value(&mut keys.pool, String::new(), "All crosshairs");
                        ui.selectable_value(&mut keys.pool, "favorites".to_string(), "Favorites");
                        for c in &library.categories {
                            ui.selectable_value(&mut keys.pool, format!("category:{}", c.name), &c.name);
                        }
                    });
                    changed |= keys.pool != before;
                });
                row(ui, "New one for every game", "A random crosshair each time a game comes to the front: another game, or the same one started again.", |ui| {
                    changed |= toggle(ui, &mut keys.random_on_game).changed();
                });
                row(ui, "Random crosshair now", "", |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Pick one").font(semi(13.5)).color(ON_ACCENT)).fill(ACCENT).stroke(egui::Stroke::NONE).min_size(Vec2::new(0.0, 34.0)).corner_radius(8)).clicked() {
                        action = Some(Action::RandomNow);
                    }
                });
                row_last(ui, "Make up a new one", "A random design of lines, a dot and maybe a circle. It opens in the designer: save it if you like it.", |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Generate").font(semi(13.5))).min_size(Vec2::new(0.0, 34.0)).corner_radius(8)).clicked() {
                        action = Some(Action::Generate(generate()));
                    }
                });
            });
            ui.add_space(20.0);
            });
        });
        (changed, action)
    }
}
