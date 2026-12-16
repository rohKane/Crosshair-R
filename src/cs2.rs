// Reads a Counter-Strike crosshair share code into our layers. The byte layouts follow akiver/csgo-sharecode
// (MIT): the CS2 codes (CS + 44 characters, "cs2-v1"), and the older CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx
// codes (legacy v1, v3 and v4).
// cs2-v1 / v3 / v4 hold sizes in pixels for the screen height they were made on: scaled to this screen.
// legacy v1 holds the old console values (cl_crosshairsize ...): turned into pixels the way CS:GO did,
// size and thickness x height / 480, gap 4 x height / 1200 rounded up, plus cl_crosshairgap. An estimate.
// Dynamic parts (spread, recoil, split) are left out: the crosshair can't see you shoot or move.
use crate::design::{Design, Dot, Layer, Lines, Outline};

const DICT: &str = "ABCDEFGHJKLMNOPQRSTUVWXYZabcdefhijkmnopqrstuvwxyz23456789";

/// base 57, least significant character first -> `n` bytes, most significant first.
fn chars_to_bytes(chars: &str, n: usize) -> Option<Vec<u8>> {
    let mut big = vec![0u8; n]; // big-endian
    for c in chars.chars().rev() {
        let d = DICT.find(c)? as u32;
        // big = big * 57 + d
        let mut carry = d;
        for b in big.iter_mut().rev() {
            let v = *b as u32 * 57 + carry;
            *b = (v & 0xff) as u8;
            carry = v >> 8;
        }
        if carry != 0 {
            return None; // too big for n bytes
        }
    }
    Some(big)
}

fn checksum_ok(b: &[u8]) -> bool {
    b[1..].iter().map(|&x| x as u32).sum::<u32>() % 256 == b[0] as u32
}

/// What a code says, in pixels for this screen.
struct Cross {
    rgba: [u8; 4],
    length: f32,
    thickness: f32,
    gap: f32,
    dot: bool,
    t_style: bool,
    outline: Option<(f32, [u8; 4])>,
}

fn hex(c: [u8; 4]) -> String {
    if c[3] == 255 { format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) } else { format!("#{:02X}{:02X}{:02X}{:02X}", c[0], c[1], c[2], c[3]) }
}

fn to_design(c: Cross) -> Design {
    let color = hex(c.rgba);
    let outline = match c.outline {
        Some((t, oc)) => Outline { enabled: true, color: hex([oc[0], oc[1], oc[2], 255]), thickness: t.round().max(1.0) as u32, opacity: oc[3] as f32 / 255.0 },
        None => Outline { enabled: false, ..Outline::default() },
    };
    let thickness = c.thickness.round().max(1.0) as u32;
    let mut layers = Vec::new();
    let length = c.length.round().max(0.0) as u32;
    if length > 0 {
        layers.push(Layer::Lines(Lines {
            name: "Lines".into(),
            color: color.clone(),
            outline: outline.clone(),
            length,
            thickness,
            gap: c.gap.round().max(0.0) as u32,
            top: !c.t_style,
            ..Lines::default()
        }));
    }
    if c.dot {
        layers.push(Layer::Dot(Dot { name: "Center dot".into(), color, outline, size: thickness as f32, ..Dot::default() }));
    }
    Design { name: "CS2 crosshair".into(), layers, ..Design::default() }
}

pub fn is_code(s: &str) -> bool {
    let s = s.trim();
    s.starts_with("CSGO-") || (s.starts_with("CS") && s.len() == 46)
}

/// `screen_h`: this screen's height in pixels.
pub fn parse(code: &str, screen_h: f32) -> Result<Design, String> {
    let code: String = code.trim().chars().filter(|c| !c.is_whitespace()).collect();
    let bad = || "That isn't a CS2 crosshair code, or part of it is missing. They look like CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx.".to_string();
    let cross = if let Some(rest) = code.strip_prefix("CSGO") {
        let chars: String = rest.chars().filter(|&c| c != '-').collect();
        if chars.len() != 25 {
            return Err(bad());
        }
        let b = chars_to_bytes(&chars, 18).ok_or_else(bad)?;
        if !checksum_ok(&b) {
            return Err(bad());
        }
        match b[1] {
            1 => legacy_v1(&b, screen_h),
            3 | 4 => legacy_pixels(&b, screen_h),
            _ => return Err("This crosshair code is a kind this app doesn't know yet.".into()),
        }
    } else if let Some(rest) = code.strip_prefix("CS").filter(|r| r.len() == 44) {
        let b = chars_to_bytes(rest, 32).ok_or_else(bad)?;
        if !checksum_ok(&b) || b[1] != 1 {
            return Err(bad());
        }
        cs2_v1(&b, screen_h)?
    } else {
        return Err(bad());
    };
    let d = to_design(cross);
    if d.layers.is_empty() {
        return Err("This code's crosshair has no lines and no dot, so there's nothing to show.".into());
    }
    Ok(d)
}

