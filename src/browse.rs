// The built-in catalog for Browse: our own crosshairs, made here in code (no files, no server), sorted into
// categories. Every entry is its own design, not a recolor of another: colors only vary so the grid isn't
// all one color (the designer changes a color in a click). Adding one copies it into your crosshairs.
use crate::design::{Circle, Design, Dot, Layer, Lines, Outline, Shape, ShapeKind};

const WHITE: &str = "#FFFFFF";
const CYAN: &str = "#00FFFF";
const GREEN: &str = "#00FF00";
const YELLOW: &str = "#FFFF00";
const PINK: &str = "#FF00FF";
const RED: &str = "#FF3B3B";
const LIME: &str = "#B6FF00";
const ORANGE: &str = "#FF9A1F";
const SKY: &str = "#5AB8FF";

pub const CATEGORIES: [&str; 9] = ["Dots", "Crosses", "T and X", "Circles", "Shapes", "Combos", "Sniper and shotgun", "Minimal", "High visibility"];

// ---- small builders

fn ol() -> Outline {
    Outline::default()
}
fn no_ol() -> Outline {
    Outline { enabled: false, ..Outline::default() }
}
fn thick_ol() -> Outline {
    Outline { thickness: 2, ..Outline::default() }
}

/// lines: length, gap, thickness
fn ln(c: &str, length: u32, gap: u32, t: u32) -> Lines {
    Lines { color: c.into(), outline: ol(), length, gap, thickness: t, ..Lines::default() }
}
fn dot(c: &str, size: f32, round: bool) -> Dot {
    Dot { color: c.into(), outline: ol(), size, round, ..Dot::default() }
}
fn ring(c: &str, radius: f32, t: f32) -> Circle {
    Circle { color: c.into(), outline: ol(), radius, thickness: t, ..Circle::default() }
}
fn shape(c: &str, kind: ShapeKind, w: u32, h: u32, t: u32) -> Shape {
    Shape { color: c.into(), outline: ol(), kind, width: w, height: h, thickness: t, ..Shape::default() }
}

fn l(x: Lines) -> Layer {
    Layer::Lines(x)
}
fn d(x: Dot) -> Layer {
    Layer::Dot(x)
}
fn r(x: Circle) -> Layer {
    Layer::Circle(x)
}
fn s(x: Shape) -> Layer {
    Layer::Shape(x)
}

