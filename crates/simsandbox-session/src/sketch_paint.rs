//! A mechanism's sketch painted (ADR 0116 point 3): its bodies' shapes at
//! the start pose on a grid with a scale bar, the ground hatched under the
//! joints on it, sliders' tracks, pins and welds, centres of mass, gravity's
//! arrow and the bodies' names; one body or joint marked as selected (ADR 0119). The app's
//! sketcher paints through this and handles the mouse; headless rendering
//! calls [`show`].

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Vec2, Visuals};
pub use simsandbox_mech::drawing;
pub use simsandbox_mech::sketch::Sketch;
pub use simsandbox_mech::sketch::{Handle, HandleAt, Part};

/// The margin around the sketch, in points.
const MARGIN: f32 = 28.0;

/// Where the sketch is on screen: the world's origin and points per
/// metre, y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub origin: Pos2,
    pub scale: f32,
}

impl Fit {
    /// The sketch fitted to `rect`, centred, true to size.
    pub fn new(sk: &Sketch, rect: Rect) -> Self {
        let [x0, y0, x1, y1] = sk.bounds;
        let (w, h) = ((x1 - x0).max(1e-6) as f32, (y1 - y0).max(1e-6) as f32);
        let inner = rect.shrink(MARGIN);
        let scale = (inner.width() / w).min(inner.height() / h).max(1e-3);
        let mid = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let centre = inner.center();
        Fit {
            origin: Pos2::new(
                centre.x - mid[0] as f32 * scale,
                centre.y + mid[1] as f32 * scale,
            ),
            scale,
        }
    }

    pub fn to_screen(&self, [x, y]: [f64; 2]) -> Pos2 {
        Pos2::new(
            self.origin.x + x as f32 * self.scale,
            self.origin.y - y as f32 * self.scale,
        )
    }

