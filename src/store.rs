// Where settings and crosshairs live, shared by the background process and the app window.
//   %LOCALAPPDATA%\Crosshair\settings.json   - Settings
//   %LOCALAPPDATA%\Crosshair\library.json    - favorites and categories (the app window)
//   %LOCALAPPDATA%\Crosshair\crosshairs\*.json - one Design per file; the file name is its name
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::Registry::*;

use crate::design::{self, Design};
use crate::util::*;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "Crosshair R";
/// Run values of earlier builds (part of GameBarStats, then plain "Crosshair").
const OLD_RUN_VALUES: [&str; 2] = ["GameBarStats Crosshair", "Crosshair"];

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    GameBar,
    Overlay,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub mode: Mode,
    /// Game Bar mode: show our own window until the widget is up (after sign-in, before Win + G)
    pub overlay_until_game_bar: bool,
    /// file name (without .json) in crosshairs\
    pub active: String,
    /// where the crosshair shows: everywhere, only in games, ...
    pub show_when: ShowWhen,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ShowWhen {
    /// everywhere (a game's own rule can still hide it there)
    #[default]
    Always,
    /// only while a game is in front: one of yours, one Windows knows, or anything fullscreen
    Games,
    /// only in the games on your list
    Selected,
    /// everywhere except the games on your list
    Except,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: true, mode: Mode::GameBar, overlay_until_game_bar: true, active: "Small cross".into(), show_when: ShowWhen::Always }
    }
}

pub fn settings_file() -> PathBuf {
    data_dir().join("settings.json")
}

pub fn designs_dir() -> PathBuf {
    data_dir().join("crosshairs")
}

pub fn load_settings() -> Settings {
    std::fs::read_to_string(settings_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_settings(s: &Settings) {
    if let Ok(t) = serde_json::to_string_pretty(s) {
        write_replace(&settings_file(), t.as_bytes());
    }
}

/// The saved crosshairs, by file name. Writes the presets the first time.
pub fn design_names() -> Vec<String> {
    let dir = designs_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
                .filter_map(|e| e.path().file_stem().map(|s| s.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() && !dir.join(".presets-written").exists() {
        let _ = std::fs::create_dir_all(&dir);
        for d in design::presets() {
            if let Ok(t) = serde_json::to_string_pretty(&d) {
                let _ = std::fs::write(dir.join(format!("{}.json", d.name)), t);
                names.push(d.name.clone());
            }
        }
        let _ = std::fs::write(dir.join(".presets-written"), b"");
    }
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub fn load_design(name: &str) -> Option<Design> {
    let text = std::fs::read_to_string(designs_dir().join(format!("{name}.json"))).ok()?;
    serde_json::from_str(&text).ok()
}

// ---------------------------------------------------------------- start with Windows (HKCU Run, no admin)

pub fn startup_command() -> String {
    format!("\"{}\" --background", exe_path().display())
}

pub fn startup_enabled() -> bool {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
    rc == 0 && from_wide(&buf).eq_ignore_ascii_case(&startup_command())
}

/// Swaps the old Run value for the new one (keeping "start with Windows" as it was).
pub fn move_old_startup() {
    let k = wide(RUN_KEY);
    for old in OLD_RUN_VALUES {
        let v = wide(old);
        let mut size = 0u32;
        let had = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) } == 0;
        if had {
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr()) };
            set_startup(true);
        }
    }
    // Upgrade earlier no-arg startup entry to --background so boot stays in the tray.
    let v = wide(RUN_VALUE);
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size) };
    let no_arg = format!("\"{}\"", exe_path().display());
    if rc == 0 && from_wide(&buf).eq_ignore_ascii_case(&no_arg) {
        set_startup(true);
    }
}

pub fn set_startup(on: bool) {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        if on {
            let cmd = wide(&startup_command());
            RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), REG_SZ, cmd.as_ptr() as *const _, (cmd.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr());
        }
    }
}


pub fn design_file(name: &str) -> PathBuf {
    designs_dir().join(format!("{name}.json"))
}

pub fn save_design(name: &str, d: &Design) -> bool {
    let _ = std::fs::create_dir_all(designs_dir());
    serde_json::to_string_pretty(d).map(|t| write_replace(&design_file(name), t.as_bytes())).unwrap_or(false)
}

