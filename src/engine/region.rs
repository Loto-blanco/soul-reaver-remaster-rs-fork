//! The units joined to the player's by doorways, alive together with it
//! (`docs/notes/unit-doorways.md`).
//!
//! Every unit is a [`FrameState`]; only the player's has him. Walking through a
//! doorway makes two units trade places, so each one is found again as it was
//! left: its monsters, its wounds and its doors.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;

use crate::engine::doorway::Doorway;
use crate::engine::frame::{FrameError, FrameState};
use crate::engine::play::{self, RunError};
use crate::engine::scene::SceneAssets;
use crate::engine::world::{World, WorldError};

/// How many doorways away a unit is kept alive and drawn.
const DEPTH: usize = 2;

/// A unit as it lies around the player's, behind one or more doorways.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub name: String,
    /// What to add to its coordinates to get the player's unit's.
    pub shift: [i32; 3],
    /// The doorways on the way, the nearest first, in those coordinates.
    pub doors: Vec<Doorway>,
}

#[derive(Default)]
pub struct Region {
    units: BTreeMap<String, FrameState>,
    places: Vec<Place>,
    /// Units that the doorways name and that do not exist.
    missing: BTreeSet<String>,
}

fn key(name: &str) -> String {
    name.to_ascii_lowercase()
}

impl Region {
    /// The loaded units around the player's. One can have several places.
    pub fn places(&self) -> &[Place] {
        &self.places
    }

    pub fn unit(&self, name: &str) -> Option<&FrameState> {
        self.units.get(name)
    }

    /// Units kept, visited or near, without the player's.
    pub fn count(&self) -> usize {
        self.units.len()
    }

    /// Forget every unit: the player was put somewhere else.
    pub fn clear(&mut self) {
        (self.units, self.places) = (BTreeMap::new(), Vec::new());
    }

    /// Find the places around `main`. Returns the nearest unit that is not
    /// loaded yet and how many doorways away it is.
    fn join(&mut self, main: &FrameState) -> Option<(String, usize)> {
        let mut places: Vec<Place> = Vec::new();
        let mut next = None;
        let mut queue: VecDeque<Option<usize>> = VecDeque::from([None]);
        while let Some(from) = queue.pop_front() {
            let from = from.map(|index| places[index].clone());
            let (world, shift, doors) = match &from {
                None => (main.world(), [0; 3], Vec::new()),
                Some(place) => (self.units[&place.name].world(), place.shift, place.doors.clone()),
            };
            for door in &world.doorways {
                let target = key(&door.target);
                let back = key(&main.world().level.name) == target || doors.iter().any(|door| key(&door.target) == target);
                if back || self.missing.contains(&target) {
                    continue;
                }
                let Some(unit) = self.units.get(&target) else {
                    next.get_or_insert((target, doors.len() + 1));
                    continue;
                };
                let Some(twin) = twin(unit.world(), door) else { continue };
                let here = moved(door, shift);
                let place = Place {
                    name: target,
                    shift: std::array::from_fn(|axis| here.corner[axis] - twin.corner[axis]),
                    doors: doors.iter().cloned().chain([here]).collect(),
                };
                if place.doors.len() < DEPTH {
                    queue.push_back(Some(places.len()));
                }
                places.push(place);
            }
        }
        self.places = places;
        next
    }

    /// Load the nearest unit that is missing, up to `depth` doorways away.
    /// Returns whether there was one, so a window can load one per frame.
    pub fn load_next(
        &mut self,
        main: &mut FrameState,
        assets: &mut SceneAssets,
        bigfile: &Path,
        depth: usize,
    ) -> Result<bool, RunError> {
        let Some((name, _)) = self.join(main).filter(|(_, away)| *away <= depth) else { return Ok(false) };
        match load(main, assets, bigfile, &name)? {
            Some(unit) => {
                self.units.insert(name.clone(), unit);
                self.join(main);
                // One tick puts its objects in place.
                self.tick_unit(main, &name).map_err(RunError::engine)?;
            }
            None => {
                self.missing.insert(name);
            }
        }
        Ok(true)
    }

    /// One tick of every unit around `main`.
    pub fn tick(&mut self, main: &mut FrameState) -> Result<(), FrameError> {
        let names: BTreeSet<String> = self.places.iter().map(|place| place.name.clone()).collect();
        names.iter().try_for_each(|name| self.tick_unit(main, name))
    }

