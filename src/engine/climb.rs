//! Raziel on a wall he can climb (`docs/notes/wall-climbing.md`).
//!
//! In the air, two lines ahead that both meet a climbable face take hold of
//! the wall. On it the stick picks a move up, down or to a side; each move
//! is a clip whose root motion carries him, and lines in his frame check that
//! the wall goes on that way.

use crate::engine::axis::{HORIZONTAL_A, HORIZONTAL_B, UP};
use crate::engine::collision::CollisionMesh;
use crate::engine::monster_fight::Play;
use crate::engine::perception;

/// Ability bits (`Raziel.Abilities`): climbing walls and swimming.
pub const WALL_CRAWL: u32 = 0x2;
pub const SWIM: u32 = 0x10;
/// The abilities the game gives in the Lost Levels and the demo.
pub const LOOSE_ABILITIES: u32 = 0x1FF_FC7F;

/// The grab's two lines: this far ahead, at these heights over his root.
pub const GRAB_REACH: i32 = 256;
pub const GRAB_HEIGHTS: [i32; 2] = [544, 400];
/// The lines on the wall: this far ahead, the one above at [`ABOVE`], the
/// two of a side move [`SIDE`] to that side at [`SIDE_HEIGHTS`], and the one
/// below at [`BELOW`] under his root.
pub const WALL_REACH: i32 = 320;
pub const ABOVE: i32 = 160;
pub const SIDE: i32 = 128;
pub const SIDE_HEIGHTS: [i32; 2] = [192, 0];
pub const BELOW: i32 = 320;
/// Letting go plays clip 35, once, without a blend.
pub const DROP_CLIP: usize = 35;

/// The moves on a wall, in the order of `PlayerMoves::climbs.moves`.
pub const UP_WAY: usize = 0;
pub const DOWN_WAY: usize = 1;
/// To his left (his `+x`), then to his right.
pub const LEFT_WAY: usize = 2;
pub const RIGHT_WAY: usize = 3;

/// What a line meets first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Touch {
    Nothing,
    Plain,
    /// A climbable face, with its normal.
    Climbable([i64; 3]),
}

/// Where Raziel is on a wall; each part plays its clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Climb {
    Grab(Play),
    Hold(Play),
    Move { way: usize, play: Play },
    Stop(Play),
}

impl Climb {
    pub fn play(&self) -> &Play {
        match self {
            Self::Grab(play) | Self::Hold(play) | Self::Stop(play) | Self::Move { play, .. } => play,
        }
    }
}

/// The face a line from `from` to `to` meets first, and whether it is one
/// Raziel can climb.
pub fn touch(world: &CollisionMesh, climbable: &CollisionMesh, from: [i32; 3], to: [i32; 3]) -> Touch {
    let Some((first, _)) = world.line_face(from, to) else {
        return Touch::Nothing;
    };
    match climbable.line_face(from, to) {
        Some((at, normal)) if at <= first + 1e-9 => Touch::Climbable(normal),
        _ => Touch::Plain,
    }
}

/// A point of his frame (`+x` his left, `-y` ahead, `+z` up) in the world.
pub fn point(at: [i32; 3], facing: i64, local: [i32; 3]) -> [i32; 3] {
    let turned = perception::turned(local, facing + 0x400);
    let mut world = at;
    world[HORIZONTAL_A] += (turned[0] as f64 / 4096.0).round() as i32;
    world[HORIZONTAL_B] += (turned[1] as f64 / 4096.0).round() as i32;
    world[UP] += local[2];
    world
}

/// The line `reach` ahead from a point of his frame.
fn ahead(at: [i32; 3], facing: i64, local: [i32; 3], reach: i32) -> ([i32; 3], [i32; 3]) {
    (point(at, facing, local), point(at, facing, [local[0], local[1] - reach, local[2]]))
}

/// A face this steep is a wall: its normal's up part is under half its length.
fn steep(normal: [i64; 3]) -> bool {
    let length = (normal.iter().map(|part| (*part as f64).powi(2)).sum::<f64>()).sqrt();
    (normal[UP] as f64).abs() * 2.0 < length
}

/// Both lines of a side move, `side` to one side, meet climbable faces.
pub fn side_clear(world: &CollisionMesh, climbable: &CollisionMesh, at: [i32; 3], facing: i64, side: i32) -> bool {
    SIDE_HEIGHTS.iter().all(|&height| {
        let (from, to) = ahead(at, facing, [side, 0, height], WALL_REACH);
        matches!(touch(world, climbable, from, to), Touch::Climbable(_))
    })
}

