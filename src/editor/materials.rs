//! The textures of a level and those it can take from any level of the
//! released game, the cut levels and the demo.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use egui::{Color32, ColorImage, Image, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureHandle, TextureOptions, Ui, pos2, vec2};

use super::Editor;
use super::library::{LevelTextures, Origin};
use super::panels::{ACCENT, origin_name};
use crate::level::Tile;
use crate::object_texture::PageBank;

/// Side of a texture in the panel, in points.
const SIDE: f32 = 52.0;
/// Texels along a page.
const PAGE: f32 = 256.0;
/// How many pages are decoded in one frame, so that scrolling stays smooth.
const PER_FRAME: usize = 6;
/// How many pages are kept: 64 MB.
const KEPT: usize = 256;
/// Smaller rectangles are trims and single colours.
const SMALLEST: u8 = 14;

/// The pages as pictures, decoded when they are first seen.
pub struct Pictures {
    bank: Option<PageBank>,
    ready: BTreeMap<u16, Option<TextureHandle>>,
    /// How many more this frame may decode.
    left: usize,
}

impl Pictures {
    pub fn open(textures: &Path) -> Self {
        Self { bank: PageBank::open(textures).ok(), ready: BTreeMap::new(), left: 0 }
    }

    /// Start a frame.
    fn renew(&mut self) {
        self.left = PER_FRAME;
        if self.ready.len() > KEPT {
            self.ready.clear();
        }
    }

    /// The picture of a page; `None` when it does not decode, or not yet.
    fn get(&mut self, ui: &Ui, page: u16) -> Option<TextureHandle> {
        if let Some(known) = self.ready.get(&page) {
            return known.clone();
        }
        if self.left == 0 {
            ui.ctx().request_repaint();
            return None;
        }
        self.left -= 1;
        let image = self.bank.as_ref().and_then(|bank| bank.decode_page(page).ok());
        let picture = image.map(|image| {
            let pixels = ColorImage::from_rgba_unmultiplied([image.width as usize, image.height as usize], &image.rgba8);
            ui.ctx().load_texture(format!("page {page}"), pixels, TextureOptions::LINEAR)
        });
        self.ready.insert(page, picture.clone());
        picture
    }
}

/// The textures to choose from, and what they were chosen by.
#[derive(Default)]
pub struct Palette {
    only: Option<Origin>,
    search: String,
    shown: Vec<Tile>,
    /// The filter that `shown` answers.
    by: Option<(Option<Origin>, String)>,
}

/// The textures of the levels that fit the filter. One that is only a part of
/// another is left out.
fn choose(levels: &[LevelTextures], only: Option<Origin>, search: &str) -> Vec<Tile> {
    let fits = |level: &&LevelTextures| only.is_none_or(|only| level.origin == only) && level.name.contains(search);
    let found: BTreeSet<Tile> = levels.iter().filter(fits).flat_map(|level| level.tiles.iter().copied()).collect();
    let mut pages: BTreeMap<u16, Vec<Tile>> = BTreeMap::new();
    for tile in found {
        if (0..2).all(|axis| tile.high[axis] - tile.low[axis] >= SMALLEST) {
            pages.entry(tile.page).or_default().push(tile);
        }
    }
    let inside = |a: &Tile, b: &Tile| a != b && (0..2).all(|axis| a.low[axis] >= b.low[axis] && a.high[axis] <= b.high[axis]);
    pages.into_values().flat_map(|tiles| tiles.iter().filter(|a| !tiles.iter().any(|b| inside(a, b))).copied().collect::<Vec<_>>()).collect()
}

