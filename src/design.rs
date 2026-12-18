// A crosshair design: a stack of layers (lines, dot, circle), saved as one .json file per crosshair in
// %LOCALAPPDATA%\Crosshair\crosshairs. All sizes are in screen pixels.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Design {
    pub name: String,
    /// 0..1, for the whole crosshair
    pub opacity: f32,
    /// anti-aliasing on curves and rotated shapes (false = hard pixel edges)
    pub smooth: bool,
    /// moves the whole crosshair, for games whose center isn't the screen's center
    pub offset_x: i32,
    pub offset_y: i32,
    pub layers: Vec<Layer>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Outline {
    pub enabled: bool,
    pub color: String,
    pub thickness: u32,
    /// 0..1
    pub opacity: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Layer {
    Lines(Lines),
    Dot(Dot),
    Circle(Circle),
    Shape(Shape),
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ShapeKind {
    /// filled rectangle
    Rect,
    /// hollow rectangle, `thickness` wide
    Box,
    /// filled, pointing up
    Triangle,
    /// a ^ of two strokes, `thickness` wide, pointing up
    Chevron,
}

/// A rectangle, box, triangle or chevron, `width` x `height`, centered on (x, y).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Shape {
    pub visible: bool,
    pub name: String,
    pub color: String,
    /// 0..1, of the color (the outline has its own)
    pub opacity: f32,
    pub outline: Outline,
    pub kind: ShapeKind,
    pub width: u32,
    pub height: u32,
    pub thickness: u32,
    pub rotation: f32,
    pub x: i32,
    pub y: i32,
}

/// A cross (or T, or single arms). rotation 45 makes an X.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Lines {
    pub visible: bool,
    /// shown in the designer; empty = the layer type
    pub name: String,
    pub color: String,
    /// 0..1, of the color (the outline has its own)
    pub opacity: f32,
    pub outline: Outline,
    pub length: u32,
    /// top and bottom arms' length, when it differs from `length`
    pub length_v: Option<u32>,
    pub thickness: u32,
    /// empty pixels between the center and each arm
    pub gap: u32,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
    pub rotation: f32,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Dot {
    pub visible: bool,
    /// shown in the designer; empty = the layer type
    pub name: String,
    pub color: String,
    /// 0..1, of the color (the outline has its own)
    pub opacity: f32,
    pub outline: Outline,
    /// across, in pixels; halves allowed (a round 3.5 looks rounder than a 3)
    pub size: f32,
    pub round: bool,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Circle {
    pub visible: bool,
    /// shown in the designer; empty = the layer type
    pub name: String,
    pub color: String,
    /// 0..1, of the color (the outline has its own)
    pub opacity: f32,
    pub outline: Outline,
    /// to the middle of the ring
    pub radius: f32,
    pub thickness: f32,
    pub x: i32,
    pub y: i32,
}

impl Default for Design {
    fn default() -> Self {
        Design { name: "Small cross".into(), opacity: 1.0, smooth: true, offset_x: 0, offset_y: 0, layers: vec![Layer::Lines(Lines::default())] }
    }
}

impl Default for Outline {
    fn default() -> Self {
        Outline { enabled: true, color: "#000000".into(), thickness: 1, opacity: 1.0 }
    }
}

impl Default for Lines {
    fn default() -> Self {
        Lines {
            visible: true, name: String::new(), color: "#FFFFFF".into(), opacity: 1.0, outline: Outline::default(), length: 5, length_v: None, thickness: 2, gap: 3,
            top: true, right: true, bottom: true, left: true, rotation: 0.0, x: 0, y: 0,
        }
    }
}

impl Default for Dot {
    fn default() -> Self {
        Dot { visible: true, name: String::new(), color: "#FFFFFF".into(), opacity: 1.0, outline: Outline::default(), size: 2.0, round: false, x: 0, y: 0 }
    }
}

impl Default for Circle {
    fn default() -> Self {
        Circle { visible: true, name: String::new(), color: "#FFFFFF".into(), opacity: 1.0, outline: Outline::default(), radius: 10.0, thickness: 1.5, x: 0, y: 0 }
    }
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            visible: true, name: String::new(), color: "#FFFFFF".into(), opacity: 1.0, outline: Outline::default(), kind: ShapeKind::Box,
            width: 9, height: 9, thickness: 1, rotation: 0.0, x: 0, y: 0,
        }
    }
}

