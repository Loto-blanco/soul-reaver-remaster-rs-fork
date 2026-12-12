//! The level in 3D: the camera, the scene to draw and what the pointer is on.

use std::collections::BTreeMap;

use super::document::Document;
use super::pick::Ray;
use crate::engine::collision::CollisionMesh;
use crate::engine::scene::{CameraView, DrawItem, MeshData, MeshHandle, RenderScene, SceneTransform, SourceMesh, remap_mesh};
use crate::level::{self, ObjectRecord};
use crate::object::ModelResolver;
use crate::pose;
use crate::render::{self, FlyCamera};

/// Half the side of the box that stands for an object without a model.
const MARKER: f32 = 80.0;
/// The floor of an object may be this much above it.
const STEP: i32 = 128;
/// Where the camera stops to look at a point: this far away, and above it.
const FOCUS: (f32, f32) = (1800.0, 900.0);
/// How fast the camera flies, in world units a second.
const SPEED: f32 = 3500.0;

/// One placed object as it is drawn.
struct Shown {
    mesh: SourceMesh,
    place: [f32; 3],
    low: [f32; 3],
    high: [f32; 3],
}

pub struct View {
    pub camera: FlyCamera,
    pub scene: RenderScene,
    /// Width over height of the part of the window the level is drawn in.
    pub aspect: f32,
    room: SourceMesh,
    /// The texture pages the room was read with.
    pages: std::collections::BTreeSet<u16>,
    floors: CollisionMesh,
    objects: Vec<Shown>,
    models: BTreeMap<String, Option<SourceMesh>>,
    /// Where each texture page is in the scene's list.
    known: BTreeMap<u16, u16>,
    /// The model that is about to be placed.
    ghost: Option<String>,
}

/// What the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Object(usize),
    Room,
}

impl View {
    pub fn new(open: &Document, models: &mut ModelResolver) -> Result<Self, String> {
        let triangles = &open.facts.triangles;
        let room = room(open)?;
        let (center, scale) = render::fit_bounds(&room.positions)?;
        let transform = SceneTransform { center, scale };
        let start = open.facts.objects.objects.iter().find(|object| object.name.eq_ignore_ascii_case("raziel"));
        let start = start.map(|start| start.position.map(f32::from));
        let mut view = Self {
            camera: FlyCamera::looking_at_with_up([-1.2, -1.2, 1.2], [0.0; 3], true),
            scene: RenderScene {
                camera: CameraView::identity(),
                transform,
                items: Vec::new(),
                meshes: Vec::new(),
                material_pages: Vec::new(),
                background: [18, 22, 26],
            },
            aspect: 1.0,
            room,
            pages: open.facts.pages.clone(),
            floors: CollisionMesh::from_room_triangles(&triangles.vertices, &triangles.faces),
            objects: Vec::new(),
            models: BTreeMap::new(),
            known: BTreeMap::new(),
            ghost: None,
        };
        view.update(open, models)?;
        if let Some([x, y, z]) = start {
            view.look_from_near([x, y, z + 300.0]);
        }
        Ok(view)
    }

    /// The level over a wide floor at height 0, seen from the south.
    #[cfg(test)]
    pub fn over_a_floor(open: &Document, models: &mut ModelResolver) -> Self {
        let mut room = marker();
        room.positions.iter_mut().for_each(|[x, y, z]| (*x, *y, *z) = (*x * 100.0, *y * 100.0, z.min(0.0) * 10.0));
        let mut view = Self {
            camera: FlyCamera::looking_at_with_up([0.0, -2.0, 1.0], [0.0; 3], true),
            scene: RenderScene {
                camera: CameraView::identity(),
                transform: SceneTransform { center: [0.0; 3], scale: 0.001 },
                items: Vec::new(),
                meshes: Vec::new(),
                material_pages: Vec::new(),
                background: [0; 3],
            },
            aspect: 1.0,
            room,
            pages: open.facts.pages.clone(),
            floors: CollisionMesh::from_room_triangles(&[], &[]),
            objects: Vec::new(),
            models: BTreeMap::new(),
            known: BTreeMap::new(),
            ghost: None,
        };
        view.update(open, models).expect("the same room");
        view
    }

