//! The force bolt Raziel throws with his bare hands (`docs/notes/force.md`).

use crate::engine::glows::Shape;
use crate::engine::monster_hurt::Blow;
use crate::engine::weapons::Missile;

/// The ability bit that lets him throw it.
pub const FORCE: u32 = 0x4;
/// The class of its throw record.
pub const CLASS: usize = 5;
/// Its sphere, which its place is the middle of.
pub const RADIUS: i32 = 107;
/// Its weapon record: damage, and how far and how long it pushes.
const DAMAGE: i64 = 0x1000;
const PUSH: [i64; 2] = [200, 4];

/// Its light: a ring that faces the camera, bright along its rim. The inner
/// edge comes and goes, and at first it fades in.
const RIM: f32 = 120.0;
const WIDTH: f32 = 32.0;
const SWAY: f32 = 16.0;
const SWAY_FRAMES: f32 = 32.0;
const COMES_FRAMES: f32 = 32.0;
const COLOUR: f32 = 32.0;

/// One in the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bolt {
    pub at: [i32; 3],
    pub missile: Missile,
    /// Ticks since it appeared in his hand.
    pub age: u32,
}

pub fn blow(from: [i32; 3]) -> Blow {
    Blow { from, damage: DAMAGE, push_distance: PUSH[0], push_frames: PUSH[1], fire: false }
}

/// The light of one that is `age` ticks old.
pub fn halo(at: [f32; 3], age: u32) -> Shape {
    let frames = age as f32 / 2.0;
    let sway = SWAY * (frames / SWAY_FRAMES * std::f32::consts::TAU).sin();
    let light = (COLOUR * (frames / COMES_FRAMES).min(1.0)) as u8;
    Shape::Halo { at, radii: [RIM - WIDTH - sway, RIM], colour: [light; 3] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_light_fades_in_and_sways() {
        let of = |age| match halo([0.0; 3], age) {
            Shape::Halo { radii, colour, .. } => (radii[0].round(), radii[1], colour[0]),
            other => panic!("{other:?}"),
        };
        assert_eq!([of(0), of(16), of(32), of(48), of(64)], [(88.0, 120.0, 0), (72.0, 120.0, 8), (88.0, 120.0, 16), (104.0, 120.0, 24), (88.0, 120.0, 32)]);
    }
}
