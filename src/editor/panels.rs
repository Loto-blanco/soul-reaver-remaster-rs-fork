//! The bars and panels around the level. The text is in Spanish, the language
//! of the person who edits with it.

use egui::{Align, Button, Color32, DragValue, Event, Key, KeyboardShortcut, Layout, Modifiers, Panel, Rect, RichText, ScrollArea, TextEdit, Ui};

use super::library::Origin;
use super::{Editor, Leave, Page};

/// The spectral blue of the chosen thing, and the warm one of its facing.
pub(super) const ACCENT: Color32 = Color32::from_rgb(88, 214, 196);
pub(super) const WARM: Color32 = Color32::from_rgb(255, 170, 70);
pub(super) const FAULT: Color32 = Color32::from_rgb(255, 120, 110);

const SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const COPY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::D);
const PLAY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F5);

/// The longest name a new level can have: a link stores it with a number.
const LONGEST_NAME: usize = 8;

const HELP: [(&str, &str); 16] = [
    ("Clic", "elegir un objeto"),
    ("Doble clic en un nivel vecino", "abrirlo sin mover la cámara"),
    ("Arrastrar un objeto", "moverlo por el suelo"),
    ("Mayús + arrastrar", "subirlo o bajarlo"),
    ("Arrastrar el fondo", "mirar alrededor"),
    ("W A S D", "volar; Q baja, E sube, Mayús acelera"),
    ("Rueda", "acercarse o alejarse"),
    ("F", "ir al objeto elegido"),
    ("R / Mayús + R", "girarlo 45 grados"),
    ("Ctrl+D", "duplicarlo"),
    ("Supr", "quitarlo"),
    ("Ctrl+C / Ctrl+V", "en Geometría: copiar y pegar paredes o pasillos, también de otro nivel"),
    ("Mayús + clic", "en Geometría: elegir varias partes; al pegar, poner varias"),
    ("Ctrl+Z / Ctrl+Y", "deshacer / rehacer"),
    ("Ctrl+S", "guardar"),
    ("F5", "guardar y probar el nivel en el juego"),
];

pub(super) fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::New => "Nuevos",
        Origin::Released => "Finales",
        Origin::Cut => "Cortados",
        Origin::Demo => "Demo 1998",
    }
}

impl Editor {
    /// Draw everything. The result is the part of the window the level is in.
    pub fn ui(&mut self, ui: &mut Ui) -> Rect {
        self.refresh();
        self.shortcuts(ui);
        Panel::top("bar").show(ui, |ui| self.bar(ui));
        Panel::bottom("status").show(ui, |ui| self.status(ui));
        Panel::left("levels").default_size(210.0).show(ui, |ui| self.level_list(ui));
        Panel::right("level").default_size(290.0).min_size(250.0).show(ui, |ui| self.inspector(ui));
        let area = egui::CentralPanel::no_frame().show(ui, |ui| self.viewport(ui)).inner;
        self.dialogs(ui);
        if std::mem::take(&mut self.again) || self.loading.is_some() {
            ui.ctx().request_repaint();
        }
        area
    }