fn legacy_v1(b: &[u8], h: f32) -> Cross {
    let gap = (b[2] as i8) as f32 / 10.0;
    let outline = b[3] as f32 / 2.0;
    let color = b[10] & 7;
    let outline_on = b[10] & 8 == 8;
    let thickness = b[12] as f32 / 10.0;
    let flags = b[13] >> 4;
    let alpha = if flags & 4 == 4 { b[7] } else { 255 };
    let length = b[14] as f32 / 10.0;
    let rgb = match color {
        0 => [250, 50, 50],
        1 => [50, 250, 50],
        2 => [250, 250, 50],
        3 => [50, 50, 250],
        4 => [50, 250, 250],
        _ => [b[4], b[5], b[6]],
    };
    Cross {
        rgba: [rgb[0], rgb[1], rgb[2], alpha],
        length: length * h / 480.0,
        thickness: (thickness * h / 480.0).max(1.0),
        gap: (4.0 * h / 1200.0).ceil() + gap,
        dot: flags & 1 == 1,
        t_style: flags & 8 == 8,
        outline: outline_on.then_some((outline.max(1.0), [0, 0, 0, 255])),
    }
}

fn legacy_pixels(b: &[u8], h: f32) -> Cross {
    let bits = u32::from_le_bytes([b[10], b[11], b[12], b[13]]);
    let screen = (b[14] as u32 | (b[15] as u32) << 8).max(240) as f32;
    let k = h / screen;
    let outline = if b[1] == 3 { b[2] & 0x20 == 0x20 } else { (b[13] >> 4) & 3 != 0 };
    Cross {
        rgba: [b[3], b[4], b[5], b[6]],
        length: b[8] as f32 * k,
        thickness: ((bits >> 23) & 0x1f) as f32 * k,
        gap: b[7] as f32 * k,
        dot: b[2] & 0x40 == 0x40,
        t_style: b[2] & 0x80 == 0x80,
        outline: outline.then_some((1.0, [0, 0, 0, 255])),
    }
}

fn cs2_v1(b: &[u8], h: f32) -> Result<Cross, String> {
    let screen = b[2] as u32 | (b[3] as u32) << 8;
    if screen == 0 {
        return Err("This CS2 code is damaged.".into());
    }
    let k = h / screen.max(240) as f32;
    let gap = (b[14] as u16 | (b[15] as u16) << 8) as i16;
    let mode = (b[13] >> 6).min(2);
    Ok(Cross {
        rgba: [b[5], b[6], b[7], b[8]],
        length: b[16] as f32 * k,
        thickness: (b[13] & 0x3f).min(32) as f32 * k,
        gap: (gap.clamp(-3840, 3840)) as f32 * k,
        dot: b[4] & 0x40 == 0x40,
        t_style: b[4] & 0x80 == 0x80,
        // 1 = full outline, 2 = half: drawn at half its opacity
        outline: (mode != 0).then(|| (1.0, [b[9], b[10], b[11], if mode == 2 { b[12] / 2 } else { b[12] }])),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readme_example() {
        // csgo-sharecode's README: style 2, red, center dot, no outline, gap 0, length 5, thickness 1, height 768
        let d = parse("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe", 768.0).unwrap();
        assert_eq!(d.layers.len(), 2);
        let Layer::Lines(l) = &d.layers[0] else { panic!() };
        assert_eq!((l.length, l.thickness, l.gap, l.color.as_str(), l.outline.enabled, l.top), (5, 1, 0, "#FF0000", false, true));
        let Layer::Dot(dot) = &d.layers[1] else { panic!() };
        assert_eq!(dot.size, 1.0);
        // on a 1080 screen it's scaled up
        let d = parse("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRe", 1536.0).unwrap();
        let Layer::Lines(l) = &d.layers[0] else { panic!() };
        assert_eq!((l.length, l.thickness), (10, 2));
    }

    #[test]
    fn rejects_damaged() {
        assert!(parse("CSvbPubOq37zTGqtsPTP5QTrp5CB4xFXiKRLfzJsm49ZRf", 1080.0).is_err());
        assert!(parse("CSGO-abcde", 1080.0).is_err());
    }
}
