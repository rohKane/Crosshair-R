<p align="center"><img src="assets/logo-256.png" width="128" alt="Crosshair R logo"></p>

<h1 align="center">Crosshair R — Free Crosshair X Alternative</h1>

<p align="center">
  <img src="https://img.shields.io/github/license/rohKane/Crosshair-R" alt="MIT License">
  <img src="https://img.shields.io/github/v/release/rohKane/Crosshair-R" alt="Latest release">
  <img src="https://img.shields.io/github/stars/rohKane/Crosshair-R?style=social" alt="GitHub stars">
</p>

**A free, open-source alternative to Crosshair X for Windows.** A crosshair on your screen's exact center pixel, over
any game, exclusive fullscreen included, with a designer, a library of 99 built-in crosshairs, Valorant / CS2 code
import, per-game rules and hotkeys.

It's built to stay out of your game's way: the app is written in **Rust**, and the Xbox Game Bar widget in **C++**
(C++/WinRT, no .NET). While you play, the crosshair costs **0% CPU** (it draws once, then waits for Windows events) and
**under 4 MB of memory**, widget included. The settings window is a separate process that gives its memory back when you
close it.

<p align="center"><img src="docs/task-manager.png" alt="Task Manager: Crosshair R at 0% CPU and 3.5 MB + 0.1 MB, Crosshair X at 0.5% CPU and 292.1 MB" width="671"></p>
<p align="center"><sub>Task Manager, December 2026: both apps minimized, each only showing its crosshair. Crosshair R's widget (3.5 MB) and background app (0.1 MB) next to Crosshair X.</sub></p>

> Not affiliated with or endorsed by Microsoft, Riot Games, Valve or the makers of Crosshair X. Xbox, Game Bar,
> Valorant and Counter-Strike are their owners' trademarks, named only to say what Crosshair R works with.
> Crosshair R doesn't read or change any game's memory; it's a picture on top of your screen. Still, check your
> game's or tournament's rules: some don't allow crosshair overlays.

<p align="center"><img src="docs/browse.png" alt="Crosshair R: the Browse library" width="840"></p>

## Screenshots

| Designer | Per-game rules |
|---|---|
| <img src="docs/designer.png" alt="The designer, with layers" width="420"> | <img src="docs/games.png" alt="Per-game rules" width="420"> |
| **Valorant / CS2 / share codes** | **Hotkeys and randomizer** |
| <img src="docs/share-codes.png" alt="Pasting a CS2 code" width="420"> | <img src="docs/keybinds.png" alt="Keybinds" width="420"> |

## Two ways to show the crosshair

| | Game Bar mode (default) | Overlay mode |
|---|---|---|
| How | A Game Bar widget (C++) shows it | The app draws its own see-through window |
| Exclusive fullscreen games (e.g. FiveM) | Yes | No |
| Needs | The widget installed once (needs Developer Mode) | Nothing |

## Install

Download `CrosshairR.exe` from [Releases](../../releases). It's the whole app; the Game Bar widget is packed inside it.

1. Put `CrosshairR.exe` somewhere it can stay (for example `C:\Apps\Crosshair R`) and run it. Its icon appears in the
   tray; click it to open the window.
2. Click **Install the Game Bar widget** (top of the window; also in **Crosshairs › More** and **Settings**).
   - Windows only installs widgets that aren't from the Microsoft Store when **Developer Mode** is on. If it's off,
     Crosshair R asks first, then can turn it on for you (one admin prompt), or open the Settings page so you do it
     yourself. You can turn it off again in Settings › System › For developers.
3. Press **Win + G**, open **Widgets**, pick **Crosshair R**, then click its **pin** and **click-through** icons.

Skip step 2 to use **Overlay** mode only.

Requires Windows 10 (1903 or later) or Windows 11, 64-bit.

**Command line:** `CrosshairR.exe --install-widget` / `--remove-widget` (Developer Mode must already be on).

**Uninstall:** **More › Remove Game Bar widget**, turn off **Start with Windows** in Settings, exit from the tray
icon, then delete `CrosshairR.exe`. Your crosshairs and settings are in `%LOCALAPPDATA%\Crosshair`; delete that folder
too if you like.

## Features

