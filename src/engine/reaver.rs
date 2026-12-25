//! The Soul Reaver on Raziel's arm (`docs/notes/soul-reaver.md`).

use crate::engine::glows::Shape;
use crate::engine::realm::Plane;
use crate::engine::spells::{self, Bolt, Place};
use crate::engine::weapons;
use crate::object;

/// The ability bit that gives it, and what comes with it: its two first kinds.
pub const REAVER: u32 = 0x8;
pub const GIVES: u32 = REAVER | 0xC00;
/// Its kinds. Kind `n` is ability bit `9 + n`.
pub const SPECTRAL: u8 = 1;
pub const MATERIAL: u8 = 2;
pub const FIRE: u8 = 6;
const KINDS: usize = 8;

/// The object whose tuning has its colours, and the bone of his that it is on.
pub const OBJECT: &str = "sreavr";
pub const BONE: usize = 41;

/// What it adds to the number of a combo.
pub const COMBO: usize = 3;

/// It is whole after 32 ticks.
const WHOLE: i32 = 0x1000;
const GROWS: i32 = 0x80;

/// How it winds, `0x1000` a turn: each 1/30 s this much and up to 31 more.
const TURNS: i32 = 0x100;
const TURNS_MORE: u32 = 0x1F;
pub const SWAY: f32 = 32.0;

/// Its three lights: his bone, how far along it, the parts, and half of the
/// width of the wide light and of the narrow one.
const LIGHTS: [(usize, f32, usize, [f32; 2]); 3] = [(BONE - 1, -128.0, 16, [30.0, 6.0]), (BONE - 2, -96.0, 16, [30.0, 6.0]), (BONE, -380.0, 4, [0.0, 18.0])];
/// The narrow light of the blade of the spectral realm.
const PALE: [u8; 3] = [0xD3, 0xFF, 0xFC];

/// The blade: how many squares, half of the first, and how much smaller each is.
const SQUARES: i32 = 39;
const HALF: i32 = 78;
const SMALLER: i32 = 2;

/// The ring as it changes: 20 steps of 1/30 s, from this radius to nothing.
const RING: f32 = 320.0;
const RING_FRAMES: f32 = 20.0;
const RING_WIDTH: f32 = 240.0;
const RING_HEIGHTS: [f32; 3] = [0.0, 160.0, 320.0];

/// The colours of each kind: the blade, and its narrow and its wide light.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colours([[[u8; 3]; 3]; KINDS]);

impl Colours {
    /// From the data of [`OBJECT`].
    pub fn read(data: &[u8]) -> Option<Self> {
        let at = crate::engine::flames::word(data, 0x1C).filter(|at| *at != 0)?;
        let table = data.get(at..at.checked_add(4 * 3 * KINDS)?)?;
        Some(Self(std::array::from_fn(|kind| [0, 1, 2].map(|part| spells::colour(table, 4 * (kind + part * KINDS))))))
    }

    /// The colour of the blade of a kind.
    pub fn blade(&self, kind: u8) -> [u8; 3] {
        self.of(kind)[0]
    }

    fn of(&self, kind: u8) -> [[u8; 3]; 3] {
        self.0[usize::from(kind).clamp(1, KINDS) - 1]
    }
}

/// What his blows with it take: from a monster of the spectral realm, from one of
/// the material realm, and from any while it burns.
pub fn damage(kind: u8, spectral: bool) -> i64 {
    match (kind, spectral) {
        (FIRE, _) => 0x6000,
        (_, true) => 0x2000,
        (_, false) => 0x3000,
    }
}

/// The blade of [`OBJECT`] as it hangs from his bone [`BONE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blade {
    /// What strikes: centre and radius.
    pub spheres: Vec<([i32; 3], i32)>,
    /// Its own bones.
    pub bones: Vec<[i32; 3]>,
}

