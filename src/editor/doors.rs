//! Doors to other levels. A door has two halves, one in each level: the panel
//! shows which are missing and leads from one to the other.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Button, DragValue, RichText, ScrollArea, TextEdit, Ui};

use super::library::Origin;
use super::panels::{ACCENT, FAULT, WARM};
use super::{Editor, Leave, pick};
use crate::engine::doorway::Doorway;
use crate::level;
use crate::level_edit::{self, Change, Experience, Opening};

const HOW: &str = "1. Haz clic en la pared donde va la puerta. Con Mayús eliges varias partes. Si el pasillo acaba abierto, haz clic en el último trozo de suelo mirando hacia fuera.
2. Escribe a qué nivel lleva y pulsa «Crear puerta».
3. Pulsa «Poner el otro lado»: se abre ese nivel, mirando hacia donde se entra.
4. Haz clic en la pared por la que se entra y pulsa «Poner aquí».";

/// The walls of the two halves may differ from opposite by this: 11 degrees.
const ASKEW: i32 = 128;
/// How high a door is that stands on the edge of a floor.
const HEADROOM: i16 = 960;
/// How many levels the list offers at once.
const OFFERED: usize = 40;

/// What a level says about its doors.
#[derive(Debug, Clone, Default)]
pub(super) struct Side {
    id: i32,
    pub(super) doors: Vec<Doorway>,
    /// The connection numbers that are taken.
    numbers: BTreeSet<i32>,
}

impl Side {
    pub(super) fn read(bytes: &[u8]) -> Option<Self> {
        let (_, objects, _, _, doors) = level::unit_world(bytes).ok()?;
        let links = level::parse_pcm_bytes(bytes).ok()?.link_table;
        let numbers = links.iter().map(|link| link.prelude[1]).chain(doors.iter().map(|door| door.number)).collect();
        Some(Self { id: objects.unit_id?.into(), doors, numbers })
    }

    /// The lowest number that is free here and that no door of `other` counts on.
    fn free_number(&self, other: &Side, name: &str) -> i32 {
        let promised = |number: i32| other.doors.iter().any(|door| door.target == name && door.target_number == number);
        (1..).find(|number| !self.numbers.contains(number) && !promised(*number)).unwrap_or(1)
    }
}

/// The half that is still to be made, and where it belongs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Half {
    /// The level it is made in, and its number there.
    unit: String,
    own: i32,
    /// The level it leads to, the number there and that level's id.
    target: String,
    number: u32,
    id: i32,
    /// Its size and facing.
    opening: Opening,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    /// The other level has no such door.
    Half,
    NoLevel,
    /// A warp gate, which is not a door.
    Gate,
}

/// Where a level is looked at from.
#[derive(Debug, Clone, Copy)]
struct Eye {
    at: [f32; 3],
    /// The way out, for a door without a wall.
    facing: i16,
}

/// The way out and the size of a door: from its faces, from the wall it goes
/// in, or from the floor whose far edge it stands on.
fn opening_of(faces: &[[[f32; 3]; 3]], eye: Option<Eye>) -> Result<Opening, &'static str> {
    let size = |face: &[[f32; 3]; 3]| pick::area(*face);
    let Some(widest) = faces.iter().max_by(|a, b| size(a).total_cmp(&size(b))) else { return Err("Elige primero una pared.") };
    let mut normal = pick::normal(*widest);
    let floor = normal[2].abs() > 0.5;
    // 0 looks to -y and a quarter turn to +x.
    let angle = match eye {
        Some(eye) if floor && widest[0][2] < eye.at[2] => f32::from(eye.facing) * std::f32::consts::TAU / 4096.0,
        _ if floor => return Err("Eso es un techo: elige una pared o el suelo."),
        _ => {
            // The front of a door's own faces is inside.
            let outward = eye.is_some_and(|eye| pick::dot(normal, std::array::from_fn(|axis| widest[0][axis] - eye.at[axis])) > 0.0);
            if !outward {
                normal = normal.map(|value| -value);
            }
            normal[0].atan2(-normal[1])
        }
    };
    let facing = (angle * 4096.0 / std::f32::consts::TAU).round() as i32;
    let (sin, cos) = angle.sin_cos();
    let corners = || faces.iter().flatten();
    let span = |measure: &dyn Fn(&[f32; 3]) -> f32| {
        let values = corners().map(measure);
        values.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), value| (low.min(value), high.max(value)))
    };
    let (left, right) = span(&|[x, y, _]| x * cos + y * sin);
    let depth = |[x, y, _]: &[f32; 3]| x * sin - y * cos;
    let (near, far) = span(&depth);
    let (mut low, high) = span(&|corner| corner[2]);
    let (along, mut out, mut height) = ((left + right) / 2.0, (near + far) / 2.0, high - low);
    if floor {
        // A slope ends at the height of its far edge.
        let edge = corners().filter(|corner| far - depth(corner) < 1.0).map(|corner| corner[2]);
        (low, out, height) = (edge.fold(high, f32::min), far, HEADROOM.into());
    }
    let short = |value: f32| value.round() as i16;
    Ok(Opening {
        position: [short(along * cos + out * sin), short(along * sin - out * cos), short(low)],
        facing: facing.rem_euclid(4096) as i16,
        width: short(right - left).max(1),
        height: short(height).max(1),
    })
}