    /// The grid's step (m): 1, 2 or 5 times a power of ten that puts
    /// lines 40 points apart or more. Snapping uses it too.
    pub fn grid_step(&self) -> f64 {
        let want = 40.0 / self.scale as f64;
        let step = 10f64.powf(want.log10().floor());
        [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .map(|m| step * m)
            .find(|s| *s >= want * (1.0 - 1e-9))
            .unwrap_or(step * 10.0)
    }

    pub fn to_world(&self, p: Pos2) -> [f64; 2] {
        [
            ((p.x - self.origin.x) / self.scale) as f64,
            ((self.origin.y - p.y) / self.scale) as f64,
        ]
    }
}

/// Draw the sketch filling `ui`'s space, fitted, with names and nothing
/// selected: as headless rendering shows it.
pub fn show(ui: &mut egui::Ui, sk: &Sketch) {
    let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    let fit = Fit::new(sk, rect);
    paint(&ui.painter_at(rect), ui.visuals(), rect, sk, &fit, None);
}

/// A body's fill: a light tint of its own colour, picked by its row.
pub fn tint(row: usize, dark: bool) -> Color32 {
    const HUES: [(u8, u8, u8); 6] = [
        (70, 130, 180),
        (205, 133, 63),
        (60, 160, 110),
        (150, 100, 180),
        (190, 80, 90),
        (120, 140, 60),
    ];
    let (r, g, b) = HUES[row % HUES.len()];
    Color32::from_rgba_unmultiplied(r, g, b, if dark { 110 } else { 90 })
}

/// Paint the sketch into `rect` at `fit`; `selected` is the body or joint
/// drawn marked.
pub fn paint(
    painter: &Painter,
    visuals: &Visuals,
    rect: Rect,
    sk: &Sketch,
    fit: &Fit,
    selected: Option<Part>,
) {
    let body = |row: usize| selected == Some(Part::Body(row));
    let ink = visuals.text_color();
    let faint = visuals.weak_text_color().gamma_multiply(0.12);
    let accent = visuals.selection.stroke.color;
    painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
    let step = grid(painter, rect, fit, faint);
    scale_bar(painter, rect, fit, step, ink);
    gravity(painter, rect, sk.gravity, ink);
    let to = |q: [f64; 2]| fit.to_screen(q);
    // The ground under every joint on it, then the tracks.
    for [a, b] in sk.joints.iter().filter_map(|j| j.ground) {
        hatch(painter, to(a), to(b), ink);
    }
    for j in &sk.joints {
        if let Some([a, b]) = j.track {
            dashed(
                painter,
                to(a),
                to(b),
                Stroke::new(1.5, ink.gamma_multiply(0.7)),
            );
        }
    }
    // The stops (ADR 0117): a bar across a slider's track, a dashed ray
    // from a hinge's pin capped by a bar.
    for j in &sk.joints {
        for st in &j.stops {
            let (foot, end) = (to(st.mark[0]), to(st.mark[1]));
            let d = end - foot;
            let stroke = Stroke::new(3.0, ink);
            if j.kind == "prismatic" {
                painter.line_segment([foot - d * 0.5, end], stroke);
            } else {
                dashed(painter, foot, end, Stroke::new(1.5, ink));
                let n = Vec2::new(-d.y, d.x).normalized() * 6.0;
                painter.line_segment([end - n, end + n], stroke);
            }
        }
    }
    // The bodies, in order: each a shape, or a line to a point.
    for b in &sk.bodies {
        let on = body(b.row);
        let line = if on {
            Stroke::new(2.5, accent)
        } else {
            Stroke::new(1.5, ink)
        };
        if b.outline.is_empty() {
            painter.line_segment([to(b.origin), to(b.centre)], line);
            painter.circle_filled(to(b.centre), 6.0, tint(b.row, visuals.dark_mode));
            painter.circle_stroke(to(b.centre), 6.0, line);
        } else {
            let pts: Vec<Pos2> = b.outline.iter().map(|q| to(*q)).collect();
            painter.add(Shape::convex_polygon(
                pts.clone(),
                tint(b.row, visuals.dark_mode),
                Stroke::NONE,
            ));
            painter.add(Shape::closed_line(pts, line));
        }
        centre_mark(painter, to(b.centre), ink);
    }
    // The joints over the bodies: a pin, a weld, or a slider's block.
    for (k, j) in sk.joints.iter().enumerate() {
        let p = to(j.at);
        let (colour, width) = if selected == Some(Part::Joint(k)) {
            (accent, 2.5)
        } else {
            (ink, 1.5)
        };
        match j.kind.as_str() {
            "revolute" => {
                painter.circle_filled(p, 4.5, visuals.extreme_bg_color);
                painter.circle_stroke(p, 4.5, Stroke::new(width, colour));
            }
            "fixed" => {
                painter.rect_filled(Rect::from_center_size(p, Vec2::splat(7.0)), 0.0, colour);
            }
            _ => {
                painter.rect_stroke(
                    Rect::from_center_size(p, Vec2::new(10.0, 6.0)),
                    1.0,
                    Stroke::new(width, colour),
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
    // The names, beside each body's centre.
    for b in &sk.bodies {
        let colour = if body(b.row) { accent } else { ink };
        painter.text(
            to(b.centre) + Vec2::new(9.0, -9.0),
            Align2::LEFT_BOTTOM,
            &b.name,
            FontId::proportional(13.0),
            colour,
        );
    }
}

/// A 1–2–5 step that puts grid lines 40 points apart or more; drawn, and
/// returned.
fn grid(painter: &Painter, rect: Rect, fit: &Fit, colour: Color32) -> f64 {
    let step = fit.grid_step();
    let [x0, y1] = fit.to_world(rect.left_top());
    let [x1, y0] = fit.to_world(rect.right_bottom());
    let stroke = Stroke::new(1.0, colour);
    let mut x = (x0 / step).ceil() * step;
    while x <= x1 {
        let sx = fit.to_screen([x, 0.0]).x;
        painter.line_segment(
            [Pos2::new(sx, rect.top()), Pos2::new(sx, rect.bottom())],
            stroke,
        );
        x += step;
    }
    let mut y = (y0 / step).ceil() * step;
    while y <= y1 {
        let sy = fit.to_screen([0.0, y]).y;
        painter.line_segment(
            [Pos2::new(rect.left(), sy), Pos2::new(rect.right(), sy)],
            stroke,
        );
        y += step;
    }
    step
}

/// A bar one grid step long at the bottom left, with its length.
fn scale_bar(painter: &Painter, rect: Rect, fit: &Fit, step: f64, ink: Color32) {
    let a = rect.left_bottom() + Vec2::new(12.0, -12.0);
    let b = a + Vec2::X * (step as f32 * fit.scale);
    let s = Stroke::new(2.0, ink);
    painter.line_segment([a, b], s);
    painter.line_segment([a, a - Vec2::Y * 5.0], s);
    painter.line_segment([b, b - Vec2::Y * 5.0], s);
    painter.text(
        (a + b.to_vec2()) / 2.0 - Vec2::Y * 6.0,
        Align2::CENTER_BOTTOM,
        format!("{} m", crate::diagram_paint::format_number(step)),
        FontId::proportional(12.0),
        ink,
    );
}

/// Gravity's arrow at the top right, pointing down, with its size.
fn gravity(painter: &Painter, rect: Rect, g: f64, ink: Color32) {
    if g == 0.0 {
        return;
    }
    let top = rect.right_top() + Vec2::new(-18.0, 12.0);
    painter.arrow(top, Vec2::Y * 30.0, Stroke::new(2.0, ink));
    painter.text(
        top + Vec2::new(-8.0, 15.0),
        Align2::RIGHT_CENTER,
        format!("g = {} m/s²", crate::diagram_paint::format_number(g)),
        FontId::proportional(12.0),
        ink,
    );
}

/// The ground: a line from `a` to `b` with hatching under it.
fn hatch(painter: &Painter, a: Pos2, b: Pos2, ink: Color32) {
    let s = Stroke::new(1.2, ink);
    painter.line_segment([a, b], s);
    let len = (b - a).length();
    if len < 1.0 {
        return;
    }
    let along = (b - a) / len;
    let mut t = 0.0;
    while t <= len {
        let p = a + along * t;
        painter.line_segment([p, p + Vec2::new(-6.0, 6.0)], Stroke::new(1.0, ink));
        t += 8.0;
    }
}

fn dashed(painter: &Painter, a: Pos2, b: Pos2, s: Stroke) {
    painter.extend(Shape::dashed_line(&[a, b], s, 8.0, 5.0));
}

/// A centre of mass: a circle quartered, two quarters filled.
fn centre_mark(painter: &Painter, c: Pos2, ink: Color32) {
    let r = 5.0;
    painter.circle_filled(c, r, Color32::WHITE);
    for q in [0, 2] {
        let a0 = q as f32 * std::f32::consts::FRAC_PI_2;
        let mut pts = vec![c];
        for k in 0..=8 {
            let a = a0 + k as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
            pts.push(c + Vec2::new(a.cos(), -a.sin()) * r);
        }
        painter.add(Shape::convex_polygon(pts, ink, Stroke::NONE));
    }
    painter.circle_stroke(c, r, Stroke::new(1.0, ink));
}

/// The handles of `part` (ADR 0116 point 4, ADR 0119): a joint's ring on
/// its pin, arrow at its track's end and a square on each stop; a body's
/// squares on its shape; `hot` (under the pointer or dragged) filled.
pub fn paint_handles(
    painter: &Painter,
    visuals: &Visuals,
    sk: &Sketch,
    fit: &Fit,
    part: Part,
    hot: Option<Handle>,
) {
    let row = part.row();
    let accent = visuals.selection.stroke.color;
    let bg = visuals.extreme_bg_color;
    for h in sk.handles.iter().filter(|h| h.handle.part() == part) {
        let p = fit.to_screen(h.at);
        let fill = if Some(h.handle) == hot { accent } else { bg };
        let stroke = Stroke::new(1.5, accent);
        match h.handle {
            Handle::Pin { .. } => {
                painter.circle_stroke(p, 8.0, stroke);
                if Some(h.handle) == hot {
                    painter.circle_stroke(p, 9.5, stroke);
                }
            }
            Handle::Track { .. } => {
                let j = &sk.joints[row];
                let d = p - fit.to_screen(j.zero);
                let dir = if d.length() > 0.0 {
                    d.normalized()
                } else {
                    Vec2::X
                };
                let side = Vec2::new(-dir.y, dir.x);
                painter.add(Shape::convex_polygon(
                    vec![
                        p + dir * 8.0,
                        p - dir * 4.0 + side * 6.0,
                        p - dir * 4.0 - side * 6.0,
                    ],
                    fill,
                    stroke,
                ));
            }
            _ => {
                painter.rect(
                    Rect::from_center_size(p, Vec2::splat(8.0)),
                    1.0,
                    fill,
                    stroke,
                    egui::StrokeKind::Middle,
                );
            }
        }
    }
}
