//! Flames, smoke and sparks: the particles that objects throw
//! (`docs/notes/particles.md`).
//!
//! Only the picture has them. The simulation never sees them, so their chance
//! does not touch its determinism.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use crate::engine::frame::FrameState;
use crate::engine::live::LiveId;
use crate::engine::next_rooms::ScreenPart;
use crate::engine::realm;
use crate::engine::scene::{ActorPose, SceneAssets, Sprite};
use crate::object;

/// The object that holds the table of emitters and the shared sprites.
const COMMON: &str = "particle";
/// The object header: its models, its data and its list of effects.
const MODELS: usize = 0x0C;
const DATA: usize = 0x1C;
const EFFECTS: usize = 0x36;
/// One entry of the emitter table.
const RECORD: usize = 0x30;
/// Effect types: a torch and an emitter of the table.
const TORCH: u8 = 1;
const TABLE: u8 = 5;
/// 1.0 of a scale or a blend.
const ONE: i32 = 0x1000;
/// The type of a clip's event that starts an effect.
const CLIP_EFFECT: u8 = 1;
/// The original has this many particles. The oldest one makes room.
const POOL: usize = 0x1000;
/// A unit that was out of sight this many frames starts afresh, with as many
/// frames already done.
const STALE: u64 = 32;
/// A torch that moves this far in a frame loses some of its flame.
const SWUNG: i32 = 0x29;

/// Where a particle comes from and whether it goes along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Around a bone; the particle is then free.
    Free,
    /// Around a bone, whose moves it repeats.
    Bone,
    /// The same, for a torch: it lags and a swing makes it smaller.
    Torch,
    /// Anywhere between the bone and this other one.
    Towards(usize),
}

/// A square of a texture page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    page: u16,
    uv: [u8; 4],
    /// It adds a quarter of its light.
    faint: bool,
}

/// One emitter: what it throws and how often.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emitter {
    look: Look,
    source: Source,
    bone: usize,
    size: i32,
    spread: i32,
    offset: [i32; 3],
    speed: [i32; 3],
    /// The speed is not shared out by chance.
    exact: bool,
    gain: [i32; 3],
    colours: [[u8; 3]; 2],
    /// Red and blue change places in the spectral realm.
    swaps: bool,
    life: i32,
    /// How many frames it works, if it ever ends.
    lasts: Option<i32>,
    /// Particles a frame; below 0, one every so many frames on average.
    count: i32,
    wave: u8,
    scale: i32,
    shrink: i32,
}

fn half(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from(i16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?)))
}

