//! How a monster chases the player (`docs/notes/monster-combat.md`): states 1
//! and 13 of [`MonsterBrain`], and the clip whose root travel moves it.

use std::sync::Arc;

use crate::engine::monster::MonsterBrain;
use crate::engine::perception::{self, Prey, Sensed};
use crate::engine::player_health::approx_distance;
use crate::engine::player_physics::TIME_MULT_PER_TICK;
use crate::monster_moves::{MonsterClip, MonsterMoves};

const WALK: usize = 2;
const RUN: usize = 3;
const ALERT: usize = 0x1D;

/// What one tick of a monster does to the world.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MonsterAct {
    /// The step its clip takes, in world units.
    pub step: [i32; 2],
}

/// The clip a monster is playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Play {
    /// The animation record.
    pub anim: usize,
    pub looping: bool,
    /// It has run to its end (once, for a looping clip).
    pub ended: bool,
    /// Blend-in and clip time in 1/4096 time units.
    blend: i64,
    time: i64,
}

impl Play {
    fn new(anim: usize, clip: &MonsterClip, looping: bool) -> Self {
        let blend = (clip.blend * 100) << 12;
        Self { anim, looping, ended: false, blend, time: (clip.start_key * clip.key_time) << 12 }
    }

    /// Whole time units played.
    fn time(&self) -> i64 {
        self.time >> 12
    }

    /// One tick: the root's travel in the model's frame.
    fn advance(&mut self, clip: &MonsterClip) -> [i32; 3] {
        let mut passed = clip.speed * 100 * TIME_MULT_PER_TICK >> 12;
        // The clip waits while the old pose blends into it.
        let blended = passed.min(self.blend);
        self.blend -= blended;
        passed -= blended;
        let end = clip.duration() << 12;
        let before = clip.root_at(self.time());
        self.time += passed;
        let mut gained = [0; 3];
        if self.time >= end {
            self.ended = true;
            if self.looping && end > 0 {
                self.time %= end;
                gained = clip.root_at(clip.duration());
            } else {
                self.time = end;
            }
        }
        let after = clip.root_at(self.time());
        [0, 1, 2].map(|axis| gained[axis] + after[axis] - before[axis])
    }
}

/// The fight's own memory.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Fight {
    pub play: Option<Play>,
    /// What is left of the last step, in 1/4096 units.
    carry: [i64; 2],
}

fn flat_distance(from: [i32; 3], to: [i32; 3]) -> i64 {
    approx_distance(i64::from(to[0]) - i64::from(from[0]), i64::from(to[1]) - i64::from(from[1]))
}

impl MonsterBrain {
    fn moves(&self) -> Option<Arc<MonsterMoves>> {
        self.setup.moves.clone()
    }

    /// The combat reach, or `0` without a combat block.
    pub fn reach(&self) -> i64 {
        let moves = self.setup.moves.as_ref();
        let combat = moves.and_then(|moves| moves.variants.get(self.setup.variant_index)?.combat.as_ref());
        combat.map_or(0, |combat| i64::from(combat.reach))
    }

    /// The animation record of an action.
    fn action(&self, number: usize) -> Option<usize> {
        let variant = self.setup.moves.as_ref()?.variants.get(self.setup.variant_index)?;
        usize::try_from(*variant.enums.get(number)?).ok()
    }

    fn play(&mut self, anim: Option<usize>, looping: bool) -> bool {
        let moves = self.moves();
        let started = anim.zip(moves).and_then(|(anim, moves)| Some(Play::new(anim, moves.clip(anim)?, looping)));
        if started.is_some() {
            self.fight.play = started;
        }
        started.is_some()
    }

    /// Advance the clip and turn its root travel into a world step.
    pub(super) fn advance_clip(&mut self) -> [i32; 2] {
        let facing = self.facing();
        let Some((play, moves)) = self.fight.play.as_mut().zip(self.setup.moves.as_ref()) else {
            return [0; 2];
        };
        let Some(clip) = moves.clip(play.anim) else { return [0; 2] };
        let step = perception::turned(play.advance(clip), facing);
        [0, 1].map(|axis| {
            let total = self.fight.carry[axis] + step[axis];
            self.fight.carry[axis] = total.rem_euclid(0x1000);
            total.div_euclid(0x1000) as i32
        })
    }

    /// State 25's entry: the alert clip, once.
    pub(super) fn play_alert(&mut self) {
        if !self.play(self.action(ALERT), false) {
            self.stand();
        }
    }

    /// State 25 lasts that clip. Without clip data it does not end.
    pub(super) fn alert_played(&self) -> bool {
        self.fight.play.is_some_and(|play| play.ended)
    }

    /// Stand: no clip moves the body.
    pub(super) fn stand(&mut self) {
        self.fight.play = None;
    }

