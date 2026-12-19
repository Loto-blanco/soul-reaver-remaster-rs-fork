//! The record that makes a placed object a door or a switch
//! (`docs/notes/physical-objects.md`).

use std::collections::BTreeMap;
use std::path::Path;

use crate::engine::monster_hurt::Exposure;
use crate::engine::player_health::approx_distance;
use crate::engine::weapons::{self, Weapon};
use crate::monster_moves::MonsterClip;
use crate::object::{self, ObjectModel};
use crate::sra::SraAnimation;

/// The object header's pointer to its tuning, and what marks a physical object.
const TUNING: usize = 0x1C;
const PHYSICAL: u16 = 0xB00B;
/// The class of doors and switches.
const SWITCH_CLASS: u16 = 2;
/// The class of things he works with what he holds.
const FIXTURE_CLASS: u16 = 3;
const FIXTURE_SIZE: usize = 0x28;
/// What an unlit torch in his hand gives (`+0x0A`) and what his bare hands do
/// (`+0x08`), with the uses that light it (`+0x0E`) and pull a weapon out
/// (`+0x0C`).
const TAKES_UNLIT: u16 = 0x400;
const LIGHTS: u16 = 2;
const TAKES_NOTHING: u16 = 0x800;
const PULLS: u16 = 1;
/// `+0x06`: it plays clips of its own.
const OWN_CLIPS: u16 = 0x8000;
/// `+0x1C`: he lines up with how it is turned.
const SQUARED: u16 = 1;
const RECORD_SIZE: usize = 0x20;
/// Raziel's bones: his gestures are in the object's own `.SRA`.
pub const RAZIEL_SLOTS: usize = 66;
/// A clip field that names none.
const NO_CLIP: u8 = 0xFF;

/// What kind of switch it is, from `+0x0A`.
pub const TURNS: u8 = 7;
pub const HELD: u8 = 6;
pub const DOOR: u8 = 9;

/// The states of a switch. The turning bits last as long as its clip.
pub const ON: u16 = 1;
pub const ENABLED: u16 = 2;
pub const TURNING_ON: u16 = 4;
pub const TURNING_OFF: u16 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchRecord {
    /// `+0x08`: where Raziel stands on the object's y axis to use it.
    pub stand: i32,
    /// `+0x0A`.
    pub kind: u8,
    /// `+0x0C`..`+0x0F`: the object's clips when it goes on and off, and when
    /// it is disabled and stays off or on.
    pub on: u8,
    pub off: u8,
    pub refuse: [Option<u8>; 2],
    /// `+0x10`: the clip of a door that closes, or of a switch that is enabled.
    pub settle: u8,
    /// `+0x11`, `+0x12`: how long he walks on through a door, when it was left
    /// on and off.
    pub walk_on: i64,
    pub walk_off: i64,
    /// `+0x14`: his clip, by on (1) and disabled (2).
    pub gestures: [Option<u8>; 4],
    /// `+0x18`, `+0x19`: the state and the clip it starts with.
    pub state: u16,
    pub rest: u8,
    /// `+0x1A`: how near he has to be, and between which heights.
    pub reach: i64,
    pub below: i64,
    pub above: i64,
    /// `+0x1E`: how far it may be from where he looks, around and up, 4096 per
    /// turn.
    pub cone: [i64; 2],
}

impl SwitchRecord {
    /// Read the record of an object's container, if it is a door or a switch.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        Self::read(object::object_view(bytes)?.0)
    }

    fn read(data: &[u8]) -> Option<Self> {
        let at = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
        let record = data.get(at..at.checked_add(RECORD_SIZE)?).filter(|_| at != 0)?;
        let word = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        if word(4) != PHYSICAL || word(2) != SWITCH_CLASS {
            return None;
        }
        let clip = |at: usize| Some(record[at]).filter(|&clip| clip != NO_CLIP);
        let degrees = |at: usize| i64::from(record[at]) * 4096 / 360;
        Some(Self {
            stand: i32::from(word(8) as i16),
            kind: record[0x0A],
            on: record[0x0C],
            off: record[0x0D],
            refuse: [clip(0x0E), clip(0x0F)],
            settle: record[0x10],
            walk_on: i64::from(record[0x11]),
            walk_off: i64::from(record[0x12]),
            gestures: [clip(0x14), clip(0x15), clip(0x16), clip(0x17)],
            state: u16::from(record[0x18]),
            rest: clip(0x19).unwrap_or(0),
            reach: i64::from(word(0x1A)),
            below: i64::from(record[0x1C] as i8),
            above: i64::from(record[0x1D] as i8),
            cone: [degrees(0x1E), degrees(0x1F)],
        })
    }

    pub fn is_door(&self) -> bool {
        self.kind == DOOR
    }
}

