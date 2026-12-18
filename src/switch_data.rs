//! The record that makes a placed object a door or a switch
//! (`docs/notes/physical-objects.md`).

use std::collections::BTreeMap;
use std::path::Path;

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
/// What an unlit torch in his hand gives (`+0x0A`), and the use that lights it
/// (`+0x0E`).
const TAKES_UNLIT: u16 = 0x400;
const LIGHTS: u16 = 2;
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

/// A fire that lights a torch (`docs/notes/weapons.md` §8), with his clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fire {
    /// `+0x13`: his clip, and `+0x14`: its time when the torch takes fire.
    pub clip: u8,
    pub lights: i64,
    /// `+0x16`: how far from it he stands.
    pub stand: i64,
    /// `+0x1E`..`+0x25`: how near he has to be, between which heights, and how
    /// far it may be from where he looks.
    pub reach: i64,
    pub below: i64,
    pub above: i64,
    pub cone: [i64; 2],
    pub gesture: MonsterClip,
}

impl Fire {
    pub fn load(dat: &Path, bytes: &[u8], model: &ObjectModel) -> Option<Self> {
        let mut fire = Self::read(object::object_view(bytes)?.0)?;
        let file = dat.with_file_name("OBJECT").join(format!("{}.SRA", model.name.to_uppercase()));
        let animation = SraAnimation::load_beside(&file, std::fs::read(&file).ok()?, RAZIEL_SLOTS).ok()?;
        fire.gesture = MonsterClip::read(&animation, usize::from(fire.clip), 0x1000, 0, 0)?;
        Some(fire)
    }

    fn read(data: &[u8]) -> Option<Self> {
        let at = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
        let record = data.get(at..at.checked_add(FIXTURE_SIZE)?).filter(|_| at != 0)?;
        let word = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        let is_fire = word(4) == PHYSICAL && word(2) == FIXTURE_CLASS && word(0x0A) & TAKES_UNLIT != 0 && word(0x0E) == LIGHTS;
        if !is_fire || record[0x13] == NO_CLIP {
            return None;
        }
        let degrees = |at: usize| i64::from(record[at]) * 4096 / 360;
        Some(Self {
            clip: record[0x13],
            lights: i64::from(record[0x14]) * 100,
            stand: i64::from(word(0x16)),
            reach: i64::from(word(0x1E)),
            below: i64::from(word(0x20) as i16),
            above: i64::from(word(0x22) as i16),
            cone: [degrees(0x24), degrees(0x25)],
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
        let fire = Fire::read(&data).expect("a fire");
        assert_eq!((fire.clip, fire.lights, fire.stand, fire.reach), (2, 2000, 320, 500));
        assert_eq!((fire.below, fire.above, fire.cone), (-640, 384, [1365, 1024]));
        // Decoration: it takes nothing.
        data[0x4B] = 0;
        assert_eq!(Fire::read(&data), None);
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