    /// Take over the document's present state. The camera stays.
    pub fn update(&mut self, open: &Document, models: &mut ModelResolver) -> Result<(), String> {
        // Only a change of material changes the room.
        if self.pages != open.facts.pages {
            self.room = room(open)?;
            self.pages = open.facts.pages.clone();
        }
        self.objects = open.facts.objects.objects.iter().map(|object| shown(object, self.model(&object.name, models))).collect();

        let (mut pages, mut known) = (vec![None], BTreeMap::new());
        let mut meshes: Vec<MeshData> = vec![remap_mesh(&self.room, &mut pages, &mut known)];
        meshes.extend(self.objects.iter().map(|object| remap_mesh(&object.mesh, &mut pages, &mut known)));
        let places = std::iter::once([0; 3]).chain(self.objects.iter().map(|object| object.place.map(|value| value as i32)));
        self.scene.items = (0..).zip(places).map(|(mesh, world)| {
            DrawItem { mesh: MeshHandle(mesh), world, visible: true, class: 0, part: None }
        }).collect();
        (self.scene.meshes, self.scene.material_pages) = (meshes, pages);
        (self.known, self.ghost) = (known, None);
        Ok(())
    }

    fn model(&mut self, name: &str, models: &mut ModelResolver) -> Option<&SourceMesh> {
        if !self.models.contains_key(name) {
            let mesh = models.textured(name).filter(|mesh| !mesh.indices.is_empty()).map(SourceMesh::from_textured);
            self.models.insert(name.to_string(), mesh);
        }
        self.models.get(name).and_then(Option::as_ref)
    }

    /// Draw the model `name` at a point although it is not in the level, or
    /// stop doing so.
    pub fn show_ghost(&mut self, ghost: Option<(&str, [i16; 3])>, models: &mut ModelResolver) {
        let own = self.objects.len() + 1;
        let name = ghost.map(|(name, _)| name.to_string());
        if self.ghost != name {
            self.scene.meshes.truncate(own);
            self.scene.items.truncate(own);
            if let Some(name) = &name {
                let mesh = shown(&ObjectRecord::default(), self.model(name, models)).mesh;
                self.scene.meshes.push(remap_mesh(&mesh, &mut self.scene.material_pages, &mut self.known));
                self.scene.items.push(DrawItem { mesh: MeshHandle(own as u32), world: [0; 3], visible: true, class: 0, part: None });
            }
            self.ghost = name;
        }
        if let (Some(item), Some((_, place))) = (self.scene.items.get_mut(own), ghost) {
            item.world = place.map(i32::from);
        }
    }

    pub fn mvp(&self) -> [[f32; 4]; 4] {
        self.camera.mvp(self.aspect)
    }

    /// Where a point of the world is in the view, from -1 to 1 with y up, or
    /// nothing when it is behind the camera.
    pub fn project(&self, point: [f32; 3]) -> Option<[f32; 2]> {
        let mvp = self.mvp();
        let [x, y, z] = self.scene.transform.apply(point);
        let clip = |row: usize| mvp[0][row] * x + mvp[1][row] * y + mvp[2][row] * z + mvp[3][row];
        let depth = clip(3);
        (depth > 0.01).then(|| [clip(0) / depth, clip(1) / depth])
    }

    pub fn ray(&self, [x, y]: [f32; 2]) -> Option<Ray> {
        Ray::through(&self.mvp(), &self.scene.transform, x, y)
    }

