//! A soul (`docs/notes/souls.md`): it rises from a dead body, floats, fades
//! into the spectral realm, and flies to Raziel while he sucks it in.
//!
//! The velocities are per 1/30 s frame, kept in 1/4096 units so that the
//! half frames of the 60 Hz tick add up.

use crate::engine::monster_fight::Play;
use crate::engine::player_physics::TIME_MULT_PER_TICK as T;
use crate::player_moves::{Devours, Gait, DEVOUR_FROM};

/// What a dead human's soul gives (`juice`): its health quartered, at most
/// `0x1000`, which every human reaches. `0x1000` is a fifth of a bar.
pub const HUMAN_JUICE: i16 = 0x1000;
/// What a soul that a level has gives.
pub const PLACED_JUICE: i16 = 0x2000;
/// Born this far above the body.
const RISE: i64 = 120;
/// The birth state lasts 1500 ms, then it idles.
const BIRTH_TICKS: u64 = 90;
/// 6500 ms after its birth it fades into the spectral realm (the fade
/// itself takes 100 ms).
const FADE_TICKS: u64 = 396;
/// Its largest speed on each axis, floating and drawn to him.
const FLOAT: [i64; 3] = [15, 15, 17];
pub(super) const DRAWN: [i64; 3] = [600, 600, 17];
/// It bobs: `±4` a frame, changing every 16 frames.
const BOB: i64 = 4;
/// Floating, it slows by at most 3 a frame.
const BRAKE: i64 = 3;
/// Farther than this, his suck does not reach it.
pub const REACH: i64 = 7000;
/// This near his bone 15 it is his (INFERRED: the original waits for its
/// sphere to touch his).
pub const TOUCH: i64 = 150;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Birth,
    Idle,
    Drawn,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Soul {
    /// Position and velocity in 1/4096 units.
    fine: [i64; 3],
    velocity: [i64; 3],
    phase: Phase,
    /// Ticks since its birth.
    age: u64,
    /// What it gives Raziel.
    pub juice: i16,
    /// It has faded into the spectral realm.
    pub spectral: bool,
    /// The body it came out of.
    pub body: Option<crate::engine::live::LiveId>,
}

/// One axis: the speed after a tick and the travel, in 1/4096 units.
pub(super) fn integrate(velocity: &mut i64, accel: i64, most: i64) -> i64 {
    let gained = accel * T;
    let travel = *velocity * T / 4096 + gained * T / 8192;
    *velocity = (*velocity + gained).clamp(-most << 12, most << 12);
    travel
}

/// `SOUL_CalcAccel`: a pull toward the target, stronger against its motion.
pub(super) fn pull(delta: i64, velocity: i64, distance: i64) -> i64 {
    let against = if delta < 1 { velocity >= 1 } else { velocity < 0 };
    delta * if against { 16 } else { 5 } / distance.max(1)
}

impl Soul {
    /// `MON_BirthSoul` and the birth state's entry.
    pub fn born(body: [i32; 3], juice: i16) -> Self {
        let at = [i64::from(body[0]), i64::from(body[1]), i64::from(body[2]) + RISE];
        Self { fine: at.map(|axis| axis << 12), velocity: [0; 3], phase: Phase::Birth, age: 0, juice, spectral: false, body: None }
    }

    /// One that a level has: it floats where it is, in the spectral realm.
    pub fn placed(at: [i32; 3]) -> Self {
        Self { fine: at.map(|axis| i64::from(axis) << 12), phase: Phase::Idle, spectral: true, ..Self::born(at, PLACED_JUICE) }
    }

    pub fn position(&self) -> [i32; 3] {
        self.fine.map(|axis| (axis >> 12) as i32)
    }

    /// One tick. `drawn_to` is his bone 15 while he sucks, when it is in his
    /// realm and within [`REACH`]. Returns whether it reached him.
    pub fn tick(&mut self, drawn_to: Option<[i32; 3]>) -> bool {
        self.age += 1;
        let frame = (self.age - 1) / 2;
        let bob = if frame & 31 < 16 { BOB } else { -BOB };
        let mut accel = [0, 0, bob];
        let most = match (drawn_to, self.phase) {
            (Some(target), _) => {
                self.phase = Phase::Drawn;
                let delta = [0, 1, 2].map(|axis| i64::from(target[axis]) - (self.fine[axis] >> 12));
                let distance = (delta.iter().map(|part| (part * part) as f64).sum::<f64>()).sqrt() as i64;
                if distance < TOUCH {
                    return true;
                }
                for axis in 0..3 {
                    accel[axis] += pull(delta[axis], self.velocity[axis] >> 12, distance);
                }
                DRAWN
            }
            (None, Phase::Birth) if self.age >= BIRTH_TICKS => {
                self.phase = Phase::Idle;
                FLOAT
            }
            (None, Phase::Birth) => FLOAT,
            (None, _) => {
                self.phase = Phase::Idle;
                // Floating, it comes to rest across.
                for axis in 0..2 {
                    accel[axis] = -(self.velocity[axis] >> 12).clamp(-BRAKE, BRAKE);
                }
                if self.age >= FADE_TICKS {
                    self.spectral = true;
                }
                FLOAT
            }
        };
        for axis in 0..3 {
            self.fine[axis] += integrate(&mut self.velocity[axis], accel[axis], most[axis]);
        }
        false
    }
}