fn shape(door: &Doorway) -> Vec<[[f32; 3]; 3]> {
    door.faces.iter().map(|face| face.map(|corner| corner.map(|value| value as f32))).collect()
}

impl Editor {
    /// Read this level's doors again. The levels behind them are read once.
    pub(super) fn read_doors(&mut self) {
        let Some(open) = &self.open else { return };
        self.side = Side::read(&open.level.bytes).unwrap_or_default();
        for door in self.side.doors.clone() {
            self.other_side(&door.target);
        }
    }

    /// What another level says about its doors, as it was saved.
    fn other_side(&mut self, unit: &str) -> Option<&Side> {
        if !self.other_sides.contains_key(unit) {
            let experience = Experience::load(&self.options.folder).ok();
            let source = level_edit::resolve(&self.options.dat, unit, experience.as_ref());
            let side = source.and_then(|source| Side::read(&source.bytes(&self.options.dat).ok()?));
            self.other_sides.insert(unit.to_string(), side);
        }
        self.other_sides.get(unit)?.as_ref()
    }

    fn door_state(&self, door: &Doorway) -> State {
        match self.other_sides.get(&door.target) {
            _ if door.target.starts_with("warpg") => State::Gate,
            Some(Some(side)) if side.doors.iter().any(|twin| twin.number == door.target_number) => State::Open,
            Some(Some(_)) => State::Half,
            _ => State::NoLevel,
        }
    }

    /// The change that made a door, when it was made here.
    fn door_change(&self, door: &Doorway) -> Option<usize> {
        let changes = self.open.as_ref()?.level.changes();
        changes.iter().rposition(|change| matches!(change, Change::Door { target, own, .. } | Change::Exit { target, own, .. } if *own == door.number && target.eq_ignore_ascii_case(&door.target)))
    }

    /// Every door with its outline and whether it is the chosen one.
    pub(super) fn door_marks(&self) -> Vec<(String, Vec<[[f32; 3]; 3]>, bool)> {
        let doors = self.side.doors.iter();
        doors.map(|door| (door.target.clone(), shape(door), self.door == Some(door.number))).collect()
    }