    /// The nearest thing on the ray, and how far it is.
    pub fn hit(&self, ray: &Ray) -> Option<(Hit, f32)> {
        let room = self.hit_room(ray).map(|at| (Hit::Room, at));
        let objects = self.objects.iter().enumerate().filter_map(|(index, object)| {
            let mesh = &object.mesh;
            Some((Hit::Object(index), ray.mesh(&mesh.positions, &mesh.indices, object.place)?))
        });
        objects.chain(room).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Where the ray meets the room itself.
    pub fn hit_room(&self, ray: &Ray) -> Option<f32> {
        ray.mesh(&self.room.positions, &self.room.indices, [0.0; 3])
    }

    /// The highest floor under a point, looked for from a step above it.
    pub fn floor(&self, [x, y, z]: [i32; 3]) -> Option<i32> {
        self.floors.ground_height(x, y, z + STEP)
    }

    /// The corners of the box around an object: bit 0 of the number is the high
    /// side along x, bit 1 along y, bit 2 along z.
    pub fn corners(&self, object: usize) -> Option<[[f32; 3]; 8]> {
        let Shown { low, high, place, .. } = self.objects.get(object)?;
        Some(std::array::from_fn(|corner| {
            std::array::from_fn(|axis| place[axis] + if corner >> axis & 1 == 0 { low[axis] } else { high[axis] })
        }))
    }

    pub fn look_at(&mut self, object: usize) {
        if let Some(corners) = self.corners(object) {
            let middle = std::array::from_fn(|axis| (corners[0][axis] + corners[7][axis]) / 2.0);
            self.look_from_near(middle);
        }
    }

    /// Look at a point from the side with the most room between the walls.
    fn look_from_near(&mut self, point: [f32; 3]) {
        let free = |side: usize| {
            let (sin, cos) = (side as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            let ray = Ray { from: point, step: [-sin * FOCUS.0, -cos * FOCUS.0, FOCUS.1] };
            // Stay clear of the wall behind.
            let wall = ray.mesh(&self.room.positions, &self.room.indices, [0.0; 3]).unwrap_or(f32::INFINITY);
            (ray, (wall * 0.85).min(1.0))
        };
        let (ray, distance) = (1..8).map(free).fold(free(0), |best, next| if next.1 > best.1 { next } else { best });
        let transform = &self.scene.transform;
        self.camera = FlyCamera::looking_at_with_up(transform.apply(ray.at(distance)), transform.apply(point), true);
    }

    /// Fly for a time, as fast in a small level as in a big one.
    pub fn fly(&mut self, forward: f32, strafe: f32, rise: f32, seconds: f32, fast: bool) {
        let pace = SPEED * self.scene.transform.scale / render::FLY_SPEED;
        self.camera.fly(forward * pace, strafe * pace, rise * pace, seconds, fast);
    }
}

fn room(open: &Document) -> Result<SourceMesh, String> {
    level::unit_room_mesh(open.bytes.clone()).map(SourceMesh::from_room).map_err(|error| error.to_string())
}

/// The model turned as the record says, or a box.
fn shown(object: &ObjectRecord, model: Option<&SourceMesh>) -> Shown {
    let mut mesh = model.cloned().unwrap_or_else(marker);
    let [a, b, c] = object.rotation.map(f32::from);
    let turn = pose::rotation_from_binary_angles(a, b, c);
    for position in &mut mesh.positions {
        let point = *position;
        *position = std::array::from_fn(|row| (0..3).map(|column| turn[row][column] * point[column]).sum());
    }
    let edge = |pick: fn(f32, f32) -> f32, from: f32| -> [f32; 3] {
        std::array::from_fn(|axis| mesh.positions.iter().map(|position| position[axis]).fold(from, pick))
    };
    let (low, high) = (edge(f32::min, f32::INFINITY), edge(f32::max, f32::NEG_INFINITY));
    Shown { mesh, place: object.position.map(f32::from), low, high }
}

fn marker() -> SourceMesh {
    let positions: Vec<[f32; 3]> =
        (0..8).map(|corner| std::array::from_fn(|axis| if corner >> axis & 1 == 0 { -MARKER } else { MARKER })).collect();
    let quads = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
    let indices = quads.iter().flat_map(|[a, b, c, d]| [*a, *b, *c, *a, *c, *d]).collect();
    SourceMesh { uvs: vec![[0; 2]; 8], material_indices: vec![1; 8], pages: Vec::new(), positions, indices }
}

#[cfg(test)]
mod tests {
    use super::{marker, shown};
    use crate::level::ObjectRecord;

    #[test]
    fn an_object_is_drawn_turned_and_boxed() {
        let mut beam = marker();
        // A beam towards -y, where an unturned body looks.
        beam.positions.iter_mut().for_each(|point| point[1] = if point[1] < 0.0 { -900.0 } else { 0.0 });
        let record = ObjectRecord { position: [5, 6, 7], rotation: [0, 0, 1024], ..ObjectRecord::default() };
        let turned = shown(&record, Some(&beam));
        assert_eq!(turned.place, [5.0, 6.0, 7.0]);
        let facing = crate::engine::perception::turned([0, -1, 0], 1024);
        assert_eq!(facing, [4096, 0], "a quarter turn looks to +x");
        assert_eq!((turned.low[0].round(), turned.high[0].round()), (0.0, 900.0));
    }
}
