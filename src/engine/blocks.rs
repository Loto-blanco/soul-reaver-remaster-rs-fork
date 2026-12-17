//! The blocks Raziel pushes and pulls (`docs/notes/push-blocks.md`): their
//! record, the square they move by, the checks before a move and the move
//! itself.

use crate::engine::collision::CollisionMesh;
use crate::engine::live::LiveId;
use crate::engine::movers::Shape;
use crate::object;

const TUNING: usize = 0x1C;
const PHYSICAL: u16 = 0xB00B;
const BLOCK_FAMILY: u16 = 1;
/// Type bit: it can be pushed.
pub const PUSHED: u16 = 0x8;

/// The side of a block, and how far one move takes it.
pub const SQUARE: i32 = 640;
/// How far ahead of the block the floor is looked for, and how far down.
const PROBE_AHEAD: i32 = 0x2C0;
const PROBE_DOWN: i32 = 0xA0;
/// How far from its centre Raziel stands to hold it: 320 and 141.
pub const HOLD_AT: i32 = 0x140 + 0x8D;
/// Where Raziel can take hold of one: nearer than 525, at most 255 above or
/// below, and in front of him within `0x3C7` of 4096.
pub const GRAB_REACH: i64 = 0x20D;
pub const GRAB_HEIGHT: i32 = 0xFF;
pub const GRAB_ANGLE: i64 = 0x3C7;

/// The paths of `PATHS.SRA` a block moves with, and their ticks: keys of 50
/// time units, 50 units a tick.
pub const PUSH_PATH: u8 = 5;
pub const PULL_PATH: u8 = 4;
const PUSH_TICKS: u32 = 92;
const PULL_TICKS: u32 = 82;

/// Raziel's clips: taking hold (6 frames of blend), holding, pushing and
/// pulling.
pub const GRAB_CLIP: usize = 21;
pub const GRAB_BLEND: u8 = 6;
pub const HOLD_CLIP: usize = 22;
pub const PUSH_CLIP: usize = 46;
pub const PULL_CLIP: usize = 31;

/// Raziel holding a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    pub block: LiveId,
    /// From the block to him, along an axis.
    pub toward: [i32; 2],
    /// Ticks since he took hold.
    pub ticks: u64,
    /// The path of the move under way.
    pub path: Option<u8>,
    /// Counts the moves, so that two pushes in a row show as two clips.
    pub serial: u64,
}

/// The type bits of an object's record when it is a block that can be pushed.
pub fn block_kind(bytes: &[u8]) -> Option<u16> {
    kind_in(object::object_view(bytes)?.0)
}

fn kind_in(data: &[u8]) -> Option<u16> {
    let at = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
    let record = data.get(at..at.checked_add(8)?).filter(|_| at != 0)?;
    let word = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
    (word(4) == PHYSICAL && word(2) == BLOCK_FAMILY && word(6) & PUSHED != 0).then(|| word(6))
}

/// One move of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slide {
    pub path: u8,
    from: [i32; 3],
    /// One square along an axis.
    step: [i32; 2],
    ticks: u32,
    length: u32,
}

impl Slide {
    /// Where the block is after this many ticks. The clip that carries it is
    /// not decoded yet, so it moves evenly.
    fn at(&self) -> [i32; 3] {
        let part = |step: i32| step * self.ticks as i32 / self.length as i32;
        [self.from[0] + part(self.step[0]), self.from[1] + part(self.step[1]), self.from[2]]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: u16,
    shape: Shape,
    pub slide: Option<Slide>,
}

impl Block {
    /// A block with its solid triangles, or the cube of its side without them.
    pub fn new(kind: u16, shape: Shape) -> Self {
        let shape = if shape.is_empty() { cube() } else { shape };
        Self { kind, shape, slide: None }
    }

    pub fn moving(&self) -> bool {
        self.slide.is_some()
    }

    /// Its triangles where it stands.
    pub fn solid(&self, at: [i32; 3]) -> CollisionMesh {
        let points: Vec<[i32; 3]> = self.shape.iter().flatten().map(|point| [0, 1, 2].map(|axis| point[axis] + at[axis])).collect();
        let faces: Vec<[u32; 3]> = (0..self.shape.len() as u32).map(|face| [3 * face, 3 * face + 1, 3 * face + 2]).collect();
        CollisionMesh::from_room_triangles(&points, &faces)
    }

    /// Start a move of one square along `axis` (each part −1, 0 or 1) with
    /// `path`. The caller has checked the way ([`floor_ahead`], [`clear_ahead`]).
    pub fn start(&mut self, at: [i32; 3], axis: [i32; 2], path: u8) -> bool {
        if self.moving() {
            return false;
        }
        let length = if path == PULL_PATH { PULL_TICKS } else { PUSH_TICKS };
        self.slide = Some(Slide { path, from: at, step: axis.map(|part| part * SQUARE), ticks: 0, length });
        true
    }

