//! Raziel swimming (`docs/notes/swimming.md`).
//!
//! With the swim ability, in material, deep water does not drive him out.
//! He sinks while the water damps his fall, floats, and kicks his way
//! along his body under water. Near the surface he treads water and swims
//! along it, and where the floor comes near the surface he stands up.
//!
//! Positions here are his bone 1 (the pelvis), in 1/4096 units, because
//! the original measures the water against that bone.

use crate::engine::collision::CollisionMesh;
use crate::engine::monster_fight::Play;
use crate::engine::climb;
use crate::player_moves::{Gait, SwimTuning, Swims};

/// Bone 1 deeper than this under the water: he swims (or drowns).
pub const SWIM_DEPTH: i32 = 256;
/// The floor less than this under the water: he can stand.
pub const WADE_DEPTH: i32 = 416;
/// Bone 1 less than this under the water: he is at the surface.
pub const TREAD_DEPTH: i32 = 112;
/// At the surface the tread holds bone 1 this far under the water.
pub const SURFACE_DEPTH: i32 = 96;
/// His tilt as he reaches the surface (`ExtraRot.x`).
const SURFACE_TILT: i64 = 128;
/// A 60 Hz tick is half a 1/30 s frame.
const T: i64 = 0x800;
const MAX_SPEED: i64 = 256;
/// The stick turns him 32 and tilts him 48 per 1/30 s frame.
const TURN: i64 = 32;
const TILT: i64 = 48;
const MAX_TILT: i64 = 0x800;
/// The kick's alarm: 1500 clip time units, after its 5 blend frames.
const KICK_ALARM_TICKS: u64 = (500 + 1500) / 50;

/// Where he is in the water.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The water damps the fall that brought him in.
    Sink,
    Under,
    Surface,
}

/// The swim clip playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stroke {
    Float,
    FloatAfterKick,
    Kick,
    Stroke,
    Tread,
    SurfKick,
    SurfStroke,
}

impl Stroke {
    pub fn gait(self, swims: &Swims) -> &Gait {
        match self {
            Self::Float => &swims.float,
            Self::FloatAfterKick => &swims.float_after_kick,
            Self::Kick => &swims.kick,
            Self::Stroke => &swims.stroke,
            Self::Tread => &swims.tread,
            Self::SurfKick => &swims.surf_kick,
            Self::SurfStroke => &swims.surf_stroke,
        }
    }
}

/// One tick of the player's buttons.
#[derive(Debug, Clone, Copy, Default)]
pub struct Buttons {
    /// The move keys, `[right, forward]`.
    pub stick: [i32; 2],
    pub jump_pressed: bool,
    pub jump_held: bool,
}

/// What the water does with him this tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Swims,
    /// He came out of the water rising (the fall state, with this upward
    /// speed).
    Falls(i64),
    /// The floor is near the surface: he stands up.
    Stands,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swim {
    pub phase: Phase,
    /// Bone 1, in 1/4096 units.
    pub pelvis: [i64; 3],
    /// His tilt: `0` upright, `0x400` level, `0x800` head down.
    pub pitch: i64,
    pub facing: i64,
    /// His speed along his body (1/4096 units per 1/30 s frame), its
    /// acceleration (units per frame) and the speed it stops at (units).
    speed: i64,
    accel: i64,
    target: i64,
    /// While sinking: the fall's velocity (forward along `facing`, up; in
    /// 1/4096) and the damping.
    sink: [i64; 2],
    sink_accel: [i64; 2],
    pub stroke: Stroke,
    pub play: Play,
    plays: u64,
    /// Ticks since the clip started.
    ticks: u64,
    /// A kick asked for while kicking.
    queued: bool,
}

/// `instance->Accl = damp(Vel, damping)` (`SetDampingPhysics`).
fn damp(velocity: i64, damping: i64) -> i64 {
    let mut temp = velocity * damping;
    if temp < 0 {
        temp += 0xFFF;
    }
    -(temp >> 12)
}

/// One `PhysicsMove` step of a velocity (kept in 1/4096 so the half
/// frames add up), then `PHYSICS_StopIfCloseToTarget`. Returns the travel
/// in 1/4096 units.
fn integrate(speed: &mut i64, accel: &mut i64, target: i64) -> i64 {
    let gained = *accel * T;
    let travel = *speed * T / 4096 + gained * T / 8192;
    *speed = (*speed + gained).clamp(-MAX_SPEED << 12, MAX_SPEED << 12);
    if (*accel < 0 && *speed <= target << 12) || (*accel > 0 && *speed >= target << 12) {
        *accel = 0;
        *speed = target << 12;
    }
    travel
}