- **Game Bar mode (default):** the **Crosshair R** Game Bar widget shows it, so it works over exclusive-fullscreen games too. Set it up once: Win + G → Widgets → **Crosshair R** → click its **pin**, then its **click-through** icon (so it never takes your clicks). The widget sizes and centers itself and keeps the crosshair on the center pixel.
- **Overlay mode:** `CrosshairR.exe` draws its own see-through, click-through window. No Game Bar needed, but it can't show over a game in true exclusive fullscreen.
- **After a reboot:** Game Bar doesn't start at sign-in, so the widget only comes back once you press Win + G. Until then Crosshair R shows its overlay instead (Settings: **Use the overlay until the widget is up**), and hides it as soon as the widget is showing.
- **The window:** click the tray icon (right-click it for **Open Crosshair R** and **Exit**; everything else is in the window). **Crosshairs** is your library: click one to use it, click its star to favorite it, right-click for **Add to category**, **Rename**, **Duplicate** and **Delete** (to the Recycle Bin). The top bar navigates between pages, shows the active crosshair, and toggles visibility on or off; the window also remembers its position, size, and maximized state. **Settings** shows whether the Game Bar widget is installed, showing, pinned and click-through, and installs, updates or removes it. The window is its own process: closing it gives all its memory back, and the crosshair keeps showing.
- **Designer:** **New crosshair**, or double-click a crosshair (right-click → **Edit in designer**). Build it from layers: **Lines** (any arms, gap, rotation for an X), **Dot**, **Circle**, and shapes (**Rectangle**, **Box**, **Triangle**, **Chevron**), each with its own color and opacity, outline and position. The canvas shows real pixels, zoomable, with the center pixel marked; drag the selected layer or nudge it with the arrow keys. Ctrl+Z / Ctrl+Y undo and redo. **Preview on screen** shows what you're editing in Game Bar or the overlay as you change it, and goes back to your saved crosshair when you leave the page or close the window. **Save**, **Save as copy**, or **Save and use**.
- **Codes:** Crosshairs › More › **Paste a code** reads three kinds and opens the crosshair in the designer:
  - **Share codes** (`XC1-…`): any Crosshair R crosshair as one line of text, every layer and setting, about 55 to 125 characters. No server: the code is the crosshair. A card's ⋯ menu › **Copy share code**.
  - **Valorant codes** (`0;P;…`): color, outlines, center dot, inner and outer lines (length, separate vertical length, thickness, offset, opacity). **Copy Valorant code** on a card works when Valorant can draw it (two sets of lines, a square dot, one color, a black outline, no rotation, no T, no circles or shapes); otherwise the menu says why.
  - **CS2 codes** (`CS…` and the older `CSGO-xxxxx-…`): color, outline, center dot, T style, length, thickness, gap. The byte layouts follow akiver/csgo-sharecode (MIT). Pixel codes are scaled from the screen they were made on to yours; the oldest codes (console values) are turned into pixels the way CS:GO did, an estimate.
  - Firing / movement error, spread and recoil are left out: the crosshair can't see you shoot or move.