/// What an object does to the monsters by it: a fire, a ray of sun or falling
/// water (`docs/notes/vampire-deaths.md` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hazard {
    /// The bits of `+0x08` in [`HARMS`].
    harms: u16,
    /// Half of `+0x1E`: how near it reaches, and `+0x20` and `+0x22`: between
    /// which heights over the monster.
    reach: i64,
    below: i64,
    above: i64,
}

/// `+0x08`: what harms a monster, and how.
const HARMS: [(u16, Exposure); 3] = [(0x40, Exposure::Fire), (8, Exposure::Sun), (0x10, Exposure::Water)];

impl Hazard {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        Self::read(object::object_view(bytes)?.0)
    }

    fn read(data: &[u8]) -> Option<Self> {
        let at = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
        let record = data.get(at..at.checked_add(FIXTURE_SIZE)?).filter(|_| at != 0)?;
        let word = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        let harms = word(8) & HARMS.iter().fold(0, |all, (bit, _)| all | bit);
        (word(4) == PHYSICAL && word(2) == FIXTURE_CLASS && harms != 0).then(|| Self {
            harms,
            reach: i64::from(word(0x1E) / 2),
            below: i64::from(word(0x20) as i16),
            above: i64::from(word(0x22) as i16),
        })
    }

    /// What reaches a monster from this one, so far from it along the axes.
    pub fn reaches(&self, away: [i32; 3]) -> impl Iterator<Item = Exposure> {
        let Self { harms, reach, below, above } = *self;
        let [x, y, up] = away.map(i64::from);
        let within = approx_distance(x, y) < reach && (below + 1..above).contains(&up);
        HARMS.into_iter().filter(move |(bit, _)| within && harms & bit != 0).map(|(_, exposure)| exposure)
    }
}

/// A fire that lights a torch or a weapon stuck in a wall
/// (`docs/notes/weapons.md` §8 and §9), with his clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixture {
    /// `+0x12` or `+0x13`: his clip, and `+0x14`: its time when the torch takes
    /// fire or the weapon comes out.
    pub clip: u8,
    pub acts: i64,
    /// `+0x16`: how far from it he stands.
    pub stand: i64,
    /// `+0x1E`..`+0x25`: how near he has to be, between which heights, and how
    /// far it may be from where he looks.
    pub reach: i64,
    pub below: i64,
    pub above: i64,
    pub cone: [i64; 2],
    /// He stands where its front is, not where he comes from.
    pub squared: bool,
    /// `+0x10`: its own clip until then.
    pub rest: Option<u8>,
    /// What he pulls out.
    pub weapon: Option<Weapon>,
    pub gesture: MonsterClip,
}

impl Fixture {
    pub fn load(dat: &Path, bytes: &[u8], model: &ObjectModel) -> Option<Self> {
        let mut fixture = Self::read(object::object_view(bytes)?.0)?;
        fixture.weapon = fixture.weapon.map(|weapon| weapon.with_edges(model, &object::spheres(bytes)));
        let file = dat.with_file_name("OBJECT").join(format!("{}.SRA", model.name.to_uppercase()));
        let animation = SraAnimation::load_beside(&file, std::fs::read(&file).ok()?, RAZIEL_SLOTS).ok()?;
        fixture.gesture = MonsterClip::read(&animation, usize::from(fixture.clip), 0x1000, 0, 0)?;
        Some(fixture)
    }

