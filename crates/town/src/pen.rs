//! Draws the outline of a shape, which a material then fills.

use tiny_skia::{
    BlendMode, Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

/// Lengths are those of the picture, before it is scaled and gets its margin.
pub struct Pen {
    map: Pixmap,
    to: Transform,
    path: PathBuilder,
    /// How strong it draws, and how wide a line is.
    pub strength: f32,
    pub line: f32,
    /// What is filled is taken away.
    pub erase: bool,
}

impl Pen {
    pub fn new(width: u32, height: u32, scale: f32, margin: f32) -> Option<Self> {
        Some(Self {
            map: Pixmap::new(width, height)?,
            to: Transform::from_scale(scale, scale).pre_translate(margin, margin),
            path: PathBuilder::new(),
            strength: 1.0,
            line: 1.0,
            erase: false,
        })
    }

    /// Everything after this is drawn further on.
    pub fn shift(&mut self, x: f32, y: f32) {
        self.to = self.to.pre_translate(x, y);
    }

    /// How much of each pixel is covered.
    pub fn cover(&self) -> Vec<u8> {
        self.map.pixels().iter().map(|one| one.alpha()).collect()
    }

    pub fn cover_at(&self, at: usize) -> u8 {
        self.map.pixels()[at].alpha()
    }

    pub fn to(&mut self, x: f32, y: f32) {
        self.path.move_to(x, y);
    }

    pub fn line(&mut self, x: f32, y: f32) {
        self.path.line_to(x, y);
    }

    pub fn quad(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.path.quad_to(cx, cy, x, y);
    }

    pub fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32)) {
        self.path.cubic_to(a.0, a.1, b.0, b.1, end.0, end.1);
    }

    /// Part of an ellipse, in radians, clockwise from the right.
    pub fn arc(&mut self, x: f32, y: f32, rx: f32, ry: f32, from: f32, to: f32) {
        let steps = ((to - from).abs() / 0.8).ceil().max(1.0);
        let turn = (to - from) / steps;
        let reach = 4.0 / 3.0 * (turn / 4.0).tan();
        let at = |angle: f32| (x + rx * angle.cos(), y + ry * angle.sin());
        let along = |angle: f32| (-rx * angle.sin() * reach, ry * angle.cos() * reach);
        let start = at(from);
        match self.path.is_empty() {
            true => self.to(start.0, start.1),
            false => self.line(start.0, start.1),
        }
        for step in 0..steps as u32 {
            let (a, b) = (from + turn * step as f32, from + turn * (step + 1) as f32);
            let ((ax, ay), (bx, by)) = (at(a), at(b));
            let ((adx, ady), (bdx, bdy)) = (along(a), along(b));
            self.curve((ax + adx, ay + ady), (bx - bdx, by - bdy), (bx, by));
        }
    }

    pub fn close(&mut self) {
        self.path.close();
    }

    /// Adds a box to the path.
    pub fn frame(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.to(x, y);
        self.line(x + w, y);
        self.line(x + w, y + h);
        self.line(x, y + h);
        self.close();
    }

    pub fn round_box(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.to(x + r, y);
        self.line(x + w - r, y);
        self.quad(x + w, y, x + w, y + r);
        self.line(x + w, y + h - r);
        self.quad(x + w, y + h, x + w - r, y + h);
        self.line(x + r, y + h);
        self.quad(x, y + h, x, y + h - r);
        self.line(x, y + r);
        self.quad(x, y, x + r, y);
        self.close();
    }

    pub fn fill(&mut self) {
        let blend = match self.erase {
            true => BlendMode::DestinationOut,
            false => BlendMode::SourceOver,
        };
        self.put(FillRule::Winding, blend);
    }

    /// Where the path lies inside itself, it is a hole.
    pub fn fill_with_holes(&mut self) {
        self.put(FillRule::EvenOdd, BlendMode::SourceOver);
    }

    pub fn cut_out(&mut self) {
        self.put(FillRule::Winding, BlendMode::DestinationOut);
    }

    pub fn fill_box(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.frame(x, y, w, h);
        self.fill();
    }

    pub fn stroke(&mut self) {
        let path = std::mem::replace(&mut self.path, PathBuilder::new());
        let stroke = Stroke {
            width: self.line,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(path) = path.finish() {
            let paint = self.paint(BlendMode::SourceOver);
            self.map.stroke_path(&path, &paint, &stroke, self.to, None);
        }
    }

    fn put(&mut self, rule: FillRule, blend: BlendMode) {
        let path = std::mem::replace(&mut self.path, PathBuilder::new());
        if let Some(path) = path.finish() {
            let paint = self.paint(blend);
            self.map.fill_path(&path, &paint, rule, self.to, None);
        }
    }

    fn paint(&self, blend_mode: BlendMode) -> Paint<'static> {
        let mut paint = Paint {
            blend_mode,
            anti_alias: true,
            ..Paint::default()
        };
        let strength = self.strength.clamp(0.0, 1.0);
        paint.set_color(Color::from_rgba(0.0, 0.0, 0.0, strength).unwrap_or(Color::BLACK));
        paint
    }
}
