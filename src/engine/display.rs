//! What a running game writes and draws over its picture: Raziel's health, the
//! advice and what the voices say (`docs/notes/player-health.md` §5,
//! `docs/notes/advice.md`).

use egui::epaint::Mesh;
use egui::{Color32, Rect, Shape};

use crate::engine::backend_wgpu::WgpuBackend;
use crate::engine::spiral::{self, Colour, Spiral};
use crate::engine::subtitles::Layer;
use crate::engine::title_view::{LINES, MIDDLE, Place, TitleView, dark_strip, wrapped};

/// The spiral's middle: this far from the right side and from the top.
const SPIRAL: [f32; 2] = [40.0, 200.0];
/// The light behind it, in its middle.
const GLOW: Colour = [0.0, 64.0 / 255.0, 0.0, 0.0];
const GLOW_SIDES: usize = 16;

/// The letters of an advice and of the voices.
const SIZE: f32 = 0.5;
/// The base line of the last line that is spoken, and how wide the lines are.
const SPOKEN: f32 = 224.0;
const SPOKEN_WIDTH: f32 = 320.0;
/// From one line to the next, for letters of size 1.
const STEP: f32 = 20.0;
/// How far over its base line a strip begins.
const OVER: f32 = 16.0;

/// Where an advice waits under the picture, and how far up it goes.
const ADVICE: [f32; 2] = [252.0, 52.0];
/// Its base line under that.
const ADVICE_BASE: f32 = 9.0;

/// What is over a game now.
#[derive(Default)]
pub struct Shown<'a> {
    pub health: Option<&'a Spiral>,
    /// How black the picture is, 0 to 1.
    pub black: f32,
    pub spoken: &'a str,
    /// An advice and how far in it is, 0 to 1.
    pub advice: Option<(String, f32)>,
}

impl Shown<'_> {
    pub fn is_empty(&self) -> bool {
        self.health.is_none() && self.spoken.is_empty() && self.advice.is_none()
    }
}

/// A colour that is added to a part of the picture; its last number says how much
/// of the picture goes away.
fn light([r, g, b, hides]: Colour, black: f32) -> Color32 {
    let byte = |part: f32| (part * (1.0 - black) * 255.0).round() as u8;
    Color32::from_rgba_premultiplied(byte(r), byte(g), byte(b), byte(hides))
}

/// The spiral with the light behind it.
pub fn health(spiral: &Spiral, place: Place, black: f32) -> Vec<Shape> {
    let right = MIDDLE + place.area.width() / place.line / 2.0;
    let at = |[x, y]: [f32; 2]| place.square(right - SPIRAL[0] + x, SPIRAL[1] + y);
    let ribs = spiral.ribs();
    let mut shapes = Vec::new();
    if spiral.glows() {
        let ([x, y], radius) = spiral::glow(&ribs);
        let mut mesh = Mesh::default();
        mesh.colored_vertex(at([x, y]), light(GLOW, black));
        for side in 0..=GLOW_SIDES {
            let (sine, cosine) = (side as f32 * std::f32::consts::TAU / GLOW_SIDES as f32).sin_cos();
            mesh.colored_vertex(at([x + radius * cosine, y + radius * sine]), Color32::TRANSPARENT);
            if side > 0 {
                mesh.add_triangle(0, side as u32, side as u32 + 1);
            }
        }
        shapes.push(Shape::mesh(mesh));
    }
    let edge = light(spiral.edge(), black);
    let mut mesh = Mesh::default();
    for (piece, rib) in ribs.iter().enumerate() {
        mesh.colored_vertex(at(rib.inner), edge);
        mesh.colored_vertex(at(rib.middle), light(rib.colour, black));
        mesh.colored_vertex(at(rib.outer), edge);
        if piece > 0 {
            let new = 3 * piece as u32;
            for side in [new, new + 1] {
                mesh.add_triangle(side - 3, side - 2, side);
                mesh.add_triangle(side - 2, side, side + 1);
            }
        }
    }
    shapes.push(Shape::mesh(mesh));
    shapes
}