    fn tick_unit(&mut self, main: &mut FrameState, name: &str) -> Result<(), FrameError> {
        let shift = self.places.iter().find(|place| place.name == name).map_or([0; 3], |place| place.shift);
        match self.units.get_mut(name) {
            Some(unit) => unit.tick_beside(main, shift.map(|axis| -axis)),
            None => Ok(()),
        }
    }

    /// Follow the player through `door`. Returns the name of the unit he left,
    /// or `None` when the doorway leads nowhere: then he steps back.
    pub fn cross(
        &mut self,
        main: &mut FrameState,
        assets: &mut SceneAssets,
        bigfile: &Path,
        door: &Doorway,
    ) -> Result<Option<String>, RunError> {
        let target = key(&door.target);
        let unit = match self.units.remove(&target) {
            Some(unit) => Some(unit),
            None => load(main, assets, bigfile, &target)?,
        };
        let there = unit.and_then(|unit| {
            let corner = twin(unit.world(), door)?.corner;
            Some((unit, corner))
        });
        let Some((mut unit, corner)) = there else {
            main.step_back();
            return Ok(None);
        };
        let left = key(&main.world().level.name);
        main.walk_into_unit(&mut unit, std::array::from_fn(|axis| corner[axis] - door.corner[axis]));
        self.units.insert(left.clone(), unit);
        self.join(main);
        Ok(Some(left))
    }
}

/// The other side of `door` in the unit behind it.
fn twin<'a>(world: &'a World, door: &Doorway) -> Option<&'a Doorway> {
    world.doorways.iter().find(|twin| twin.number == door.target_number)
}

fn moved(door: &Doorway, shift: [i32; 3]) -> Doorway {
    let point = |point: [i32; 3]| std::array::from_fn(|axis| point[axis] + shift[axis]);
    Doorway {
        corner: point(door.corner),
        faces: door.faces.iter().map(|face| face.map(point)).collect(),
        ..door.clone()
    }
}

/// Load a unit without the player, with its objects about to appear.
fn load(
    main: &FrameState,
    assets: &mut SceneAssets,
    bigfile: &Path,
    name: &str,
) -> Result<Option<FrameState>, RunError> {
    let world = match World::load_with(bigfile, name, main.world().level.experience.clone()) {
        Ok(world) => world,
        Err(WorldError::UnitNotFound { .. }) => return Ok(None),
        Err(error) => return Err(RunError::World(error)),
    };
    let mut unit = FrameState::without_player(world);
    unit.set_npc_motion(main.npc_motion());
    unit.set_interactions_enabled(main.interactions_enabled());
    play::boot_world(&mut unit, bigfile)?;
    if unit.interactions_enabled() {
        let base = assets.interaction_collision(unit.world());
        unit.install_interaction_base(base);
    }
    Ok(Some(unit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::world::LevelData;

    /// A unit whose doorways are `(number, target, its number, corner)`.
    fn unit(name: &str, doors: &[(i32, &str, i32, [i32; 3])]) -> FrameState {
        let doorways = doors.iter().map(|&(number, target, target_number, corner)| Doorway {
            target: target.into(),
            target_number,
            number,
            corner,
            ..Doorway::default()
        });
        FrameState::without_player(World {
            level: LevelData { name: name.into(), ..LevelData::default() },
            doorways: doorways.collect(),
            ..World::default()
        })
    }

    #[test]
    fn the_units_around_lie_where_their_doorways_meet() {
        let main = unit("A", &[(1, "b", 7, [100, 0, 0]), (2, "gone", 1, [0; 3])]);
        let mut region = Region::default();
        assert_eq!(region.join(&main), Some(("b".into(), 1)));
        let b = unit("b", &[(7, "a", 1, [-50, 0, 0]), (8, "c", 3, [-50, 400, 0])]);
        region.units.insert("b".into(), b);
        region.missing.insert("gone".into());
        assert_eq!(region.join(&main), Some(("c".into(), 2)), "not back to a");
        region.units.insert("c".into(), unit("c", &[(3, "b", 8, [0; 3]), (4, "d", 1, [9; 3])]));
        assert_eq!(region.join(&main), None, "d is three doorways away");
        let found: Vec<_> =
            region.places().iter().map(|place| (place.name.as_str(), place.shift, place.doors.len())).collect();
        assert_eq!(found, [("b", [150, 0, 0], 1), ("c", [100, 400, 0], 2)]);
        assert_eq!(region.places()[1].doors[1].corner, [100, 400, 0], "the second doorway, seen from a");
    }
}