/// Raziel's soul suck state (`StateHandlerSoulSuck`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Draw { armed: bool },
    Hold,
    Gulp,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Devour {
    pub stage: Stage,
    pub play: Play,
    /// The blend its clip came in with.
    pub blend: u8,
    plays: u64,
}

impl Stage {
    pub fn gait(self, devours: &Devours) -> &Gait {
        match self {
            Stage::Draw { armed: false } => &devours.draw,
            Stage::Draw { armed: true } => &devours.armed,
            Stage::Hold => &devours.hold,
            Stage::Gulp => &devours.gulp,
            Stage::Close => &devours.close,
        }
    }
}

impl Devour {
    /// `armed` is whether he has something in his hand, or the Soul Reaver.
    pub fn start(devours: &Devours, armed: bool, serial: u64) -> Self {
        let stage = Stage::Draw { armed };
        let gait = stage.gait(devours);
        Self { stage, play: Play::new(gait.clips[1], &gait.motion, false, serial), blend: gait.blend, plays: serial }
    }

    fn switch(&mut self, devours: &Devours, stage: Stage, blend: u8) {
        self.plays += 1;
        self.stage = stage;
        self.blend = blend;
        let gait = stage.gait(devours);
        let motion = crate::monster_moves::MonsterClip { blend: i64::from(blend), ..gait.motion.clone() };
        self.play = Play::new(gait.clips[1], &motion, gait.looping, self.plays);
    }

    /// From the draw's event on, the souls near him fly to him.
    pub fn sucking(&self) -> bool {
        match self.stage {
            Stage::Draw { armed } => self.play.time() >= DEVOUR_FROM[usize::from(armed)],
            Stage::Hold | Stage::Gulp => true,
            Stage::Close => false,
        }
    }

    /// A soul reached him.
    pub fn gulp(&mut self, devours: &Devours) {
        self.switch(devours, Stage::Gulp, devours.gulp.blend);
    }

    /// One tick, with the button `held`. Returns whether the state goes on.
    pub fn tick(&mut self, devours: &Devours, held: bool) -> bool {
        self.play.advance(&self.stage.gait(devours).motion);
        if !held {
            // Let go while holding, his hands close; otherwise he stands.
            if self.stage != Stage::Hold {
                return self.stage == Stage::Close && !self.play.ended;
            }
            self.switch(devours, Stage::Close, devours.close.blend);
            return true;
        }
        match self.stage {
            Stage::Draw { .. } if self.play.ended => self.switch(devours, Stage::Hold, devours.hold.blend),
            Stage::Gulp if self.play.ended => self.switch(devours, Stage::Hold, 8),
            Stage::Close => return !self.play.ended,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rises_above_the_body_and_bobs() {
        let mut soul = Soul::born([0, 0, 0], HUMAN_JUICE);
        assert_eq!(soul.position(), [0, 0, 120]);
        let mut heights = Vec::new();
        for _ in 0..128 {
            soul.tick(None);
            heights.push(soul.position()[2]);
        }
        let (low, high) = (*heights.iter().min().unwrap(), *heights.iter().max().unwrap());
        assert!(high > 120 + 100 && low >= 120, "it rises and falls back: {low}..{high}");
        assert_eq!(soul.position()[..2], [0, 0], "it does not drift");
    }

    #[test]
    fn left_alone_it_fades_into_the_spectral_realm() {
        let mut soul = Soul::born([0, 0, 0], HUMAN_JUICE);
        for _ in 0..FADE_TICKS - 1 {
            soul.tick(None);
        }
        assert!(!soul.spectral);
        soul.tick(None);
        assert!(soul.spectral, "6.5 s after its birth");
    }

    #[test]
    fn drawn_to_him_it_flies_to_his_bone_and_is_his() {
        let mut soul = Soul::born([2000, 0, 0], HUMAN_JUICE);
        let mouth = [0, 0, 300];
        let ticks = (1..400).find(|_| soul.tick(Some(mouth))).expect("it reaches him");
        assert!((20..200).contains(&ticks), "{ticks} ticks");
        // Let go, it slows down and floats.
        let mut soul = Soul::born([2000, 0, 0], HUMAN_JUICE);
        for _ in 0..30 {
            soul.tick(Some(mouth));
        }
        let fast = soul.velocity[0].abs();
        for _ in 0..4 {
            soul.tick(None);
        }
        assert!(soul.velocity[0].abs() <= 15 << 12 && fast > 15 << 12);
    }
}
