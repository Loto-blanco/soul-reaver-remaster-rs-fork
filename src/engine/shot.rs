//! Authored cutscene camera shots: what a scene's camera does between cuts.
//!
//! A shot is either still or a move between two eyes, with a fixed look
//! direction, played over a time window. `--cutscene` uses the shot list of the
//! loaded unit when the scene has one (`docs/notes/cutscene-shots.md`) instead
//! of the campath chain. Times are milliseconds of the cutscene clock, which is
//! the dialogue clock (`crate::engine::cutscene::elapsed_ms`).

use crate::engine::cutscene::elapsed_ms;

/// How a shot's progress runs from 0 to 1 over its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    /// Constant speed: `s = t`.
    Linear,
    /// Ease in and out: `s = 3t^2 - 2t^3`.
    Smoothstep,
}

impl Easing {
    fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Easing::Linear => t,
            Easing::Smoothstep => t * t * (3.0 - 2.0 * t),
        }
    }
}

/// One camera shot: still when `from == to`, otherwise a move with one fixed
/// look direction for its whole window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    pub start_ms: u64,
    pub end_ms: u64,
    pub from: [f32; 3],
    pub to: [f32; 3],
    /// The direction the camera looks along (the forward vector), constant
    /// across the shot.
    pub look: [f32; 3],
    pub easing: Easing,
}

impl Shot {
    /// Whether the eye does not move: a still shot.
    pub fn is_still(&self) -> bool {
        self.from == self.to
    }
}

/// The measured shot list of the `train2` scene `UND` - Raziel's "I have no
/// desire for blood" cutscene.
///
/// Six shots captured from the original (`docs/notes/cutscene-shots.md`): four
/// moves and two stills. The first move is linear, the second eases in and out,
/// and the last three are approximated with the same ease (the original moves
/// are curved there; the endpoints and the look directions are the measured
/// values).
///
/// The values are in `train2`'s own world frame, Z-up as stored: its floor sits
/// around z = -1220 (not 0 as in `under1`), and every eye below clears that
/// floor. No axis conversion is applied.
const TRAIN2: [Shot; 6] = [
    Shot {
        start_ms: 0,
        end_ms: 2535,
        from: [2457.0, 1153.0, -117.0],
        to: [1663.0, 736.0, -117.0],
        look: [-0.985, -0.083, 0.153],
        easing: Easing::Linear,
    },
    Shot {
        start_ms: 2535,
        end_ms: 10799,
        from: [-672.0, -72.0, -449.0],
        to: [-672.0, -72.0, -449.0],
        look: [0.453, 0.794, 0.407],
        easing: Easing::Linear,
    },
    Shot {
        start_ms: 10799,
        end_ms: 17466,
        from: [-4020.0, -1748.0, -236.0],
        to: [-3329.0, -2429.0, -193.0],
        look: [0.858, 0.505, 0.092],
        easing: Easing::Smoothstep,
    },
    Shot {
        start_ms: 17466,
        end_ms: 22309,
        from: [70.0, 480.0, -69.0],
        to: [-80.0, 408.0, -122.0],
        look: [-0.9, -0.431, -0.069],
        easing: Easing::Smoothstep,
    },
    Shot {
        start_ms: 22309,
        end_ms: 33371,
        from: [-2089.0, 1287.0, 203.0],
        to: [-827.0, 674.0, 203.0],
        look: [-0.135, -0.991, 0.003],
        easing: Easing::Smoothstep,
    },
    Shot {
        start_ms: 33371,
        end_ms: 61303,
        from: [791.0, 614.0, 310.0],
        to: [791.0, 614.0, 310.0],
        look: [-0.919, -0.145, -0.367],
        easing: Easing::Linear,
    },
];

/// A list of shots played in order: the active shot is the last one whose
/// window has started, so a cut lands on its first tick and gaps hold the
/// previous shot's end position.
#[derive(Debug, Clone, PartialEq)]
pub struct ShotCamera {
    shots: Vec<Shot>,
}

impl ShotCamera {
    /// `None` when the list is empty: there is no shot to play.
    pub fn new(shots: Vec<Shot>) -> Option<Self> {
        (!shots.is_empty()).then_some(Self { shots })
    }

    /// The measured shot list of a unit's scene token, when one exists.
    pub fn for_scene(unit: &str, token: &str) -> Option<Self> {
        match (unit, token) {
            ("train2", "UND") => Some(Self {
                shots: TRAIN2.to_vec(),
            }),
            _ => None,
        }
    }

    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    /// The active shot at `ms`: the last one that has started.
    fn index(&self, ms: u64) -> usize {
        let mut index = 0;
        for (position, shot) in self.shots.iter().enumerate() {
            if shot.start_ms <= ms {
                index = position;
            } else {
                break;
            }
        }
        index
    }

    /// The camera eye at `tick` on the cutscene clock.
    pub fn eye(&self, tick: u64) -> [f32; 3] {
        let shot = &self.shots[self.index(elapsed_ms(tick))];
        let ms = elapsed_ms(tick);
        let span = shot.end_ms.saturating_sub(shot.start_ms);
        let t = if span == 0 {
            1.0
        } else {
            (ms.saturating_sub(shot.start_ms) as f32) / (span as f32)
        };
        let s = shot.easing.apply(t);
        [
            shot.from[0] + (shot.to[0] - shot.from[0]) * s,
            shot.from[1] + (shot.to[1] - shot.from[1]) * s,
            shot.from[2] + (shot.to[2] - shot.from[2]) * s,
        ]
    }

