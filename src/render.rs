// Turns a design into pixels. The overlay window, the Game Bar widget's image and (later) every preview
// use this, so they all look the same.
//
// Pixel rules: the image has one center pixel (cx, cy), which goes on the screen's center pixel
// (width / 2, height / 2). A bar of odd thickness is centered on that pixel; an even one on its top-left
// edge. Straight lines and square dots are drawn without anti-aliasing, so they stay sharp.
use tiny_skia::{BlendMode, FillRule, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

use crate::design::{parse_color, Circle, Design, Dot, Layer, Lines, Outline, Shape, ShapeKind};

pub struct Image {
    pub w: u32,
    pub h: u32,
    /// the pixel that goes on the screen's center
    pub cx: i32,
    pub cy: i32,
    /// premultiplied RGBA
    pub rgba: Vec<u8>,
}

fn outline_px(o: &Outline) -> i32 {
    if o.enabled { o.thickness as i32 } else { 0 }
}

fn reach(layer: &Layer) -> i32 {
    match layer {
        Layer::Lines(l) => {
            l.x.abs().max(l.y.abs()) + l.gap as i32 + l.length.max(l.length_v.unwrap_or(0)) as i32 + l.thickness as i32 + outline_px(&l.outline)
        }
        Layer::Dot(d) => d.x.abs().max(d.y.abs()) + (d.size / 2.0).ceil() as i32 + 1 + outline_px(&d.outline),
        Layer::Circle(c) => {
            c.x.abs().max(c.y.abs()) + (c.radius + c.thickness / 2.0).ceil() as i32 + 1 + outline_px(&c.outline)
        }
        Layer::Shape(s) => {
            let half = ((s.width as f32).hypot(s.height as f32) / 2.0).ceil() as i32;
            s.x.abs().max(s.y.abs()) + half + s.thickness as i32 + 1 + outline_px(&s.outline)
        }
    }
}

/// `opacity` multiplies the color's own alpha.
fn paint(color: &str, opacity: f32, aa: bool) -> Paint<'static> {
    let (r, g, b, a) = parse_color(color);
    let a = (a as f32 * opacity.clamp(0.0, 1.0) + 0.5) as u8;
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = aa;
    // BlendMode::SourceOver lets opaque anti-aliased fills blend smoothly into their outline;
    // translucent fills use Source so the outline doesn't bleed through underneath.
    p.blend_mode = if aa && a == 255 { BlendMode::SourceOver } else { BlendMode::Source };
    p
}

fn fill_rects(pm: &mut Pixmap, rects: &[(i32, i32, i32, i32)], grow: i32, p: &Paint, ts: Transform, base: Transform) {
    let ts = base.pre_concat(ts);
    for &(x, y, w, h) in rects {
        if let Some(r) = Rect::from_xywh((x - grow) as f32, (y - grow) as f32, (w + 2 * grow) as f32, (h + 2 * grow) as f32) {
            pm.fill_rect(r, p, ts, None);
        }
    }
}

fn draw_lines(pm: &mut Pixmap, l: &Lines, c: i32, base: Transform, aa: bool) {
    let t = l.thickness.max(1) as i32;
    let len = l.length as i32;
    let vlen = l.length_v.unwrap_or(l.length) as i32;
    let g = l.gap as i32;
    let odd = t % 2;
    let a = -(t / 2); // where a bar starts across its width
    let (ox, oy) = (c + l.x, c + l.y);
    let mut rects = Vec::new();
    if len > 0 {
        if l.right { rects.push((ox + odd + g, oy + a, len, t)); }
        if l.left { rects.push((ox - g - len, oy + a, len, t)); }
    }
    if vlen > 0 {
        if l.bottom { rects.push((ox + a, oy + odd + g, t, vlen)); }
        if l.top { rects.push((ox + a, oy - g - vlen, t, vlen)); }
    }
    {
        // no gap: the arms meet in a solid center
        if g == 0 && !rects.is_empty() { rects.push((ox + a, oy + a, t, t)); }
    }
    let rotated = l.rotation.rem_euclid(360.0) != 0.0;
    let half = odd as f32 * 0.5;
    let ts = if rotated { Transform::from_rotate_at(l.rotation, ox as f32 + half, oy as f32 + half) } else { Transform::identity() };
    let edge_aa = rotated && aa;
    let o = outline_px(&l.outline);
    if o > 0 { fill_rects(pm, &rects, o, &paint(&l.outline.color, l.outline.opacity, edge_aa), ts, base); }
    fill_rects(pm, &rects, 0, &paint(&l.color, l.opacity, edge_aa), ts, base);
}

