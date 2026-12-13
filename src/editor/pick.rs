//! What the pointer is on, in world units.

use crate::engine::scene::SceneTransform;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub from: [f32; 3],
    /// Not of unit length: hit distances count in this step.
    pub step: [f32; 3],
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The direction a triangle faces, 1 long.
pub fn normal([a, b, c]: [[f32; 3]; 3]) -> [f32; 3] {
    let normal = cross(sub(b, a), sub(c, a));
    let length = dot(normal, normal).sqrt().max(f32::MIN_POSITIVE);
    normal.map(|value| value / length)
}

pub fn area([a, b, c]: [[f32; 3]; 3]) -> f32 {
    let normal = cross(sub(b, a), sub(c, a));
    dot(normal, normal).sqrt() / 2.0
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Ray {
    /// The ray through a point of the view, `x` and `y` from -1 to 1 with `y` up.
    pub fn through(mvp: &[[f32; 4]; 4], transform: &SceneTransform, x: f32, y: f32) -> Option<Self> {
        // A point p is on it when row0(p) = x row3(p) and row1(p) = y row3(p):
        // two planes, which meet in the line. The eye is where all three rows
        // are 0.
        let row = |row: usize| [mvp[0][row], mvp[1][row], mvp[2][row], mvp[3][row]];
        let (across, up, depth) = (row(0), row(1), row(3));
        let plane = |side: [f32; 4], at: f32| -> [f32; 3] { std::array::from_fn(|axis| side[axis] - at * depth[axis]) };
        let direction = cross(plane(up, y), plane(across, x));
        let facing = dot(direction, [depth[0], depth[1], depth[2]]);
        let direction = direction.map(|value| value / facing);
        let eye = solve([across, up, depth])?;
        let from = std::array::from_fn(|axis| eye[axis] / transform.scale + transform.center[axis]);
        let step = direction.map(|value| value / transform.scale);
        step.iter().all(|value| value.is_finite()).then_some(Self { from, step })
    }

    pub fn at(&self, distance: f32) -> [f32; 3] {
        std::array::from_fn(|axis| self.from[axis] + self.step[axis] * distance)
    }

    /// Where it meets a triangle, from either side.
    pub fn triangle(&self, [a, b, c]: [[f32; 3]; 3]) -> Option<f32> {
        let (ab, ac) = (sub(b, a), sub(c, a));
        let p = cross(self.step, ac);
        let det = dot(ab, p);
        if det == 0.0 {
            return None;
        }
        let from = sub(self.from, a);
        let u = dot(from, p) / det;
        let q = cross(from, ab);
        let (v, distance) = (dot(self.step, q) / det, dot(ac, q) / det);
        (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0).then_some(distance)
    }

    /// The nearest hit on a mesh that stands at `place`, and the face it is on.
    pub fn mesh(&self, positions: &[[f32; 3]], indices: &[u32], place: [f32; 3]) -> Option<(f32, usize)> {
        let local = Self { from: sub(self.from, place), step: self.step };
        indices
            .chunks_exact(3)
            .enumerate()
            .filter_map(|(index, face)| Some((local.triangle([0, 1, 2].map(|corner| positions[face[corner] as usize]))?, index)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Where it meets the level `height`.
    pub fn height(&self, height: f32) -> Option<f32> {
        let distance = (height - self.from[2]) / self.step[2];
        (distance.is_finite() && distance > 0.0).then_some(distance)
    }
}

/// The point where the three planes `[a, b, c, d]` are 0.
fn solve(planes: [[f32; 4]; 3]) -> Option<[f32; 3]> {
    let normal = planes.map(|[a, b, c, _]| [a, b, c]);
    let det = dot(normal[0], cross(normal[1], normal[2]));
    let parts = [cross(normal[1], normal[2]), cross(normal[2], normal[0]), cross(normal[0], normal[1])];
    let point: [f32; 3] =
        std::array::from_fn(|axis| -(0..3).map(|plane| planes[plane][3] * parts[plane][axis]).sum::<f32>() / det);
    point.iter().all(|value| value.is_finite()).then_some(point)
}

#[cfg(test)]
mod tests {
    use super::Ray;
    use crate::engine::scene::SceneTransform;
    use crate::render::FlyCamera;

    /// A camera 1000 units south of the origin, looking north.
    fn ray(x: f32, y: f32) -> Ray {
        let transform = SceneTransform { center: [0.0, 1000.0, 0.0], scale: 0.001 };
        let mvp = FlyCamera::looking_at_with_up([0.0, -2.0, 0.0], [0.0; 3], true).mvp(1.0);
        Ray::through(&mvp, &transform, x, y).expect("a ray")
    }

    #[test]
    fn a_ray_starts_at_the_eye_and_goes_through_the_pointer() {
        let middle = ray(0.0, 0.0);
        assert!((middle.from[1] + 1000.0).abs() < 1.0 && middle.from[0].abs() < 1.0, "{middle:?}");
        let at = |ray: Ray| ray.at((0.0 - ray.from[1]) / ray.step[1]);
        assert!(at(middle)[2].abs() < 1.0);
        assert!(middle.step[1] > 0.0, "forward");
        assert!(at(ray(0.5, 0.0))[0] > 100.0, "right is +x");
        assert!(at(ray(0.0, 0.5))[2] > 100.0, "up is +z");
    }

    #[test]
    fn the_nearest_face_of_a_mesh_is_hit_from_either_side() {
        let wall = [[-50.0, 0.0, -50.0], [50.0, 0.0, -50.0], [0.0, 0.0, 50.0]];
        let mesh: Vec<[f32; 3]> = wall.iter().chain(&wall.map(|[x, _, z]| [x, 200.0, z])).copied().collect();
        let hit = |indices: &[u32], place| ray(0.0, 0.0).mesh(&mesh, indices, place).map(|(at, face)| (ray(0.0, 0.0).at(at)[1].round(), face));
        assert_eq!(hit(&[3, 4, 5, 0, 1, 2], [0.0; 3]), Some((0.0, 1)));
        assert_eq!(hit(&[5, 4, 3], [0.0, 10.0, 0.0]), Some((210.0, 0)));
        assert_eq!(hit(&[0, 1, 2], [200.0, 0.0, 0.0]), None, "beside it");
        assert_eq!(hit(&[0, 1, 2], [0.0, -2000.0, 0.0]), None, "behind the eye");
    }

    #[test]
    fn a_level_height_is_hit_only_ahead() {
        let down = ray(0.0, -0.5);
        let floor = down.at(down.height(-100.0).expect("ahead"));
        assert!((floor[2] + 100.0).abs() < 1.0);
        assert_eq!(down.height(100.0), None);
    }
}