impl Layer {
    pub fn type_name(&self) -> &'static str {
        match self {
            Layer::Lines(_) => "Lines",
            Layer::Dot(_) => "Dot",
            Layer::Circle(_) => "Circle",
            Layer::Shape(s) => match s.kind {
                ShapeKind::Rect => "Rectangle",
                ShapeKind::Box => "Box",
                ShapeKind::Triangle => "Triangle",
                ShapeKind::Chevron => "Chevron",
            },
        }
    }

    /// its name, or its type if it has none
    pub fn label(&self) -> String {
        let n = match self {
            Layer::Lines(l) => &l.name,
            Layer::Dot(l) => &l.name,
            Layer::Circle(l) => &l.name,
            Layer::Shape(l) => &l.name,
        };
        if n.trim().is_empty() { self.type_name().to_string() } else { n.clone() }
    }

    pub fn name_mut(&mut self) -> &mut String {
        match self {
            Layer::Lines(l) => &mut l.name,
            Layer::Dot(l) => &mut l.name,
            Layer::Circle(l) => &mut l.name,
            Layer::Shape(l) => &mut l.name,
        }
    }

    pub fn visible(&self) -> bool {
        match self {
            Layer::Lines(l) => l.visible,
            Layer::Dot(l) => l.visible,
            Layer::Circle(l) => l.visible,
            Layer::Shape(l) => l.visible,
        }
    }

    pub fn visible_mut(&mut self) -> &mut bool {
        match self {
            Layer::Lines(l) => &mut l.visible,
            Layer::Dot(l) => &mut l.visible,
            Layer::Circle(l) => &mut l.visible,
            Layer::Shape(l) => &mut l.visible,
        }
    }

    /// the layer's X / Y position, in pixels from the center
    pub fn pos_mut(&mut self) -> (&mut i32, &mut i32) {
        match self {
            Layer::Lines(l) => (&mut l.x, &mut l.y),
            Layer::Dot(l) => (&mut l.x, &mut l.y),
            Layer::Circle(l) => (&mut l.x, &mut l.y),
            Layer::Shape(l) => (&mut l.x, &mut l.y),
        }
    }

    pub fn color_mut(&mut self) -> &mut String {
        match self {
            Layer::Lines(l) => &mut l.color,
            Layer::Dot(l) => &mut l.color,
            Layer::Circle(l) => &mut l.color,
            Layer::Shape(l) => &mut l.color,
        }
    }

    pub fn opacity_mut(&mut self) -> &mut f32 {
        match self {
            Layer::Lines(l) => &mut l.opacity,
            Layer::Dot(l) => &mut l.opacity,
            Layer::Circle(l) => &mut l.opacity,
            Layer::Shape(l) => &mut l.opacity,
        }
    }

    pub fn outline_mut(&mut self) -> &mut Outline {
        match self {
            Layer::Lines(l) => &mut l.outline,
            Layer::Dot(l) => &mut l.outline,
            Layer::Circle(l) => &mut l.outline,
            Layer::Shape(l) => &mut l.outline,
        }
    }
}

/// "#RRGGBB" or "#RRGGBBAA" -> (r, g, b, a). Anything unreadable is white.
pub fn parse_color(s: &str) -> (u8, u8, u8, u8) {
    let h = s.trim().trim_start_matches('#');
    let byte = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok());
    match (h.len(), byte(0), byte(2), byte(4)) {
        (6, Some(r), Some(g), Some(b)) => (r, g, b, 255),
        (8, Some(r), Some(g), Some(b)) => (r, g, b, byte(6).unwrap_or(255)),
        _ => (255, 255, 255, 255),
    }
}

/// The crosshairs written on first start. Our own simple designs.
pub fn presets() -> Vec<Design> {
    let green = "#2BFF88".to_string();
    let cyan = "#3DE8FF".to_string();
    vec![
        Design::default(),
        Design {
            name: "Dot".into(),
            layers: vec![Layer::Dot(Dot { size: 4.0, round: true, ..Dot::default() })],
            ..Design::default()
        },
        Design {
            name: "Cross and dot".into(),
            layers: vec![
                Layer::Lines(Lines { color: green.clone(), length: 6, gap: 4, ..Lines::default() }),
                Layer::Dot(Dot { color: green, ..Dot::default() }),
            ],
            ..Design::default()
        },
        Design {
            name: "Circle".into(),
            layers: vec![Layer::Circle(Circle::default()), Layer::Dot(Dot::default())],
            ..Design::default()
        },
        Design {
            name: "T-shape".into(),
            layers: vec![Layer::Lines(Lines { color: cyan, top: false, length: 6, ..Lines::default() })],
            ..Design::default()
        },
    ]
}