impl Blade {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let model = object::parse_object(bytes).ok()?;
        let grip = weapons::grip(&model);
        let seen = |point: [i32; 3]| [0, 1, 2].map(|axis| point[axis] - grip[axis]);
        let bones: Vec<_> = (0..model.bones.len()).map(|bone| seen(object::bone_rest_position(&model, bone).unwrap_or_default())).collect();
        // The clips turn on those of its first bone.
        let spheres = object::spheres(bytes).into_iter().filter(|sphere| sphere.id == object::STRIKES && sphere.bone == 0);
        let spheres = spheres.map(|sphere| ([0, 1, 2].map(|axis| sphere.centre[axis] + bones[0][axis]), sphere.radius)).collect();
        Some(Self { spheres, bones })
    }
}

/// How it is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reaver {
    kind: u8,
    out: bool,
    size: i32,
    turn: i32,
    /// Ticks since it last changed.
    since: u32,
    chance: u32,
}

/// The natural kind for a realm.
fn natural(plane: Plane) -> u8 {
    if plane == Plane::Spectral { SPECTRAL } else { MATERIAL }
}

impl Reaver {
    pub fn new(plane: Plane) -> Self {
        Self { kind: natural(plane), out: false, size: 0, turn: 0, since: 0, chance: 0 }
    }

    pub fn kind(&self) -> u8 {
        self.kind
    }

    pub fn out(&self) -> bool {
        self.out
    }

    /// It becomes another kind, or shows its ring again.
    pub fn turn_into(&mut self, kind: u8) {
        (self.kind, self.since) = (kind, 0);
    }

    /// One tick. `out` is whether it can be out, `wet` whether it is under water.
    pub fn tick(&mut self, out: bool, plane: Plane, wet: bool) {
        self.since = self.since.saturating_add(1);
        self.out = out;
        self.size = (self.size + if out { GROWS } else { -GROWS }).clamp(0, WHOLE);
        self.chance = self.chance.wrapping_mul(0x41C6_4E6D).wrapping_add(0x3039);
        self.turn = (self.turn + (TURNS + (self.chance >> 16 & TURNS_MORE) as i32) / 2) & 0xFFF;
        let becomes = match (plane, self.kind) {
            (Plane::Spectral, kind) if out && kind != SPECTRAL => Some(SPECTRAL),
            (Plane::Material, SPECTRAL) if out => Some(MATERIAL),
            (_, FIRE) if wet => Some(MATERIAL),
            _ => None,
        };
        if let Some(kind) = becomes {
            self.turn_into(kind);
        }
    }

    /// Its light, with the bones of his body.
    pub fn shapes(&self, bones: &[Place], colours: &Colours, tick: u64) -> Vec<Shape> {
        let [blade, narrow, wide] = colours.of(self.kind);
        let mut shapes: Vec<_> = bones.get(BONE).and_then(|bone| self.ring(bone, blade)).into_iter().collect();
        if !self.out {
            return shapes;
        }
        let (frame, way) = (tick / 2, if tick.is_multiple_of(2) { 0.5 } else { 1.0 });
        for (index, (bone, length, steps, [outer, inner])) in LIGHTS.into_iter().enumerate() {
            let on_blade = bone == BONE;
            let length = if on_blade { length * self.size as f32 / WHOLE as f32 } else { length };
            let narrow = if on_blade && self.kind == SPECTRAL { PALE } else { narrow };
            let bolt = Bolt::winding(bone, length, steps, -self.turn, [(outer, wide), (inner, narrow)]);
            let chance = |frame: u64| (frame as u32).wrapping_mul(0x9E37_79B1).wrapping_add(index as u32 * 0x2_4C7B) >> 8;
            shapes.extend(bolt.shapes(bones, 0, way, [frame.saturating_sub(1), frame].map(chance)));
        }
        shapes
    }

    fn ring(&self, bone: &Place, colour: [u8; 3]) -> Option<Shape> {
        let left = 1.0 - self.since as f32 / 2.0 / RING_FRAMES;
        let radius = RING * left;
        // Its light goes with its size.
        let colour = colour.map(|part| (f32::from(part) * left) as u8);
        let at = bone.at.map(|side| side as f32);
        (left > 0.0).then_some(Shape::Ring { at, turn: bone.turn, radii: [radius, radius, radius + RING_WIDTH], heights: RING_HEIGHTS, colour })
    }