fn draw_dot(pm: &mut Pixmap, d: &Dot, c: i32, base: Transform, aa: bool) {
    let o = outline_px(&d.outline);
    // whole pixels for its place: an odd size is centered on the center pixel, an even one on its corner
    let si = d.size.max(0.5).round().max(1.0) as i32;
    if d.round {
        let r = d.size.max(0.5) / 2.0;
        let odd = if si % 2 == 1 { 0.5 } else { 0.0 };
        let (mx, my) = ((c + d.x) as f32 + odd, (c + d.y) as f32 + odd);
        for (radius, color, op) in [(r + o as f32, &d.outline.color, d.outline.opacity), (r, &d.color, d.opacity)] {
            if radius <= 0.0 || (radius > r && o == 0) { continue; }
            if let Some(path) = PathBuilder::from_circle(mx, my, radius) {
                pm.fill_path(&path, &paint(color, op, aa), FillRule::Winding, base, None);
            }
        }
    } else {
        let (x, y) = (c + d.x - si / 2, c + d.y - si / 2);
        if o > 0 { fill_rects(pm, &[(x, y, si, si)], o, &paint(&d.outline.color, d.outline.opacity, false), Transform::identity(), base); }
        fill_rects(pm, &[(x, y, si, si)], 0, &paint(&d.color, d.opacity, false), Transform::identity(), base);
    }
}

fn draw_circle(pm: &mut Pixmap, ci: &Circle, c: i32, base: Transform, aa: bool) {
    let (mx, my) = ((c + ci.x) as f32 + 0.5, (c + ci.y) as f32 + 0.5);
    let Some(path) = PathBuilder::from_circle(mx, my, ci.radius.max(0.5)) else { return };
    let o = outline_px(&ci.outline) as f32;
    let t = ci.thickness.max(0.5);
    if o > 0.0 {
        pm.stroke_path(&path, &paint(&ci.outline.color, ci.outline.opacity, aa), &Stroke { width: t + 2.0 * o, ..Stroke::default() }, base, None);
    }
    pm.stroke_path(&path, &paint(&ci.color, ci.opacity, aa), &Stroke { width: t, ..Stroke::default() }, base, None);
}