/// A name that can be a file name: no \ / : * ? " < > |, trimmed, not empty.
pub fn clean_name(s: &str) -> String {
    let t: String = s.chars().filter(|c| !"\\/:*?\"<>|".contains(*c) && !c.is_control()).collect();
    let t = t.trim().trim_end_matches('.').trim().to_string();
    if t.is_empty() { "Crosshair".into() } else { t.chars().take(60).collect() }
}

/// `base`, or `base 2`, `base 3`... whichever isn't taken yet.
pub fn unique_name(base: &str) -> String {
    let base = clean_name(base);
    if !design_file(&base).exists() {
        return base;
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !design_file(n).exists()).unwrap()
}

/// Writes any starter crosshair that's missing. Returns how many.
pub fn restore_presets() -> usize {
    let mut n = 0;
    for d in design::presets() {
        if !design_file(&d.name).exists() && save_design(&d.name, &d) {
            n += 1;
        }
    }
    n
}

// ---------------------------------------------------------------- library (favorites, categories)

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Category {
    pub name: String,
    pub items: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub favorites: Vec<String>,
    pub categories: Vec<Category>,
}

fn library_file() -> PathBuf {
    data_dir().join("library.json")
}

pub fn load_library() -> Library {
    std::fs::read_to_string(library_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_library(l: &Library) {
    if let Ok(t) = serde_json::to_string_pretty(l) {
        write_replace(&library_file(), t.as_bytes());
    }
}

impl Library {
    pub fn rename(&mut self, from: &str, to: &str) {
        for n in self.favorites.iter_mut().chain(self.categories.iter_mut().flat_map(|c| c.items.iter_mut())) {
            if n == from {
                *n = to.to_string();
            }
        }
    }

    pub fn forget(&mut self, name: &str) {
        self.favorites.retain(|n| n != name);
        for c in &mut self.categories {
            c.items.retain(|n| n != name);
        }
    }
}

// ---------------------------------------------------------------- live preview from the designer

/// While the designer's "Preview on screen" is on, the crosshair being edited is shown instead of the
/// active one. `pid` is the app window's process: when it exits, the preview ends by itself.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Preview {
    pub pid: u32,
    pub design: Design,
}

pub fn preview_file() -> PathBuf {
    data_dir().join("preview.json")
}

pub fn load_preview() -> Option<Preview> {
    std::fs::read_to_string(preview_file()).ok().and_then(|t| serde_json::from_str(&t).ok())
}

pub fn save_preview(p: &Preview) {
    if let Ok(t) = serde_json::to_string(p) {
        write_replace(&preview_file(), t.as_bytes());
    }
}

pub fn clear_preview() {
    let _ = std::fs::remove_file(preview_file());
}

// ---------------------------------------------------------------- per-game rules

/// What to do while a game is in front. Its first enabled rule that matches wins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameRule {
    pub name: String,
    /// the exe's file name; * matches any text (FiveM_*GTAProcess.exe)
    pub pattern: String,
    /// where it was found, for its icon
    pub path: String,
    pub enabled: bool,
    /// no crosshair in this game
    pub hide: bool,
    /// a crosshair of its own; empty = the one in use
    pub crosshair: String,
    /// its own display mode; None = the global one
    pub mode: Option<Mode>,
    /// added to the crosshair's own offset
    pub offset_x: i32,
    pub offset_y: i32,
}