    /// The door for the chosen wall.
    fn wanted_opening(&self) -> Result<Opening, &'static str> {
        let Some(open) = &self.open else { return Err("Abre un nivel.") };
        // A quarter turn is near enough to what the user means by looking out.
        let ahead = open.view.looking().map_or(0, |facing| (i32::from(facing) + 512) / 1024 % 4 * 1024) as i16;
        let facing = self.half.as_ref().map_or(ahead, |half| half.opening.facing);
        opening_of(&open.view.outline(&self.faces), Some(Eye { at: open.view.eye(), facing }))
    }

    /// Whether the chosen faces are a wall, which can have a gap.
    fn on_wall(&self) -> bool {
        self.open.as_ref().is_some_and(|open| {
            open.view.outline(&self.faces).into_iter().all(|face| pick::normal(face)[2].abs() <= 0.5)
        })
    }

    fn make_door(&mut self, target: &str) -> Result<(), String> {
        let opening = self.wanted_opening()?;
        let Some(name) = self.open.as_ref().map(|open| open.level.unit.to_ascii_lowercase()) else { return Ok(()) };
        let Some(other) = self.other_side(target).cloned() else { return Err(format!("No se puede leer el nivel {target}.")) };
        let own = self.side.free_number(&other, &name);
        let number = other.free_number(&self.side, target);
        self.put_door(target, number as u32, own, other.id, opening)
    }

    fn put_door(&mut self, target: &str, number: u32, own: i32, id: i32, opening: Opening) -> Result<(), String> {
        let gap = if self.door_gap && self.on_wall() { self.faces.clone() } else { BTreeSet::new() };
        let Some(open) = &mut self.open else { return Ok(()) };
        open.level.add_door(Change::Door { target: target.to_string(), number, own, id, opening }, &gap)?;
        self.faces.clear();
        self.door = Some(own);
        Ok(())
    }

    /// Make the missing half on the chosen wall.
    fn finish_door(&mut self, half: &Half) -> Result<(), String> {
        let wall = self.wanted_opening()?;
        let askew = (i32::from(wall.facing) - i32::from(half.opening.facing) + 2048).rem_euclid(4096) - 2048;
        if askew.abs() > ASKEW {
            return Err("Esa pared mira hacia otro lado. Los niveles no giran al cruzar: pulsa «Mirar hacia allí» y elige una de enfrente.".to_string());
        }
        let opening = Opening { position: wall.position, ..half.opening };
        self.put_door(&half.target, half.number, half.own, half.id, opening)?;
        self.half = None;
        Ok(())
    }

    /// Go to the level behind a door, to make the half that is missing there or
    /// to look at the one that is.
    fn follow_door(&mut self, door: &Doorway, missing: bool) -> Result<(), String> {
        let Some(open) = &self.open else { return Ok(()) };
        if missing {
            let here = opening_of(&shape(door), None).map_err(|_| "Esa puerta no tiene abertura.".to_string())?;
            let facing = (i32::from(here.facing) + 2048).rem_euclid(4096) as i16;
            self.half = Some(Half {
                unit: door.target.clone(),
                own: door.target_number,
                target: open.level.unit.to_ascii_lowercase(),
                number: u32::try_from(door.number).map_err(|_| "Esa puerta no tiene un número válido.".to_string())?,
                id: self.side.id,
                opening: Opening { facing, ..here },
            });
        }
        self.arrive = (!missing).then_some(door.target_number);
        self.ask(Leave::Open(door.target.clone()));
        Ok(())
    }

    /// A level was opened: is it the one a door led to?
    pub(super) fn arrive(&mut self) {
        self.other_sides.clear();
        self.door = None;
        self.read_doors();
        let unit = self.open.as_ref().map(|open| open.level.unit.to_ascii_lowercase());
        self.half = self.half.take().filter(|half| Some(&half.unit) == unit.as_ref());
        if let Some(number) = self.arrive.take()
            && self.side.doors.iter().any(|door| door.number == number)
        {
            self.choose_door(number);
        }
        self.look_for_half();
    }

    /// Look the way that the missing half has to face.
    fn look_for_half(&mut self) {
        if let (Some(open), Some(half)) = (&mut self.open, &self.half) {
            open.view.look_towards(half.opening.facing);
        }
    }

    fn choose_door(&mut self, number: i32) {
        self.door = Some(number);
        self.faces.clear();
        let faces = self.side.doors.iter().find(|door| door.number == number).map(shape).unwrap_or_default();
        if let Some(open) = &mut self.open {
            open.view.look_at_corners(faces.as_flattened());
        }
    }

    pub(super) fn remove_door(&mut self) {
        let door = self.door.and_then(|number| self.side.doors.iter().find(|door| door.number == number)).cloned();
        match door.and_then(|door| self.door_change(&door)) {
            Some(change) => {
                self.door = None;
                self.change(|level| level.drop_change(change));
            }
            None if self.door.is_some() => self.report(Err("Esa puerta es del nivel original: no se puede quitar.".to_string()), ""),
            None => {}
        }
    }

    pub(super) fn doors(&mut self, ui: &mut Ui) {
        if self.open.is_none() {
            ui.weak("Abre un nivel para ver sus puertas.");
            return;
        }
        // It waits while the question about unsaved changes is open.
        let here = |half: &Half| self.open.as_ref().is_some_and(|open| open.level.unit.eq_ignore_ascii_case(&half.unit));
        if let Some(half) = self.half.clone().filter(here) {
            self.missing_half(ui, &half);
            ui.separator();
        } else if self.door.is_none() {
            self.new_door(ui);
            ui.separator();
        }
        self.door_list(ui);
    }

    fn missing_half(&mut self, ui: &mut Ui, half: &Half) {
        ui.label(RichText::new(format!("Falta el otro lado de la puerta de {}", half.target)).color(WARM).size(15.0));
        ui.label(format!("Haz clic en la pared por la que se entra desde {}, o en el suelo donde acaba el pasillo.", half.target));
        let wall = self.wanted_opening();
        ui.add_enabled(self.faces.is_empty() || self.on_wall(), egui::Checkbox::new(&mut self.door_gap, "Abrir el hueco en la pared"));
        let (mut put, mut look, mut later) = (false, false, false);
        ui.horizontal(|ui| {
            put = ui.add_enabled(wall.is_ok(), Button::new("Poner aquí")).clicked();
            look = ui.button("Mirar hacia allí").on_hover_text("La pared tiene que estar de frente").clicked();
            later = ui.button("Más tarde").clicked();
        });
        if let (Err(fault), false) = (&wall, self.faces.is_empty()) {
            ui.label(RichText::new(*fault).color(WARM));
        }
        if put {
            let outcome = self.finish_door(half);
            self.report(outcome, "La puerta está completa. Guarda para usarla.");
        }
        if look {
            self.look_for_half();
        }
        if later {
            self.half = None;
        }
    }

    fn new_door(&mut self, ui: &mut Ui) {
        if self.faces.is_empty() {
            egui::CollapsingHeader::new("Cómo hacer una puerta").default_open(true).show(ui, |ui| {
                ui.label(HOW);
            });
            return;
        }
        ui.label(RichText::new("Puerta nueva").color(ACCENT).size(16.0));
        let wall = match self.wanted_opening() {
            Ok(wall) => wall,
            Err(fault) => {
                ui.label(RichText::new(fault).color(WARM));
                return;
            }
        };
        ui.weak(format!("{} de ancho y {} de alto", wall.width, wall.height));
        if self.on_wall() {
            ui.checkbox(&mut self.door_gap, "Abrir el hueco en la pared");
        } else {
            ui.weak("En el borde del suelo, hacia donde miras.");
        }
        ui.add(TextEdit::singleline(&mut self.door_to).hint_text("¿A qué nivel lleva?").desired_width(f32::INFINITY));
        let wanted = self.door_to.trim().to_ascii_lowercase();
        let own = self.open.as_ref().map(|open| open.level.unit.to_ascii_lowercase()).unwrap_or_default();
        // The demo is only a source: nobody can go there.
        let fits = |entry: &&super::Entry| entry.origin != Origin::Demo && entry.name != own;
        let known = self.levels.iter().filter(fits).any(|entry| entry.name == wanted);
        if !wanted.is_empty() && !known {
            let offered: Vec<String> =
                self.levels.iter().filter(fits).filter(|entry| entry.name.contains(&wanted)).take(OFFERED).map(|entry| entry.name.clone()).collect();
            if offered.is_empty() {
                ui.weak("No hay ningún nivel con ese nombre.");
            }
            ui.horizontal_wrapped(|ui| {
                for name in offered {
                    if ui.small_button(&name).clicked() {
                        self.door_to = name;
                    }
                }
            });
        }
        if ui.add_enabled(known, Button::new("Crear puerta")).clicked() {
            let outcome = self.make_door(&wanted);
            self.report(outcome, &format!("Puerta creada. Falta el otro lado, en {wanted}."));
        }
    }

    fn door_list(&mut self, ui: &mut Ui) {
        let rows: Vec<(Doorway, State, Option<usize>)> =
            self.side.doors.iter().map(|door| (door.clone(), self.door_state(door), self.door_change(door))).collect();
        ui.strong(format!("Puertas ({})", rows.len()));
        ScrollArea::vertical().id_salt("doors").auto_shrink(false).show(ui, |ui| {
            for (door, state, change) in rows {
                let chosen = self.door == Some(door.number);
                ui.horizontal(|ui| {
                    if ui.selectable_label(chosen, &door.target).on_hover_text(format!("Su número aquí: {}", door.number)).clicked() {
                        self.choose_door(door.number);
                    }
                    ui.label(match state {
                        State::Open => RichText::new(if change.is_some() { "abierta · nueva" } else { "abierta" }).weak(),
                        State::Half => RichText::new("falta el otro lado").color(WARM),
                        State::NoLevel => RichText::new("ese nivel no existe").color(FAULT),
                        State::Gate => RichText::new("puerta de teletransporte").weak(),
                    });
                });
                if chosen {
                    self.door_settings(ui, &door, state, change);
                }
            }
        });
    }

    fn door_settings(&mut self, ui: &mut Ui, door: &Doorway, state: State, change: Option<usize>) {
        let placed = change.and_then(|change| match self.open.as_ref()?.level.changes().get(change)? {
            Change::Door { opening, .. } => Some((change, *opening)),
            _ => None,
        });
        if let Some((change, mut opening)) = placed {
            let mut changed = None;
            ui.horizontal(|ui| {
                for (axis, label) in ["x ", "y ", "z "].into_iter().enumerate() {
                    let response = ui.add(DragValue::new(&mut opening.position[axis]).prefix(label).speed(8.0));
                    if response.changed() {
                        changed = Some(response.dragged() && !response.drag_started());
                    }
                }
            });
            if let Some(joined) = changed {
                self.change(|level| level.place_door(change, opening.position, joined));
            }
        }
        let (mut go, mut remove) = (false, false);
        ui.horizontal(|ui| {
            go = match state {
                State::Open => ui.button("Ir al otro lado").clicked(),
                State::Half => ui.button("Poner el otro lado").clicked(),
                State::NoLevel | State::Gate => false,
            };
            remove = change.is_some() && ui.button("Quitar").on_hover_text("Supr").clicked();
        });
        if go {
            let outcome = self.follow_door(door, state == State::Half);
            if outcome.is_err() {
                self.report(outcome, "");
            }
        }
        if remove {
            self.remove_door();
        }
    }
}