fn draw_shape(pm: &mut Pixmap, s: &Shape, c: i32, base: Transform, aa: bool) {
    let (w, h) = (s.width.max(1) as i32, s.height.max(1) as i32);
    // like a dot: an odd size is centered on the pixel, an even one on its top-left edge
    let (x0, y0) = (c + s.x - w / 2, c + s.y - h / 2);
    let (mx, my) = (x0 as f32 + w as f32 / 2.0, y0 as f32 + h as f32 / 2.0);
    let rotated = s.rotation.rem_euclid(360.0) != 0.0;
    let ts = if rotated { Transform::from_rotate_at(s.rotation, mx, my) } else { Transform::identity() };
    let o = outline_px(&s.outline);
    let t = (s.thickness.max(1) as i32).min(w.min(h));
    match s.kind {
        ShapeKind::Rect | ShapeKind::Box => {
            let rects = if s.kind == ShapeKind::Rect {
                vec![(x0, y0, w, h)]
            } else {
                vec![(x0, y0, w, t), (x0, y0 + h - t, w, t), (x0, y0 + t, t, h - 2 * t), (x0 + w - t, y0 + t, t, h - 2 * t)]
            };
            let rects: Vec<_> = rects.into_iter().filter(|r| r.2 > 0 && r.3 > 0).collect();
            let edge_aa = rotated && aa;
            if o > 0 {
                fill_rects(pm, &rects, o, &paint(&s.outline.color, s.outline.opacity, edge_aa), ts, base);
            }
            fill_rects(pm, &rects, 0, &paint(&s.color, s.opacity, edge_aa), ts, base);
        }
        ShapeKind::Triangle | ShapeKind::Chevron => {
            let (l, r, top, bottom) = (x0 as f32, (x0 + w) as f32, y0 as f32, (y0 + h) as f32);
            let mut pb = PathBuilder::new();
            pb.move_to(l, bottom);
            pb.line_to(mx, top);
            pb.line_to(r, bottom);
            let filled = s.kind == ShapeKind::Triangle;
            if filled {
                pb.close();
            }
            let Some(path) = pb.finish() else { return };
            let stroke = |width: f32| Stroke { width, line_join: tiny_skia::LineJoin::Miter, ..Stroke::default() };
            if filled {
                if o > 0 {
                    pm.stroke_path(&path, &paint(&s.outline.color, s.outline.opacity, aa), &stroke(2.0 * o as f32), base.pre_concat(ts), None);
                    pm.fill_path(&path, &paint(&s.outline.color, s.outline.opacity, aa), FillRule::Winding, base.pre_concat(ts), None);
                }
                pm.fill_path(&path, &paint(&s.color, s.opacity, aa), FillRule::Winding, base.pre_concat(ts), None);
            } else {
                if o > 0 {
                    pm.stroke_path(&path, &paint(&s.outline.color, s.outline.opacity, aa), &stroke(t as f32 + 2.0 * o as f32), base.pre_concat(ts), None);
                }
                pm.stroke_path(&path, &paint(&s.color, s.opacity, aa), &stroke(t as f32), base.pre_concat(ts), None);
            }
        }
    }
}

pub fn render(d: &Design) -> Image {
    render_scaled(d, 1)
}

/// Drawn `k` times bigger: what the shapes are, not the screen's pixels (the designer's Smooth view).
/// cx / cy stay in crosshair pixels.
pub fn render_scaled(d: &Design, k: u32) -> Image {
    let k = k.max(1);
    let base = Transform::from_scale(k as f32, k as f32);
    let visible: Vec<&Layer> = d.layers.iter().filter(|l| l.visible()).collect();
    let r = visible.iter().map(|l| reach(l)).max().unwrap_or(0).clamp(1, 1000) + 2;
    let n = (2 * r + 1) as u32;
    let c = r;
    let mut out = Pixmap::new(n * k, n * k).expect("size");
    let aa = d.smooth || k > 1;
    for layer in visible {
        // each layer on its own, then stacked: see paint()
        let mut pm = Pixmap::new(n * k, n * k).expect("size");
        match layer {
            Layer::Lines(l) => draw_lines(&mut pm, l, c, base, aa),
            Layer::Dot(x) => draw_dot(&mut pm, x, c, base, aa),
            Layer::Circle(x) => draw_circle(&mut pm, x, c, base, aa),
            Layer::Shape(x) => draw_shape(&mut pm, x, c, base, aa),
        }
        out.draw_pixmap(0, 0, pm.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    let mut rgba = out.take();
    let opacity = d.opacity.clamp(0.0, 1.0);
    if opacity < 1.0 {
        for v in rgba.iter_mut() {
            *v = (*v as f32 * opacity + 0.5) as u8;
        }
    }
    Image { w: n * k, h: n * k, cx: c, cy: c, rgba }
}

impl Image {
    /// premultiplied BGRA, for UpdateLayeredWindow
    pub fn bgra(&self) -> Vec<u8> {
        let mut v = self.rgba.clone();
        for px in v.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        v
    }

    /// a normal (straight-alpha) PNG, for the Game Bar widget
    pub fn png(&self) -> Vec<u8> {
        let mut straight = self.rgba.clone();
        for px in straight.chunks_exact_mut(4) {
            let a = px[3] as u32;
            if a > 0 && a < 255 {
                for ch in &mut px[..3] {
                    *ch = ((*ch as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        png(self.w, self.h, &straight)
    }
}

// Minimal PNG writer (RGBA, 8-bit), as in StatsHelper.
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(((w * 4 + 1) * h) as usize);
    for y in 0..h as usize {
        raw.push(0); // filter: none
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let idat = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &idat);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}
