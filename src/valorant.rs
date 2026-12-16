// Reads a Valorant crosshair code (the one its "Import profile code" takes, like
// 0;P;c;5;h;0;0l;4;0o;2;0a;1;0f;0;1b;0) into our layers: outer lines, inner lines, center dot.
// Only the primary crosshair (after "P") is used; the ADS ("A") and sniper ("S") parts are skipped.
// Firing and movement error are skipped too: the crosshair can't see you shoot or move, so it stays still.
// Keys a code leaves out take Valorant's defaults.
use std::collections::HashMap;

use crate::design::{Design, Dot, Layer, Lines, Outline};

const COLORS: [&str; 8] = ["#FFFFFF", "#00FF00", "#7FFF00", "#DFFF00", "#FFFF00", "#00FFFF", "#FF00FF", "#FF0000"];

pub fn parse(code: &str) -> Result<Design, String> {
    let code = code.trim().trim_matches('"');
    let parts: Vec<&str> = code.split(';').map(str::trim).collect();
    if parts.len() < 2 || parts[0] != "0" {
        return Err("That isn't a Valorant crosshair code. They start with 0; like 0;P;c;5;...".into());
    }
    // key -> value, for the primary crosshair only
    let mut p: HashMap<&str, &str> = HashMap::new();
    let mut section = "";
    let mut i = 1;
    while i < parts.len() {
        let k = parts[i];
        if matches!(k, "P" | "A" | "S") {
            section = k;
            i += 1;
            continue;
        }
        let Some(v) = parts.get(i + 1) else { break };
        if section == "P" {
            p.insert(k, v);
        }
        i += 2;
    }
    let num = |k: &str, d: f32| -> f32 { p.get(k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d) };
    let on = |k: &str, d: bool| -> bool { p.get(k).map_or(d, |v| *v != "0") };
    let px = |k: &str, d: f32| -> u32 { num(k, d).round().max(0.0) as u32 };

    let color = match p.get("c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) {
        8 => p.get("u").map(|u| format!("#{}", u.trim_start_matches('#').to_uppercase())).filter(|h| h.len() == 7 || h.len() == 9).unwrap_or_else(|| "#FFFFFF".into()),
        i => COLORS.get(i).unwrap_or(&COLORS[0]).to_string(),
    };
    let outline = Outline { enabled: on("h", true), color: "#000000".into(), thickness: px("t", 1.0).clamp(1, 6), opacity: num("o", 0.5).clamp(0.0, 1.0) };

    let lines = |pre: &str, name: &str, len: f32, thick: f32, gap: f32, alpha: f32| -> Option<Layer> {
        let k = |s: &str| format!("{pre}{s}");
        let show = on(&k("b"), true);
        let t = px(&k("t"), thick);
        let length = px(&k("l"), len);
        let length_v = if on(&k("g"), false) { Some(px(&k("v"), length as f32)) } else { None };
        if !show || t == 0 || (length == 0 && length_v.unwrap_or(0) == 0) {
            return None;
        }
        Some(Layer::Lines(Lines {
            name: name.into(),
            color: color.clone(),
            opacity: num(&k("a"), alpha).clamp(0.0, 1.0),
            outline: outline.clone(),
            length,
            length_v,
            thickness: t,
            gap: px(&k("o"), gap),
            ..Lines::default()
        }))
    };
    let mut layers = Vec::new();
    layers.extend(lines("1", "Outer lines", 2.0, 2.0, 10.0, 0.35));
    layers.extend(lines("0", "Inner lines", 6.0, 2.0, 3.0, 0.8));
    if on("d", false) {
        layers.push(Layer::Dot(Dot {
            name: "Center dot".into(),
            color: color.clone(),
            opacity: num("a", 1.0).clamp(0.0, 1.0),
            outline: outline.clone(),
            size: px("z", 2.0).max(1) as f32,
            ..Dot::default()
        }));
    }
    if layers.is_empty() {
        return Err("This code has no lines and no center dot, so there's nothing to show.".into());
    }
    Ok(Design { name: "Valorant crosshair".into(), layers, ..Design::default() })
}