/// (category, design). Names are unique, and no two designs are the same shape.
pub fn catalog() -> Vec<(&'static str, Design)> {
    let mut out: Vec<(&'static str, Design)> = Vec::new();
    let mut add = |cat: &'static str, name: &str, layers: Vec<Layer>| out.push((cat, Design { name: name.into(), layers, ..Design::default() }));

    // ---------------------------------------------------------------- dots
    add("Dots", "Pin dot", vec![d(dot(WHITE, 2.0, false))]);
    add("Dots", "Round dot", vec![d(dot(CYAN, 3.0, true))]);
    add("Dots", "Big round dot", vec![d(dot(GREEN, 5.0, true))]);
    add("Dots", "Square dot", vec![d(dot(YELLOW, 4.0, false))]);
    add("Dots", "Diamond dot", vec![s(Shape { rotation: 45.0, ..shape(PINK, ShapeKind::Rect, 4, 4, 1) })]);
    add("Dots", "Hollow dot", vec![r(ring(WHITE, 2.5, 1.0))]);
    add("Dots", "Halo dot", vec![r(Circle { opacity: 0.45, outline: no_ol(), ..ring(CYAN, 5.0, 1.5) }), d(dot(CYAN, 2.0, true))]);
    add("Dots", "Glow dot", vec![d(Dot { opacity: 0.3, outline: no_ol(), ..dot(LIME, 7.0, true) }), d(dot(LIME, 3.0, true))]);
    add("Dots", "Bullseye dot", vec![r(ring(RED, 4.0, 1.0)), d(dot(RED, 2.0, true))]);
    add("Dots", "Twin dots", vec![d(Dot { y: -2, ..dot(WHITE, 2.0, false) }), d(Dot { y: 2, ..dot(WHITE, 2.0, false) })]);
    add("Dots", "Triangle dot", vec![s(shape(ORANGE, ShapeKind::Triangle, 6, 5, 1))]);
    add("Dots", "Soft dot", vec![d(Dot { opacity: 0.6, outline: no_ol(), ..dot(WHITE, 4.0, true) })]);
    add("Dots", "Framed dot", vec![s(shape(SKY, ShapeKind::Box, 7, 7, 1)), d(dot(SKY, 1.0, false))]);

    // ---------------------------------------------------------------- crosses
    add("Crosses", "Classic cross", vec![l(ln(CYAN, 5, 3, 2))]);
    add("Crosses", "Plus", vec![l(ln(GREEN, 4, 0, 2))]);
    add("Crosses", "Thin cross", vec![l(ln(WHITE, 6, 3, 1))]);
    add("Crosses", "Chunky cross", vec![l(ln(YELLOW, 4, 2, 3))]);
    add("Crosses", "Wide-gap cross", vec![l(ln(PINK, 5, 7, 2))]);
    add("Crosses", "Long cross", vec![l(ln(SKY, 10, 4, 2))]);
    add("Crosses", "Tall cross", vec![l(Lines { length_v: Some(8), ..ln(LIME, 4, 3, 2) })]);
    add("Crosses", "Flat cross", vec![l(Lines { length_v: Some(2), ..ln(ORANGE, 7, 3, 2) })]);
    add("Crosses", "Two-part cross", vec![l(Lines { opacity: 0.4, ..ln(CYAN, 3, 10, 2) }), l(ln(CYAN, 5, 2, 2))]);
    add("Crosses", "Split cross", vec![l(ln(GREEN, 3, 2, 2)), l(ln(GREEN, 3, 8, 2))]);
    add("Crosses", "Faded cross", vec![l(Lines { opacity: 0.55, ..ln(WHITE, 6, 3, 2) })]);
    add("Crosses", "Side bars", vec![l(Lines { top: false, bottom: false, ..ln(RED, 6, 3, 2) })]);
    add("Crosses", "Pillars", vec![l(Lines { left: false, right: false, ..ln(SKY, 6, 3, 2) })]);
    add("Crosses", "Thick and thin", vec![l(Lines { top: false, bottom: false, ..ln(YELLOW, 6, 3, 3) }), l(Lines { left: false, right: false, ..ln(YELLOW, 6, 3, 1) })]);

    // ---------------------------------------------------------------- T and X
    add("T and X", "T", vec![l(Lines { top: false, ..ln(CYAN, 6, 3, 2) })]);
    add("T and X", "Thin T", vec![l(Lines { top: false, ..ln(WHITE, 7, 2, 1) })]);
    add("T and X", "T with dot", vec![l(Lines { top: false, ..ln(GREEN, 5, 4, 2) }), d(dot(GREEN, 2.0, false))]);
    add("T and X", "Upside-down T", vec![l(Lines { bottom: false, ..ln(ORANGE, 6, 3, 2) })]);
    add("T and X", "Corner", vec![l(Lines { top: false, left: false, ..ln(PINK, 6, 2, 2) })]);
    add("T and X", "Pointer", vec![l(Lines { top: false, left: false, right: false, ..ln(YELLOW, 7, 3, 2) }), d(dot(YELLOW, 2.0, false))]);
    add("T and X", "X", vec![l(Lines { rotation: 45.0, ..ln(WHITE, 6, 3, 2) })]);
    add("T and X", "Thin X", vec![l(Lines { rotation: 45.0, ..ln(RED, 7, 2, 1) })]);
    add("T and X", "X with dot", vec![l(Lines { rotation: 45.0, ..ln(CYAN, 5, 4, 2) }), d(dot(CYAN, 2.0, true))]);
    add("T and X", "Open X", vec![l(Lines { rotation: 45.0, ..ln(LIME, 4, 7, 2) })]);
    add("T and X", "Y", vec![l(Lines { top: false, left: false, right: false, ..ln(SKY, 6, 2, 2) }), l(Lines { rotation: 45.0, bottom: false, right: false, ..ln(SKY, 6, 2, 2) })]);
    add("T and X", "Tilted T", vec![l(Lines { rotation: 45.0, top: false, ..ln(PINK, 6, 3, 2) })]);

    // ---------------------------------------------------------------- circles
    add("Circles", "Ring", vec![r(ring(WHITE, 8.0, 1.5))]);
    add("Circles", "Ring and dot", vec![r(ring(CYAN, 9.0, 1.5)), d(dot(CYAN, 2.0, true))]);
    add("Circles", "Thick ring", vec![r(ring(GREEN, 7.0, 3.0))]);
    add("Circles", "Thin big ring", vec![r(ring(SKY, 16.0, 1.0)), d(dot(SKY, 2.0, true))]);
    add("Circles", "Double ring", vec![r(ring(YELLOW, 5.0, 1.0)), r(Circle { opacity: 0.6, ..ring(YELLOW, 11.0, 1.5) })]);
    add("Circles", "Target", vec![r(ring(RED, 4.0, 1.0)), r(ring(RED, 9.0, 1.0)), r(ring(RED, 14.0, 1.0)), d(dot(RED, 2.0, true))]);
    add("Circles", "Ring with cross", vec![r(ring(WHITE, 10.0, 1.5)), l(ln(WHITE, 4, 2, 1))]);
    add("Circles", "Ring with ticks", vec![r(ring(LIME, 9.0, 1.5)), l(ln(LIME, 4, 11, 2))]);
    add("Circles", "Ring through cross", vec![r(ring(ORANGE, 7.0, 1.5)), l(ln(ORANGE, 9, 3, 1))]);
    add("Circles", "Faint ring", vec![r(Circle { opacity: 0.4, outline: no_ol(), ..ring(PINK, 12.0, 2.0) }), d(dot(PINK, 3.0, true))]);
    add("Circles", "Ring and T", vec![r(ring(CYAN, 12.0, 1.0)), l(Lines { top: false, ..ln(CYAN, 5, 3, 2) })]);

    // ---------------------------------------------------------------- shapes
    add("Shapes", "Box", vec![s(shape(WHITE, ShapeKind::Box, 11, 11, 1))]);
    add("Shapes", "Box and dot", vec![s(shape(GREEN, ShapeKind::Box, 13, 13, 1)), d(dot(GREEN, 2.0, false))]);
    add("Shapes", "Diamond", vec![s(Shape { rotation: 45.0, ..shape(CYAN, ShapeKind::Box, 10, 10, 1) })]);
    add("Shapes", "Diamond and dot", vec![s(Shape { rotation: 45.0, ..shape(PINK, ShapeKind::Box, 12, 12, 2) }), d(dot(PINK, 2.0, true))]);
    add("Shapes", "Triangle", vec![s(shape(YELLOW, ShapeKind::Triangle, 9, 8, 1))]);
    add("Shapes", "Down triangle", vec![s(Shape { rotation: 180.0, y: -5, ..shape(RED, ShapeKind::Triangle, 7, 6, 1) }), d(dot(RED, 2.0, false))]);
    add("Shapes", "Chevron", vec![s(shape(ORANGE, ShapeKind::Chevron, 12, 6, 2))]);
    add("Shapes", "Chevron and dot", vec![s(Shape { y: 5, ..shape(SKY, ShapeKind::Chevron, 11, 6, 2) }), d(dot(SKY, 2.0, true))]);
    add("Shapes", "Double chevron", vec![s(Shape { y: 2, ..shape(LIME, ShapeKind::Chevron, 11, 5, 2) }), s(Shape { y: 7, opacity: 0.6, ..shape(LIME, ShapeKind::Chevron, 11, 5, 2) })]);
    add("Shapes", "Down chevron", vec![s(Shape { rotation: 180.0, y: -5, ..shape(WHITE, ShapeKind::Chevron, 11, 6, 2) }), d(dot(WHITE, 2.0, false))]);
    add("Shapes", "Side chevrons", vec![s(Shape { rotation: 90.0, x: -6, ..shape(CYAN, ShapeKind::Chevron, 9, 5, 2) }), s(Shape { rotation: 270.0, x: 6, ..shape(CYAN, ShapeKind::Chevron, 9, 5, 2) })]);
    add("Shapes", "Bar", vec![s(Shape { y: 4, ..shape(GREEN, ShapeKind::Rect, 9, 2, 1) }), d(dot(GREEN, 2.0, false))]);

    // ---------------------------------------------------------------- combos
    add("Combos", "Cross and dot", vec![l(ln(GREEN, 5, 4, 2)), d(dot(GREEN, 2.0, false))]);
    add("Combos", "Thin cross, round dot", vec![l(ln(WHITE, 6, 4, 1)), d(dot(WHITE, 3.0, true))]);
    add("Combos", "Star", vec![l(ln(YELLOW, 6, 3, 2)), l(Lines { rotation: 45.0, ..ln(YELLOW, 4, 3, 1) })]);
    add("Combos", "Asterisk", vec![l(ln(CYAN, 5, 0, 1)), l(Lines { rotation: 45.0, ..ln(CYAN, 4, 0, 1) })]);
    add("Combos", "Compass", vec![r(ring(SKY, 8.0, 1.0)), l(ln(SKY, 4, 10, 2)), d(dot(SKY, 2.0, true))]);
    add("Combos", "Box and cross", vec![s(shape(PINK, ShapeKind::Box, 17, 17, 1)), l(ln(PINK, 4, 2, 2))]);
    add("Combos", "Diamond cross", vec![s(Shape { rotation: 45.0, ..shape(ORANGE, ShapeKind::Box, 14, 14, 1) }), l(ln(ORANGE, 3, 3, 2))]);
    add("Combos", "Chevron and T", vec![s(Shape { y: 8, ..shape(LIME, ShapeKind::Chevron, 9, 4, 1) }), l(Lines { top: false, ..ln(LIME, 4, 3, 2) })]);
    add("Combos", "X in a ring", vec![r(ring(RED, 9.0, 1.5)), l(Lines { rotation: 45.0, ..ln(RED, 4, 2, 2) })]);
    add("Combos", "Dot between bars", vec![l(Lines { top: false, bottom: false, ..ln(WHITE, 4, 5, 2) }), d(dot(WHITE, 3.0, true))]);
    add("Combos", "Cross with outer ring", vec![l(ln(CYAN, 4, 2, 2)), r(Circle { opacity: 0.5, ..ring(CYAN, 13.0, 1.0) })]);

    // ---------------------------------------------------------------- sniper and shotgun
    add("Sniper and shotgun", "Spread ring", vec![r(ring(WHITE, 22.0, 2.0)), d(dot(WHITE, 3.0, true))]);
    add("Sniper and shotgun", "Scope", vec![l(Lines { outline: no_ol(), ..ln(GREEN, 22, 4, 1) }), d(Dot { outline: no_ol(), ..dot(GREEN, 2.0, false) })]);
    add("Sniper and shotgun", "Mil-dots", vec![
        l(Lines { outline: no_ol(), ..ln(WHITE, 20, 0, 1) }),
        d(Dot { x: 7, ..dot(WHITE, 2.0, true) }),
        d(Dot { x: -7, ..dot(WHITE, 2.0, true) }),
        d(Dot { y: 7, ..dot(WHITE, 2.0, true) }),
        d(Dot { y: -7, ..dot(WHITE, 2.0, true) }),
    ]);
    add("Sniper and shotgun", "Corner brackets", vec![l(Lines { rotation: 45.0, ..ln(CYAN, 4, 10, 2) }), d(dot(CYAN, 2.0, true))]);
    add("Sniper and shotgun", "Shotgun box", vec![s(shape(YELLOW, ShapeKind::Box, 31, 21, 1)), d(dot(YELLOW, 2.0, true))]);
    add("Sniper and shotgun", "Spread brackets", vec![l(Lines { top: false, bottom: false, ..ln(ORANGE, 3, 16, 2) }), l(Lines { left: false, right: false, ..ln(ORANGE, 3, 11, 2) }), d(dot(ORANGE, 2.0, false))]);
    add("Sniper and shotgun", "Duplex", vec![l(ln(SKY, 8, 9, 3)), l(Lines { outline: no_ol(), ..ln(SKY, 9, 0, 1) })]);
    add("Sniper and shotgun", "Wide circle and cross", vec![r(Circle { opacity: 0.7, ..ring(RED, 18.0, 1.5) }), l(ln(RED, 6, 3, 1))]);
    add("Sniper and shotgun", "Bowl", vec![s(Shape { rotation: 180.0, y: 5, ..shape(PINK, ShapeKind::Chevron, 17, 6, 2) }), d(dot(PINK, 2.0, true))]);

    // ---------------------------------------------------------------- minimal
    add("Minimal", "Pixel", vec![d(Dot { outline: no_ol(), ..dot(WHITE, 1.0, false) })]);
    add("Minimal", "Outlined pixel", vec![d(dot(WHITE, 1.0, false))]);
    add("Minimal", "Micro plus", vec![l(Lines { outline: no_ol(), ..ln(GREEN, 2, 0, 1) })]);
    add("Minimal", "Micro X", vec![l(Lines { rotation: 45.0, outline: no_ol(), ..ln(CYAN, 2, 0, 1) })]);
    add("Minimal", "Tiny gap cross", vec![l(Lines { outline: no_ol(), ..ln(YELLOW, 2, 1, 1) })]);
    add("Minimal", "Under line", vec![l(Lines { top: false, left: false, right: false, outline: no_ol(), ..ln(WHITE, 4, 2, 1) })]);
    add("Minimal", "Little bars", vec![l(Lines { top: false, bottom: false, outline: no_ol(), ..ln(PINK, 3, 2, 1) })]);
    add("Minimal", "Ghost cross", vec![l(Lines { opacity: 0.35, outline: no_ol(), ..ln(WHITE, 5, 3, 2) })]);
    add("Minimal", "Dash", vec![s(Shape { outline: no_ol(), ..shape(LIME, ShapeKind::Rect, 4, 1, 1) })]);

    // ---------------------------------------------------------------- high visibility
    add("High visibility", "Heavy cross", vec![l(Lines { outline: thick_ol(), ..ln(PINK, 6, 3, 3) })]);
    add("High visibility", "Big dot", vec![d(Dot { outline: thick_ol(), ..dot(YELLOW, 6.0, true) })]);
    add("High visibility", "Neon plus", vec![l(Lines { outline: thick_ol(), ..ln(LIME, 5, 0, 3) })]);
    add("High visibility", "Bold ring", vec![r(Circle { outline: thick_ol(), ..ring(CYAN, 7.0, 2.5) }), d(Dot { outline: thick_ol(), ..dot(CYAN, 3.0, true) })]);
    add("High visibility", "Bold X", vec![l(Lines { rotation: 45.0, outline: thick_ol(), ..ln(ORANGE, 6, 3, 3) })]);
    add("High visibility", "Bold T", vec![l(Lines { top: false, outline: thick_ol(), ..ln(RED, 7, 3, 3) })]);
    add("High visibility", "Bold chevron", vec![s(Shape { outline: thick_ol(), ..shape(YELLOW, ShapeKind::Chevron, 14, 7, 3) })]);
    add("High visibility", "Bold box", vec![s(Shape { outline: thick_ol(), ..shape(GREEN, ShapeKind::Box, 13, 13, 2) }), d(Dot { outline: thick_ol(), ..dot(GREEN, 3.0, false) })]);
    out
}

#[cfg(test)]
mod tests {
    use crate::design::Layer;

    /// The shape of a design with its colors taken out: two entries may not differ only in color.
    fn shape_only(d: &crate::design::Design) -> String {
        let layers: Vec<Layer> = d
            .layers
            .iter()
            .cloned()
            .map(|mut l| {
                *l.color_mut() = String::new();
                l
            })
            .collect();
        serde_json::to_string(&layers).unwrap()
    }

    #[test]
    fn every_entry_is_its_own_design() {
        let c = super::catalog();
        assert!(c.len() >= 90, "{}", c.len());
        let mut names: Vec<_> = c.iter().map(|(_, d)| d.name.clone()).collect();
        names.sort();
        let dupes: Vec<_> = names.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0].clone()).collect();
        assert!(dupes.is_empty(), "same name: {dupes:?}");
        let mut shapes: Vec<(String, String)> = c.iter().map(|(_, d)| (shape_only(d), d.name.clone())).collect();
        shapes.sort();
        let same: Vec<_> = shapes.windows(2).filter(|w| w[0].0 == w[1].0).map(|w| format!("{} = {}", w[0].1, w[1].1)).collect();
        assert!(same.is_empty(), "only the color differs: {same:?}");
        assert!(c.iter().all(|(cat, _)| super::CATEGORIES.contains(cat)));
    }
}