    /// State 1: run at the player, or home when too far from it.
    pub(super) fn chase(&mut self, position: [i32; 3], prey: &Prey, enemy: Option<Sensed>, allowed: bool) {
        let leash = i64::from(self.setup.distance_b);
        let leashed = self.setup.behaviour == 7;
        let homeward = leashed && flat_distance(position, self.home()) > leash;
        if !allowed {
            // Its way back into an allowed unit is not modelled.
            self.stand();
            return;
        }
        let (target, limit) = match enemy {
            _ if homeward => (self.home(), 0),
            None => return self.switch(2),
            Some(_) if leashed && flat_distance(prey.position, self.home()) > leash => return self.switch(2),
            Some(_) => (prey.position, self.reach() - 200),
        };
        let distance = flat_distance(position, target);
        if distance < limit {
            return self.switch(13);
        }
        let walk = self.action(WALK).and_then(|anim| Some(self.moves()?.clip(anim)?.travel()));
        // Walk when one more pass of the walk gets it there.
        let near = enemy.is_some_and(|record| record.distance < walk.unwrap_or(0) + limit);
        let gait = if !homeward && near { WALK } else { RUN };
        let anim = self.action(gait);
        if self.fight.play.map(|play| play.anim) != anim {
            self.play(anim, true);
        }
        let Some(moves) = self.moves() else { return };
        let variant = &moves.variants[self.setup.variant_index];
        let rate = i64::from(if gait == WALK { variant.walk_turn } else { variant.run_turn });
        let speed = anim.and_then(|anim| moves.clip(anim)).map_or(0, MonsterClip::ground_speed);
        // Twice the rate when its turning circle would miss the target.
        let tight = rate > 0 && (speed << 12) / rate > distance * 3;
        self.turn_at(position, target, if tight { rate * 2 } else { rate });
    }

    /// State 13: back to the chase when the player gets out of reach. Its
    /// attacks are the next slice.
    pub(super) fn decide(&mut self, position: [i32; 3], prey: &Prey, record: Sensed) {
        if record.distance >= self.reach() && self.setup.behaviour != 10 {
            return self.switch(if self.setup.behaviour == 9 { 5 } else { 1 });
        }
        self.stand();
        self.turn_toward(position, prey.position);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::collision::CollisionMesh;
    use crate::engine::monster::MonsterSetup;
    use crate::monster_data::{MonsterAttributes, tests::synthetic_monster};
    use crate::monster_moves::tests::clip;

    /// A monster with reach 1500. Every action is a clip that moves 40 units
    /// ahead.
    fn fighter(behaviour: u8) -> MonsterBrain {
        let bytes = synthetic_monster(0, &[(640, 240, behaviour, behaviour, false)]);
        let attributes = MonsterAttributes::parse(&bytes).expect("monster");
        let mut moves = MonsterMoves::parse(&bytes, None).expect("moves");
        moves.variants[0].enums = vec![0; 0x30];
        (moves.variants[0].walk_turn, moves.variants[0].run_turn) = (240, 240);
        moves.variants[0].combat.as_mut().expect("combat").reach = 1500;
        moves.clips = vec![Some(clip())];
        let mut brain = MonsterBrain::new(MonsterSetup {
            moves: Some(Arc::new(moves)),
            ..MonsterSetup::new(&attributes, &[]).expect("setup")
        });
        brain.create(true);
        brain
    }

    /// Switch state and run its entry, as the end of a tick does.
    fn enter(brain: &mut MonsterBrain, state: i32) {
        brain.switch(state);
        brain.run_pending_entry();
    }

    fn prey(y: i32) -> Prey {
        let sight_point = [0, y, 317];
        Prey { position: [0, y, 0], sight_point, silent: false }
    }

    /// Run `ticks`.
    fn run(brain: &mut MonsterBrain, position: &mut [i32; 3], prey: &Prey, ticks: usize) {
        let walls = CollisionMesh::default();
        for _ in 0..ticks {
            brain.refresh_senses(*position, prey, &walls);
            let act = brain.think(*position, prey, None);
            position[0] += act.step[0];
            position[1] += act.step[1];
        }
    }

    #[test]
    fn the_alert_clip_ends_state_25_and_the_chase_stops_inside_the_reach() {
        let (mut brain, mut position) = (fighter(6), [0; 3]);
        run(&mut brain, &mut position, &prey(-2500), 1);
        assert_eq!(brain.state(), 25);
        run(&mut brain, &mut position, &prey(-2500), 4);
        assert_eq!(brain.state(), 1, "150 units are 3 ticks, then 13 sends it running");
        position = [0; 3];
        run(&mut brain, &mut position, &prey(-2500), 30);
        assert_eq!(position, [0, -390, 0], "40 units every 3 ticks after the first");
        while brain.state() == 1 {
            run(&mut brain, &mut position, &prey(-2500), 1);
        }
        assert_eq!(brain.state(), 13);
        let left = 2500 + i64::from(position[1]);
        assert!((1200..1400).contains(&left), "about the reach minus 200: {left}");
    }

    #[test]
    fn behaviour_7_does_not_chase_past_its_distance_from_home() {
        let (mut brain, mut position) = (fighter(7), [0; 3]);
        brain.setup.distance_b = 1000;
        brain.switch(1);
        run(&mut brain, &mut position, &prey(-2000), 2);
        assert_eq!((brain.state(), position), (2, [0; 3]), "the player is beyond it");
        brain.switch(1);
        position = [0, -1500, 0];
        enter(&mut brain, 1);
        for _ in 0..200 {
            if brain.state() == 1 {
                run(&mut brain, &mut position, &prey(-2000), 1);
            }
        }
        assert_eq!(brain.state(), 2);
        assert!((-1100..0).contains(&position[1]), "too far from home itself, it went back first");
    }

    #[test]
    fn a_turned_clip_step_keeps_its_fractions() {
        let mut setup = fighter(6).setup;
        setup.facing = 0x400;
        let (mut brain, mut position) = (MonsterBrain::new(setup), [0; 3]);
        enter(&mut brain, 1);
        // Straight along +x: no drift to the side after many small steps.
        let aside = Prey { position: [4500, 0, 0], sight_point: [4500, 0, 0], ..prey(0) };
        run(&mut brain, &mut position, &aside, 61);
        assert_eq!(position, [800, 0, 0], "20 passes of 40 units");
    }
}