fn word(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// Sprite `index` of a model: the pictures that follow the one of its second
/// face, in the same 16-byte records.
fn look(data: &[u8], model: usize, index: usize) -> Option<Look> {
    let model = word(data, word(data, MODELS)? + 4 * model)?;
    if word(data, model + 0x10)? < 2 {
        return None;
    }
    let at = word(data, word(data, model + 0x14)? + 12 + 8)? + (index + 1) * 16;
    let record = data.get(at..at + 16)?;
    let (u, v) = ([record[0], record[4], record[8]], [record[1], record[5], record[9]]);
    let [low, high] = [|side: [u8; 3]| side[0].min(side[1]).min(side[2]), |side: [u8; 3]| side[0].max(side[1]).max(side[2])];
    Some(Look {
        page: u16::from_le_bytes([record[2], record[3]]) & object::TEXTURE_PAGE_MASK,
        uv: [low(u), low(v), high(u), high(v)],
        faint: record[6] & 0x40 != 0,
    })
}

/// Entry `index` of the table. An object names another bone or time than the
/// entry with a value that is not 0.
/// With `asked`, also one that does not work from the start.
fn entry(data: &[u8], common: &[u8], [_, index, bone, lasts]: [u8; 4], asked: bool) -> Option<Emitter> {
    let at = word(common, word(common, DATA)?)? + usize::from(index) * RECORD;
    let record = common.get(at..at + RECORD)?;
    let signed = |at: usize| i32::from(record[at] as i8);
    let half = |at: usize| half(record, at).unwrap_or_default();
    // One that waits to be asked, hangs from another object or has no sprite.
    if record[0x02] == 0 && !asked || record[0x1F] != 0 || record[0x1B] == 0xFF {
        return None;
    }
    let source = match record[0x03] {
        0 => Source::Free,
        1 => Source::Bone,
        2 => Source::Towards(usize::from(record[0x07])),
        _ => return None,
    };
    let lasts = if lasts == 0 { half(0x1C) } else { i32::from(lasts) };
    Some(Emitter {
        look: look(if record[0x13] == 0 { common } else { data }, usize::from(record[0x17]), usize::from(record[0x1B]))?,
        source,
        bone: usize::from(if bone == 0 { record[0x06] } else { bone }),
        size: half(0x00),
        spread: half(0x04),
        offset: [0x28, 0x2A, 0x2C].map(half),
        speed: [0x08, 0x0A, 0x0C].map(half),
        exact: record[0x0F] != 0,
        gain: [0x10, 0x11, 0x12].map(signed),
        colours: [0x14, 0x18].map(|at| [record[at], record[at + 1], record[at + 2]]),
        swaps: record[0x0E] == 1,
        life: i32::from(record[0x1E]).max(1),
        lasts: (lasts > 0).then_some(lasts),
        count: signed(0x24),
        wave: record[0x25],
        scale: half(0x2E),
        shrink: half(0x26),
    })
}

/// The flame of a torch, its core and its sparks.
fn torch(data: &[u8], common: &[u8], bone: u8) -> Option<[Emitter; 3]> {
    let flame = |index, spread, count, speed| {
        Some(Emitter {
            look: look(data, 1, index)?,
            source: Source::Torch,
            bone: usize::from(bone),
            size: 0x30,
            spread,
            offset: [0; 3],
            speed,
            exact: false,
            gain: [0, 0, 1],
            colours: [[0xF0, 0x40, 0], [0; 3]],
            swaps: true,
            life: 0x10,
            lasts: None,
            count,
            wave: 0,
            scale: ONE,
            shrink: 100,
        })
    };
    let core = flame(1, 8, -1, [0x18, 0x10, 0x10])?;
    let sparks = Emitter {
        look: look(common, 0, 1)?,
        source: Source::Free,
        size: 10,
        spread: 0x14,
        speed: [0x80; 3],
        colours: [[0xE4, 0x93, 0], [0; 3]],
        life: 0xF,
        count: 1,
        shrink: 0,
        ..core.clone()
    };
    Some([flame(0, 0x10, -5, [0x30, 0x20, 0x38])?, core, sparks])
}

/// What an object throws from the start, out of its list of effects.
pub fn emitters(data: &[u8], common: &[u8]) -> Vec<Emitter> {
    let count = half(data, EFFECTS).unwrap_or_default().max(0) as usize;
    (0..count).filter_map(|index| listed(data, index)).flat_map(|effect| emitters_of(data, common, effect, false)).collect()
}

/// Effect `index` of an object's list.
fn listed(data: &[u8], index: usize) -> Option<[u8; 4]> {
    let at = word(data, EFFECTS + 2).filter(|_| (index as i32) < half(data, EFFECTS).unwrap_or_default())? + 4 * index;
    data.get(at..at + 4)?.try_into().ok()
}

/// The emitters of one effect: its type and three arguments.
fn emitters_of(data: &[u8], common: &[u8], effect: [u8; 4], asked: bool) -> Vec<Emitter> {
    match effect {
        [TORCH, bone, ..] => torch(data, common, bone).map(Vec::from).unwrap_or_default(),
        [TABLE, ..] => entry(data, common, effect, asked).into_iter().collect(),
        _ => Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Particle {
    at: [i32; 3],
    was: [i32; 3],
    speed: [i32; 3],
    gain: [i32; 3],
    /// The bone whose moves it repeats, and whether it burns on a torch.
    rides: Option<(LiveId, usize, bool)>,
    look: Look,
    size: i32,
    scale: i32,
    shrink: i32,
    colours: [[u8; 3]; 2],
    fade: i32,
    fades: i32,
    life: i32,
}

impl Particle {
    /// One frame; `false` once it is gone. `moved` is how far its bone went.
    fn step(&mut self, moved: Option<[i32; 3]>) -> bool {
        self.was = self.at;
        if let (Some((_, _, torch)), Some(mut moved)) = (self.rides, moved) {
            if torch {
                moved = moved.map(|way| way * 0x6E / 0x80);
                let far: i32 = moved.iter().map(|way| way.abs()).sum();
                self.gain[2] = i32::from(far < SWUNG);
                if far >= SWUNG {
                    self.scale = (self.scale - far * 3 / 2).max(0);
                }
            }
            self.at = [0, 1, 2].map(|axis| self.at[axis] + moved[axis]);
        }
        self.life -= 1;
        self.fade = (self.fade + self.fades).clamp(0, ONE);
        self.scale -= self.shrink;
        self.speed = [0, 1, 2].map(|axis| self.speed[axis] + self.gain[axis]);
        self.at = [0, 1, 2].map(|axis| self.at[axis] + self.speed[axis]);
        self.life > 0 && self.scale > 0
    }

    fn colour(&self) -> [u8; 3] {
        [0, 1, 2].map(|part| {
            let colour = blend(self.colours[0][part], self.colours[1][part], self.fade);
            if self.look.faint { colour / 4 } else { colour }
        })
    }
}

fn blend(from: u8, to: u8, weight: i32) -> u8 {
    ((i32::from(from) * (ONE - weight) + i32::from(to) * weight) >> 12) as u8
}

/// What burns in one unit.
#[derive(Debug, Default)]
struct Burning {
    frame: u64,
    /// Where the bones of each object were, and how long it has burned.
    sources: HashMap<LiveId, (Vec<[i32; 3]>, i32)>,
    particles: Vec<Particle>,
    /// What a clip or a script started, and how long ago.
    started: Vec<(LiveId, Emitter, i32)>,
}

/// An object that burns now, with its bones in the world.
struct Burner {
    id: LiveId,
    emitters: Arc<[Emitter]>,
    bones: Vec<[i32; 3]>,
}

/// The particles of every unit in sight.
#[derive(Default)]
pub struct Flames {
    common: Option<Option<Arc<[u8]>>>,
    known: BTreeMap<String, (Arc<[Emitter]>, Option<Arc<[u8]>>)>,
    units: BTreeMap<String, Burning>,
    chance: u32,
}

impl Flames {
    /// Bring the particles of a unit to `tick`. Two ticks make a frame.
    pub fn follow(&mut self, assets: &mut SceneAssets, name: &str, unit: &FrameState, poses: &[ActorPose], tick: u64) {
        for pose in poses {
            for event in pose.events.iter().filter(|event| event.kind == CLIP_EFFECT) {
                if let (Some(&effect), Ok(object)) = (event.data.first_chunk::<4>(), unit.live().get(pose.actor)) {
                    self.start(assets, name, &object.name, pose.actor, |_| Some(effect));
                }
            }
        }
        let frame = tick / 2;
        if self.units.get(name).is_some_and(|burning| burning.frame == frame) {
            return;
        }
        let burning = self.units.entry(name.to_string()).or_default();
        burning.started.retain(|(id, ..)| unit.live().get(*id).is_ok());
        let asked: HashSet<LiveId> = burning.started.iter().map(|(id, ..)| *id).collect();
        let mut burners = Vec::new();
        for (id, object) in unit.live().iter() {
            if !object.visible {
                continue;
            }
            let emitters = if unit.is_spent(id) { [].into() } else { self.known(assets, &object.name).0 };
            if emitters.is_empty() && !asked.contains(&id) {
                continue;
            }
            let pose = poses.iter().find(|pose| pose.actor == id);
            if let Some(bones) = assets.bones_in_world(object, pose) {
                burners.push(Burner { id, emitters, bones });
            }
        }
        self.advance(name, frame, unit.realm().vertex_weight(), &burners);
    }

    /// Start effect `number` of an object's own list.
    pub fn start_listed(&mut self, assets: &SceneAssets, name: &str, unit: &FrameState, id: LiveId, number: u8) {
        if let Ok(object) = unit.live().get(id) {
            self.start(assets, name, &object.name, id, |data| listed(data, usize::from(number)));
        }
    }

    fn start(&mut self, assets: &SceneAssets, name: &str, model: &str, id: LiveId, effect: impl Fn(&[u8]) -> Option<[u8; 4]>) {
        let (_, Some(data)) = self.known(assets, model) else { return };
        let Some(Some(common)) = &self.common else { return };
        let Some(effect) = effect(&data) else { return };
        let emitters = emitters_of(&data, common, effect, true);
        let started = &mut self.units.entry(name.to_string()).or_default().started;
        started.extend(emitters.into_iter().map(|emitter| (id, emitter, 0)));
    }

    /// What an object throws from the start, and its data.
    fn known(&mut self, assets: &SceneAssets, name: &str) -> (Arc<[Emitter]>, Option<Arc<[u8]>>) {
        if let Some(known) = self.known.get(name) {
            return known.clone();
        }
        let view = |name: &str| Some(Arc::from(object::object_view(&assets.object_bytes(name)?)?.0));
        let common = self.common.get_or_insert_with(|| view(COMMON)).clone();
        let data: Option<Arc<[u8]>> = common.is_some().then(|| view(name)).flatten();
        let found = data.as_ref().zip(common).map_or_else(Vec::new, |(data, common)| emitters(data, &common));
        let found = (Arc::from(found), data);
        self.known.insert(name.to_string(), found.clone());
        found
    }

    fn advance(&mut self, name: &str, frame: u64, spectral: i32, burners: &[Burner]) {
        let mut burning = self.units.remove(name).unwrap_or_default();
        let steps = match frame.checked_sub(burning.frame) {
            Some(steps) if steps < STALE => steps,
            _ => {
                // What was started went on out of sight.
                let unseen = frame.saturating_sub(burning.frame + STALE).min(i32::MAX as u64) as i32;
                if burning.frame > 0 {
                    burning.started.iter_mut().for_each(|(_, _, age)| *age = age.saturating_add(unseen));
                }
                burning.particles.clear();
                burning.sources.clear();
                STALE
            }
        };
        burning.frame = frame;
        burning.sources.retain(|id, _| burners.iter().any(|burner| burner.id == *id));
        for step in 0..steps {
            // Bones only move in the first frame of several.
            let moved = |id: LiveId, bone: usize| {
                let now = burners.iter().find(|burner| burner.id == id)?.bones.get(bone)?;
                let was = burning.sources.get(&id)?.0.get(bone)?;
                Some([0, 1, 2].map(|axis| now[axis] - was[axis])).filter(|_| step == 0)
            };
            burning.particles.retain_mut(|particle| {
                let moved = particle.rides.and_then(|(id, bone, _)| moved(id, bone));
                particle.step(moved)
            });
            for burner in burners {
                let age = burning.sources.entry(burner.id).or_default();
                for emitter in burner.emitters.iter().filter(|emitter| emitter.lasts.is_none_or(|lasts| age.1 < lasts)) {
                    self.emit(emitter, burner, frame - (steps - 1 - step).min(frame), spectral, &mut burning.particles);
                }
                age.1 = age.1.saturating_add(1);
                age.0.clone_from(&burner.bones);
            }
            for (id, emitter, age) in &mut burning.started {
                // Hidden, it throws nothing, but its time goes on.
                if let Some(burner) = burners.iter().find(|burner| burner.id == *id) {
                    self.emit(emitter, burner, frame - (steps - 1 - step).min(frame), spectral, &mut burning.particles);
                }
                *age = age.saturating_add(1);
            }
            burning.started.retain(|(_, emitter, age)| emitter.lasts.is_none_or(|lasts| *age < lasts));
        }
        let spare = burning.particles.len().saturating_sub(POOL);
        burning.particles.drain(..spare);
        self.units.insert(name.to_string(), burning);
    }

    fn emit(&mut self, emitter: &Emitter, burner: &Burner, frame: u64, spectral: i32, particles: &mut Vec<Particle>) {
        let count = match emitter.count {
            count if count < 0 => i32::from(self.roll() as i32 % count == 0),
            count => count,
        };
        let Some(&bone) = burner.bones.get(emitter.bone) else { return };
        let reach = match emitter.source {
            Source::Towards(end) => match burner.bones.get(end) {
                Some(end) => [0, 1, 2].map(|axis| end[axis] - bone[axis] + emitter.spread),
                None => return,
            },
            _ => [emitter.spread; 3],
        };
        for _ in 0..count {
            let mut at = [0, 1, 2].map(|axis| {
                bone[axis] + emitter.offset[axis] - emitter.spread / 2 + ((self.roll() & 0x7F) as i32 * (reach[axis] * 32) >> 12)
            });
            at[2] += wave(emitter.wave, frame);
            let speed = emitter.speed.map(|speed| {
                if emitter.exact { speed } else { speed * ((self.roll() & 0x1FF) as i32 - 0xFF) / ONE }
            });
            let [mut from, to] = emitter.colours;
            if emitter.swaps {
                from = [blend(from[0], from[2], spectral), from[1], blend(from[2], from[0], spectral)];
            }
            particles.push(Particle {
                at,
                was: at,
                speed,
                gain: emitter.gain,
                rides: match emitter.source {
                    Source::Bone => Some((burner.id, emitter.bone, false)),
                    Source::Torch => Some((burner.id, emitter.bone, true)),
                    _ => None,
                },
                look: emitter.look,
                size: emitter.size,
                scale: if emitter.shrink == 0 { ONE } else { emitter.scale },
                shrink: emitter.shrink,
                colours: [from, to],
                fade: 0,
                fades: ONE / emitter.life,
                life: emitter.life,
            });
        }
    }

    /// 15 bits of chance.
    fn roll(&mut self) -> u32 {
        self.chance = self.chance.wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
        self.chance >> 16 & 0x7FFF
    }

    /// The particles of a unit as the picture of `tick` shows them.
    pub fn sprites(&self, name: &str, tick: u64, shift: [i32; 3], part: Option<ScreenPart>) -> impl Iterator<Item = Sprite> + '_ {
        // The odd tick of a frame is halfway to where the step went.
        let way = if tick % 2 == 0 { 0.5 } else { 1.0 };
        self.units.get(name).into_iter().flat_map(|burning| &burning.particles).map(move |particle| Sprite {
            at: [0, 1, 2].map(|axis| {
                let (was, at) = (particle.was[axis] as f32, particle.at[axis] as f32);
                was + (at - was) * way + shift[axis] as f32
            }),
            half: ((particle.size + 1) * particle.scale >> 12) as f32,
            page: particle.look.page,
            uv: particle.look.uv,
            colour: particle.colour(),
            part,
        })
    }
}

/// How far up a flame starts as it sways.
fn wave(kind: u8, frame: u64) -> i32 {
    let (turn, high) = match kind {
        1 => (0x80, 20),
        2 => (0x100, 10),
        3 => (0x100, 8),
        4 => (0x100, 4),
        _ => return 0,
    };
    let sway = if kind == 3 { 15 } else { high * 2 };
    let angle = (frame * turn & 0xFFF) as f32 / realm::ONE as f32 * std::f32::consts::TAU;
    (angle.sin() * sway as f32) as i32 + high
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRE: [u8; RECORD] = {
        let mut record = [0; RECORD];
        record[0x00] = 0x30; // size
        record[0x02] = 1; // from the start
        record[0x03] = 1; // goes along
        record[0x04] = 0x10; // spread
        record[0x06] = 1; // bone
        record[0x08] = 0x20; // speed along x
        record[0x0E] = 1; // blue in the spectral realm
        record[0x12] = 1; // rises
        record[0x13] = 0xFF; // its own sprite
        record[0x14] = 0xF0;
        record[0x15] = 0x40;
        record[0x17] = 1; // model
        record[0x1B] = 1; // sprite
        record[0x1C] = 0xFF;
        record[0x1D] = 0xFF; // for ever
        record[0x1E] = 0x10; // life
        record[0x24] = 0xFE; // one every 2 frames
        record[0x26] = 100; // shrinks
        record[0x2F] = 0x10; // from 1.0
        record
    };

    fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
        data[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// An object of two models with three sprites each and these effects.
    fn model(effects: &[[u8; 4]], blend: u8) -> Vec<u8> {
        let mut data = vec![0; 0x400];
        let word = |value: u32| value.to_le_bytes();
        put(&mut data, MODELS, &word(0x60));
        put(&mut data, DATA, &word(0x70));
        put(&mut data, EFFECTS, &[effects.len() as u8, 0]);
        put(&mut data, EFFECTS + 2, &word(0x80));
        put(&mut data, 0x80, &effects.concat());
        put(&mut data, 0x60, &[word(0x100), word(0x100)].concat());
        put(&mut data, 0x110, &word(2));
        put(&mut data, 0x114, &word(0x140));
        put(&mut data, 0x140 + 12 + 8, &word(0x180));
        for index in 0..4u8 {
            put(&mut data, 0x180 + 16 * usize::from(index), &[0, 30 + index, 61, 0x60, 30, 30 + index, blend << 5 | 8, 1, 30, index, 1, 0]);
        }
        data
    }

    fn common() -> Vec<u8> {
        let mut data = model(&[], 1);
        put(&mut data, 0x70, &0x200u32.to_le_bytes());
        put(&mut data, 0x200 + RECORD, &FIRE);
        data
    }

    fn burner(emitters: Vec<Emitter>, at: [i32; 3]) -> (LiveId, Burner) {
        let id = LiveId { index: 0, generation: 1 };
        (id, Burner { id, emitters: emitters.into(), bones: vec![[0; 3], at] })
    }

    #[test]
    fn an_object_names_its_emitters_in_the_shared_table() {
        let fire = &emitters(&model(&[[TABLE, 1, 0, 0]], 1), &common())[0];
        assert_eq!((fire.source, fire.bone, fire.size, fire.life, fire.count, fire.lasts), (Source::Bone, 1, 0x30, 0x10, -2, None));
        assert_eq!((fire.speed, fire.gain, fire.scale, fire.shrink), ([0x20, 0, 0], [0, 0, 1], ONE, 100));
        // Sprite 1 comes two records after the picture of the second face.
        assert_eq!(fire.look, Look { page: 61, uv: [0, 2, 30, 32], faint: false });
        assert!(emitters(&model(&[[TABLE, 1, 0, 0]], 2), &common())[0].look.faint);
        // The object names another bone and an end.
        let other = &emitters(&model(&[[TABLE, 1, 3, 9]], 1), &common())[0];
        assert_eq!((other.bone, other.lasts), (3, Some(9)));
        // One that waits for a script, and an effect that is not an emitter.
        assert!(emitters(&model(&[[TABLE, 0, 0, 0], [6, 1, 0, 0]], 1), &common()).is_empty());
        assert_eq!(emitters(&model(&[[TORCH, 5, 0, 0]], 1), &common()).len(), 3);
    }

    #[test]
    fn a_flame_keeps_burning_and_dies_with_its_object() {
        let mut flames = Flames::default();
        let (_, fire) = burner(emitters(&model(&[[TABLE, 1, 0, 0]], 1), &common()), [1000, 0, 500]);
        flames.advance("a", 100, 0, std::slice::from_ref(&fire));
        for frame in 101..200 {
            flames.advance("a", frame, 0, std::slice::from_ref(&fire));
            let alive = flames.units["a"].particles.len();
            assert!((1..=16).contains(&alive), "{alive} at {frame}");
        }
        let sprites: Vec<_> = flames.sprites("a", 399, [0, 0, 7], None).collect();
        assert!(sprites.iter().all(|sprite| (sprite.at[0] - 1000.0).abs() < 60.0 && (490.0..=650.0).contains(&sprite.at[2])));
        assert!(sprites.iter().all(|sprite| sprite.colour[0] >= sprite.colour[1] && sprite.colour[2] == 0 && sprite.half <= 49.0));
        for frame in 200..216 {
            flames.advance("a", frame, 0, &[]);
        }
        assert!(flames.units["a"].particles.is_empty());
        // In the spectral realm it burns blue.
        flames.advance("a", 300, ONE, std::slice::from_ref(&fire));
        assert!(flames.sprites("a", 600, [0; 3], None).all(|sprite| sprite.colour[0] == 0 && sprite.colour[2] > 0));
    }

    #[test]
    fn what_a_clip_starts_ends_by_itself() {
        let mut waits = FIRE;
        waits[0x02] = 0;
        let mut common = common();
        let table = word(&common, word(&common, DATA).unwrap()).unwrap();
        put(&mut common, table + RECORD, &waits);
        let data = model(&[[TABLE, 1, 0, 0]], 0x20);
        assert!(emitters(&data, &common).is_empty(), "it waits to be asked");
        assert_eq!((listed(&data, 0), listed(&data, 1)), (Some([TABLE, 1, 0, 0]), None));
        let mut asked = emitters_of(&data, &common, [TABLE, 1, 1, 3], true);
        assert_eq!(asked[0].lasts, Some(3));
        asked[0].count = 2;
        let mut flames = Flames::default();
        let (id, burner) = burner(Vec::new(), [0; 3]);
        let burners = [burner];
        flames.advance("a", 100, 0, &burners);
        flames.units.get_mut("a").unwrap().started = vec![(id, asked[0].clone(), 0)];
        let mut thrown = |frame, seen: bool| {
            flames.advance("a", frame, 0, if seen { &burners } else { &[] });
            (flames.units["a"].particles.len(), flames.units["a"].started.len())
        };
        assert_eq!(thrown(101, true), (2, 1));
        assert_eq!(thrown(102, false), (2, 1), "hidden, it throws nothing");
        assert_eq!(thrown(103, true), (4, 0), "and its time goes on");
        assert_eq!(thrown(104, true), (4, 0));
    }

    #[test]
    fn a_torch_takes_its_flame_along_and_a_swing_makes_it_smaller() {
        let list = emitters(&model(&[[TORCH, 1, 0, 0]], 1), &common());
        let core = |flames: &Flames, life| {
            let burning = flames.units["a"].particles.iter().copied();
            burning.into_iter().find(|particle| particle.rides.is_some() && particle.life == life).expect("a flame")
        };
        let mut flames = Flames::default();
        flames.advance("a", 100, 0, &[burner(list.clone(), [0; 3]).1]);
        let before = core(&flames, 10);
        flames.advance("a", 101, 0, &[burner(list.clone(), [20, 0, 0]).1]);
        let slow = core(&flames, 9);
        assert!((15..=19).contains(&(slow.at[0] - before.at[0] - slow.speed[0])), "it lags");
        flames.advance("a", 102, 0, &[burner(list, [400, 0, 0]).1]);
        let swung = core(&flames, 8);
        assert_eq!((slow.scale - swung.scale, swung.gain[2]), (100 + 380 * 0x6E / 0x80 * 3 / 2, 0));
    }
}