/// A forward travel along `facing`, in the world, both in 1/4096 units.
fn ahead(facing: i64, travel: i64) -> [i64; 2] {
    let (sin, cos) = sin_cos(facing + 0x400);
    // His forward is his model's `-y`.
    [travel * sin / 4096, -travel * cos / 4096]
}

/// `rsin`/`rcos` of a binary angle, in 1/4096.
fn sin_cos(angle: i64) -> (i64, i64) {
    let radians = angle as f64 / 4096.0 * std::f64::consts::TAU;
    ((radians.sin() * 4096.0).round() as i64, (radians.cos() * 4096.0).round() as i64)
}

impl Swim {
    /// He goes under with the fall's velocity: forward `speed` along
    /// `facing` and `rise` up (units per 1/30 s frame).
    pub fn sink(swims: &Swims, pelvis: [i32; 3], facing: i64, speed: i64, rise: i64) -> Self {
        let damping = swims.tuning.fall_damping;
        let mut swim = Self {
            phase: Phase::Sink,
            pelvis: pelvis.map(|part| i64::from(part) << 12),
            pitch: 0,
            facing,
            speed: 0,
            accel: 0,
            target: 0,
            sink: [speed << 12, rise << 12],
            sink_accel: [damp(speed, damping), damp(rise, damping)],
            stroke: Stroke::Float,
            play: Play::new(0, &swims.float.motion, true, 0),
            plays: 0,
            ticks: 0,
            queued: false,
        };
        swim.switch(swims, Stroke::Float);
        swim
    }

    /// His speed along his body, in units per 1/30 s frame.
    pub fn speed(&self) -> i64 {
        self.speed >> 12
    }

    pub fn pelvis(&self) -> [i32; 3] {
        self.pelvis.map(|part| (part >> 12) as i32)
    }

    /// His root, for a body tilted about bone 1 `pelvis` high.
    pub fn root(&self, pelvis: i32) -> [i32; 3] {
        let (sin, cos) = sin_cos(self.pitch);
        let local = [0, (i64::from(pelvis) * sin >> 12) as i32, -(i64::from(pelvis) * cos >> 12) as i32];
        climb::point(self.pelvis(), self.facing, local)
    }

    fn switch(&mut self, swims: &Swims, stroke: Stroke) {
        self.plays += 1;
        self.stroke = stroke;
        self.ticks = 0;
        self.play = Play::new(stroke.gait(swims).clips[0], &stroke.gait(swims).motion, true, self.plays);
    }

    /// `razSetSwimVelocity`.
    fn set_velocity(&mut self, target: i64, accel: i64) {
        self.target = target;
        self.accel = if target << 12 < self.speed { -accel } else { accel };
    }

    fn start_under(&mut self, swims: &Swims) {
        self.phase = Phase::Under;
        self.set_velocity(0, swims.tuning.under_deceleration);
        self.switch(swims, Stroke::Float);
    }

    fn start_surface(&mut self, swims: &Swims) {
        self.phase = Phase::Surface;
        self.pitch = SURFACE_TILT;
        self.set_velocity(0, swims.tuning.surf_acceleration_out);
        self.switch(swims, Stroke::Tread);
    }

    /// `SteerSwim`: the stick's direction turns and tilts him.
    fn steer(&mut self, stick: [i32; 2]) {
        let Some(angle) = crate::engine::player_physics::direction_angle(stick) else { return };
        // The original's stick angle is ours plus a quarter turn.
        let (sin, cos) = sin_cos(angle);
        self.facing = (self.facing - (TURN * T / 4096) * cos / 4096) & 0xFFF;
        self.pitch = (self.pitch + (TILT * T / 4096) * sin / 4096).clamp(0, MAX_TILT);
    }

    /// One tick in `water` (its level), moving through `world`.
    pub fn tick(&mut self, swims: &Swims, buttons: Buttons, water: i32, world: &CollisionMesh) -> Out {
        let tuning = &swims.tuning;
        let before = self.pelvis();
        match self.phase {
            Phase::Sink => {
                let mut travel = [0; 2];
                for axis in 0..2 {
                    travel[axis] = integrate(&mut self.sink[axis], &mut self.sink_accel[axis], 0);
                }
                let step = ahead(self.facing, travel[0]);
                self.pelvis[0] += step[0];
                self.pelvis[1] += step[1];
                self.pelvis[2] += travel[1];
                if self.sink[1] == 0 {
                    self.start_under(swims);
                }
            }
            Phase::Under | Phase::Surface => {
                if buttons.stick != [0; 2] {
                    self.steer(buttons.stick);
                }
                if self.phase == Phase::Surface {
                    self.pitch = self.pitch.clamp(tuning.surf_min_rotation, tuning.surf_max_rotation);
                }
                self.press(tuning, swims, buttons);
                let travel = integrate(&mut self.speed, &mut self.accel, self.target);
                let (sin, cos) = sin_cos(self.pitch);
                let step = ahead(self.facing, travel * sin / 4096);
                self.pelvis[0] += step[0];
                self.pelvis[1] += step[1];
                if self.phase == Phase::Under {
                    self.pelvis[2] += travel * cos / 4096;
                }
                self.play_on(tuning, swims, buttons);
            }
        }
        // Faces stop him.
        let after = self.pelvis();
        if after != before && world.line_face(before, after).is_some() {
            self.pelvis = before.map(|part| i64::from(part) << 12);
            self.speed = 0;
            self.sink = [0, self.sink[1]];
        }
        self.water(swims, water, world)
    }