- **Files:** a card's ⋯ menu › **Export file**, or More › **Export all crosshairs**, writes `.json` files to `Documents\Crosshair exports`. Drop `.json` files on the window to import them.
- **Browse:** 99 built-in crosshairs of our own in 9 categories (dots, crosses, T and X, circles, shapes, combos, sniper and shotgun, minimal, high visibility). Each one is a different design, not a recolor; change the color in the designer. Click one to use it (it's copied into your crosshairs), double-click to open it in the designer. They're made from small tables in the code, so they add almost nothing to the app.
- **Opacity:** each layer has its own opacity, and so does its outline.
- **Smooth or Pixels:** the designer's canvas shows the shapes smoothly (like a drawing) or the exact screen pixels it draws. A round dot's size can be a half pixel (2.5, 3.5), which looks rounder on screen.
- **Keybinds:** global hotkeys for crosshair on/off, next, previous, random, and a key per crosshair. They work over games, exclusive fullscreen included. Windows holds them for us (`RegisterHotKey`), so nothing runs until you press one. A key another app already has is marked on the page. A key on its own (no Ctrl / Alt / Shift) is only allowed for F-keys, Insert, Delete, Home, End, Page Up and Page Down, so it doesn't stop you typing.
- **Randomizer:** pick from all crosshairs, Favorites or a category; a random one now, by hotkey, or each time a game comes to the front (another game, or the same one restarted). **Generate** makes up a new design and opens it in the designer.
- **Designer:** **Discard changes** goes back to the saved version (Ctrl+Z brings the changes back).
- **Games:** choose where the crosshair shows: **Everywhere**, **In games** (one of yours, one Windows knows as a game, or anything fullscreen), **Only in my games**, or **Not in my games**. **+ Add game** picks from the apps running now or the games on this PC (Windows' own list, the one Game Bar uses), or by exe name. Each game can hide the crosshair, use a crosshair of its own, use its own display mode (Game Bar for exclusive fullscreen, like FiveM), and move it with an X/Y offset. A game is matched by its exe's file name; `*` matches any text, so `FiveM_*GTAProcess.exe` works for every FiveM build. Crosshair R switches the moment a game comes to the front: Windows tells it, nothing polls.
- **Files:** each crosshair is one `.json` in `%LOCALAPPDATA%\Crosshair\crosshairs` (shape layers: lines, dot, circle, with color, size, thickness, gap, outline, opacity and X/Y offset); favorites and categories are in `library.json`, game rules in `games.json`. You can also edit one in Notepad (right-click → **Show file in folder**); saving applies it at once.
- **Cost:** the background process draws once, then waits for Windows events. Measured with the overlay showing: 0 ms CPU over 10 s, 1.1 MB in Task Manager. The window, while open: 0 ms CPU when idle, about 20 to 100 MB while you use it (mostly the graphics driver), about 12 MB once it's in the background.

## Build from source

The logo and icons are committed images; `tools\make-logo.py` (Python + Pillow) redraws them.

Needs:
- [Rust](https://rustup.rs) (stable, MSVC toolchain)
- Visual Studio 2022 with **Desktop development with C++** and the C++ **Universal Windows Platform tools**
  (Windows SDK 10.0.26100 or set `WindowsTargetPlatformVersion`)

```powershell
git clone https://github.com/rohKane/Crosshair-R.git
cd Crosshair-R
.\build.ps1
```

`build.ps1`:
1. downloads the two NuGet packages the widget needs into `packages\` (C++/WinRT and the Microsoft Game Bar SDK; not
   in this repository, since the SDK's license doesn't allow republishing it),
2. builds the widget with MSBuild and unpacks it to `Widget\bin\Layout`,
3. builds the app with Cargo. `build.rs` packs the widget into the exe: the result is `bin\CrosshairR.exe`.

`.\build.ps1 -NoWidget` rebuilds only the app (reusing the last widget). `cargo test` runs the tests (share codes,
Valorant and CS2 codes, the catalog).

## How it works

```
CrosshairR.exe (Rust)                          Game Bar widget (C++/WinRT)
  background: tray icon, hotkeys, game rules     shows image.png 1:1, centered on the
  draws the crosshair (tiny-skia) -> image.png   screen's center pixel; reports pinned /
  --app: the window (egui)                       click-through / showing in status.txt
              \________ files in the widget's LocalState\crosshair ________/
```

Both sides wait on folder-change notifications; nothing polls and no timers run. The app finds the game in front from
Windows' foreground event and applies that game's rule (hide, another crosshair, another mode, an offset).

| Path | What |
|---|---|
| `src/` | the app: `main.rs` (background, tray, hotkeys), `app.rs` (window), `designer.rs`, `render.rs`, `browse.rs` (catalog), `valorant.rs`, `cs2.rs`, `sharecode.rs`, `install.rs` (widget install) |
| `Widget/` | the Game Bar widget, C++/WinRT (`CrosshairPage.cpp` does the work) |
| `build.ps1`, `build.rs` | the build |
| `PLAN.md` | the design notes and what each phase added |

## Credits

- CS2 share-code byte layouts: [akiver/csgo-sharecode](https://github.com/akiver/csgo-sharecode) (MIT).
- Built with [egui](https://github.com/emilk/egui), [tiny-skia](https://github.com/linebender/tiny-skia),
  [serde](https://serde.rs), [miniz_oxide](https://github.com/Frommi/miniz_oxide) and
  [windows-rs](https://github.com/microsoft/windows-rs).
- The widget follows Microsoft's [XboxGameBarSamples](https://github.com/microsoft/XboxGameBarSamples).

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

[MIT](LICENSE)