    /// One tick: where the block is now, and whether its move ended.
    pub fn tick(&mut self) -> Option<([i32; 3], bool)> {
        let slide = self.slide.as_mut()?;
        slide.ticks += 1;
        let (at, over) = (slide.at(), slide.ticks >= slide.length);
        if over {
            self.slide = None;
        }
        Some((at, over))
    }
}

/// A floor in `mesh` under the point 704 ahead of a block's base, at most
/// 160 below it: the original's first probe.
pub fn floor_ahead(at: [i32; 3], axis: [i32; 2], mesh: &CollisionMesh) -> bool {
    let ahead = [at[0] + axis[0] * PROBE_AHEAD, at[1] + axis[1] * PROBE_AHEAD];
    mesh.ground_height(ahead[0], ahead[1], at[2] + PROBE_DOWN).is_some_and(|ground| at[2] - ground <= PROBE_DOWN)
}

/// Nothing of `mesh` in the square ahead: lines at half height along the
/// middle and both sides of the block, from its centre to the far side of the
/// next square. Ours: the original's wall probe is not read yet.
pub fn clear_ahead(at: [i32; 3], axis: [i32; 2], mesh: &CollisionMesh) -> bool {
    let side = [axis[1], -axis[0]];
    [-1, 0, 1].iter().all(|&edge| {
        let reach = SQUARE / 2 - 16;
        let from = [at[0] + side[0] * edge * reach, at[1] + side[1] * edge * reach, at[2] + SQUARE / 2];
        let to = [from[0] + axis[0] * (SQUARE / 2 + SQUARE), from[1] + axis[1] * (SQUARE / 2 + SQUARE), from[2]];
        mesh.line_clear(from, to)
    })
}

/// The direction from a block to Raziel, cut to the nearest axis.
pub fn face_toward(block: [i32; 3], player: [i32; 3]) -> [i32; 2] {
    let (dx, dy) = (player[0] - block[0], player[1] - block[1]);
    if dx.abs() >= dy.abs() { [dx.signum(), 0] } else { [0, dy.signum()] }
}

/// The 12 triangles of the block's cube, its base at the origin.
fn cube() -> Shape {
    let (low, high) = ([-SQUARE / 2, -SQUARE / 2, 0], [SQUARE / 2, SQUARE / 2, SQUARE]);
    let corner = |bits: usize| [0, 1, 2].map(|axis| if bits >> axis & 1 == 0 { low[axis] } else { high[axis] });
    let faces = [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]];
    faces.iter().flat_map(|&[a, b, c, d]| [[corner(a), corner(b), corner(c)], [corner(a), corner(c), corner(d)]]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A floor of `width` along x from 0, around y = 0, at height 0.
    fn floor(width: i32) -> CollisionMesh {
        let points = [[-2000, -2000, 0], [width, -2000, 0], [width, 2000, 0], [-2000, 2000, 0]];
        CollisionMesh::from_room_triangles(&points, &[[0, 1, 2], [0, 2, 3]])
    }

    #[test]
    fn a_block_moves_one_square_over_its_clip() {
        let mut block = Block::new(0x0E, Shape::from(Vec::new()));
        assert_eq!(block.shape.len(), 12, "the cube stands in for missing triangles");
        assert!(block.start([0, 0, 0], [1, 0], PUSH_PATH));
        assert!(!block.start([0, 0, 0], [1, 0], PUSH_PATH), "one move at a time");
        let mut last = None;
        for tick in 1..=PUSH_TICKS {
            let (at, over) = block.tick().expect("moving");
            assert_eq!(over, tick == PUSH_TICKS);
            if tick == PUSH_TICKS / 2 {
                assert_eq!(at, [320, 0, 0]);
            }
            last = Some(at);
        }
        assert_eq!(last, Some([SQUARE, 0, 0]));
        assert!(block.tick().is_none() && !block.moving());
    }

    #[test]
    fn the_floor_and_the_way_ahead_are_probed() {
        assert!(!floor_ahead([0, 0, 0], [1, 0], &floor(500)), "the floor ends under the next square");
        assert!(floor_ahead([0, 0, 0], [-1, 0], &floor(500)));
        assert!(!floor_ahead([0, 0, 400], [-1, 0], &floor(500)), "too far down");
        let wall = Block::new(0x0E, Shape::from(Vec::new())).solid([SQUARE, 0, 0]);
        assert!(!clear_ahead([0, 0, 0], [1, 0], &wall), "another block in the next square");
        assert!(clear_ahead([0, 0, 0], [-1, 0], &wall));
        assert!(clear_ahead([0, 0, 0], [0, 1], &wall));
        assert!(floor_ahead([0, 0, SQUARE], [1, 0], &wall), "the top of a block is a floor");
    }

    #[test]
    fn the_record_marks_a_push_block() {
        let mut data = vec![0u8; 0x40];
        data[TUNING..TUNING + 4].copy_from_slice(&0x30u32.to_le_bytes());
        data[0x30..0x38].copy_from_slice(&[0xE3, 0x2F, 1, 0, 0x0B, 0xB0, 0x0E, 0]);
        assert_eq!(kind_in(&data), Some(0x0E));
        data[0x36] = 0x02;
        assert_eq!(kind_in(&data), None, "no push bit");
    }

    #[test]
    fn raziel_faces_the_side_he_stands_at() {
        assert_eq!(face_toward([0, 0, 0], [500, 100, 0]), [1, 0]);
        assert_eq!(face_toward([0, 0, 0], [100, -500, 0]), [0, -1]);
    }
}
