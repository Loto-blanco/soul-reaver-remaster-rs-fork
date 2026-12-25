//! What is thrown and breaks: its faces fly apart (`docs/notes/weapons.md` §10).
//!
//! The pieces are a function of the wreck and its age, so nothing of them has
//! to be kept.

use crate::engine::live::{LiveId, LiveObject};
use crate::engine::next_rooms::ScreenPart;
use crate::engine::scene::{ActorPose, MeshData};

/// Ticks of ours in a frame of the original.
const TICKS: u64 = 2;

/// How something breaks: the record its tuning points at with `+0x20`. Speeds
/// are per frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Splinters {
    /// `+0x04`, `+0x06`: the speed of the four groups away from its middle, and up.
    pub speed: i32,
    pub rise: i32,
    /// `+0x08`, `+0x0A`: what chance adds to or takes from that for a whole
    /// group, and for one face.
    pub spread: i32,
    pub scatter: i32,
    /// `+0x0C`: frames they last.
    pub life: u64,
    /// `+0x10`: the most they turn, 4096 for a whole turn.
    pub turn: i32,
    /// `+0x12`.
    pub fall: i32,
}

impl Splinters {
    /// Of something whose record does not say how it breaks.
    pub const PLAIN: Self = Self { speed: 15, rise: 100, spread: 4, scatter: 4, life: 32, turn: 4, fall: -8 };

    pub fn read(data: &[u8], at: usize) -> Option<Self> {
        let half = |field: usize| Some(i32::from(i16::from_le_bytes(data.get(at + field..at + field + 2)?.try_into().ok()?)));
        Some(Self {
            speed: half(4)?,
            rise: half(6)?,
            spread: half(8)?,
            scatter: half(0xA)?,
            life: half(0xC)?.max(0) as u64,
            turn: half(0x10)?,
            fall: half(0x12)?,
        })
    }
}

/// Something that broke, as it was then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wreck {
    pub id: LiveId,
    pub object: LiveObject,
    pub splinters: Splinters,
    /// Ticks since then. Each unit has its own clock, so no moment is kept.
    pub age: u64,
}

/// A wreck to draw: in which unit it is, if that is not the player's, where
/// that unit lies and the part of the screen it shows in.
#[derive(Debug, Clone)]
pub struct Debris {
    pub wreck: Wreck,
    pub unit: Option<String>,
    pub shift: [i32; 3],
    pub part: Option<ScreenPart>,
    /// How a body was posed when it broke.
    pub pose: Option<ActorPose>,
}

struct Chance(u32);

impl Chance {
    /// From `-side` up to `side`, without it.
    fn about(&mut self, side: i32) -> i32 {
        self.0 = self.0.wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
        if side <= 0 { 0 } else { (self.0 >> 16 & 0x7FFF) as i32 % (2 * side) - side }
    }
}

impl Wreck {
    /// Whether its pieces are still there.
    pub fn lasts(&self) -> bool {
        self.age < self.splinters.life * TICKS
    }