    fn shortcuts(&mut self, ui: &Ui) {
        if self.leave.is_some() || self.new_level.is_some() {
            return;
        }
        let ctx = ui.ctx().clone();
        let hit = |shortcut: &KeyboardShortcut| ctx.input_mut(|input| input.consume_shortcut(shortcut));
        if hit(&SAVE) {
            self.save();
        }
        if hit(&PLAY) {
            self.play();
        }
        // A text field has its own undo.
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if hit(&UNDO) {
            self.change(|level| level.undo());
        }
        if hit(&REDO) {
            self.change(|level| level.redo());
        }
        if hit(&COPY) {
            match self.page {
                Page::Level | Page::Add => self.duplicate(),
                Page::Geometry => {
                    if self.copy_faces() {
                        self.paste();
                    }
                }
                Page::Textures | Page::Doors => {}
            }
        }
        if self.page == Page::Geometry {
            let [copy, cut, paste] = ctx.input(|input| {
                let wanted: [fn(&Event) -> bool; 3] =
                    [|event| *event == Event::Copy, |event| *event == Event::Cut, |event| matches!(event, Event::Paste(_))];
                wanted.map(|wanted| input.events.iter().any(wanted))
            });
            if (copy || cut) && self.copy_faces() {
                // Without any text on the clipboard Ctrl+V is not reported.
                ctx.copy_text("Soul Reaver".to_string());
                if cut {
                    self.erase_faces();
                }
            }
            if paste {
                self.paste();
            }
        }
        let key = |modifiers, key| ctx.input_mut(|input| input.consume_key(modifiers, key));
        if key(Modifiers::NONE, Key::Delete) {
            match self.page {
                Page::Geometry => self.erase_faces(),
                Page::Doors => self.remove_door(),
                Page::Textures => {}
                Page::Level | Page::Add => self.remove_selected(),
            }
        }
        if key(Modifiers::NONE, Key::Escape) && !std::mem::take(&mut self.pasting) && self.adding.take().is_none() {
            (self.selected, self.piece, self.door) = (None, None, None);
            self.faces.clear();
        }
        // The chosen object is not what these pages are about.
        if self.page.on_walls() {
            if key(Modifiers::NONE, Key::F) {
                self.look_at_faces();
            }
            if self.page != Page::Geometry {
                return;
            }
            if key(Modifiers::SHIFT, Key::R) {
                self.turn_piece(-1024);
            } else if key(Modifiers::NONE, Key::R) {
                self.turn_piece(1024);
            }
            return;
        }
        if key(Modifiers::NONE, Key::F)
            && let (Some(open), Some(object)) = (&mut self.open, self.selected)
        {
            open.view.look_at(object);
        }
        let turn = if key(Modifiers::SHIFT, Key::R) { -512 } else if key(Modifiers::NONE, Key::R) { 512 } else { 0 };
        if let (Some(object), true) = (self.selected, turn != 0) {
            self.change(|level| {
                let facing = i32::from(level.facts.objects.objects[object].rotation[2]);
                level.turn(object, (facing + turn).rem_euclid(4096) as i16, false)
            });
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let unit = self.open.as_ref().map_or("Sin nivel", |open| open.level.unit.as_str());
            ui.label(RichText::new(&self.title).color(ACCENT).strong());
            ui.label("›");
            ui.heading(unit);
            ui.separator();
            let (undo, redo) = self.open.as_ref().map_or((false, false), |open| (open.level.can_undo(), open.level.can_redo()));
            let opened = self.open.is_some();
            let save = opened && !self.is_saved();
            let button = |ui: &mut Ui, on: bool, text: &str, hint: &str| ui.add_enabled(on, Button::new(text)).on_hover_text(hint).clicked();
            if button(ui, save, "Guardar", "Ctrl+S") {
                self.save();
            }
            if button(ui, undo, "Deshacer", "Ctrl+Z") {
                self.change(|level| level.undo());
            }
            if button(ui, redo, "Rehacer", "Ctrl+Y") {
                self.change(|level| level.redo());
            }
            ui.separator();
            if button(ui, opened, "Probar", "F5: guarda y abre el juego en este nivel") {
                self.play();
            }
            self.sample_note(ui);
            if !self.is_saved() {
                ui.label(RichText::new("Sin guardar").color(WARM));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.toggle_value(&mut self.help, "Ayuda");
                ui.toggle_value(&mut self.names, "Nombres").on_hover_text("Escribe el nombre sobre cada objeto");
                ui.toggle_value(&mut self.follow_floor, "Seguir el suelo")
                    .on_hover_text("Al mover un objeto, sube y baja con el suelo");
                self.nearby_switch(ui);
            });
        });
        ui.add_space(4.0);
    }

    fn status(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (text, fault) = &self.message;
            ui.label(if *fault { RichText::new(text).color(FAULT) } else { RichText::new(text) });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.weak(match (&self.open, self.selected, self.drag.is_some()) {
                    (None, ..) => "",
                    _ if self.adding.is_some() => "Clic en el suelo para colocarlo · Mayús: colocar varios · Esc cancela",
                    _ if self.pasting => "Clic para ponerlo · R gira · Mayús: poner varios · Esc cancela",
                    _ if self.page == Page::Geometry && self.piece.is_some() => "Arrastra para mover · Mayús: subir o bajar · R gira · Supr quita",
                    _ if self.page == Page::Geometry => "Clic en una pared o en el suelo · Mayús: varios · Ctrl+C copia · Supr abre un hueco",
                    _ if self.page == Page::Doors => "Clic en la pared donde va la puerta · Mayús: varias partes",
                    _ if self.page == Page::Textures => "Clic en una pared o en el suelo para elegir su textura",
                    (_, _, true) => "Mayús: subir o bajar",
                    _ if self.nearby.hovered.is_some() => "Es otro nivel: doble clic para abrirlo",
                    (_, Some(_), _) => "Arrastra para mover · R gira · F enfoca · Supr quita",
                    _ => "Clic en un objeto para elegirlo · arrastra el fondo para mirar · W A S D para volar",
                });
            });
        });
    }

    fn level_list(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.heading("Niveles");
        ui.add(TextEdit::singleline(&mut self.search).hint_text("Buscar...").desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.only, None, "Todos");
            for origin in Origin::ALL {
                ui.selectable_value(&mut self.only, Some(origin), origin_name(origin));
            }
        });
        ui.separator();
        self.nearby_list(ui);
        if self.loading.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Leyendo...");
            });
        }
        let wanted = self.search.trim().to_ascii_lowercase();
        let rows: Vec<&super::Entry> = self
            .levels
            .iter()
            .filter(|entry| self.only.is_none_or(|only| entry.origin == only) && entry.name.contains(&wanted))
            .collect();
        if rows.is_empty() && self.loading.is_none() {
            ui.weak("Ningún nivel.");
        }
        let current = self.open.as_ref().map(|open| open.level.unit.as_str());
        let (mut chosen, mut base) = (None, None);
        let height = ui.spacing().interact_size.y;
        ScrollArea::vertical().auto_shrink(false).show_rows(ui, height, rows.len(), |ui, range| {
            for entry in &rows[range] {
                let name = entry.name.trim_start_matches(crate::loose::DEMO_PREFIX);
                let response = ui
                    .horizontal(|ui| {
                        let response = ui.selectable_label(current == Some(&entry.name), name);
                        ui.weak(match entry.origin {
                            Origin::New => "nuevo",
                            Origin::Released => "",
                            Origin::Cut => "cortado",
                            Origin::Demo => "demo",
                        });
                        response
                    })
                    .inner;
                if response.clicked() && current != Some(&entry.name) {
                    chosen = Some(entry.name.clone());
                }
                response.context_menu(|ui| {
                    if ui.button("Crear un nivel nuevo a partir de este...").clicked() {
                        base = Some(entry.name.clone());
                        ui.close();
                    }
                });
            }
        });
        if let Some(unit) = chosen {
            self.ask(Leave::Open(unit));
        }
        if let Some(base) = base {
            self.new_level = Some((base, String::new()));
        }
    }

    fn inspector(&mut self, ui: &mut Ui) {
        ui.set_min_width(ui.available_width());
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (page, name) in [(Page::Level, "Objetos"), (Page::Add, "Añadir"), (Page::Textures, "Texturas"), (Page::Geometry, "Geometría"), (Page::Doors, "Puertas")] {
                if ui.selectable_value(&mut self.page, page, RichText::new(name).size(14.0)).clicked() {
                    (self.adding, self.pasting) = (None, false);
                }
            }
        });
        ui.separator();
        match self.page {
            Page::Level => {}
            Page::Add => return self.palette(ui),
            Page::Textures => return self.textures(ui),
            Page::Geometry => return self.geometry(ui),
            Page::Doors => return self.doors(ui),
        }
        let Some(open) = &self.open else { return };
        match self.selected.and_then(|object| Some((object, open.level.facts.objects.objects.get(object)?.clone()))) {
            None => {
                ui.weak("Ninguno elegido.");
            }
            Some((object, record)) => self.object(ui, object, &record),
        }
        ui.separator();
        self.changes(ui);
        ui.separator();
        self.objects(ui);
    }

    /// The settings of the chosen object.
    fn object(&mut self, ui: &mut Ui, object: usize, record: &crate::level::ObjectRecord) {
        let Some(open) = &self.open else { return };
        let floor = open.view.floor(record.position.map(i32::from));
        ui.horizontal(|ui| {
            ui.label(RichText::new(&record.name).color(ACCENT).size(16.0));
            ui.weak(format!("n.º {object}"));
        });
        let mut position = record.position;
        // Whether it moved, and if that goes on with the last step.
        let mut moved = None;
        ui.horizontal(|ui| {
            for (axis, label) in ["x ", "y ", "z "].into_iter().enumerate() {
                let response = ui.add(DragValue::new(&mut position[axis]).prefix(label).speed(8.0));
                if response.changed() {
                    moved = Some(response.dragged() && !response.drag_started());
                }
            }
        });
        let mut degrees = f32::from(record.rotation[2]).rem_euclid(4096.0) * 360.0 / 4096.0;
        let turned = ui.horizontal(|ui| {
            ui.label("Mira a");
            ui.add(egui::Slider::new(&mut degrees, 0.0..=360.0).suffix("°").fixed_decimals(0))
        }).inner;
        let (mut copy, mut remove) = (false, false);
        ui.horizontal(|ui| {
            let down = ui.add_enabled(floor.is_some(), Button::new("Al suelo")).on_hover_text("Lo apoya en el suelo que tiene debajo");
            if let (true, Some(floor)) = (down.clicked(), floor) {
                position[2] = floor.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
                moved = Some(false);
            }
            copy = ui.button("Duplicar").on_hover_text("Ctrl+D").clicked();
            remove = ui.button("Quitar").on_hover_text("Supr").clicked();
        });
        if floor.is_none() {
            ui.label(RichText::new("No hay suelo debajo.").color(WARM));
        }
        if let Some(joined) = moved {
            self.change(|level| level.place(object, position, joined));
        }
        if turned.changed() {
            let facing = ((degrees * 4096.0 / 360.0).round() as i32).rem_euclid(4096) as i16;
            self.change(|level| level.turn(object, facing, turned.dragged() && !turned.drag_started()));
        }
        if copy {
            self.duplicate();
        }
        if remove {
            self.remove_selected();
        }
    }

    /// Everything that can be placed, from the three sets.
    fn palette(&mut self, ui: &mut Ui) {
        if self.open.is_none() {
            ui.weak("Abre un nivel para añadirle objetos.");
            return;
        }
        ui.add(TextEdit::singleline(&mut self.model_search).hint_text("Buscar...").desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.models_of, None, "Todos");
            for origin in [Origin::Released, Origin::Cut, Origin::Demo] {
                ui.selectable_value(&mut self.models_of, Some(origin), origin_name(origin));
            }
        });
        ui.separator();
        if self.placeable.is_empty() && self.loading.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Leyendo los objetos...");
            });
        }
        let wanted = self.model_search.trim().to_ascii_lowercase();
        let rows: Vec<(&String, &Origin)> = self
            .placeable
            .iter()
            .filter(|(name, origin)| self.models_of.is_none_or(|only| **origin == only) && name.contains(&wanted))
            .collect();
        let height = ui.spacing().interact_size.y;
        ScrollArea::vertical().id_salt("models").auto_shrink(false).show_rows(ui, height, rows.len(), |ui, range| {
            for (name, origin) in &rows[range] {
                ui.horizontal(|ui| {
                    let chosen = self.adding.as_ref() == Some(*name);
                    if ui.selectable_label(chosen, *name).clicked() {
                        self.adding = (!chosen).then(|| name.to_string());
                    }
                    ui.weak(match origin {
                        Origin::Cut => "cortado",
                        Origin::Demo => "demo",
                        Origin::New | Origin::Released => "",
                    });
                });
            }
        });
    }

    /// What was changed in this level, line by line.
    fn changes(&mut self, ui: &mut Ui) {
        let Some(open) = &self.open else { return };
        let changes = open.level.changes();
        let mut dropped = None;
        egui::CollapsingHeader::new(format!("Cambios ({})", changes.len())).id_salt("changes").show(ui, |ui| {
            ScrollArea::vertical().id_salt("change rows").max_height(180.0).show(ui, |ui| {
                for (index, change) in changes.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("×").on_hover_text("Quitar este cambio").clicked() {
                            dropped = Some(index);
                        }
                        ui.monospace(change.to_string());
                    });
                }
            });
        });
        if let Some(index) = dropped {
            self.change(|level| level.drop_change(index));
        }
    }

    fn objects(&mut self, ui: &mut Ui) {
        let Some(open) = &mut self.open else { return };
        let objects = &open.level.facts.objects.objects;
        ui.strong(format!("Objetos ({})", objects.len()));
        let height = ui.spacing().interact_size.y;
        ScrollArea::vertical().id_salt("objects").auto_shrink(false).show_rows(ui, height, objects.len(), |ui, range| {
            for index in range {
                let response = ui
                    .selectable_label(self.selected == Some(index), &objects[index].name)
                    .on_hover_text("Doble clic: ir hasta él");
                if response.clicked() {
                    self.selected = Some(index);
                }
                if response.double_clicked() {
                    open.view.look_at(index);
                }
            }
        });
    }

    fn dialogs(&mut self, ui: &Ui) {
        let ctx = ui.ctx();
        egui::Window::new("Ayuda").open(&mut self.help).collapsible(false).resizable(false).default_pos(ctx.content_rect().center()).pivot(egui::Align2::CENTER_CENTER).show(ctx, |ui| {
            egui::Grid::new("help").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
                for (keys, what) in HELP {
                    ui.label(RichText::new(keys).color(ACCENT));
                    ui.label(what);
                    ui.end_row();
                }
            });
        });
        if let Some(leave) = self.leave.take() {
            let mut keep = true;
            let modal = egui::Modal::new(egui::Id::unique("leave")).show(ctx, |ui| {
                ui.heading("Hay cambios sin guardar");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let [save, discard, cancel] = ["Guardar", "Descartar", "Cancelar"].map(|text| ui.button(text).clicked());
                    keep = !(save || discard || cancel);
                    if discard || (save && self.save()) {
                        self.go(leave.clone());
                    }
                });
            });
            self.leave = (keep && !modal.should_close()).then_some(leave);
        }
        if let Some((base, mut unit)) = self.new_level.take() {
            let mut keep = true;
            let modal = egui::Modal::new(egui::Id::unique("new level")).show(ctx, |ui| {
                ui.heading("Nivel nuevo");
                ui.label(format!("Empieza como una copia de {base}. El original no cambia."));
                let field = ui.add(TextEdit::singleline(&mut unit).hint_text("nombre, como city40").char_limit(LONGEST_NAME));
                if unit.is_empty() {
                    field.request_focus();
                }
                let fault = self.name_fault(&unit);
                ui.label(RichText::new(fault.unwrap_or(" ")).color(WARM));
                ui.horizontal(|ui| {
                    let enter = ui.input(|input| input.key_pressed(Key::Enter));
                    let create = ui.add_enabled(fault.is_none(), Button::new("Crear")).clicked();
                    keep = !ui.button("Cancelar").clicked();
                    if create || (enter && fault.is_none()) {
                        keep = false;
                        self.ask(Leave::New { base: base.clone(), unit: unit.to_ascii_lowercase() });
                    }
                });
            });
            self.new_level = (keep && !modal.should_close()).then_some((base, unit));
        }
    }

    /// Why a new level cannot have this name: the game reads a level's family
    /// and its number from it.
    fn name_fault(&self, unit: &str) -> Option<&'static str> {
        let family = unit.trim_end_matches(|c: char| c.is_ascii_digit());
        if family.is_empty() || family.len() == unit.len() || !family.bytes().all(|byte| byte.is_ascii_alphabetic()) {
            Some("Letras y un número al final.")
        } else if self.levels.iter().any(|entry| entry.name.eq_ignore_ascii_case(unit)) {
            Some("Ya hay un nivel con ese nombre.")
        } else {
            None
        }
    }
}