/// Whether the wall goes on the way of a move: checked when it starts
/// (`starting`) and on every tick of it. `Err(())` going down means ground
/// under him: he steps off the wall.
pub fn goes_on(
    world: &CollisionMesh,
    climbable: &CollisionMesh,
    at: [i32; 3],
    facing: i64,
    way: usize,
    starting: bool,
) -> Result<bool, ()> {
    let line = |local, reach| {
        let (from, to) = ahead(at, facing, local, reach);
        touch(world, climbable, from, to)
    };
    Ok(match way {
        UP_WAY => matches!(line([0, 0, ABOVE], WALL_REACH), Touch::Climbable(_)),
        DOWN_WAY => {
            if !starting && world.line_hit(at, point(at, facing, [0, 0, -BELOW])).is_some() {
                return Err(());
            }
            match line([0, 0, -BELOW], WALL_REACH) {
                Touch::Climbable(_) => true,
                Touch::Nothing => starting,
                Touch::Plain => false,
            }
        }
        LEFT_WAY => side_clear(world, climbable, at, facing, SIDE),
        _ => side_clear(world, climbable, at, facing, -SIDE),
    })
}

/// The facing that holds a wall ahead of Raziel at `at`, or `None`: both
/// grab lines meet climbable faces, the lower one steep, and both side moves
/// are free.
pub fn grab(world: &CollisionMesh, climbable: &CollisionMesh, at: [i32; 3], facing: i64) -> Option<i64> {
    let mut normal = None;
    for height in GRAB_HEIGHTS {
        let (from, to) = ahead(at, facing, [0, 0, height], GRAB_REACH);
        let Touch::Climbable(face) = touch(world, climbable, from, to) else {
            return None;
        };
        normal = Some(face);
    }
    let normal = normal.filter(|&normal| steep(normal))?;
    if !side_clear(world, climbable, at, facing, SIDE) || !side_clear(world, climbable, at, facing, -SIDE) {
        return None;
    }
    // He faces into the wall: against the normal's side that looks at him.
    let toward = perception::turned([0, -1, 0], facing + 0x400);
    let sign = if normal[HORIZONTAL_A] * toward[0] + normal[HORIZONTAL_B] * toward[1] > 0 { 1.0 } else { -1.0 };
    let yaw = crate::pose::binary_yaw_from_direction(sign * normal[HORIZONTAL_A] as f32, sign * normal[HORIZONTAL_B] as f32)?;
    Some((yaw.round() as i64) & 0xfff)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A climbable wall across `y = -300`, from `x = -1000` to `1000`, and up
    /// from `0` to `top`, with ground at `0`.
    pub fn wall(top: i32) -> (CollisionMesh, CollisionMesh) {
        let vertices = vec![
            [-1000, -300, 0],
            [1000, -300, 0],
            [1000, -300, top],
            [-1000, -300, top],
            [-3000, -3000, 0],
            [3000, -3000, 0],
            [3000, 3000, 0],
            [-3000, 3000, 0],
        ];
        let wall = [[0u32, 1, 2], [0, 2, 3]];
        let ground = [[4u32, 5, 6], [4, 6, 7]];
        let all: Vec<_> = wall.iter().chain(&ground).copied().collect();
        (CollisionMesh::from_room_triangles(&vertices, &all), CollisionMesh::from_room_triangles(&vertices, &wall))
    }

    /// Facing `-y`: binary angle `3072`.
    const TO_WALL: i64 = 3072;

    #[test]
    fn a_climbable_wall_ahead_is_taken_hold_of_facing_it() {
        let (world, climbable) = wall(3000);
        assert_eq!(point([0; 3], TO_WALL, [0, -100, 50]), [0, -100, 50]);
        assert_eq!(grab(&world, &climbable, [0, -100, 600], TO_WALL - 300), Some(TO_WALL));
        assert_eq!(grab(&world, &climbable, [0, -100, 600], 1024), None, "facing away");
        assert_eq!(grab(&world, &climbable, [0, -100, 2800], TO_WALL), None, "over its top");
        assert_eq!(grab(&world, &climbable, [0, 200, 600], TO_WALL), None, "out of reach");
        let plain = CollisionMesh::default();
        assert_eq!(grab(&world, &plain, [0, -100, 600], TO_WALL), None, "not climbable");
    }

    #[test]
    fn the_wall_goes_on_up_down_and_to_the_sides_while_it_is_there() {
        let (world, climbable) = wall(3000);
        let on = |at, way| goes_on(&world, &climbable, at, TO_WALL, way, false);
        assert_eq!(on([0, 0, 1000], UP_WAY), Ok(true));
        assert_eq!(on([0, 0, 2900], UP_WAY), Ok(false), "the top");
        assert_eq!(on([0, 0, 1000], DOWN_WAY), Ok(true));
        assert_eq!(on([0, 0, 200], DOWN_WAY), Err(()), "the ground");
        assert_eq!(on([0, 0, 1000], LEFT_WAY), Ok(true));
        assert_eq!(on([950, 0, 1000], RIGHT_WAY), Ok(true), "his right is -x facing -y");
        assert_eq!(on([950, 0, 1000], LEFT_WAY), Ok(false), "the edge");
    }
}
