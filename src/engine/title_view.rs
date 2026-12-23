//! Draws the title and the main menu with the original's pictures and letters
//! (`docs/notes/menus.md`). Nothing of them is kept here: they are read from
//! the game's folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, ColorImage, FontId, Mesh, Pos2, Rect, Shape, TextureHandle, TextureOptions, pos2, vec2};

use crate::dds::{self, LoadedTexture};
use crate::engine::backend_wgpu::WgpuBackend;
use crate::engine::letters::{Cut, Letters};
use crate::engine::subtitles::Layer;
use crate::engine::title::{FACES, Look, Page, Title};

/// The pictures of the menus are this wide for each line.
const WIDE: f32 = 16.0 / 9.0;
/// The menus are laid out on 512 by 240 points. Theirs are narrower than high;
/// those of the faces and of the words with serifs are square.
const LINES: f32 = 240.0;
const MIDDLE: f32 = 256.0;
const NARROW: f32 = 292.0 / 512.0;
/// The letters' sheets are 256 units wide.
const SHEET: f32 = 256.0;

/// The middle, the top, the width and the height of a line of the menus.
const MENU: [f32; 2] = [121.0, 30.0];
const MENU_WIDTH: f32 = 190.0;
const LINE: f32 = 14.0;
const GAP: f32 = 2.0;

/// Where the title's words go: their middle and the two base lines.
const PRESS: [[f32; 2]; 2] = [[325.0, 153.0], [325.0, 165.0]];
const PRESS_SIZE: f32 = 0.48;
/// Japanese, Chinese and the like say it longer.
const PRESS_SMALL: f32 = 0.35;
const PROMPT: [f32; 2] = [MIDDLE, 224.0];
const PROMPT_SIZE: f32 = 0.45;
/// The strip behind a line of serif letters: up from the base line, its height,
/// how far it fades out and how far its corners do.
const STRIP: [f32; 4] = [16.0, 20.0, 5.0, 3.53];

/// Place and size on the screen, then the first picture and the size of all in
/// the sheet, which has 2048 units a side.
const FACE: [([f32; 4], [f32; 4]); FACES] = [
    ([243.3, 49.0, 30.0, 48.0], [0.0, 0.0, 143.0, 224.0]),
    ([263.3, 97.0, 30.0, 48.0], [1144.0, 0.0, 143.0, 224.0]),
    ([266.4, 156.0, 30.0, 48.0], [286.0, 224.0, 143.0, 224.0]),
    ([299.47, 49.0, 30.0, 48.0], [1430.0, 224.0, 143.0, 224.0]),
    ([309.4, 120.0, 30.0, 48.0], [572.0, 448.0, 143.0, 224.0]),
    ([351.3, 14.0, 40.0, 64.0], [0.0, 896.0, 188.0, 296.0]),
    ([335.2, 78.0, 30.0, 48.0], [1716.0, 448.0, 143.0, 224.0]),
    ([345.83, 150.0, 30.0, 48.0], [858.0, 672.0, 143.0, 224.0]),
];
const FACE_SHEET: f32 = 2048.0;
/// The pictures of a face have this much between them.
const FACE_EDGE: f32 = 4.0;

/// The part of the window with the picture, and its points.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    area: Rect,
    /// Pixels in a line of the screen.
    line: f32,
}

impl Place {
    fn of([width, height]: [f32; 2]) -> Self {
        let size = if width / height > WIDE { vec2(height * WIDE, height) } else { vec2(width, width / WIDE) };
        Self { area: Rect::from_center_size(pos2(width / 2.0, height / 2.0), size), line: size.y / LINES }
    }

    fn square(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.area.center().x + (x - MIDDLE) * self.line, self.area.top() + y * self.line)
    }

    fn narrow(&self, x: f32, y: f32) -> Pos2 {
        self.square(MIDDLE + (x - MIDDLE) * NARROW, y)
    }
}