    /// The point the camera looks at: the eye plus the active shot's direction.
    pub fn target(&self, tick: u64) -> [f32; 3] {
        let eye = self.eye(tick);
        let shot = &self.shots[self.index(elapsed_ms(tick))];
        [
            eye[0] + shot.look[0],
            eye[1] + shot.look[1],
            eye[2] + shot.look[2],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{Easing, Shot, ShotCamera};

    fn shot(start_ms: u64, end_ms: u64, from: [f32; 3], to: [f32; 3], look: [f32; 3], easing: Easing) -> Shot {
        Shot { start_ms, end_ms, from, to, look, easing }
    }

    #[test]
    fn a_linear_shot_moves_at_constant_speed() {
        let camera = ShotCamera::new(vec![shot(
            0,
            1000,
            [0.0, 0.0, 0.0],
            [100.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            Easing::Linear,
        )])
        .unwrap();
        // 500 ms is tick 30 on the 60 Hz cutscene clock.
        let eye = camera.eye(30);
        assert!((eye[0] - 50.0).abs() < 1e-3, "midpoint at half time, got {eye:?}");
        assert!(camera.eye(15)[0] < camera.eye(30)[0], "advances with the tick");
    }

    #[test]
    fn a_smoothstep_shot_eases_in_and_out() {
        let camera = ShotCamera::new(vec![shot(
            0,
            1000,
            [0.0, 0.0, 0.0],
            [100.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            Easing::Smoothstep,
        )])
        .unwrap();
        // 250 ms = tick 15; smoothstep(0.25) = 0.15625.
        let quarter = camera.eye(15)[0];
        assert!((quarter - 15.625).abs() < 0.05, "got {quarter}");
        assert!((camera.eye(30)[0] - 50.0).abs() < 1e-3, "halfway at half time");
    }

    #[test]
    fn a_still_shot_keeps_its_eye_and_direction() {
        let camera = ShotCamera::new(vec![shot(
            0,
            5000,
            [10.0, 20.0, 30.0],
            [10.0, 20.0, 30.0],
            [0.0, 1.0, 0.0],
            Easing::Linear,
        )])
        .unwrap();
        assert!(camera.shots()[0].is_still());
        assert_eq!(camera.eye(0), [10.0, 20.0, 30.0]);
        assert_eq!(camera.eye(600), [10.0, 20.0, 30.0]);
        assert_eq!(camera.target(600), [10.0, 21.0, 30.0]);
    }

    #[test]
    fn a_ticks_window_selects_the_shot_that_owns_it() {
        let camera = ShotCamera::new(vec![
            shot(0, 1000, [0.0; 3], [10.0, 0.0, 0.0], [1.0, 0.0, 0.0], Easing::Linear),
            shot(1000, 2000, [500.0, 0.0, 0.0], [500.0, 0.0, 0.0], [-1.0, 0.0, 0.0], Easing::Linear),
        ])
        .unwrap();
        // Tick 59 is 983 ms: still the first shot, almost at its end.
        assert!(camera.eye(59)[0] < 10.0 && camera.eye(59)[0] > 9.0);
        // Tick 60 is 1000 ms: the cut has landed on the second shot's start.
        assert_eq!(camera.eye(60), [500.0, 0.0, 0.0]);
        assert_eq!(camera.target(60), [499.0, 0.0, 0.0], "the look direction changes with the cut");
    }

    #[test]
    fn past_the_last_shot_the_final_position_holds() {
        let camera = ShotCamera::new(vec![
            shot(0, 1000, [0.0; 3], [10.0, 0.0, 0.0], [1.0, 0.0, 0.0], Easing::Linear),
            shot(1000, 2000, [10.0, 0.0, 0.0], [20.0, 0.0, 0.0], [1.0, 0.0, 0.0], Easing::Linear),
        ])
        .unwrap();
        assert_eq!(camera.eye(120), [20.0, 0.0, 0.0]);
        assert_eq!(camera.eye(10_000), [20.0, 0.0, 0.0]);
    }

    #[test]
    fn an_empty_shot_list_is_no_camera() {
        assert!(ShotCamera::new(Vec::new()).is_none());
    }

    #[test]
    fn only_the_measured_scene_resolves_a_shot_list() {
        let camera = ShotCamera::for_scene("train2", "UND").expect("the train2 scene has shots");
        assert_eq!(camera.shots().len(), 6);
        assert!(camera.shots().iter().filter(|shot| shot.is_still()).count() == 2);
        assert!(ShotCamera::for_scene("train2", "ORC").is_none());
        assert!(ShotCamera::for_scene("under1", "UND").is_none());
        assert!(ShotCamera::for_scene("chrono", "UND").is_none());
    }

    #[test]
    fn the_train2_list_starts_at_the_first_shot_and_is_contiguous() {
        let camera = ShotCamera::for_scene("train2", "UND").unwrap();
        let shots = camera.shots();
        assert_eq!(shots[0].start_ms, 0);
        for pair in shots.windows(2) {
            assert_eq!(pair[0].end_ms, pair[1].start_ms, "shots meet without a gap");
        }
        assert_eq!(shots.last().unwrap().end_ms, 61303, "the last shot holds to the scene's end");
    }
}
