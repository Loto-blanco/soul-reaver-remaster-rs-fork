//! Raziel holding a stunned monster, and the monster's flight when he
//! throws it (`docs/notes/vampire-grab.md`).

use crate::engine::live::LiveId;
use crate::engine::monster_fight::Play;
use crate::engine::player_physics::TIME_MULT_PER_TICK as T;
use crate::player_moves::Grips;

/// He takes a stunned monster this near, within this height and in front of
/// him (his senses' grab check: 640, 256 and a third of a turn).
pub const REACH: i64 = 640;
pub const HEIGHT: i64 = 256;
pub const ARC: i64 = 0x555;
/// Where he holds it, in front of him (INFERRED: the original hangs it from
/// his hand).
pub const HELD_AHEAD: i64 = 200;
/// The throw: across at the power, up at 50, falling by 8 a frame. A blow
/// that makes him let go drops it at power 10.
pub const THROW_POWER: i64 = 100;
pub const DROP_POWER: i64 = 10;
const THROW_LIFT: i64 = 50;
const GRAVITY: i64 = -8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Grab,
    Hold,
}

/// His grab state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grip {
    pub monster: LiveId,
    pub stage: Stage,
    pub play: Play,
    plays: u64,
}

impl Grip {
    pub fn start(grips: &Grips, monster: LiveId, serial: u64) -> Self {
        let gait = &grips.grab;
        Self { monster, stage: Stage::Grab, play: Play::new(gait.clips[0], &gait.motion, false, serial), plays: serial }
    }

    pub fn gait(&self, grips: &Grips) -> crate::player_moves::Gait {
        match self.stage {
            Stage::Grab => grips.grab.clone(),
            Stage::Hold => grips.hold.clone(),
        }
    }

    /// One tick: the grab clip, then the hold.
    pub fn tick(&mut self, grips: &Grips) {
        self.play.advance(&self.gait(grips).motion);
        if self.stage == Stage::Grab && self.play.ended {
            self.plays += 1;
            self.stage = Stage::Hold;
            self.play = Play::new(grips.hold.clips[0], &grips.hold.motion, true, self.plays);
        }
    }
}

/// A thrown monster's velocity, per 1/30 s frame in 1/4096 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flight {
    pub velocity: [i64; 3],
}

impl Flight {
    /// Thrown along `angle` (Raziel's facing) at `power`.
    pub fn thrown(angle: i64, power: i64) -> Self {
        let radians = angle as f64 * std::f64::consts::TAU / 4096.0;
        let across = |part: f64| (power as f64 * part * 4096.0).round() as i64;
        Self { velocity: [across(radians.cos()), across(radians.sin()), THROW_LIFT << 12] }
    }

    /// One tick of the fall: the travel in whole units.
    pub fn step(&mut self) -> [i32; 3] {
        let gained = GRAVITY * T;
        let travel = [0, 1, 2].map(|axis| {
            let extra = if axis == 2 { gained * T / 8192 } else { 0 };
            ((self.velocity[axis] * T / 4096 + extra) >> 12) as i32
        });
        self.velocity[2] += gained;
        travel
    }

    /// Its vertical speed, per frame.
    pub fn fall(&self) -> i64 {
        self.velocity[2] >> 12
    }

    /// It hit a wall: it drops straight down.
    pub fn stop(&mut self) {
        (self.velocity[0], self.velocity[1]) = (0, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_throw_flies_about_twelve_hundred_across() {
        let mut flight = Flight::thrown(0, THROW_POWER);
        let (mut at, mut ticks) = ([0i32; 3], 0);
        while at[2] >= 0 && ticks < 200 {
            let step = flight.step();
            at = [0, 1, 2].map(|axis| at[axis] + step[axis]);
            ticks += 1;
        }
        assert!((1100..1400).contains(&at[0]), "{at:?} after {ticks} ticks");
        assert_eq!(at[1], 0);
        assert!(flight.fall() < -40);
    }
}