/// The picture of a face in the sheet: after the last of a row comes the next.
fn face_picture(first: [f32; 4], frame: usize) -> Rect {
    let [x, y, width, height] = first;
    let row = (FACE_SHEET / width) as usize;
    let at = (x / width) as usize + frame + 1;
    let corner = pos2((at % row) as f32 * width, y + (at / row) as f32 * height);
    Rect::from_min_size(corner, vec2(width, height)).shrink(FACE_EDGE).scale_from_origin(1.0 / FACE_SHEET)
}

trait FromOrigin {
    fn scale_from_origin(self, by: f32) -> Self;
}

impl FromOrigin for Rect {
    fn scale_from_origin(self, by: f32) -> Self {
        Rect::from_min_max((self.min.to_vec2() * by).to_pos2(), (self.max.to_vec2() * by).to_pos2())
    }
}

/// The words of `text` in lines no wider than `wide`.
fn wrapped(text: &str, wide: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for part in text.split('\n') {
        let mut line = String::new();
        for word in part.split(' ') {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if line.is_empty() || measure(&longer) <= wide {
                line = longer;
            } else {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            }
        }
        lines.push(line);
    }
    lines
}

fn colour(look: Look) -> Color32 {
    let [r, g, b] = match look {
        Look::Heading => [88, 88, 104],
        Look::Chosen => [128, 128, 128],
        Look::Plain => [64, 64, 64],
        Look::Grey => [16, 16, 24],
    };
    Color32::from_rgb(2 * r - 1, 2 * g - 1, 2 * b - 1)
}

pub struct TitleView {
    ctx: egui::Context,
    painter: egui_wgpu::Renderer,
    letters: Letters,
    game: PathBuf,
    pictures: HashMap<String, Option<TextureHandle>>,
}

impl TitleView {
    pub fn new(backend: &WgpuBackend, bigfile: &Path) -> Self {
        let game = bigfile.parent().unwrap_or(Path::new(".")).to_path_buf();
        Self {
            ctx: egui::Context::default(),
            painter: egui_wgpu::Renderer::new(backend.device(), backend.format(), egui_wgpu::RendererOptions::default()),
            letters: std::fs::read(game.join("sr1.dll")).map(|module| Letters::of(&module)).unwrap_or_default(),
            game,
            pictures: HashMap::new(),
        }
    }

