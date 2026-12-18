//! Weapons lying in the world that Raziel picks up and carries
//! (`docs/notes/weapons.md`).

use crate::engine::live::LiveId;
use crate::engine::monster_fight::Play;
use crate::object;
use crate::pose::{self, PoseMatrix};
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
/// A monster placed dead (initial behaviour 13) by a weapon has the nearest one
/// within this distance in it.
pub const PLACED_DEAD: u8 = 13;
pub const CORPSE_REACH: i64 = 1000;
/// The class too heavy to run a vampire through, and the bone a weapon that
/// does hangs from.
const HEAVY: u8 = 3;
pub const SKEWER_BONE: usize = 3;
/// He runs through a vampire nearer than this, in front of him and from this
/// far below his feet to this far above. They end this far apart.
pub const STAB_REACH: i64 = 960;
pub const STAB_BELOW: i32 = -0xFF;
pub const STAB_ABOVE: i32 = 0x100;
pub const STAB_APART: i64 = 520;
/// The ticks his clip blends in, after which the vampire is taken, and the
/// clip time the staff leaves his hand for the body.
const STAB_BLEND: u32 = 6;
const STAB_IN: i64 = 4500;

/// A type bit: it can burn; unlit it strikes with its other damage.
pub const BURNS: u16 = 0x20;
/// The bits of an attack's hand mask, and what each turns on of a held
/// weapon: its right-hand, left-hand and throw segment.
pub const RIGHT: u16 = 1;
pub const LEFT: u16 = 2;
pub const THROWN: u16 = 4;

/// A sphere that strikes, in the weapon's model frame, and the hand bit that
/// turns its segment on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub hands: u16,
    pub centre: [i32; 3],
    pub radius: i32,
}

/// A weapon's record (`PhysObWeaponProperties`).
#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// The segments of its throw, left-hand and right-hand spheres
    /// (`+0x15`..`+0x17`).
    pub segments: [i8; 3],
    /// Its striking spheres, once its model is read.
    pub edges: Vec<Edge>,
}

impl Weapon {
    /// It can run a vampire through: neither heavy nor a thing that burns.
    pub fn pierces(&self) -> bool {
        self.class != HEAVY && self.kind & BURNS == 0
    }

    pub fn liftable(&self) -> bool {
        self.kind & LIFTABLE != 0
    }

    /// Fill in the striking spheres from the model: each sphere of a segment
    /// the record names, moved to the segment's place at rest.
    pub fn with_edges(mut self, model: &object::ObjectModel, spheres: &[object::Sphere]) -> Self {
        let [thrown, left, right] = self.segments;
        for sphere in spheres.iter().filter(|sphere| sphere.id == object::STRIKES) {
            let hands = [(right, RIGHT), (left, LEFT), (thrown, THROWN)]
                .iter()
                .filter(|&&(segment, _)| usize::try_from(segment).is_ok_and(|segment| segment == sphere.bone))
                .fold(0, |hands, &(_, bit)| hands | bit);
            if hands == 0 {
                continue;
            }
            let rest = object::bone_rest_position(model, sphere.bone).unwrap_or_default();
            let centre = [0, 1, 2].map(|axis| rest[axis] + sphere.centre[axis]);
            self.edges.push(Edge { hands, centre, radius: sphere.radius });
        }
        self
    }

    /// The attack combo with it in hand: the bare-hand one plus 1, 2 or 4 for
    /// class 1, 2 or 3.
    pub fn combo(&self, bare: usize) -> usize {
        bare + match self.class {
            1 => 1,
            2 => 2,
            3 => 4,
            _ => 0,
        }
    }

    /// The damage of a blow with it: its damage (the other one while a
    /// burning weapon is unlit) scaled by the attack's (`0x1000` = 1).
    pub fn damage(&self, attack: i64) -> i64 {
        let own = if self.kind & BURNS != 0 { self.alt_damage } else { self.damage };
        own * attack >> 12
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
        segments: [0x15, 0x16, 0x17].map(|field| data.get(at + field).map_or(-1, |&byte| byte as i8)),
        edges: Vec::new(),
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

/// Raziel running a vampire through.
#[derive(Debug, Clone, PartialEq)]
pub struct Stab {
    pub play: Play,
    pub monster: LiveId,
    /// Where he starts and where he ends up while his clip blends in.
    pub path: [[i32; 3]; 2],
    ticks: u32,
}

/// What happens in one tick of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StabTick {
    pub at: [i32; 3],
    /// The vampire is taken; the staff goes in; his clip is over.
    pub takes: bool,
    pub goes_in: bool,
    pub over: bool,
}

impl Stab {
    pub fn start(gait: &Gait, monster: LiveId, path: [[i32; 3]; 2], serial: u64) -> Self {
        Self { play: Play::new(gait.clips[0], &gait.motion, false, serial), monster, path, ticks: 0 }
    }

    pub fn tick(&mut self, gait: &Gait) -> StabTick {
        let before = self.play.time();
        self.play.advance(&gait.motion);
        self.ticks += 1;
        let [from, to] = self.path;
        let part = self.ticks.min(STAB_BLEND) as i32;
        StabTick {
            at: [0, 1, 2].map(|axis| from[axis] + (to[axis] - from[axis]) * part / STAB_BLEND as i32),
            takes: self.ticks == STAB_BLEND,
            goes_in: before < STAB_IN && self.play.time() >= STAB_IN,
            over: self.play.ended,
        }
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

/// Where a weapon hanging from a bone is drawn, and its angles: the bone's
/// own place and turn, with the body at `at` turned by `yaw`.
pub fn grasped(at: [i32; 3], yaw: f32, bone: &PoseMatrix) -> ([i32; 3], [i16; 3]) {
    let stand = PoseMatrix {
        rotation: pose::rotation_from_binary_angles(0.0, 0.0, yaw),
        translation: at.map(|axis| axis as f32),
        ..PoseMatrix::identity()
    };
    let there = stand.then(bone);
    (there.translation.map(|axis| axis.round() as i32), pose::binary_angles_of(there.rotation))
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
    fn a_weapon_picks_its_combo_and_damage() {
        let staff = Weapon { kind: 0x201, damage: 0x2000, alt_damage: 0x1000, class: 1, lit: false, segments: [0, 0, 2], edges: Vec::new() };
        assert_eq!((staff.combo(0), staff.combo(10)), (1, 11));
        assert_eq!(staff.damage(0x9C4), 0x1388);
        let torch = Weapon { kind: 0x21, class: 2, ..staff.clone() };
        assert_eq!((torch.combo(0), torch.damage(0x1000)), (2, 0x1000), "an unlit torch strikes with its other damage");
        let urn = Weapon { class: 3, ..staff };
        assert_eq!(urn.combo(10), 14);
    }

    #[test]
    fn a_held_weapon_takes_the_place_and_turn_of_the_hand() {
        let tilt = pose::rotation_from_binary_angles(0x200 as f32, 0.0, 0.0);
        let hand = PoseMatrix { rotation: tilt, translation: [0.0, -50.0, 30.0], ..PoseMatrix::identity() };
        let (at, turn) = grasped([100, 0, 0], 1024.0, &hand);
        assert_eq!((at, turn), ([150, 0, 30], [0x200, 0, 0x400]));
    }

    #[test]
    fn the_hand_turns_with_him() {
        // Facing +x his model is turned a quarter: its -y points along +x.
        assert_eq!(in_hand([100, 0, 0], 0, [0, -50, 30]), [150, 0, 30]);
        assert_eq!(in_hand([0; 3], 0x400, [0, -50, 0]), [0, 50, 0]);
    }
}
