# Third-party notices

Crosshair R is MIT licensed (see `LICENSE`). It uses or follows the work below.

## csgo-sharecode (byte layouts of CS2 / CS:GO crosshair codes)

`src/cs2.rs` reads crosshair share codes following the layouts in
[akiver/csgo-sharecode](https://github.com/akiver/csgo-sharecode). No code was copied; the notice is kept as its
license asks for substantial portions.

```
The MIT License (MIT)

Copyright (c) 2017-present AkiVer

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Rust crates (compiled into CrosshairR.exe)

Each under its own license, all permissive: eframe / egui / epaint (MIT or Apache-2.0), tiny-skia (BSD-3-Clause),
serde and serde_json (MIT or Apache-2.0), miniz_oxide (MIT, Zlib or Apache-2.0), windows-sys (MIT or Apache-2.0),
raw-window-handle (MIT, Apache-2.0 or Zlib), and their dependencies. `cargo tree` lists them all; each crate's
license text is in its source on crates.io.

egui's built-in fonts are included: Hack (MIT, Bitstream Vera), Ubuntu Light (Ubuntu Font Licence 1.0),
Noto Emoji and emoji-icon-font (SIL Open Font License 1.1).

## Microsoft Game Bar SDK (the widget)

The widget (`Widget/`) is built with the Microsoft.Gaming.XboxGameBar NuGet package and follows Microsoft's
[XboxGameBarSamples](https://github.com/microsoft/XboxGameBarSamples). The SDK isn't part of this repository:
`build.ps1` downloads it from nuget.org, under Microsoft's license terms. The built widget contains the SDK's
runtime library, as every Game Bar widget does.