    /// A picture of the game, read once.
    fn picture(&mut self, name: &str) -> Option<TextureHandle> {
        if !self.pictures.contains_key(name) {
            let image = dds::load_texture(self.game.join(name)).ok().map(|texture| match texture {
                LoadedTexture::Rgba8(image) => image,
                LoadedTexture::Bc7(blocks) => dds::decode_bc7_to_rgba8(&blocks),
            });
            let texture = image.map(|image| {
                let pixels = ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba8);
                self.ctx.load_texture(name, pixels, TextureOptions::LINEAR)
            });
            self.pictures.insert(name.to_string(), texture);
        }
        self.pictures[name].clone()
    }

    fn image(&mut self, shapes: &mut Vec<Shape>, name: &str, to: Rect, from: Rect) {
        if let Some(texture) = self.picture(name) {
            shapes.push(Shape::image(texture.id(), to, from, Color32::WHITE));
        }
    }

    /// Cuts of the letter sheets with their pen at `at`.
    fn cuts(&mut self, shapes: &mut Vec<Shape>, first_sheet: usize, cuts: &[Cut], at: Pos2, unit: [f32; 2], colour: Color32) {
        for cut in cuts {
            let Some(texture) = self.picture(&format!("TEX/FONT{}.DDS", first_sheet + cut.sheet)) else { continue };
            let from = Rect::from_min_size(Pos2::from(cut.from), cut.part.into()).scale_from_origin(1.0 / SHEET);
            let mut picture = from;
            if cut.mirrored[0] {
                (picture.min.x, picture.max.x) = (from.max.x, from.min.x);
            }
            if cut.mirrored[1] {
                (picture.min.y, picture.max.y) = (from.max.y, from.min.y);
            }
            let to = at + vec2(cut.to[0] * unit[0], cut.to[1] * unit[1]);
            let to = Rect::from_min_size(to, vec2(cut.size[0] * unit[0], cut.size[1] * unit[1]));
            let mut mesh = Mesh::with_texture(texture.id());
            mesh.add_rect_with_uv(to, picture, colour);
            shapes.push(Shape::mesh(mesh));
        }
    }

    /// Letters that the game's sheets do not have.
    fn other(&self, shapes: &mut Vec<Shape>, painter: &egui::Painter, text: &str, middle: Pos2, high: f32, colour: Color32) {
        let lines = painter.layout_no_wrap(text.to_string(), FontId::proportional(high), colour);
        shapes.push(Shape::galley(middle - vec2(lines.size().x / 2.0, lines.size().y), lines, colour));
    }

    /// A line of serif letters around `middle`, on a dark strip or not.
    fn serif(&mut self, shapes: &mut Vec<Shape>, painter: &egui::Painter, place: Place, text: &str, middle: [f32; 2], size: f32, colour: Color32, strip: bool) {
        if !self.letters.serif.writes(text) {
            let at = place.square(middle[0], middle[1]);
            return self.other(shapes, painter, text, at, 18.0 * size * place.line, colour);
        }
        let (cuts, wide) = self.letters.serif.lay(text);
        let left = middle[0] - wide * size / 2.0;
        if strip {
            let top = middle[1] - STRIP[0] * size;
            shapes.push(dark_strip(place, [left, top, wide * size, STRIP[1] * size]));
        }
        self.cuts(shapes, 1, &cuts, place.square(left, middle[1]), [size * place.line; 2], colour);
    }

    /// The lines of a menu from its top down.
    fn menu(&mut self, shapes: &mut Vec<Shape>, painter: &egui::Painter, place: Place, lines: &[(String, Look)], lower: f32) {
        let mut y = MENU[1] - lower;
        for (text, look) in lines {
            let ours = self.letters.gothic.writes(&text.replace('\n', " "));
            let gothic = &self.letters.gothic;
            let parts = wrapped(text, MENU_WIDTH, |line| if ours { gothic.lay(line).1 } else { 0.0 });
            for part in parts {
                if ours {
                    let (cuts, wide) = self.letters.gothic.lay(&part);
                    let at = place.narrow(MENU[0] - (wide / 2.0).floor(), y);
                    self.cuts(shapes, 0, &cuts, at, [place.line * NARROW, place.line], colour(*look));
                } else {
                    self.other(shapes, painter, &part, place.narrow(MENU[0], y + LINE), 11.0 * place.line, colour(*look));
                }
                y += LINE;
            }
            y += GAP + if *look == Look::Heading { LINE / 2.0 } else { 0.0 };
        }
    }

    fn shapes(&mut self, title: &Title, painter: &egui::Painter, place: Place) -> Vec<Shape> {
        let mut shapes = Vec::new();
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if title.page() == Page::Title {
            self.image(&mut shapes, "PIX/TITLE1_HD.DDS", place.area, whole);
            let [r, g, b] = title.pulse();
            for (text, at) in title.press_line().iter().zip(PRESS) {
                let size = if self.letters.serif.writes(text) { PRESS_SIZE } else { PRESS_SMALL };
                self.serif(&mut shapes, painter, place, text, at, size, Color32::from_rgb(r, g, b), false);
            }
            return shapes;
        }
        self.image(&mut shapes, "PIX/BKGDMENU_HD.DDS", place.area, whole);
        for (([x, y, width, height], first), frame) in FACE.into_iter().zip(title.faces()) {
            if let Some(frame) = frame {
                let to = Rect::from_min_max(place.square(x, y), place.square(x + width, y + height));
                self.image(&mut shapes, "PIX/FACES_HD.DDS", to, face_picture(first, frame));
            }
        }
        self.menu(&mut shapes, painter, place, &title.shown(), 0.0);
        self.serif(&mut shapes, painter, place, &title.prompt(), PROMPT, PROMPT_SIZE, Color32::from_gray(255), true);
        shapes
    }

    /// Lay the menu out for a window.
    pub fn show<'a>(&'a mut self, backend: &WgpuBackend, title: &Title, size: [u32; 2]) -> Layer<'a> {
        let place = Place::of(size.map(|side| side as f32));
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(size[0] as f32, size[1] as f32));
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let ctx = self.ctx.clone();
        let output = ctx.run_ui(input, |ui| {
            let painter = ui.painter().with_clip_rect(Rect::EVERYTHING);
            let shapes = self.shapes(title, &painter, place);
            painter.extend(shapes);
        });
        Layer::of(&mut self.painter, &self.ctx, backend, output, size)
    }
}