    fn read(data: &[u8]) -> Option<Self> {
        let at = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
        let record = data.get(at..at.checked_add(FIXTURE_SIZE)?).filter(|_| at != 0)?;
        let word = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        if word(4) != PHYSICAL || word(2) != FIXTURE_CLASS {
            return None;
        }
        let (clip, weapon) = if word(0x0A) & TAKES_UNLIT != 0 && word(0x0E) == LIGHTS {
            (record[0x13], None)
        } else if word(8) & TAKES_NOTHING != 0 && word(0x0C) == PULLS {
            (record[0x12], Some(weapons::stuck_weapon(data, at)?))
        } else {
            return None;
        };
        if clip == NO_CLIP {
            return None;
        }
        let degrees = |at: usize| i64::from(record[at]) * 4096 / 360;
        Some(Self {
            clip,
            acts: i64::from(record[0x14]) * 100,
            stand: i64::from(word(0x16)),
            reach: i64::from(word(0x1E)),
            below: i64::from(word(0x20) as i16),
            above: i64::from(word(0x22) as i16),
            cone: [degrees(0x24), degrees(0x25)],
            squared: word(0x1C) == SQUARED,
            rest: (word(6) & OWN_CLIPS != 0 && record[0x10] != NO_CLIP).then_some(record[0x10]),
            weapon,
            gesture: MonsterClip { speed: 0x1000, blend: 0, start: 0, key_time: 0, tail: 0, root: Vec::new() },
        })
    }
}

/// A door or switch with the timing of its clips and of his.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchModel {
    pub record: SwitchRecord,
    pub clips: BTreeMap<u8, MonsterClip>,
    pub gestures: BTreeMap<u8, MonsterClip>,
}

