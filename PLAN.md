> Development notes, kept as written. Crosshair R began as a second widget in a Game Bar stats project
> ("GameBarStats" / "Stats Bar" below) and was called "Crosshair" (`Crosshair.exe`) until it became its own app.

# Crosshair app: plan

A lightweight crosshair app with a native library and designer, in Rust. It lives in this folder, as
its own program (`Crosshair.exe`), and doesn't need StatsHelper. The crosshair is shown by a **Game Bar
widget by default** (works over every game, including exclusive fullscreen), or by the app's own overlay
window if you pick that display mode.

**Working name:** "Crosshair". Pick a final name before release. It must not reuse another crosshair
product's name, logo, colors or look; the features can be similar, the design is our own.

## Goals

- **Light:** while you play: 0% CPU when idle, a few MB of private memory. Everything draws once and then
  waits for Windows events. No timers, no polling.
- **Reliable:** never takes mouse clicks, and is centered on the exact center pixel of the screen.
  Back after a reboot with as few clicks as Windows allows (see "After a reboot").
- **Native:** no web page, no WebView, no Electron or Tauri. Rust for the app, C++/WinRT for the widget.

## Display modes

Settings → Display → **Display mode**:

| Mode | How it's shown | Good | Limits |
|---|---|---|---|
| **Game Bar mode** (default) | A "Crosshair" Game Bar widget, pinned and click-through | Shows over **every** game, exclusive fullscreen included | Game Bar must have been opened once since sign-in (Win + G); click-through has to be turned on once in Game Bar |
| **Overlay mode** | The app's own transparent, click-through, topmost window | Starts at sign-in with no clicks; always click-through | Not over true *exclusive* fullscreen (borderless, windowed and most modern "fullscreen" games are fine) |