/// A dark strip that fades out on every side.
fn dark_strip(place: Place, [x, y, width, height]: [f32; 4]) -> Shape {
    let [_, _, far, corner] = STRIP;
    let dark = Color32::from_black_alpha(128);
    let mut mesh = Mesh::default();
    let (right, foot) = (x + width, y + height);
    let edges = [(x, y), (right, y), (right, foot), (x, foot)];
    edges.iter().for_each(|&(x, y)| mesh.colored_vertex(place.square(x, y), dark));
    let round = [
        (x, y - far), (right, y - far), (right + corner, y - corner), (right + far, y), (right + far, foot), (right + corner, foot + corner),
        (right, foot + far), (x, foot + far), (x - corner, foot + corner), (x - far, foot), (x - far, y), (x - corner, y - corner),
    ];
    round.iter().for_each(|&(x, y)| mesh.colored_vertex(place.square(x, y), Color32::TRANSPARENT));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    // Each side has two points outside, each corner fans over three.
    for side in 0..4u32 {
        let (first, next) = (side, (side + 1) % 4);
        let out = |at: u32| 4 + (3 * side + at) % 12;
        mesh.add_triangle(first, out(0), out(1));
        mesh.add_triangle(first, out(1), next);
        mesh.add_triangle(next, out(1), out(2));
        mesh.add_triangle(next, out(2), out(3));
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_goes_where_the_frame_of_the_picture_is() {
        let place = Place::of([1920.0, 1080.0]);
        assert_eq!((place.area.width(), place.line), (1920.0, 4.5));
        let middle = place.narrow(MENU[0], 0.0).x / 1920.0;
        assert!((0.31..0.33).contains(&middle), "{middle}");
        let press = place.square(PRESS[0][0], 0.0).x / 1920.0;
        assert!((0.65..0.67).contains(&press), "{press}");
        let square = Place::of([800.0, 600.0]);
        assert_eq!((square.area.top(), square.area.height()), (75.0, 450.0), "a squarer window has bars");
    }

    #[test]
    fn the_pictures_of_a_face_follow_one_another_by_rows() {
        let corner = |face: usize, frame: usize| (face_picture(FACE[face].1, frame).min.to_vec2() * FACE_SHEET - vec2(4.0, 4.0)).round();
        assert_eq!(corner(0, 0), vec2(143.0, 0.0));
        assert_eq!(corner(1, 5), vec2(0.0, 224.0));
        assert_eq!(corner(5, 9), vec2(0.0, 1192.0));
    }

    #[test]
    fn words_go_to_the_next_line_when_they_do_not_fit() {
        let lines = wrapped("one two three\nfour", 7.0, |line| line.len() as f32);
        assert_eq!(lines, ["one two", "three", "four"]);
    }

    #[test]
    fn the_strip_is_whole() {
        let place = Place::of([512.0, 288.0]);
        let Shape::Mesh(mesh) = dark_strip(place, [0.0, 0.0, 10.0, 5.0]) else { panic!("a mesh") };
        assert_eq!((mesh.vertices.len(), mesh.indices.len()), (16, 3 * 18));
    }
}
