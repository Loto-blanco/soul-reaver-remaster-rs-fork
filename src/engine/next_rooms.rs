//! The rooms behind the doorways of the loaded unit, drawn through them
//! (`docs/notes/unit-doorways.md`). Presentation only: nothing here simulates.

use std::path::Path;

use crate::engine::doorway::Doorway;
use crate::engine::realm::Realm;
use crate::engine::scene::{SceneTransform, SourceMesh, load_room, morph_room};
use crate::engine::world::World;

/// A part of the screen: left, top, right and bottom, `0..=65535` across it.
pub type ScreenPart = [u16; 4];
pub const WHOLE_SCREEN: ScreenPart = [0, 0, u16::MAX, u16::MAX];

/// Which doorways a camera can look through.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum Sight {
    /// A view of the unit alone.
    #[default]
    Closed,
    /// A free camera: every doorway whose inner side it sees.
    Free,
    /// A camera that follows the player. It may have stayed behind a doorway the
    /// player came through; then it is in the next room and sees all of it.
    Follow { player: [i32; 3], eye: [i32; 3] },
}

#[derive(Debug)]
pub struct NextRoom {
    name: String,
    world: World,
    pub mesh: SourceMesh,
    weight: Option<i32>,
}

#[derive(Debug)]
struct Way {
    room: usize,
    /// What to add to the next room's coordinates.
    shift: [i32; 3],
    door: Doorway,
}

#[derive(Debug, Default)]
pub struct NextRooms {
    rooms: Vec<NextRoom>,
    ways: Vec<Way>,
}

impl NextRooms {
    /// Load the units behind `world`'s doorways, reusing those of `before`. One
    /// that cannot be read is left out: its doorway shows nothing.
    pub fn load(path: &Path, world: &World, mut before: Self) -> Self {
        let mut next = Self::default();
        for door in &world.doorways {
            let known = next.rooms.iter().position(|room| room.name == door.target);
            let room = known.or_else(|| {
                let kept = before.rooms.iter().position(|room| room.name == door.target);
                let room = match kept {
                    Some(index) => before.rooms.swap_remove(index),
                    None => {
                        let world = World::load_with(path, &door.target, world.level.experience.clone()).ok()?;
                        let mesh = SourceMesh::from_room(load_room(path, &world.level).ok()?);
                        NextRoom { name: door.target.clone(), world, mesh, weight: None }
                    }
                };
                next.rooms.push(room);
                Some(next.rooms.len() - 1)
            });
            let Some(room) = room else { continue };
            let twins = &next.rooms[room].world.doorways;
            if let Some(twin) = twins.iter().find(|twin| twin.number == door.target_number) {
                let shift = std::array::from_fn(|axis| door.corner[axis] - twin.corner[axis]);
                next.ways.push(Way { room, shift, door: door.clone() });
            }
        }
        next
    }

    pub fn room(&self, index: usize) -> &NextRoom {
        &self.rooms[index]
    }

    /// The next rooms change realm together with the loaded one.
    pub fn apply_realm(&mut self, realm: &Realm) {
        for room in &mut self.rooms {
            morph_room(&mut room.mesh, &mut room.weight, &room.world, realm);
        }
    }

    /// What a camera sees of the next rooms: room, place and part of the screen.
    pub fn seen(
        &self,
        mvp: &[[f32; 4]; 4],
        transform: &SceneTransform,
        sight: Sight,
    ) -> Vec<(usize, [i32; 3], ScreenPart)> {
        let through = |way: &Way| match sight {
            Sight::Closed => None,
            Sight::Follow { player, eye } if way.door.crossed(player, eye) => Some(WHOLE_SCREEN),
            _ => opening(&way.door.faces, mvp, transform),
        };
        self.ways.iter().filter_map(|way| Some((way.room, way.shift, through(way)?))).collect()
    }
}