    /// The jump button: a kick, or one more after this one.
    fn press(&mut self, tuning: &SwimTuning, swims: &Swims, buttons: Buttons) {
        if !buttons.jump_pressed {
            return;
        }
        let (kick, speed, accel) = match self.phase {
            Phase::Under => (Stroke::Kick, tuning.under_kick_velocity, tuning.under_kick_accel),
            _ => (Stroke::SurfKick, tuning.surf_velocity, tuning.surf_acceleration_in),
        };
        if self.stroke == kick {
            self.queued = true;
        } else {
            self.set_velocity(speed, accel);
            self.switch(swims, kick);
        }
    }

    /// The clip's tick, its alarm and its loop's end.
    fn play_on(&mut self, tuning: &SwimTuning, swims: &Swims, buttons: Buttons) {
        self.play.advance(&self.stroke.gait(swims).motion);
        self.ticks += 1;
        if self.stroke == Stroke::Kick && self.ticks == KICK_ALARM_TICKS {
            if buttons.jump_held {
                self.set_velocity(tuning.under_velocity, tuning.under_kick_decel);
            } else {
                self.set_velocity(0, tuning.under_deceleration);
            }
        }
        if !self.play.ended {
            return;
        }
        self.play.ended = false;
        match self.stroke {
            Stroke::Kick if self.queued => {
                self.queued = false;
                self.set_velocity(tuning.under_kick_velocity, tuning.under_kick_accel);
            }
            Stroke::Kick if buttons.jump_held => self.switch(swims, Stroke::Stroke),
            Stroke::Kick => {
                self.set_velocity(0, tuning.under_deceleration);
                self.switch(swims, Stroke::FloatAfterKick);
            }
            Stroke::Stroke if !buttons.jump_held => {
                self.set_velocity(0, tuning.under_deceleration);
                self.switch(swims, Stroke::Float);
            }
            Stroke::SurfKick if self.queued => {
                self.queued = false;
                self.set_velocity(tuning.surf_velocity, tuning.surf_acceleration_in);
            }
            Stroke::SurfKick if buttons.jump_held => self.switch(swims, Stroke::SurfStroke),
            Stroke::SurfKick => {
                self.set_velocity(0, tuning.surf_kick_decel);
                self.switch(swims, Stroke::Tread);
            }
            Stroke::SurfStroke if !buttons.jump_held => {
                self.set_velocity(0, tuning.surf_acceleration_out);
                self.switch(swims, Stroke::Tread);
            }
            _ => {}
        }
    }