    /// The squares of the blade: the middle, half of the side and the colour.
    pub fn squares(&self, bones: &[Place], colours: &Colours) -> Vec<([f32; 3], f32, [u8; 3])> {
        let Some(bone) = bones.get(BONE).filter(|_| self.out) else { return Vec::new() };
        let ([colour, ..], mut along) = (colours.of(self.kind), 0);
        let square = |index: i32| {
            let half = (HALF - SMALLER * index) * self.size / WHOLE;
            // It winds less and less, and at his hand it begins in the middle.
            let mut wide = (SQUARES - index) as f32 / 40.0;
            if index < 7 {
                wide *= (index + 1) as f32 / 8.0;
            }
            let (sin, cos) = ((self.turn + TURNS * (index + 1)) as f32 / 4096.0 * std::f32::consts::TAU).sin_cos();
            let at = bone.point([cos * SWAY * wide, sin * SWAY * wide, along as f32]);
            along -= half / 4;
            (at, half as f32, colour)
        };
        (0..SQUARES).map(square).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bones() -> Vec<Place> {
        vec![Place { at: [0, 0, 500], turn: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] }; BONE + 1]
    }

    fn colours() -> Colours {
        Colours(std::array::from_fn(|kind| [[kind as u8 + 1; 3], [100; 3], [50; 3]]))
    }

    #[test]
    fn it_grows_from_his_hand_and_goes_at_once() {
        let mut one = Reaver::new(Plane::Material);
        one.tick(true, Plane::Material, false);
        let tip = |one: &Reaver| one.squares(&bones(), &colours()).last().map_or(500.0, |(at, ..)| at[2]);
        assert!(tip(&one) > 480.0);
        (0..40).for_each(|_| one.tick(true, Plane::Material, false));
        assert_eq!((one.size, one.squares(&bones(), &colours()).len()), (WHOLE, 39));
        assert!((100.0..140.0).contains(&tip(&one)), "{}", tip(&one));
        // Two lights on each of two bones of his arm in 16 parts, and one of 4.
        assert_eq!(one.shapes(&bones(), &colours(), 100).len(), 4 * 16 + 4);
        one.tick(false, Plane::Material, false);
        assert!(one.squares(&bones(), &colours()).is_empty() && one.shapes(&bones(), &colours(), 100).is_empty());
    }

    #[test]
    fn it_changes_with_the_realm_and_shows_a_ring() {
        let mut one = Reaver::new(Plane::Material);
        (0..50).for_each(|_| one.tick(true, Plane::Material, false));
        one.tick(true, Plane::Spectral, false);
        assert_eq!(one.kind(), SPECTRAL);
        assert!(matches!(one.shapes(&bones(), &colours(), 0)[0], Shape::Ring { colour: [1, 1, 1], .. }));
        one.tick(true, Plane::Material, false);
        assert_eq!(one.kind(), MATERIAL);
        one.turn_into(FIRE);
        one.tick(true, Plane::Material, false);
        assert_eq!(one.kind(), FIRE);
        one.tick(true, Plane::Material, true);
        assert_eq!(one.kind(), MATERIAL, "water puts it out");
    }

    #[test]
    fn its_colours_come_from_its_object() {
        let mut data = vec![0; 0x100];
        data[0x1C] = 0x40;
        data[0x40..0x44].copy_from_slice(&[1, 2, 3, 0]);
        data[0x40 + 4 * 8] = 4;
        data[0x40 + 4 * 16 + 4] = 5;
        let read = Colours::read(&data).expect("a table");
        assert_eq!((read.of(1), read.of(2)[2]), ([[1, 2, 3], [4, 0, 0], [0; 3]], [5, 0, 0]));
        assert_eq!(Colours::read(&[]), None);
    }
}