    /// Its mesh, whole and about its own place, as the pieces it is now.
    pub fn pieces(&self, mesh: &MeshData) -> MeshData {
        let of = self.splinters;
        let mut chance = Chance(self.id.index.wrapping_mul(0x9E37_79B9) ^ self.object.position.iter().sum::<i32>() as u32);
        // Four groups fly off, along x and y both ways.
        let groups = [[1, 0], [-1, 0], [0, 1], [0, -1]].map(|way: [i32; 2]| {
            let speed = of.speed + chance.about(of.spread);
            [way[0] * speed, way[1] * speed, of.rise + chance.about(of.spread)]
        });
        let age = self.age as f32 / TICKS as f32;
        // A frame first adds the fall to the speed and then the speed to the
        // place; between two frames they are halfway.
        let (frames, rest) = (age.floor(), age.fract());
        let fallen = of.fall as f32 * (frames * (frames + 1.0) / 2.0 + rest * (frames + 1.0));
        // They fly from the middle of the box it fills.
        let centre = [0, 1, 2].map(|axis| {
            let sides = mesh.positions.iter().map(|at| at[axis]);
            (sides.clone().fold(f32::MAX, f32::min) + sides.fold(f32::MIN, f32::max)) / 2.0
        });
        let mut pieces = MeshData { material_indices: mesh.material_indices.clone(), lit: mesh.lit, ..MeshData::default() };
        for (face, corners) in mesh.indices.chunks_exact(3).enumerate() {
            let corners = [corners[0], corners[1], corners[2]].map(|corner| corner as usize);
            let middle = [0, 1].map(|axis| corners.iter().map(|&corner| mesh.positions[corner][axis]).sum::<f32>() / 3.0 - centre[axis]);
            let group = groups[match middle[0].abs() > middle[1].abs() {
                true => usize::from(middle[0] < 1.0),
                false => 2 + usize::from(middle[1] < 1.0),
            }];
            let speed = group.map(|speed| (speed + chance.about(of.scatter)) as f32);
            let (sin, cos) = (chance.about(of.turn) as f32 * age * std::f32::consts::TAU / 4096.0).sin_cos();
            // A piece turns about a point of its group, four frames ahead.
            let hub = [centre[0] + group[0] as f32 * 4.0, centre[1] + group[1] as f32 * 4.0, centre[2]];
            for corner in corners {
                let [x, y, z] = [0, 1, 2].map(|axis| mesh.positions[corner][axis] - hub[axis]);
                let turned = [x, y * cos - z * sin, y * sin + z * cos];
                let mut at = [0, 1, 2].map(|axis| hub[axis] + turned[axis] + speed[axis] * age);
                at[2] += fallen;
                pieces.indices.push((3 * face + pieces.positions.len() % 3) as u32);
                pieces.positions.push(at);
                pieces.uvs.extend(mesh.uvs.get(corner));
                pieces.colors.extend(mesh.colors.get(corner));
            }
        }
        pieces
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::class::RenderClass;

    pub(crate) const URN: Splinters = Splinters { speed: 30, rise: 0, spread: 4, scatter: 10, life: 40, turn: 4, fall: -8 };

    #[test]
    fn a_record_says_how_an_urn_breaks() {
        let record = [0x30, 0, 0, 0, 30, 0, 0, 0, 4, 0, 10, 0, 40, 0, 0xE8, 3, 4, 0, 0xF8, 0xFF];
        assert_eq!(Splinters::read(&record, 0), Some(URN));
        assert_eq!(Splinters::read(&record[..19], 0), None);
    }

    #[test]
    fn its_faces_fly_to_their_side_and_fall() {
        let object = LiveObject {
            name: "urnz".to_string(),
            class: RenderClass::Unclassified,
            position: [0; 3],
            rotation: [0; 3],
            visible: true,
            slot: None,
            anim_index: 0,
            actor: None,
        };
        let mut wreck = Wreck { id: LiveId { index: 3, generation: 1 }, object, splinters: URN, age: 0 };
        let side = |x: f32, y: f32| [[x, y, 0.0], [x, y, 30.0], [x + 1.0, y, 0.0]];
        let mesh = MeshData {
            positions: [side(50.0, 0.0), side(-50.0, 0.0), side(0.0, 50.0), side(0.0, -50.0)].concat(),
            uvs: vec![[1, 2]; 12],
            indices: (0..12).collect(),
            material_indices: vec![1; 4],
            ..MeshData::default()
        };
        let first = wreck.pieces(&mesh);
        assert!(first.positions.iter().zip(&mesh.positions).all(|(now, was)| (0..3).all(|axis| (now[axis] - was[axis]).abs() < 0.01)), "whole at first");
        wreck.age = 20;
        let later = wreck.pieces(&mesh);
        assert_eq!((later.indices.len(), later.uvs.len(), later.material_indices.len()), (12, 12, 4));
        for (face, (axis, way)) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)].into_iter().enumerate() {
            let [was, now] = [&mesh, &later].map(|mesh| mesh.positions[3 * face]);
            let gone = (now[axis] - was[axis]) * way;
            assert!((150.0..450.0).contains(&gone), "{gone} in ten frames");
            // Ten frames of falling, 8 + 16 + ... + 80, and up to 14 a frame by chance.
            assert!((now[2] - was[2] + 440.0).abs() <= 145.0, "{now:?}");
        }
        let lasts = |age| Wreck { age, ..wreck.clone() }.lasts();
        assert!(lasts(79) && !lasts(80));
    }
}
