//! Weapons lying in the world that Raziel picks up and carries
//! (`docs/notes/weapons.md`).

use crate::engine::monster_fight::Play;
use crate::object;
use crate::player_moves::{Gait, PlayerMoves};

/// The physical-object record: its pointer in the object data, the marker of
/// a physical object and the weapon family.
const TUNING: usize = 0x1C;
const PHYSICAL: u16 = 0xB00B;
const WEAPON_FAMILY: u16 = 0;
/// A type bit: Raziel can pick it up.
pub const LIFTABLE: u16 = 1;
/// His senses engage a liftable weapon nearer than this, from this far below
/// his feet to this far above them.
pub const REACH: i64 = 0x200;
pub const BELOW: i32 = -0xFF;
pub const ABOVE: i32 = 0x280;

/// A weapon's record (`PhysObWeaponProperties`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weapon {
    /// The type bits (`+0x06`).
    pub kind: u16,
    /// Its damage and its other damage (`+0x08`, `+0x0C`).
    pub damage: i64,
    pub alt_damage: i64,
    /// 1 a staff or spear, 2 a torch or other one-hand weapon, 3 something
    /// heavy (`+0x14`).
    pub class: u8,
    /// It carries a light (`+0x18`): a torch.
    pub lit: bool,
}

impl Weapon {
    pub fn liftable(&self) -> bool {
        self.kind & LIFTABLE != 0
    }
}

/// Read the weapon record of an object, if it is a weapon.
pub fn weapon_of(bytes: &[u8]) -> Option<Weapon> {
    weapon_in(object::object_view(bytes)?.0)
}

fn weapon_in(data: &[u8]) -> Option<Weapon> {
    let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let half = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
    let at = word(TUNING)? as usize;
    if at == 0 || half(at + 4)? != PHYSICAL || half(at + 2)? != WEAPON_FAMILY {
        return None;
    }
    Some(Weapon {
        kind: half(at + 6)?,
        damage: i64::from(word(at + 8)? as i32),
        alt_damage: i64::from(word(at + 0xC)? as i32),
        class: *data.get(at + 0x14)?,
        lit: word(at + 0x18).is_some_and(|light| light != 0),
    })
}

/// His pick-up or put-down: the torso clip of the weapon's class.
#[derive(Debug, Clone, PartialEq)]
pub struct Lift {
    pub play: Play,
    pub gait: Gait,
    /// It puts the weapon down; the weapon leaves his hand at its end.
    pub dropping: bool,
}

impl Lift {
    /// The clip for a weapon of `class`, if he has one.
    pub fn start(moves: &PlayerMoves, class: u8, dropping: bool, serial: u64) -> Option<Self> {
        let clips = if dropping { &moves.drops } else { &moves.lifts };
        let gait = clips.get(usize::from(class))?.clone()?;
        Some(Self { play: Play::new(gait.clips[0], &gait.motion, false, serial), gait, dropping })
    }

    /// One tick; `true` once the clip is over.
    pub fn tick(&mut self) -> bool {
        self.play.advance(&self.gait.motion);
        self.play.ended
    }
}

/// Where a weapon in his hand is: his hand node at rest, turned with his
/// model (which looks along -y while his angle 0 is +x).
pub fn in_hand(feet: [i32; 3], facing: i64, hand: [i32; 3]) -> [i32; 3] {
    let radians = (facing + 0x400) as f64 * std::f64::consts::TAU / 4096.0;
    let (sin, cos) = radians.sin_cos();
    let [x, y, z] = hand.map(f64::from);
    [feet[0] + (x * cos - y * sin).round() as i32, feet[1] + (x * sin + y * cos).round() as i32, feet[2] + z as i32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_physical_object_of_the_weapon_family_is_a_weapon() {
        let mut data = vec![0u8; 0x60];
        data[TUNING..TUNING + 4].copy_from_slice(&0x30u32.to_le_bytes());
        let record = [0xE5, 0x2F, 0, 0, 0x0B, 0xB0, 0x01, 0x02, 0, 0x20, 0, 0, 0, 0x10, 0, 0, 0xC8, 0, 4, 0, 1, 0, 0, 2];
        data[0x30..0x30 + record.len()].copy_from_slice(&record);
        let weapon = weapon_in(&data).expect("a staff");
        assert_eq!((weapon.kind, weapon.damage, weapon.class, weapon.lit), (0x201, 0x2000, 1, false));
        assert!(weapon.liftable());
        data[0x32] = 3;
        assert_eq!(weapon_in(&data), None, "family 3 is an interactive object");
    }

    #[test]
    fn the_hand_turns_with_him() {
        // Facing +x his model is turned a quarter: its -y points along +x.
        assert_eq!(in_hand([100, 0, 0], 0, [0, -50, 30]), [150, 0, 30]);
        assert_eq!(in_hand([0; 3], 0x400, [0, -50, 0]), [0, 50, 0]);
    }
}