impl SwitchModel {
    pub fn load(dat: &Path, bytes: &[u8], model: &ObjectModel) -> Option<Self> {
        let record = SwitchRecord::parse(bytes)?;
        let file = dat.with_file_name("OBJECT").join(format!("{}.SRA", model.name.to_uppercase()));
        let timing = |slots: usize, clips: &[u8]| -> BTreeMap<u8, MonsterClip> {
            let animation = std::fs::read(&file)
                .ok()
                .and_then(|sra| SraAnimation::load_beside(&file, sra, slots).ok());
            let read = |&clip: &u8| Some((clip, MonsterClip::read(animation.as_ref()?, usize::from(clip), 0x1000, 0, 0)?));
            clips.iter().filter_map(read).collect()
        };
        let own: Vec<u8> = [record.on, record.off, record.settle, record.rest].into_iter().chain(record.refuse.into_iter().flatten()).collect();
        let his: Vec<u8> = record.gestures.into_iter().flatten().collect();
        Some(Self { clips: timing(model.bones.len(), &own), gestures: timing(RAZIEL_SLOTS, &his), record })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fire that burns what is less than 250 from it.
    pub(crate) fn fire() -> Hazard {
        Hazard { harms: 0x40, reach: 250, below: -640, above: 384 }
    }

    /// A clip of `keys` keys, 100 units apart, that walks `travel` in all.
    pub(crate) fn clip(keys: i32, travel: [i32; 3]) -> MonsterClip {
        let root = (0..=keys).map(|key| travel.map(|axis| axis * key / keys)).collect();
        MonsterClip { speed: 0x1000, blend: 0, start: 0, key_time: 100, tail: 100, root }
    }

    /// A door that takes 10 steps to open and to close, and him 8 to push.
    pub(crate) fn door() -> SwitchModel {
        SwitchModel {
            record: record(),
            clips: [0, 1, 2].map(|index| (index, clip(10, [0; 3]))).into(),
            gestures: [(3, clip(8, [0, -400, 0])), (4, clip(8, [0; 3]))].into(),
        }
    }

    fn record() -> SwitchRecord {
        SwitchRecord {
            stand: -222,
            kind: DOOR,
            on: 0,
            off: 1,
            refuse: [None, None],
            settle: 2,
            walk_on: 40,
            walk_off: 60,
            gestures: [Some(3), Some(4), None, None],
            state: ENABLED,
            rest: 0,
            reach: 320,
            below: -8,
            above: 8,
            cone: [682, 682],
        }
    }

    #[test]
    fn a_fire_is_a_fixture_that_takes_an_unlit_torch() {
        let mut data = vec![0u8; 0x80];
        data[TUNING] = 0x40;
        data[0x42] = 3;
        data[0x44..0x46].copy_from_slice(&PHYSICAL.to_le_bytes());
        data[0x48..0x66].copy_from_slice(&[
            0x40, 0, 0, 4, 6, 0, 2, 0, 0xFF, 0xFF, 1, 2, 0x14, 0, 0x40, 1, 0x80, 0, 0, 0, 0, 0, 0xF4, 1, 0x80, 0xFD, 0x80, 1, 0x78, 0x5A,
        ]);
        let lit = Fixture::read(&data).expect("a fire");
        assert_eq!((lit.clip, lit.acts, lit.stand, lit.reach), (2, 2000, 320, 500));
        assert_eq!((lit.below, lit.above, lit.cone), (-640, 384, [1365, 1024]));
        // It also burns the monsters by it.
        let hazard = Hazard::read(&data).expect("it burns");
        assert_eq!(hazard, fire());
        let reaches = |away: [i32; 3]| hazard.reaches(away).collect::<Vec<_>>();
        assert_eq!(reaches([249, 0, 383]), [Exposure::Fire]);
        assert!([[270, 0, 0], [0, 0, 384], [0, 0, -640]].into_iter().all(|away| reaches(away).is_empty()));
        // Decoration: it takes nothing.
        data[0x4B] = 0;
        assert_eq!(Fixture::read(&data), None);
    }

    #[test]
    fn a_weapon_in_a_wall_is_a_fixture_for_his_bare_hands() {
        let mut data = vec![0u8; 0x90];
        data[TUNING] = 0x40;
        data[0x42] = 3;
        data[0x44..0x46].copy_from_slice(&PHYSICAL.to_le_bytes());
        data[0x48..0x80].copy_from_slice(&[
            0, 8, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0xFF, 24, 0x89, 0xD0, 0, 1, 2, 1, 0, 1, 0, 0x40, 1, 0x80, 0xFF, 0x80, 0, 60, 60, 0, 0,
            0x6C, 0, 0, 0, 0, 0x20, 0, 0, 0, 0x10, 0, 0, 0xC8, 0, 4, 0, 1, 0, 0, 2, 0, 0, 0, 0,
        ]);
        let stuck = Fixture::read(&data).expect("a staff in a wall");
        assert_eq!((stuck.clip, stuck.acts, stuck.stand, stuck.reach, stuck.squared), (1, 2400, 208, 320, true));
        let staff = stuck.weapon.expect("a staff");
        assert_eq!((staff.kind, staff.damage, staff.alt_damage, staff.class, staff.segments), (0x201, 0x2000, 0x1000, 1, [0, 0, 2]));
        assert_eq!(stuck.rest, None);
        (data[0x46], data[0x47], data[0x50]) = (0x80, 0x80, 1);
        assert_eq!(Fixture::read(&data).and_then(|stake| stake.rest), Some(1), "a stake has its own");
        data[0x49] = 0;
        assert_eq!(Fixture::read(&data), None, "decoration");
        assert_eq!(Hazard::read(&data), None, "it harms nobody");
    }

    #[test]
    fn only_a_marked_record_of_its_class_is_a_switch() {
        let mut data = vec![0u8; 0x80];
        assert_eq!(SwitchRecord::read(&data), None);
        data[TUNING] = 0x40;
        data[0x42] = 2;
        data[0x44..0x46].copy_from_slice(&PHYSICAL.to_le_bytes());
        data[0x48..0x4A].copy_from_slice(&(-222i16).to_le_bytes());
        data[0x4A] = DOOR;
        data[0x4D..0x50].copy_from_slice(&[1, 0xFF, 0xFF]);
        data[0x50..0x5A].copy_from_slice(&[2, 40, 60, 0, 3, 4, 0xFF, 0xFF, 2, 0]);
        data[0x5A..0x5C].copy_from_slice(&320u16.to_le_bytes());
        data[0x5C..0x60].copy_from_slice(&[0xF8, 8, 60, 60]);
        assert_eq!(SwitchRecord::read(&data), Some(record()));
        data[0x42] = 3;
        assert_eq!(SwitchRecord::read(&data), None);
    }
}