/// The part of the screen an opening covers, from its inner side. `None` when
/// the camera sees it from behind or not at all.
fn opening(faces: &[[[i32; 3]; 3]], mvp: &[[f32; 4]; 4], transform: &SceneTransform) -> Option<ScreenPart> {
    let mut part: Option<[f32; 4]> = None;
    for face in faces {
        // x, y and w of each corner on the screen.
        let corners = face.map(|point| {
            let point = transform.apply(point.map(|value| value as f32));
            [0, 1, 3].map(|row| {
                mvp[0][row] * point[0] + mvp[1][row] * point[1] + mvp[2][row] * point[2] + mvp[3][row]
            })
        });
        let [a, b, c] = corners;
        let facing = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        if facing <= 0.0 {
            continue;
        }
        for [x, y, w] in in_front(corners) {
            let (x, y) = (0.5 + 0.5 * x / w, 0.5 - 0.5 * y / w);
            let part = part.get_or_insert([x, y, x, y]);
            *part = [part[0].min(x), part[1].min(y), part[2].max(x), part[3].max(y)];
        }
    }
    let part = part?.map(|side| side.clamp(0.0, 1.0));
    if part[0] >= part[2] || part[1] >= part[3] {
        return None;
    }
    let whole = f32::from(u16::MAX);
    Some([
        (part[0] * whole).floor() as u16,
        (part[1] * whole).floor() as u16,
        (part[2] * whole).ceil() as u16,
        (part[3] * whole).ceil() as u16,
    ])
}

/// The outline of a triangle without what lies behind the camera.
fn in_front(corners: [[f32; 3]; 3]) -> Vec<[f32; 3]> {
    const NEAR: f32 = 1e-4;
    let mut outline = Vec::new();
    for (index, from) in corners.iter().enumerate() {
        let to = corners[(index + 1) % 3];
        if from[2] >= NEAR {
            outline.push(*from);
        }
        if (from[2] >= NEAR) != (to[2] >= NEAR) {
            let part = (NEAR - from[2]) / (to[2] - from[2]);
            let mut point: [f32; 3] = std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * part);
            point[2] = NEAR;
            outline.push(point);
        }
    }
    outline
}

#[cfg(test)]
mod tests {
    use super::opening;
    use crate::engine::scene::SceneTransform;
    use crate::render::FlyCamera;

    /// A square opening at y = 10 whose inside is at lower y.
    const DOOR: [[[i32; 3]; 3]; 2] =
        [[[-2, 10, -2], [2, 10, -2], [2, 10, 2]], [[-2, 10, -2], [2, 10, 2], [-2, 10, 2]]];

    fn look(from: [f32; 3], to: [f32; 3]) -> Option<[u16; 4]> {
        let mvp = FlyCamera::looking_at_with_up(from, to, true).mvp(1.0);
        opening(&DOOR, &mvp, &SceneTransform::identity())
    }

    #[test]
    fn an_opening_covers_its_outline_from_inside_only() {
        let [left, top, right, bottom] = look([0.0, 0.0, 0.0], [0.0, 10.0, 0.0]).expect("in view");
        let middle = u16::MAX / 2;
        assert!(left > 0 && left < middle && right > middle && right < u16::MAX, "{left} {right}");
        assert!(top > 0 && top < middle && bottom > middle && bottom < u16::MAX, "{top} {bottom}");
        assert_eq!(look([0.0, 20.0, 0.0], [0.0, 10.0, 0.0]), None, "from outside");
        assert_eq!(look([0.0, 0.0, 0.0], [0.0, -10.0, 0.0]), None, "behind the camera");
        assert_eq!(look([0.0, 0.0, 0.0], [10.0, 1.0, 0.0]), None, "off the screen");
    }

    #[test]
    fn an_opening_beside_the_camera_covers_that_side() {
        let [left, top, right, bottom] = look([0.0, 9.9, 0.0], [10.0, 9.9, 0.0]).expect("in view");
        assert_eq!([left, top, bottom], [0, 0, u16::MAX]);
        assert!(right < u16::MAX / 2, "{right}");
    }
}