/// Textures in rows as wide as the panel. The result is the one clicked on.
fn grid(ui: &mut Ui, id: &str, height: f32, tiles: &[Tile], chosen: Option<Tile>, pictures: &mut Pictures) -> Option<Tile> {
    const GAP: f32 = 4.0;
    let columns = ((ui.available_width() - 12.0) / (SIDE + GAP)).floor().max(1.0) as usize;
    let mut clicked = None;
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    let area = ScrollArea::vertical().id_salt(id).max_height(height).auto_shrink([false, true]);
    area.show_rows(ui, SIDE, tiles.len().div_ceil(columns), |ui, rows| {
        for row in rows {
            ui.horizontal(|ui| {
                for &tile in tiles.iter().skip(row * columns).take(columns) {
                    let (place, response) = ui.allocate_exact_size(vec2(SIDE, SIDE), Sense::click());
                    ui.painter().rect_filled(place, 2.0, ui.visuals().extreme_bg_color);
                    if let Some(picture) = pictures.get(ui, tile.page) {
                        let part = |corner: [u8; 2], more: f32| pos2((f32::from(corner[0]) + more) / PAGE, (f32::from(corner[1]) + more) / PAGE);
                        Image::new(&picture).uv(Rect::from_min_max(part(tile.low, 0.0), part(tile.high, 1.0))).paint_at(ui, place);
                    }
                    if chosen == Some(tile) {
                        ui.painter().rect_stroke(place, 2.0, Stroke::new(3.0, ACCENT), StrokeKind::Inside);
                    } else if response.hovered() {
                        ui.painter().rect_stroke(place, 2.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
                    }
                    if response.on_hover_text(tile.to_string()).clicked() {
                        clicked = Some(tile);
                    }
                }
            });
        }
    });
    clicked
}

impl Editor {
    pub(super) fn textures(&mut self, ui: &mut Ui) {
        let Some(open) = &self.open else {
            ui.weak("Abre un nivel para ver sus texturas.");
            return;
        };
        self.pictures.renew();
        let own: Vec<Tile> = open.level.facts.tiles.iter().copied().collect();
        // Undo may have changed what the faces show, or taken the texture away.
        if let Some(&face) = self.faces.first() {
            self.texture = open.view.texture_of(face);
        }
        self.texture = self.texture.filter(|tile| own.contains(tile));
        ui.strong(format!("En este nivel ({})", own.len()));
        ui.weak("Haz clic en una pared o en el suelo, o elige una aquí.");
        if let Some(tile) = ui.scope(|ui| grid(ui, "own textures", 170.0, &own, self.texture, &mut self.pictures)).inner {
            self.texture = Some(tile);
            self.faces.clear();
        }
        ui.separator();
        let Some(from) = self.texture else { return };
        ui.strong("Cambiarla por:");
        ui.horizontal(|ui| {
            let one = !self.faces.is_empty();
            ui.add_enabled_ui(one, |ui| ui.radio_value(&mut self.everywhere, false, "Solo aquí"))
                .response
                .on_disabled_hover_text("Haz clic en una pared para cambiar solo esa");
            if ui.radio(self.everywhere || !one, "En todo el nivel").clicked() {
                self.everywhere = true;
            }
        });
        let palette = &mut self.palette;
        ui.add(TextEdit::singleline(&mut palette.search).hint_text("De un nivel, como lair o city9...").desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut palette.only, None, "Todas");
            for origin in [Origin::Released, Origin::Cut, Origin::Demo] {
                ui.selectable_value(&mut palette.only, Some(origin), origin_name(origin));
            }
        });
        let by = (palette.only, palette.search.trim().to_ascii_lowercase());
        if palette.by.as_ref() != Some(&by) {
            palette.shown = choose(&self.level_textures, by.0, &by.1);
            palette.by = Some(by);
        }
        if self.level_textures.is_empty() && self.loading.is_some() {
            // Ask again when they are there.
            palette.by = None;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Leyendo las texturas...");
            });
        }
        let height = ui.available_height();
        let to = ui.scope(|ui| grid(ui, "all textures", height, &self.palette.shown, None, &mut self.pictures)).inner;
        if let Some(to) = to {
            self.put_texture(from, to);
        }
    }

    /// Give the chosen faces, or every face that shows `from`, another texture.
    fn put_texture(&mut self, from: Tile, to: Tile) {
        let faces: Vec<usize> = if self.everywhere { Vec::new() } else { self.faces.iter().copied().collect() };
        self.change(|level| if faces.is_empty() { level.retexture(from, to) } else { level.paint(&faces, to) });
        self.texture = Some(to);
    }
}

#[cfg(test)]
mod tests {
    use super::{LevelTextures, Origin, choose};

    #[test]
    fn textures_are_chosen_by_set_and_level() {
        let level = |name: &str, origin, tiles: &[&str]| LevelTextures {
            name: name.to_string(),
            origin,
            tiles: tiles.iter().map(|tile| tile.parse().expect("a texture")).collect(),
        };
        let levels = [
            level("city9", Origin::Released, &["5:0,0,62,62", "5:0,0,30,62", "5:64,0,66,2"]),
            level("lair1", Origin::Cut, &["1400:0,0,62,62", "5:0,0,62,62"]),
        ];
        let names = |only, search| choose(&levels, only, search).iter().map(ToString::to_string).collect::<Vec<_>>();
        assert_eq!(names(None, ""), ["5:0,0,62,62", "1400:0,0,62,62"], "no parts of others, no specks, no repeats");
        assert_eq!(names(Some(Origin::Released), ""), ["5:0,0,62,62"]);
        assert_eq!(names(None, "lair"), ["5:0,0,62,62", "1400:0,0,62,62"]);
        assert!(names(Some(Origin::Demo), "").is_empty());
    }
}
