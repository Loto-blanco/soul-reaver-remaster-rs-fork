//! Raziel's attacks and the clips they play (`docs/notes/player-combat.md`).
//!
//! The player model lists combos: rows of attack records that follow each other
//! while the button is pressed in time. What moves him and when his hands can
//! hit is in the clips of `RAZIEL.SRA`, not in the records.

use std::collections::BTreeMap;

use crate::monster_moves::MonsterClip;
use crate::object::{self, ObjectModel};
use crate::sra::SraAnimation;

const COMBO_LIST: usize = 0x10;
const COMBO_LIST_END: usize = 0x14;
/// Records read from one combo; the shipped ones have up to three.
const MAX_STEPS: usize = 8;
/// The event type that switches the hands, and its two actions.
const HAND_EVENT: u8 = 2;
const HANDS_ON: u16 = 1;
const HANDS_OFF: u16 = 2;

/// The combo of bare hands, standing and on the run.
pub const STANDING: usize = 0;
pub const RUNNING: usize = 10;

/// One 36-byte attack record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerAttack {
    /// `+0x00`: the clip, and `+0x01` its blend-in in 1/30 s.
    pub clip: usize,
    pub blend: u8,
    /// `+0x03`: the blend-in of the idle clip after it.
    pub leave: u8,
    /// `+0x04`: the frame a queued next attack starts at.
    pub follow: i64,
    /// `+0x05`: presses from this frame on queue the next attack.
    pub accept: i64,
}

/// What the hands do during a clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttackClip {
    pub motion: MonsterClip,
    /// `(clip time, hands, on)` in time order; a hand is a bit.
    pub switches: Vec<(i64, u16, bool)>,
}

impl AttackClip {
    /// Whether the hands have done their work at a clip time.
    pub fn spent(&self, time: i64) -> bool {
        self.switches.iter().any(|&(at, _, on)| !on && at <= time)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerMoves {
    pub combos: Vec<Vec<PlayerAttack>>,
    pub clips: BTreeMap<usize, AttackClip>,
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

impl PlayerAttack {
    fn parse(data: &[u8], at: usize) -> Option<Self> {
        let record = data.get(at..at.checked_add(0x24)?)?;
        Some(Self {
            clip: usize::from(record[0]),
            blend: record[1],
            leave: record[3],
            follow: i64::from(record[4]),
            accept: i64::from(record[5]),
        })
    }
}

impl PlayerMoves {
    /// Parse the player's model and his `.SRA`.
    pub fn parse(bytes: &[u8], animation: &SraAnimation) -> Option<Self> {
        let (data, _) = object::object_view(bytes)?;
        let block = u32_at(data, 0x1C).filter(|&block| block != 0)?;
        let (list, end) = (u32_at(data, block + COMBO_LIST)?, u32_at(data, block + COMBO_LIST_END)?);
        let combos = (0..end.checked_sub(list)? / 4)
            .map(|index| {
                let combo = u32_at(data, list + 4 * index)?;
                let step = |step: usize| u32_at(data, combo + 4 * step).filter(|&at| at != 0);
                let steps = if combo == 0 { 0 } else { MAX_STEPS };
                (0..steps).map_while(step).map(|at| PlayerAttack::parse(data, at)).collect::<Option<Vec<_>>>()
            })
            .collect::<Option<Vec<_>>>()?;
        let mut clips = BTreeMap::new();
        for attack in combos.iter().flatten() {
            if let Some(clip) = read_clip(attack, animation) {
                clips.insert(attack.clip, clip);
            }
        }
        Some(Self { combos, clips })
    }

    /// Read the player's `.SRA` from the `OBJECT` folder beside the archive.
    pub fn load(dat: &std::path::Path, bytes: &[u8], model: &ObjectModel) -> Option<Self> {
        let file = dat.with_file_name("OBJECT").join(format!("{}.SRA", model.name.to_uppercase()));
        let sra = std::fs::read(&file).ok()?;
        let animation = SraAnimation::load_beside(&file, sra, model.bones.len()).ok()?;
        Self::parse(bytes, &animation)
    }

    /// A step of a combo. After the last one it goes on with the second.
    pub fn step(&self, combo: usize, step: usize) -> Option<&PlayerAttack> {
        self.combos.get(combo)?.get(step)
    }
}

fn read_clip(attack: &PlayerAttack, animation: &SraAnimation) -> Option<AttackClip> {
    let motion = MonsterClip::read(animation, attack.clip, 0x1000, i64::from(attack.blend), 0)?;
    let word = |data: &[u8], at: usize| data.get(at..at + 2).map(|word| u16::from_le_bytes([word[0], word[1]]));
    let mut switches: Vec<_> = animation
        .events_of(attack.clip)
        .iter()
        .filter(|event| event.kind == HAND_EVENT)
        .filter_map(|event| {
            let (action, hands) = (word(&event.data, 0)?, word(&event.data, 2)?);
            let on = action == HANDS_ON;
            (on || action == HANDS_OFF).then_some((event.time as i64, hands, on))
        })
        .collect();
    switches.sort_by_key(|&(time, _, _)| time);
    Some(AttackClip { motion, switches })
}