pub(super) type OtherSides = BTreeMap<String, Option<Side>>;

#[cfg(test)]
mod tests {
    use super::{Doorway, Eye, Side, opening_of};

    /// A wall from x 0 to 200 at y 100, 300 high.
    const WALL: [[[f32; 3]; 3]; 2] = [
        [[0.0, 100.0, 10.0], [200.0, 100.0, 10.0], [200.0, 100.0, 310.0]],
        [[0.0, 100.0, 10.0], [200.0, 100.0, 310.0], [0.0, 100.0, 310.0]],
    ];

    #[test]
    fn a_wall_gives_a_door_that_leads_away() {
        let door = opening_of(&WALL, Some(Eye { at: [100.0, 0.0, 50.0], facing: 0 })).expect("a wall");
        assert_eq!((door.position, door.facing, door.width, door.height), ([100, 100, 10], 2048, 200, 300), "towards +y");
        let door = opening_of(&WALL, Some(Eye { at: [100.0, 900.0, 50.0], facing: 0 })).expect("a wall");
        assert_eq!((door.position, door.facing), ([100, 100, 10], 0), "from the other side");
        // A slope that goes up to 40 at x 200.
        let floor = [
            [[0.0, 0.0, 0.0], [200.0, 0.0, 40.0], [200.0, 100.0, 40.0]],
            [[0.0, 0.0, 0.0], [200.0, 100.0, 40.0], [0.0, 100.0, 0.0]],
        ];
        let door = opening_of(&floor, Some(Eye { at: [0.0, 50.0, 300.0], facing: 1024 })).expect("its far edge");
        assert_eq!((door.position, door.facing, door.width, door.height), ([200, 50, 40], 1024, 100, super::HEADROOM));
        assert!(opening_of(&floor, Some(Eye { at: [0.0, 0.0, -300.0], facing: 0 })).is_err(), "a ceiling");
        assert!(opening_of(&[], None).is_err());
    }

    #[test]
    fn a_door_reads_back_from_its_faces() {
        for facing in [0, 700, 1024, 2048, 3500] {
            let opening = super::Opening { position: [500, -300, 20], facing, width: 640, height: 900 };
            let faces = opening.triangles().expect("fits").map(|face| face.map(|corner| corner.map(f32::from)));
            let back = opening_of(&faces, None).expect("a wall");
            let near = |a: i16, b: i16| (a - b).abs() <= 2;
            assert!(near(back.facing, facing) && near(back.width, 640) && back.height == 900, "{back:?}");
            assert!(near(back.position[0], 500) && near(back.position[1], -300) && back.position[2] == 20, "{back:?}");
        }
    }

    #[test]
    fn a_new_number_is_free_on_both_sides() {
        let here = Side { numbers: [1, 2].into(), ..Side::default() };
        let door = Doorway { target: "here".to_string(), target_number: 3, ..Doorway::default() };
        let other = Side { doors: vec![door], ..Side::default() };
        assert_eq!(here.free_number(&Side::default(), "here"), 3);
        assert_eq!(here.free_number(&other, "here"), 4, "the other level waits for number 3");
    }
}