Plus a **Game Bar status** panel under the mode picker, filled from what the widget reports:
widget installed ✓ · pinned ✓ · click-through on ✓ · showing ✓. Each line that isn't done says exactly
what to click (e.g. "Press Win + G, open Widgets → Crosshair, click the pin, then the click-through
button").

### Game Bar mode: how it works

- **The widget:** a second widget, **Crosshair**, in the existing `StatsWidget` package (one install gives
  Stats Bar and Crosshair). It shows one image at 1 physical pixel = 1 screen pixel, like Stats Bar does.
- **Who draws:** the Rust app renders the active crosshair with the same render module as the designer
  (so it looks identical) and writes `crosshair.png` + `crosshair.txt` (version, offset) into the widget's
  data folder: `%LOCALAPPDATA%\Packages\GameBarStats.Widget_9hg8z2d8zyge6\LocalState\crosshair\`.
- **No polling:** the widget waits on a folder-change notification for that folder and only reloads when
  the app writes a new image. With the app not running, the widget keeps showing the last crosshair.
- **Exact centering:** the widget calls `CenterWindowAsync`, then reads its real `WindowBounds` and
  shifts the image inside its window by whatever is left over (title bar, odd pixels), so the crosshair
  center lands on the screen's center pixel. It re-checks when the bounds or resolution change, and on
  every start (fixes the "restart the widget after boot" problem).
- **Status back to the app:** the widget writes `status.txt` (pinned, click-through, Game Bar open,
  bounds) when those change; the app shows it in the Game Bar status panel.
- **Per-game rules and hotkeys** need the Rust app running (it watches the foreground app and writes the
  crosshair to show, or "hidden"). The widget alone shows your default crosshair.
- **Memory:** the widget trims its working set after setup (`SetProcessWorkingSetSize`, like Stats Bar).

### After a reboot

Game Bar doesn't run at sign-in, and pinned widgets only come back once it has been opened. Microsoft's
docs say outside apps can't launch Game Bar widgets. So, to test in phase 1:

1. Does a pinned widget come back on its own on this PC after sign-in (e.g. when a game starts and Game Bar
   wakes up)? Record the answer here.
2. Can the app wake Game Bar at sign-in without showing it or needing a click? Only if a clean, documented
   way exists; no fake key presses.
3. **Fallback, on by default:** in Game Bar mode, the app shows its overlay window until the widget reports
   it's showing, then hides it. So the crosshair is there from sign-in either way, and moves into Game Bar
   as soon as Game Bar is up. (Exclusive fullscreen still needs Game Bar opened once.)

## How it's built

One exe, two roles:

| Part | What it is | Runs |
|---|---|---|
| **Background** (`Crosshair.exe`) | Plain Win32 (windows-sys). Tray icon, global hotkeys, game detection, writes the crosshair for the widget, and the overlay window (overlay mode / fallback): one layered, transparent, click-through, topmost window (`WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_TOPMOST \| WS_EX_NOACTIVATE \| WS_EX_TOOLWINDOW`), drawn with `UpdateLayeredWindow`. | Always, from sign-in (no admin) |
| **App window** (`Crosshair.exe --app`) | egui (eframe) window: library, designer, games, keybinds, settings. A separate process started from the tray, so closing it gives all its memory back. | Only while open |
| **Crosshair widget** (`StatsWidget`) | C++/WinRT Game Bar widget showing the image the app renders. | While Game Bar has it pinned |

- **One drawing engine for all:** a `render` module (tiny-skia, pure Rust) turns a crosshair design into
  pixels. The overlay, the widget's image and every preview in the app window use it, so the preview is
  exactly what you get.
- **Talking to each other:** the app saves to disk, then sends the background process a window message
  (`WM_COPYDATA`) to reload. No polling, no network port.
- **Exact centering (overlay mode):** the overlay window is only as big as the crosshair. It's placed by the monitor's
  real pixel size (`GetMonitorInfo`, per-monitor DPI aware), so the crosshair center is the screen center,
  plus the design's X/Y offset. It moves when the resolution or monitor changes (`WM_DISPLAYCHANGE`).
  You can pick which monitor.
- **Start with Windows:** a `HKCU\...\Run` entry; no admin needed. On/off in Settings and the tray.
- **Files:** `%LOCALAPPDATA%\Crosshair\`: `settings.json` (rules, hotkeys, options) and
  `crosshairs\*.json`, one file per crosshair, so a broken file only loses one crosshair.

## Features

### 1. Crosshairs (library)

- **Saved:** a grid of cards with live previews and names. Search, Favorites, your own categories, drag
  to reorder, sort by name or recently used. Right-click: rename, duplicate, edit, delete, share.
- **Presets:** our own built-in designs (dots, small crosses, circles, T-shapes...), drawn by us.
- **On/off switch** and the active crosshair, at the top of the window and in the tray menu.
- **Profiles:** sets of crosshairs and rules (e.g. "Default", "Streaming"), switched from the top bar or
  tray.

### 2. Designer

Make a crosshair from **layers**, like a small drawing program built for crosshairs.

- **Canvas:** zoomable pixel grid, with center guides, 1 px scale bar and a size readout (e.g.
  `5 × 5 px`). Selection box with handles. Preview over a dark, light or custom background, or a screenshot
  of your game.
- **Layers panel:** add, rename, hide, lock, reorder (drag), duplicate, delete.
- **Layer types:**
  - **Lines:** cross, T-shape, X (rotated), or any of the 4 arms on its own. Length, thickness, gap,
    rotation, end style (square or rounded).
  - **Center dot:** circle or square, size.
  - **Circle / ring:** radius, thickness, optional split segments.
  - **Shape:** rectangle, square box, triangle, chevron/arrow.
  - **Pixels (pen):** paint single pixels on the zoomed grid, for exact pixel-art crosshairs.
  - **Image:** your own PNG, scaled and positioned.
  - **Text:** a short label or symbol, any installed font.
- **Every layer:** X/Y position, scale, rotation, color with opacity, outline (on/off, color, thickness),
  optional soft glow.
- **Whole crosshair:** overall opacity and X/Y offset (for games whose center is off).
- **Editing:** undo/redo, keyboard nudging (arrow keys = 1 px), copy/paste layers, snap to pixels so
  lines stay sharp, live preview on the real screen while editing.
- **Not in the first versions: animation.** It needs a timer and redraws, which costs CPU while playing.
  It could come later as an option that's off by default and says what it costs.

### 3. Games (per-game rules)

- **Detect games automatically:** when you switch apps, Windows tells the overlay
  (`SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`, event-driven, no polling). Reuse StatsHelper's detection
  (`StatsHelper/src/game.rs`): Windows' own list of games on this PC (`HKCU\System\GameConfigStore`,
  the list Game Bar uses), plus fullscreen or borderless windows without a title bar.
- **Pick from running games:** the Games page lists running apps with their icons and names, so you can
  add one with a click instead of browsing for an exe. Games added earlier stay listed.
- **Per game:**
  - use a **different crosshair** (e.g. a dot in one game, a cross in another)
  - **disable** the crosshair in that game
  - its own X/Y offset if its center is off
  - its own **display mode**: e.g. FiveM / GTA V in exclusive fullscreen → always Game Bar, where the
    app's overlay window can't show
- **Global modes:**
  - *Always show*
  - *Only in games* (any detected game)
  - *Only in selected games* (your list)
  - *Everywhere except selected games*
- **Optional, to test first:** hide the crosshair while the game shows a mouse cursor (menus, inventory),
  using the cursor show/hide events (`EVENT_OBJECT_SHOW` / `EVENT_OBJECT_HIDE` for `OBJID_CURSOR`), not
  polling. Not every game reports these, so it's off by default.

### 4. Keybinds

Global hotkeys (`RegisterHotKey`, no CPU while waiting): show/hide, next/previous crosshair, a key per
favorite crosshair, switch profile, random crosshair. Optional "hold to show" mode is planned only if it
can work without a keyboard hook. A low-level keyboard hook runs on every key press, so it's off by
default.

### 5. Randomizer

Pick a random crosshair from all saved ones, Favorites or a category: by hotkey, on each game start, or by
a button. Optional "generate": a random new design within limits you set.

### 6. Share and import

- **Share code:** one line of text that holds a whole design (versioned and compressed), to paste to
  friends or onto another PC. **Import** pastes it back. Also export/import as `.json` files.
- **Game codes:** paste a **CS2** crosshair share code (`CSGO-xxxxx-...`) or a **Valorant** crosshair
  code, and it becomes a design here. That's how to copy pro players' crosshairs: from the games' own
  codes.
- **Your own PNG** as a crosshair (an image layer).
- **Bringing over your existing crosshairs** from another app: only from files that are yours on this PC,
  and only after checking the format. Never downloaded from another product's online catalog.

### 7. Settings

Display mode (Game Bar mode / Overlay mode) with the Game Bar status panel, overlay fallback on/off,
start with Windows, monitor, language of the UI later, theme (dark by default), hotkeys reset,
open the data folder, about/version.

## Not planned

- Online community catalog (Browse / Workshop): needs a server. Share codes cover sharing for now.
- Custom mouse cursors.
- Anything that injects into games or reads their memory.

## Phases

Each phase ends with something usable, and with CPU and RAM measured (Task Manager's numbers plus
private working set).

1. **Display core:** the render module; the **Crosshair Game Bar widget** (default mode: image from the
   app, centering with `CenterWindowAsync` + `WindowBounds`, folder-change reload, status file) added to
   `StatsWidget` and `build.ps1`; the background exe (tray on/off/exit, start with Windows, writes the
   widget's image); overlay mode and the "overlay until Game Bar is up" fallback. Test the reboot
   questions, check centering and click-through in both modes, and measure.
2. **App window:** egui window with sidebar and top bar; Crosshairs page with Saved grid, previews,
   search, Favorites, categories; live reload of the overlay.
3. **Designer:** canvas, layers, lines/dot/circle/shape layers, properties panel, undo/redo.
4. **Games:** foreground detection, running-games picker, per-game crosshair / disable / offset, global
   modes.
5. **Keybinds and Randomizer.**
6. **Share and import:** share codes, files, CS2 and Valorant codes, PNG and pen/text layers.
7. **Ship it:** add to `build.ps1`, `package.ps1`, `install.ps1`, `uninstall.ps1`; README section;
   compare RAM/CPU with the crosshair app it replaces.

## Phase 1 results (2026-12-16)

- Built: `Crosshair.exe`, the Crosshair widget (package 1.2.1.0), scripts, README section.
- **Overlay mode:** on 1920×1080 the arms are exactly on the designed pixels around (960, 540), read back
  from the screen. 0 ms CPU in 10 s, 1.1 MB in Task Manager.
- **Game Bar mode (pinned, click-through, Game Bar closed):** the widget's window isn't exactly centered
  (top-left 861, 469), and the crosshair still lands on (960, 540): same pixels as the overlay, read back from
  the screen. The overlay hid itself when the widget reported it was showing.
  `WindowBounds` is the content area, in view pixels from the screen's top-left.
- **Idle cost:** StatsWidget (shared with Stats Bar) 0 ms CPU in 10 s, 4.2 MB in Task Manager;
  Crosshair.exe 0 ms, 0.3 MB. (Right after Game Bar closes the widget settles for a few seconds.)
- **Still to test:** after a reboot, does the pinned widget come back without Win + G? Meanwhile the
  overlay covers it.

## Measuring targets

| | Target |
|---|---|
| Overlay, idle in a game | 0% CPU, ≤ 3 MB private working set |
| Overlay, switching apps (game rules) | no visible CPU |
| App window, open | ~20–40 MB, shown in under half a second |
| App window, closed | 0 MB (its process exits) |

## Phase 2 results (2026-12-16)

- `Crosshair.exe --app` opens the window (egui 0.31, OpenGL); the tray icon's left click and **Open Crosshair...** start it. Its own process and single instance (`Local\GameBarStatsCrosshairApp`); a second start brings the open one to the front.
- Crosshairs page: All / Favorites / categories, search, cards with crisp whole-pixel previews, star to favorite, click to use, right-click menu (use, favorite, add to category, rename, duplicate, show file, delete to the Recycle Bin). **New crosshair** duplicates the one in use until the designer exists; **More** restores the starter crosshairs.
- Top bar: the crosshair in use, Game Bar / Overlay mode, on/off. Settings page: display mode, overlay fallback, Game Bar widget status (installed, showing, pinned, click-through), start with Windows, files.
- Designer, Games and Keybinds pages are placeholders marked "soon".
- No polling: the window redraws on input or on a folder-change notification for the data folder and the widget's folder.
- Settings and crosshair code moved to `src/store.rs` (shared by the background process and the window); `library.json` holds favorites and categories.
- Measured: 0 ms CPU idle; about 100 MB private memory while focused (the OpenGL driver; DirectX 12 through wgpu was 424 MB by default and 98 MB with its low-memory hint, so OpenGL stays), 12 MB once unfocused (trimmed). Background process unchanged at 0.1 MB. Exe 3.8 MB (was 0.7 MB).
- Widget: the see-through background while Game Bar is open is lighter (alpha 0x33, was 0x59). Package 1.2.3.0.

### Phase 2 follow-up: look (2026-12-16)

- Our own window frame: no Windows title bar; drawn drag strip and minimize / maximize / close, Windows 11 rounded corners and dark border (DWM), resize from the edges, Snap still works (winit keeps the frame styles).
- Full-height sidebar with our mark and line icons (drawn, no icon font), "Soon" tags, the crosshair in use at the bottom. Rounded content sheet with a big page title, a status line (widget showing / pinned / click-through / startup) and Game Bar | Overlay + On/Off on the right. Settings as rows with a line under each.
- Tray menu: the owner-drawn GameBarStats look (shared code in `src/menu.rs`), only **Open Crosshair** and **Exit**. `--menu-test X Y` opens it for screenshots.
- Fixed a repaint loop: a tooltip on the card's star flickered on and off while hovered (egui 0.31), redrawing every frame. Removed it. Debug aids: `CROSSHAIR_PAGE=settings`, `CROSSHAIR_DEBUG=1` (repaint causes in app.log), `CROSSHAIR_POINTER=x,y`.

## Phase 3 results (2026-12-16)

- Designer page (`src/designer.rs`): layers list (show/hide, color chip, double-click to rename, add, move up/down, duplicate, delete), canvas (real pixels at 1-40x, pixel grid from 8x, center guides, dashed selection box with corner handles, size readout, dark / gray / light / checkered backdrop, wheel zoom, drag to move the selected layer in whole pixels, arrow keys 1 px / Shift 5 px), properties panel (per type, color with opacity + hex + quick colors, outline, X/Y; whole-crosshair opacity and offset), undo/redo (one step per finished change, 200 steps, Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z), name field, Save / Save as copy / Save and use (renames the file, favorites, categories and the active crosshair follow). Unsaved changes are kept when switching pages; opening another crosshair asks before discarding them.
- New layer type `shape` (rectangle, box, triangle, chevron; width, height, thickness, rotation). Every layer has an optional `name`.
- Live preview: while the designer is open and **Preview on screen** is on, the app writes `preview.json` (its process id and the design, at most every 80 ms); the background process shows it instead of the saved crosshair (even if the crosshair is switched off), and drops it when the page is left or the app's process exits (it waits on the process handle). Reloads are now throttled (one 80 ms timer that later changes don't push back), so the screen follows a slider drag about 12 times a second. Measured: the widget's image was rewritten 113 ms after a preview change.
- Not done from the plan's designer list: lock, drag-to-reorder (buttons instead), pixels (pen), image and text layers (phase 6), glow, scale handles, copy/paste between crosshairs, game screenshot backdrop.
- Fixed a repaint loop: the layers list and the properties panel shared one scroll-area id, so each overwrote the other's state every frame (egui 0.31). Each has its own id now. Designer idle: 0 ms CPU.
- Exe 3.9 MB, zip 3.3 MB. Background process unchanged (0.1 MB).

## Phase 4 results (2026-12-16)

- `src/games.rs` (shared): the app in front, Windows' list of games (`HKCU\System\GameConfigStore\Children`), fullscreen check (from StatsHelper's `game.rs`), running apps with a window (one per exe, games first, Windows' own apps left out), exe description and icon, `*` / `?` pattern matching on the exe's file name.
- Settings: `show_when` = always / games / selected / except. `games.json`: rules (name, pattern, path, enabled, hide, crosshair, mode, offset). The first enabled rule that matches wins.
- Background: on `EVENT_SYSTEM_FOREGROUND` it reads the app in front, and once more 2.5 s later (games often go fullscreen after they come to the front). Game Bar and its widgets in front keep the game's rule (Win + G over a game). The rule picks visibility, crosshair, display mode and offset; a designer preview still wins. It writes the last app in front to `front.txt` for the Games page.
- Games page: where it shows (4 choices), "Last app in front: X · Add it", your games with icons and a summary, a rule editor (name, pattern, on/off, show/hide, crosshair, display mode, X/Y offset, remove), and an **Add a game** picker (Running now / Games on this PC / By name, with search). FiveM's process gets `FiveM_*GTAProcess.exe` automatically.
- Tested with Character Map as the game: hide rule → widget `show=0`; own crosshair with pattern `CHAR*.exe` → the widget got Circle; leaving it → back to the crosshair in use; "In games" with a non-game in front → hidden. Games page idle 0 ms CPU; background 0.3 MB.
- Not done: hiding while the game shows a mouse cursor (the plan's optional item), detecting a game by its window title.

## Phase 5 results (2026-12-16)

- `keybinds.json`: toggle / next / previous / random hotkeys, crosshair keys, the pool (all, favorites, a category) and "random for every game". The background process registers them with `RegisterHotKey` (+ `MOD_NOREPEAT`) on its hidden window, re-registers only when the file's keys change, and writes the keys Windows refused to `hotkeys.txt`.
- Randomizer: `random_pick` never repeats the crosshair in use; "for every game" rolls when a game (or a ruled app) comes to the front with another exe or process id. Per-game rules with their own crosshair still win over it.
- Keybinds page: key capture (Esc cancels; a bare letter is refused), "Another app has this key", crosshair keys, pool, Pick one, Generate (random lines / dot / circle design into the designer).
- Also: designer **Discard changes**, and the canvas view switch is now a labelled **View: Smooth | Pixels** control.
- Tested with simulated key presses: Ctrl+Alt+F10 toggled on/off twice, the Circle key switched to Circle, next went to the next name, three randoms gave three different crosshairs, Win+L was reported as taken. Background idle CPU 0 ms; Keybinds page idle 0 ms.
- Not done: "hold to show" (needs a keyboard hook), mouse-button hotkeys (RegisterHotKey can't).

## Phase 6 results (2026-12-16)

- `sharecode.rs`: `XC1-` + `X` (deflate) or `J` (plain JSON) + URL-safe base64. Default settings are dropped and setting names shortened before compressing. Presets come out 55 to 125 characters. Round-trip tested on every preset.
- `valorant.rs::encode`: our design -> Valorant code when it fits, else a reason. Round-trip tested on 4 codes; a circle is refused.
- `cs2.rs`: cs2-v1 (`CS` + 44), legacy v1 / v3 / v4 (`CSGO-…`), ported from akiver/csgo-sharecode (MIT) byte layouts. Its README example decodes to the documented values (style 2, red, dot, length 5, thickness 1 at 768 px); scaled to the screen's height. No test vector for the legacy formats.
- App: one **Paste a code** dialog for all three; card menu **Copy share code**, **Copy Valorant code** (greyed with the reason when it can't), **Export file**; More › **Export all crosshairs** (Documents\Crosshair exports); drag and drop `.json` to import.
- `browse.rs`: 99 catalog crosshairs in 9 categories, each its own design (a test fails if two differ only in color). Shown under BROWSE in the side list (now scrollable); IN USE / ADDED tags; click = copy + use, double-click = designer, right-click = add / designer / share code.
- Card previews are drawn 4x (Browse 6x) and smoothed, so round dots look round.
- Browse open: 0 ms idle CPU, about 126 MB private while the window is open (the window frees it when closed).
- Not done: PNG / pen / text layers (left for later), an online catalog (not wanted).

## Its own app (2026-12-16)

- The Crosshair widget left the Stats Bar package. `Widget\` is its own C++/WinRT package: `Crosshair.Widget`,
  `CrosshairWidget.exe`, crosshair logos. Stats Bar's package (1.2.4.0) has only Stats Bar.
- `build.rs` packs `Widget\bin\Layout` (and the VC++ runtime .appx) into `Crosshair.exe` (about 0.6 MB more). `install.rs`
  unpacks it to `%LOCALAPPDATA%\Programs\Crosshair\Widget` and registers it (needs Developer Mode); the window has
  Install / Update / Remove, plus `--install-widget` / `--remove-widget`.
- Data moved to `%LOCALAPPDATA%\Crosshair` (moved over once from `GameBarStats\Crosshair`); the Run value is now
  "Crosshair" (the old one is swapped on start).
- `Crosshair\build.ps1` builds all of it; the GameBarStats scripts no longer touch Crosshair.
