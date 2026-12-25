//! Using what stands in the next unit, such as a door on the other side of a
//! doorway that looks at him (`docs/notes/soul-reaver.md`).

use std::sync::Arc;

use super::FrameState;
use crate::engine::live::LiveId;
use crate::engine::perception;
use crate::engine::realm::Plane;
use crate::engine::touch::Struck;
use crate::switch_data::Fixture;

/// A fixture as he finds it, in the coordinates of his unit.
#[derive(Debug, Clone)]
pub struct Found {
    pub id: LiveId,
    /// The unit it is in, when that is not his.
    pub unit: Option<String>,
    pub name: String,
    pub at: [i32; 3],
    pub yaw: i16,
    pub fixture: Arc<Fixture>,
}

/// One that he has used in another unit: which unit, the fixture and its way.
pub type Worked = (String, LiveId, usize);

impl FrameState {
    /// What of this unit he can still use, `shift` away.
    pub fn found_fixtures(&self, shift: [i32; 3]) -> impl Iterator<Item = Found> {
        let unused = |(id, fixture): &(&LiveId, &Arc<Fixture>)| !(fixture.once && self.used_fixtures.contains_key(id));
        self.fixtures.iter().filter(unused).filter_map(move |(&id, fixture)| {
            let object = self.live.get(id).ok()?;
            let at = std::array::from_fn(|axis| object.position[axis] + shift[axis]);
            Some(Found { id, unit: None, name: object.name.clone(), at, yaw: object.rotation[2], fixture: Arc::clone(fixture) })
        })
    }

    /// Tell him what there is in the units around. A weapon has to be taken out
    /// in its own.
    pub fn look_beyond(&mut self, found: Vec<Found>) {
        self.beyond = found;
        self.beyond.retain(|found| found.fixture.weapon.is_none());
    }

    /// What he has used there since the last call.
    pub fn take_worked(&mut self) -> Option<Worked> {
        self.worked_beyond.take()
    }

    /// He has used one of this unit: its marks for the scripts, and its clip.
    pub fn mark_fixture(&mut self, target: LiveId, way: usize) {
        let Some(fixture) = self.fixtures.get(&target) else { return };
        self.struck.extend(fixture.marks(way).map(|mark| (Struck::Object(target), mark)));
        self.used_fixtures.insert(target, 0);
    }

    /// The nearest fixture that he can use here with what he holds, and which of
    /// its ways that is.
    pub(super) fn fixture_in_reach(&self, at: [i32; 3], facing: i64) -> Option<(Found, usize)> {
        let material = self.realm.player_plane() == Plane::Material;
        let holds = self.holds();
        let near = self.found_fixtures([0; 3]).chain(self.beyond.iter().cloned()).filter_map(|found| {
            let fire = &found.fixture;
            let way = fire.way(holds).filter(|_| material || fire.weapon.is_none())?;
            let (distance, local) = perception::relative(at, facing, found.at);
            let [around, up] = fire.cone;
            let within = distance < fire.reach && (fire.below + 1..fire.above).contains(&local[2]);
            (within && perception::in_cone(local, around, up)).then_some((distance, found, way))
        });
        near.min_by_key(|(distance, ..)| *distance).map(|(_, found, way)| (found, way))
    }

    /// He walked from the unit `left` into `entered` while he used something.
    pub(super) fn carry_use(&mut self, left: &str, entered: &str) {
        self.beyond.clear();
        if let Some(used) = &mut self.player_use {
            used.beyond = match used.beyond.take() {
                None => Some(left.to_ascii_lowercase()),
                Some(unit) => Some(unit).filter(|unit| !unit.eq_ignore_ascii_case(entered)),
            };
        }
    }
}