/// Our crosshair as a Valorant code, when Valorant can draw it: up to two Lines layers (inner and outer) and a
/// square dot, one color, one black outline, all centered, no rotation, all four arms. Otherwise the reason.
pub fn encode(d: &Design) -> Result<String, String> {
    let layers: Vec<&Layer> = d.layers.iter().filter(|l| l.visible()).collect();
    let mut lines: Vec<&Lines> = Vec::new();
    let mut dot: Option<&Dot> = None;
    for l in &layers {
        match l {
            Layer::Lines(x) => lines.push(x),
            Layer::Dot(x) => {
                if dot.is_some() {
                    return Err("Valorant has one center dot; this crosshair has two dots.".into());
                }
                dot = Some(x);
            }
            Layer::Circle(_) => return Err("Valorant has no circles.".into()),
            Layer::Shape(_) => return Err("Valorant has no boxes, triangles or chevrons.".into()),
        }
    }
    if lines.len() > 2 {
        return Err("Valorant has two sets of lines (inner and outer); this crosshair has more.".into());
    }
    if lines.is_empty() && dot.is_none() {
        return Err("There's nothing to show.".into());
    }
    // one color and one outline for everything
    let (color, outline) = match (lines.first(), dot) {
        (Some(l), _) => (l.color.to_uppercase(), l.outline.clone()),
        (None, Some(x)) => (x.color.to_uppercase(), x.outline.clone()),
        _ => unreachable!(),
    };
    for (c, o) in lines.iter().map(|l| (&l.color, &l.outline)).chain(dot.map(|x| (&x.color, &x.outline))) {
        if c.to_uppercase() != color {
            return Err("Valorant uses one color for the whole crosshair.".into());
        }
        if o.enabled != outline.enabled || (o.enabled && (o.thickness != outline.thickness || (o.opacity - outline.opacity).abs() > 0.005)) {
            return Err("Valorant has one outline for the whole crosshair.".into());
        }
    }
    if outline.enabled && !outline.color.to_uppercase().starts_with("#000000") {
        return Err("Valorant's outline is always black.".into());
    }
    for l in &lines {
        if l.rotation.rem_euclid(360.0) != 0.0 {
            return Err("Valorant's lines can't be turned (an X shape).".into());
        }
        if !(l.top && l.right && l.bottom && l.left) {
            return Err("Valorant always draws all four arms (no T shapes).".into());
        }
        if l.x != 0 || l.y != 0 {
            return Err("Valorant's lines are always centered.".into());
        }
        if l.thickness > 10 || l.length > 20 || l.length_v.unwrap_or(0) > 20 || l.gap > 40 {
            return Err("A size is bigger than Valorant allows (thickness 10, length 20, gap 40).".into());
        }
    }
    if let Some(x) = dot {
        if x.round {
            return Err("Valorant's center dot is square; this one is round.".into());
        }
        if x.x != 0 || x.y != 0 {
            return Err("Valorant's center dot is always centered.".into());
        }
        if x.size.fract() != 0.0 || x.size > 6.0 {
            return Err("Valorant's center dot is 1 to 6 whole pixels.".into());
        }
    }
    if outline.enabled && outline.thickness > 6 {
        return Err("Valorant's outline is at most 6 pixels.".into());
    }

    let mut out = vec!["0".to_string(), "P".to_string()];
    let mut put = |k: &str, v: String| {
        out.push(k.to_string());
        out.push(v);
    };
    let num = |v: f32| {
        let t = format!("{:.3}", v);
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    match COLORS.iter().position(|c| *c == color.as_str() || format!("{c}FF") == color) {
        Some(0) => {}
        Some(i) => put("c", i.to_string()),
        None => {
            put("c", "8".into());
            let hex = color.trim_start_matches('#');
            put("u", if hex.len() == 6 { format!("{hex}FF") } else { hex.to_string() });
        }
    }
    if !outline.enabled {
        put("h", "0".into());
    } else {
        if outline.thickness != 1 {
            put("t", outline.thickness.to_string());
        }
        if (outline.opacity - 0.5).abs() > 0.005 {
            put("o", num(outline.opacity));
        }
    }
    if let Some(x) = dot {
        put("d", "1".into());
        if x.size != 2.0 {
            put("z", num(x.size));
        }
        if (x.opacity - 1.0).abs() > 0.005 {
            put("a", num(x.opacity));
        }
    }
    // the closer set is the inner lines
    let mut sorted = lines.clone();
    sorted.sort_by_key(|l| l.gap);
    for (pre, l, (len, thick, gap, alpha)) in [("0", sorted.first(), (6, 2, 3, 0.8)), ("1", sorted.get(1), (2, 2, 10, 0.35))] {
        // Valorant's movement and firing error are on by default: off, so the lines stay put like ours
        match l {
            None => put(&format!("{pre}b"), "0".into()),
            Some(l) => {
                if l.thickness != thick {
                    put(&format!("{pre}t"), l.thickness.to_string());
                }
                if l.length != len {
                    put(&format!("{pre}l"), l.length.to_string());
                }
                if let Some(v) = l.length_v {
                    put(&format!("{pre}g"), "1".into());
                    put(&format!("{pre}v"), v.to_string());
                }
                if l.gap != gap {
                    put(&format!("{pre}o"), l.gap.to_string());
                }
                if (l.opacity - alpha).abs() > 0.005 {
                    put(&format!("{pre}a"), num(l.opacity));
                }
                put(&format!("{pre}m"), "0".into());
                put(&format!("{pre}f"), "0".into());
            }
        }
    }
    Ok(out.join(";"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenz_style() {
        let d = parse("0;s;1;P;c;5;h;0;m;1;0l;4;0o;2;0a;1;0f;0;1b;0;S;c;4;o;1").unwrap();
        assert_eq!(d.layers.len(), 1);
        let Layer::Lines(l) = &d.layers[0] else { panic!() };
        assert_eq!((l.length, l.gap, l.thickness, l.opacity, l.color.as_str(), l.outline.enabled), (4, 2, 2, 1.0, "#00FFFF", false));
    }

    #[test]
    fn defaults_and_dot() {
        let d = parse("0;P;d;1;z;3").unwrap();
        assert_eq!(d.layers.len(), 3);
        let Layer::Lines(outer) = &d.layers[0] else { panic!() };
        assert_eq!((outer.length, outer.gap, outer.opacity), (2, 10, 0.35));
        let Layer::Dot(dot) = &d.layers[2] else { panic!() };
        assert_eq!((dot.size, dot.outline.opacity), (3.0, 0.5));
    }

    #[test]
    fn custom_color_and_vertical() {
        let d = parse("0;P;c;8;u;FF8800FF;0g;1;0v;9;1b;0").unwrap();
        let Layer::Lines(l) = &d.layers[0] else { panic!() };
        assert_eq!((l.color.as_str(), l.length_v), ("#FF8800FF", Some(9)));
    }

    #[test]
    fn encode_round_trips() {
        for code in ["0;s;1;P;c;5;h;0;m;1;0l;4;0o;2;0a;1;0f;0;1b;0;S;c;4;o;1", "0;P;d;1;z;3", "0;P;c;8;u;FF8800FF;0g;1;0v;9;1b;0", "0;P;c;7;t;2;o;0.8;0t;1;0l;5;0o;3;0a;1;1t;1;1l;3;1o;8;1a;0.5"] {
            let d = parse(code).unwrap();
            let back = encode(&d).unwrap();
            assert_eq!(parse(&back).unwrap().layers, d.layers, "{code} -> {back}");
        }
    }

    #[test]
    fn encode_refuses_circles() {
        let d = crate::design::presets().into_iter().find(|d| d.name == "Circle").unwrap();
        assert!(encode(&d).is_err());
    }

    #[test]
    fn rejects_other_text() {
        assert!(parse("hello").is_err());
    }
}