impl Default for GameRule {
    fn default() -> Self {
        GameRule { name: String::new(), pattern: String::new(), path: String::new(), enabled: true, hide: false, crosshair: String::new(), mode: None, offset_x: 0, offset_y: 0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameRules {
    pub rules: Vec<GameRule>,
}

impl GameRules {
    /// The rule for exe file name `exe`, if any.
    pub fn find(&self, exe: &str) -> Option<&GameRule> {
        self.rules.iter().find(|r| r.enabled && crate::games::matches(&r.pattern, exe))
    }
}

fn games_file() -> PathBuf {
    data_dir().join("games.json")
}

pub fn load_rules() -> GameRules {
    std::fs::read_to_string(games_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_rules(r: &GameRules) {
    if let Ok(t) = serde_json::to_string_pretty(r) {
        write_replace(&games_file(), t.as_bytes());
    }
}

/// The last app the background process saw in front (not the Crosshair window): "exe|path|game(0/1)".
/// Shown on the Games page, so you can see what to add.
pub fn front_file() -> PathBuf {
    data_dir().join("front.txt")
}

// ---------------------------------------------------------------- keybinds and randomizer

/// A global hotkey: RegisterHotKey's modifiers (Alt 1, Ctrl 2, Shift 4, Win 8) and virtual-key code.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

impl Hotkey {
    pub fn text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (bit, name) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
            if self.mods & bit != 0 {
                parts.push(name.into());
            }
        }
        parts.push(vk_name(self.vk));
        parts.join(" + ")
    }
}

pub fn vk_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).unwrap().to_string(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x20 => "Space".into(),
        0x0D => "Enter".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "Page Up".into(),
        0x22 => "Page Down".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x6A => "Num *".into(),
        0x6B => "Num +".into(),
        0x6D => "Num -".into(),
        0x6E => "Num .".into(),
        0x6F => "Num /".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("Key {vk}"),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrosshairKey {
    pub name: String,
    pub key: Option<Hotkey>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keybinds {
    /// crosshair on / off
    pub toggle: Option<Hotkey>,
    pub next: Option<Hotkey>,
    pub previous: Option<Hotkey>,
    pub random: Option<Hotkey>,
    /// a key that switches to one crosshair
    pub crosshairs: Vec<CrosshairKey>,
    /// what next / previous / random pick from: "all", "favorites" or "category:<name>"
    pub pool: String,
    /// a random crosshair from the pool when a game comes to the front (a new one: another game, or a restart)
    pub random_on_game: bool,
}

fn keys_file() -> PathBuf {
    data_dir().join("keybinds.json")
}

pub fn load_keys() -> Keybinds {
    std::fs::read_to_string(keys_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save_keys(k: &Keybinds) {
    if let Ok(t) = serde_json::to_string_pretty(k) {
        write_replace(&keys_file(), t.as_bytes());
    }
}

/// The hotkeys Windows wouldn't give us (another app has them): one action per line, written by the
/// background process.
pub fn hotkey_status_file() -> PathBuf {
    data_dir().join("hotkeys.txt")
}

/// The crosshairs in `pool`, in the library's order. Empty pool = all of them.
pub fn pool_names(pool: &str) -> Vec<String> {
    let all = design_names();
    let lib = load_library();
    let pick: Vec<String> = if pool == "favorites" {
        lib.favorites.clone()
    } else if let Some(c) = pool.strip_prefix("category:") {
        lib.categories.iter().find(|x| x.name == c).map(|x| x.items.clone()).unwrap_or_default()
    } else {
        return all;
    };
    let v: Vec<String> = all.into_iter().filter(|n| pick.contains(n)).collect();
    if v.is_empty() { design_names() } else { v }
}

/// A random number below `n`, without a random-number crate: the clock's nanoseconds, mixed.
pub fn random_below(n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7);
    let mut x = t ^ 0x9E37_79B9_7F4A_7C15 ^ (std::process::id() as u64).rotate_left(32);
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51afd7ed558ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ceb9fe1a85ec53);
    x ^= x >> 33;
    (x % n as u64) as usize
}

/// A random crosshair from `pool`, not `current` when there's another one.
pub fn random_pick(pool: &str, current: &str) -> Option<String> {
    let mut v = pool_names(pool);
    if v.len() > 1 {
        v.retain(|n| n != current);
    }
    if v.is_empty() { None } else { Some(v[random_below(v.len())].clone()) }
}

// ---------------------------------------------------------------- window bounds (position, size, maximized)

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

fn window_file() -> PathBuf {
    data_dir().join("window.json")
}

pub fn load_window_bounds() -> Option<WindowBounds> {
    let b: WindowBounds = std::fs::read_to_string(window_file()).ok().and_then(|t| serde_json::from_str(&t).ok())?;
    if !b.x.is_finite() || !b.y.is_finite() || !b.width.is_finite() || !b.height.is_finite() {
        return None;
    }
    if b.width < 980.0 || b.height < 600.0 || b.width > 8192.0 || b.height > 8192.0 {
        return None;
    }
    Some(b)
}

pub fn save_window_bounds(b: &WindowBounds) {
    if let Ok(t) = serde_json::to_string_pretty(b) {
        write_replace(&window_file(), t.as_bytes());
    }
}
