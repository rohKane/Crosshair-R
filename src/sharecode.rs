// Share codes: a whole crosshair as one line of text, to paste to a friend or onto another PC. No server:
// the code is the design itself. Settings left at their defaults are dropped, the rest is compressed when
// that's shorter, then written in URL-safe base64 after "XC1-" (X = compressed, J = plain JSON).
use serde_json::Value;

use crate::design::{Circle, Design, Dot, Layer, Lines, Shape};

const PREFIX: &str = "XC1-";

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len() * 4 / 3 + 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut n, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = B64.iter().position(|&x| x == c)? as u32;
        n = (n << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
            n &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Setting names, shortened in codes.
const KEYS: [(&str, &str); 27] = [
    ("name", "n"), ("opacity", "o"), ("offset_x", "ox"), ("offset_y", "oy"), ("layers", "L"), ("type", "ty"), ("visible", "vi"),
    ("color", "c"), ("outline", "ol"), ("enabled", "e"), ("thickness", "th"), ("length", "l"), ("length_v", "lv"), ("gap", "g"),
    ("top", "tp"), ("right", "rt"), ("bottom", "bt"), ("left", "lf"), ("rotation", "r"), ("x", "x"), ("y", "y"), ("size", "s"),
    ("round", "rd"), ("radius", "ra"), ("kind", "k"), ("width", "w"), ("height", "h"),
];
const TYPES: [(&str, &str); 4] = [("lines", "li"), ("dot", "d"), ("circle", "ci"), ("shape", "sh")];

/// Long names -> short (`to_short`), or back.
fn rename(v: &mut Value, to_short: bool) {
    match v {
        Value::Object(m) => {
            let old = std::mem::take(m);
            for (k, mut x) in old {
                rename(&mut x, to_short);
                let pair = KEYS.iter().find(|(l, s)| if to_short { *l == k } else { *s == k });
                let key = pair.map(|(l, s)| if to_short { *s } else { *l }).unwrap_or(&k).to_string();
                if key == "type" || key == "ty" {
                    if let Value::String(t) = &mut x {
                        if let Some((l, s)) = TYPES.iter().find(|(l, s)| if to_short { l == t } else { s == t }) {
                            *t = if to_short { s } else { l }.to_string();
                        }
                    }
                }
                m.insert(key, x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rename(x, to_short)),
        _ => {}
    }
}

/// Drops the keys of `v` that equal the same key in `default` (recursively, for the outline).
fn strip(v: &mut Value, default: &Value) {
    if let (Value::Object(m), Value::Object(d)) = (v, default) {
        m.retain(|k, x| k == "type" || d.get(k) != Some(x));
        for (k, x) in m.iter_mut() {
            if let Some(dx) = d.get(k) {
                strip(x, dx);
            }
        }
    }
}

pub fn encode(d: &Design) -> String {
    let mut v = serde_json::to_value(d).unwrap_or(Value::Null);
    if let Some(layers) = v.get_mut("layers").and_then(Value::as_array_mut) {
        for l in layers {
            let def = match l.get("type").and_then(Value::as_str) {
                Some("lines") => serde_json::to_value(Layer::Lines(Lines::default())),
                Some("dot") => serde_json::to_value(Layer::Dot(Dot::default())),
                Some("circle") => serde_json::to_value(Layer::Circle(Circle::default())),
                _ => serde_json::to_value(Layer::Shape(Shape { kind: d_kind(l), ..Shape::default() })),
            };
            if let Ok(def) = def {
                strip(l, &def);
            }
        }
    }
    let mut top = serde_json::to_value(Design { layers: vec![], name: String::new(), ..Design::default() }).unwrap_or(Value::Null);
    if let Value::Object(t) = &mut top {
        t.remove("layers");
        t.remove("name");
    }
    strip(&mut v, &top);
    rename(&mut v, true);
    let json = serde_json::to_vec(&v).unwrap_or_default();
    let packed = miniz_oxide::deflate::compress_to_vec(&json, 10);
    if packed.len() < json.len() {
        format!("{PREFIX}X{}", b64_encode(&packed))
    } else {
        format!("{PREFIX}J{}", b64_encode(&json))
    }
}

/// A shape's own kind, so its default to compare with is the same kind.
fn d_kind(l: &Value) -> crate::design::ShapeKind {
    l.get("kind").cloned().and_then(|k| serde_json::from_value(k).ok()).unwrap_or(crate::design::ShapeKind::Box)
}

pub fn is_code(s: &str) -> bool {
    s.trim().starts_with(PREFIX)
}

pub fn decode(s: &str) -> Result<Design, String> {
    let s: String = s.trim().chars().filter(|c| !c.is_whitespace()).collect();
    let body = s.strip_prefix(PREFIX).ok_or("That isn't a Crosshair R share code. They start with XC1-.")?;
    let bad = || "This share code is damaged or cut off. Copy all of it again.".to_string();
    let (kind, rest) = body.split_at(body.len().min(1));
    let bytes = b64_decode(rest).ok_or_else(bad)?;
    let json = match kind {
        "X" => miniz_oxide::inflate::decompress_to_vec_with_limit(&bytes, 1 << 20).map_err(|_| bad())?,
        "J" => bytes,
        _ => return Err(bad()),
    };
    let mut v: Value = serde_json::from_slice(&json).map_err(|_| bad())?;
    rename(&mut v, false);
    let mut d: Design = serde_json::from_value(v).map_err(|_| bad())?;
    if d.layers.is_empty() {
        return Err("This share code has no layers.".into());
    }
    if d.name.trim().is_empty() {
        d.name = "Shared crosshair".into();
    }
    Ok(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design::presets;

    #[test]
    fn round_trip_presets() {
        for d in presets() {
            let code = encode(&d);
            assert!(code.len() < 140, "{} is {} long: {code}", d.name, code.len());
            assert_eq!(decode(&code).unwrap(), d);
        }
    }

    #[test]
    fn rejects_damaged() {
        let code = encode(&presets()[2]);
        assert!(decode(&code[..code.len() - 6]).is_err());
        assert!(decode("hello").is_err());
    }
}