    /// `PhysicsDefaultCheckSwimResponse` for the swim states.
    fn water(&mut self, swims: &Swims, water: i32, world: &CollisionMesh) -> Out {
        let pelvis = self.pelvis();
        let depth = pelvis[2] - water;
        match self.phase {
            Phase::Sink => Out::Swims,
            Phase::Under => {
                let rising = self.speed * sin_cos(self.pitch).1 > 0;
                if depth > 0 {
                    Out::Falls((self.speed * sin_cos(self.pitch).1 / 4096) >> 12)
                } else if -TREAD_DEPTH < depth && rising {
                    self.start_surface(swims);
                    self.water(swims, water, world)
                } else {
                    Out::Swims
                }
            }
            Phase::Surface => {
                self.pelvis[2] = i64::from(water - SURFACE_DEPTH) << 12;
                // The floor, on a line from just above bone 1 to four wade
                // depths under it.
                let pelvis = self.pelvis();
                let top = [pelvis[0], pelvis[1], pelvis[2] + TREAD_DEPTH];
                let bottom = [pelvis[0], pelvis[1], pelvis[2] - 4 * WADE_DEPTH];
                let floor = match world.line_face(top, bottom) {
                    Some((at, _)) => f64::from(top[2]) + at * f64::from(bottom[2] - top[2]),
                    None => f64::from(bottom[2]),
                };
                if floor - f64::from(water) > -f64::from(WADE_DEPTH) {
                    Out::Stands
                } else {
                    Out::Swims
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::monster_moves::MonsterClip;

    pub(crate) fn swims() -> Swims {
        let gait = |clip: usize| Gait {
            clips: [clip; 3],
            blend: 0,
            looping: true,
            motion: MonsterClip { speed: 0x1000, blend: 0, start: 0, key_time: 100, tail: 100, root: vec![[0; 3]; 41] },
        };
        Swims {
            tuning: SwimTuning {
                fall_damping: 320,
                under_deceleration: 2,
                under_kick_velocity: 48,
                under_kick_accel: 8,
                under_velocity: 36,
                under_kick_decel: 3,
                surf_velocity: 24,
                surf_acceleration_in: 8,
                surf_acceleration_out: 2,
                surf_min_rotation: 256,
                surf_max_rotation: 512,
                surf_kick_decel: 3,
            },
            float: gait(63),
            float_after_kick: gait(63),
            kick: gait(68),
            stroke: gait(60),
            tread: gait(61),
            surf_kick: gait(66),
            surf_stroke: gait(62),
        }
    }

    fn open_water() -> CollisionMesh {
        CollisionMesh::default()
    }

    #[test]
    fn the_water_damps_his_fall_then_he_floats() {
        let swims = swims();
        let mut swim = Swim::sink(&swims, [0, 0, -1000], 1024, 0, -100);
        let mut ticks = 0;
        while swim.phase == Phase::Sink {
            assert_eq!(swim.tick(&swims, Buttons::default(), 0, &open_water()), Out::Swims);
            ticks += 1;
        }
        // The damping is 7 a frame (3.5 a tick): 100 is gone in 29 ticks.
        assert_eq!(ticks, 29);
        assert_eq!(swim.stroke, Stroke::Float);
        assert!(swim.pelvis()[2] < -1000);
    }

    #[test]
    fn a_kick_takes_him_along_his_body() {
        let swims = swims();
        let mut swim = Swim::sink(&swims, [0, 0, -2000], 1024, 0, 0);
        swim.tick(&swims, Buttons::default(), 0, &open_water());
        assert_eq!(swim.phase, Phase::Under);
        // Upright, a kick takes him up.
        let kick = Buttons { jump_pressed: true, jump_held: true, ..Buttons::default() };
        swim.tick(&swims, kick, 0, &open_water());
        assert_eq!(swim.stroke, Stroke::Kick);
        let held = Buttons { jump_held: true, ..Buttons::default() };
        for _ in 0..KICK_ALARM_TICKS + 10 {
            swim.tick(&swims, held, 0, &open_water());
        }
        assert_eq!(swim.speed(), 36, "past the alarm, held, he slows to the swim speed");
        assert!(swim.pelvis()[2] > -2000);
        assert_eq!(swim.pelvis()[..2], [0, 0]);
    }

    #[test]
    fn forward_tilts_him_head_down_and_right_turns_him() {
        let swims = swims();
        let mut swim = Swim::sink(&swims, [0, 0, -2000], 1024, 0, 0);
        swim.tick(&swims, Buttons::default(), 0, &open_water());
        let forward = Buttons { stick: [0, 1], ..Buttons::default() };
        for _ in 0..200 {
            swim.tick(&swims, forward, 0, &open_water());
        }
        assert_eq!(swim.pitch, MAX_TILT);
        let right = Buttons { stick: [1, 0], ..Buttons::default() };
        swim.tick(&swims, right, 0, &open_water());
        assert_eq!(swim.facing, 1024 - 16);
    }

    #[test]
    fn rising_near_the_surface_he_treads_and_over_a_shallow_floor_he_stands() {
        let swims = swims();
        let mut swim = Swim::sink(&swims, [0, 0, -150], 1024, 0, 0);
        swim.tick(&swims, Buttons::default(), 0, &open_water());
        let kick = Buttons { jump_pressed: true, jump_held: true, ..Buttons::default() };
        let mut out = Out::Swims;
        for _ in 0..20 {
            out = swim.tick(&swims, kick, 0, &open_water());
            if swim.phase == Phase::Surface {
                break;
            }
        }
        assert_eq!((out, swim.phase, swim.stroke), (Out::Swims, Phase::Surface, Stroke::Tread));
        assert_eq!(swim.pelvis()[2], -SURFACE_DEPTH);
        assert_eq!(swim.pitch, SURFACE_TILT);
        let floor = CollisionMesh::from_room_triangles(&[[-5000, -5000, -300], [5000, -5000, -300], [0, 5000, -300]], &[[0, 1, 2]]);
        assert_eq!(swim.tick(&swims, Buttons::default(), 0, &floor), Out::Stands);
    }
}