/// The strip with pointed ends behind an advice `wide` points wide.
fn pointed_strip(place: Place, top: f32, wide: f32) -> Shape {
    let half = (wide * 512.0 / SPOKEN_WIDTH + 32.0) / 2.0;
    // Half of the picture, twice.
    let dark = Color32::from_black_alpha(192);
    let mut mesh = Mesh::default();
    let (tip, side) = (half + 19.0, half + 5.0);
    let points = [(-tip, 6.0), (-side, -1.0), (side, -1.0), (tip, 6.0), (side, 13.0), (-side, 13.0)];
    points.iter().for_each(|&(x, y)| mesh.colored_vertex(place.narrow(MIDDLE + x, top + y), dark));
    (1..5).for_each(|at| mesh.add_triangle(0, at, at + 1));
    Shape::mesh(mesh)
}

impl TitleView {
    fn write_advice(&mut self, shapes: &mut Vec<Shape>, painter: &egui::Painter, place: Place, text: &str, risen: f32) {
        let top = ADVICE[0] - ADVICE[1] * risen;
        let wide = self.width(text, SIZE);
        shapes.push(pointed_strip(place, top, wide));
        self.serif(shapes, painter, place, text, [MIDDLE, top + ADVICE_BASE], SIZE, Color32::WHITE, false);
    }

    /// Lines at the foot of the picture, on one strip.
    fn write_spoken(&mut self, shapes: &mut Vec<Shape>, painter: &egui::Painter, place: Place, text: &str) {
        let lines = wrapped(text, SPOKEN_WIDTH, |line| self.width(line, SIZE));
        let wide = lines.iter().map(|line| self.width(line, SIZE)).fold(0.0, f32::max);
        let first = SPOKEN - (lines.len() - 1) as f32 * STEP * SIZE;
        let height = lines.len() as f32 * STEP * SIZE;
        shapes.push(dark_strip(place, [MIDDLE - wide / 2.0, first - OVER * SIZE, wide, height]));
        for (at, line) in lines.iter().enumerate() {
            let base = first + at as f32 * STEP * SIZE;
            self.serif(shapes, painter, place, line, [MIDDLE, base], SIZE, Color32::WHITE, false);
        }
    }

    /// Lay out what is over a game for a window.
    pub fn over_game<'a>(&'a mut self, backend: &WgpuBackend, shown: &Shown, size: [u32; 2]) -> Layer<'a> {
        self.lay(backend, size, |view, painter, place| {
            let mut shapes = shown.health.map_or_else(Vec::new, |spiral| health(spiral, place, shown.black));
            if let Some((text, risen)) = &shown.advice {
                view.write_advice(&mut shapes, painter, place, text, *risen);
            }
            if !shown.spoken.is_empty() {
                // The quotes of the files are kept escaped for the text output.
                view.write_spoken(&mut shapes, painter, place, &shown.spoken.replace("\\\"", "\""));
            }
            shapes
        })
    }
}

/// The part of a window that shows a game: all of it, with the lines of the
/// original from top to bottom.
pub fn whole(size: [f32; 2]) -> Place {
    Place { area: Rect::from_min_size(egui::Pos2::ZERO, size.into()), line: size[1] / LINES }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::spiral::Bar;

    #[test]
    fn the_spiral_keeps_its_corner_in_any_window() {
        let mut spiral = Spiral::default();
        (0..9).for_each(|_| spiral.tick(Bar { bars: 1, value: 100_000, full: 100_000 }));
        for size in [[640.0, 480.0], [1920.0, 1080.0], [2560.0, 1080.0]] {
            let shapes = health(&spiral, whole(size), 0.0);
            assert_eq!(shapes.len(), 2);
            let middle = shapes[0].visual_bounding_rect().center();
            let line = size[1] / 240.0;
            assert!((size[0] - middle.x - 40.0 * line).abs() < 4.0 * line && (middle.y - 200.0 * line).abs() < 4.0 * line);
        }
        let weak = Spiral::default();
        assert_eq!(health(&weak, whole([640.0, 480.0]), 0.0).len(), 1, "no light behind it");
    }
}
