//! The compass of a running game (`docs/notes/compass.md`): a ring that turns
//! with the camera, a still arrow and a light behind them.

use crate::engine::realm::MORPH_DONE;

/// Angles go 4096 to a turn.
const TURN: f32 = 4096.0;
/// The light of each realm.
const LIGHTS: [[f32; 3]; 2] = [[0.0; 3], [0.0, 140.0, 100.0]];
/// From here on a shift shows the ring of the realm it goes to.
const NEW_RING: i16 = 250;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Compass {
    light: [f32; 3],
    spectral: bool,
}

/// How much of the old light a frame of a shift keeps.
fn kept(time: i16) -> f32 {
    let time = f32::from(time);
    let kept = if time <= 500.0 { 1000.0 - (2.0 * time).powi(3) / 2.0e6 } else { (2000.0 - 2.0 * time).powi(3) / 2.0e6 };
    kept / 1000.0
}

impl Compass {
    /// One frame of the game: how far the shift is, and the realm it leaves (the
    /// realm that is there when it is done).
    pub fn tick(&mut self, time: i16, spectral: bool) {
        let done = time == MORPH_DONE;
        self.spectral = spectral ^ (!done && time >= NEW_RING);
        let light = LIGHTS[usize::from(spectral == done)];
        let keeps = if done { 0.0 } else { kept(time) };
        self.light = [0, 1, 2].map(|part| light[part] + (self.light[part] - light[part]) * keeps);
    }

    /// Red, green and blue in the middle of the light, 0 to 255.
    pub fn light(&self) -> [f32; 3] {
        self.light
    }

    pub fn spectral(&self) -> bool {
        self.spectral
    }
}

/// How far the ring turns, clockwise in radians, when a camera at `eye` looks at
/// `target`. North is up when it looks down the second axis.
pub fn turn(eye: [f32; 3], target: [f32; 3]) -> f32 {
    (target[1] - eye[1]).atan2(target[0] - eye[0]) + 1024.0 / TURN * std::f32::consts::TAU
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn north_is_up_down_the_second_axis_and_to_the_right_along_the_first() {
        assert!(turn([0.0; 3], [0.0, -5.0, 0.0]).abs() < 1e-5);
        assert!((turn([0.0; 3], [5.0, 0.0, 3.0]) - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn a_shift_changes_the_ring_early_and_the_light_little_by_little() {
        let mut compass = Compass::default();
        compass.tick(MORPH_DONE, false);
        assert_eq!((compass.spectral(), compass.light()), (false, [0.0; 3]));
        compass.tick(100, false);
        let early = compass.light()[1];
        assert!(!compass.spectral() && early > 0.0 && early < 5.0);
        compass.tick(600, false);
        assert!(compass.spectral() && compass.light()[1] > 50.0);
        compass.tick(MORPH_DONE, true);
        assert_eq!((compass.spectral(), compass.light()), (true, [0.0, 140.0, 100.0]));
    }

    #[test]
    fn half_of_a_shift_keeps_half() {
        assert_eq!([0, 500, 1000].map(kept), [1.0, 0.5, 0.0]);
    }
}
