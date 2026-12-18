//! What a hit does to a monster (`docs/notes/monster-combat.md` section 8):
//! states 8, 9, 16 and 23 of [`MonsterBrain`].

use crate::engine::monster::MonsterBrain;
use crate::engine::perception::{self, Sensed};
use crate::engine::player_physics::TIME_MULT_PER_TICK;
use crate::monster_moves::MonsterCombat;

/// Reeling, stunned, dying and dead.
pub const REELING: i32 = 8;
pub const STUNNED: i32 = 9;
pub const DYING: i32 = 16;
pub const DEAD: i32 = 23;

/// The model flag of humans: without health they die instead of being stunned.
const HUMAN: u32 = 8;
/// A body disappears this long after it fell, in ticks (4096 ms).
const BODY_TICKS: u64 = 246;

const HURT_FRONT: usize = 0;
const HURT_BACK: usize = 1;
const STUN: usize = 5;
const RECOVER: usize = 0x0C;
const FALL: usize = 0x24;

/// One hit on a monster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blow {
    /// Where the attacker stands.
    pub from: [i32; 3],
    pub damage: i64,
    /// How far it pushes back, and in how many 1/30 s frames.
    pub push_distance: i64,
    pub push_frames: i64,
}

/// What a monster remembers of its wounds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Hurt {
    /// Health lost, in 1/4096 units.
    lost: i64,
    blow: Option<Blow>,
    /// The push: distance along its facing, length in ticks, ticks done.
    push: (i64, i64, i64),
    /// Stunned and unable to heal until its clock passes these.
    stunned_until: u64,
    weak_until: u64,
    dead_since: u64,
    /// Its soul has come out.
    souled: bool,
}

fn ticks(ms: i16) -> u64 {
    u64::try_from(ms).unwrap_or(0) * 60 / 1000
}

impl MonsterBrain {
    fn combat(&self) -> Option<&MonsterCombat> {
        self.setup.moves.as_ref()?.variants.get(self.setup.variant_index)?.combat.as_ref()
    }

    fn mortal(&self) -> bool {
        self.setup.model_flags & HUMAN != 0
    }

    /// What is left of its health, in the units of the damage.
    pub fn health(&self) -> i64 {
        (self.combat().map_or(0, |combat| combat.health) - (self.hurt.lost >> 12)).max(0)
    }

    /// It lies or is falling dead: it no longer blocks or gets hit.
    pub fn defeated(&self) -> bool {
        matches!(self.state(), DYING | DEAD)
    }

    /// Once, when it lies dead: what its soul gives (`MON_DeadEntry`, which
    /// calls `MON_BirthSoul`). Only humans die; a vampire's soul comes out
    /// when something finishes it, which is not reproduced yet.
    pub fn soul(&mut self) -> Option<i16> {
        if self.state() != DEAD || self.hurt.souled {
            return None;
        }
        self.hurt.souled = true;
        Some(crate::engine::soul::HUMAN_JUICE)
    }

    /// Its body has lain long enough to disappear.
    pub fn gone(&self) -> bool {
        self.state() == DEAD && self.clock() > self.hurt.dead_since + BODY_TICKS
    }

    /// Take a hit: lose health and reel, be stunned without any left, or die.
    /// Returns whether it counted: a monster without health data takes none.
    pub fn take_blow(&mut self, position: [i32; 3], blow: Blow) -> bool {
        if self.defeated() || self.combat().is_none_or(|combat| combat.health == 0) {
            return false;
        }
        self.hurt.lost += blow.damage << 12;
        let state = match self.health() {
            0 if self.mortal() => DYING,
            0 => STUNNED,
            _ => REELING,
        };
        if state != REELING {
            self.hurt.lost = self.combat().map_or(0, |combat| combat.health) << 12;
        }
        self.hurt.blow = Some(blow);
        // A hit also tells it where the attacker is.
        let (distance, local) = perception::relative(position, self.facing(), blow.from);
        let expires = self.memory_until();
        self.remember(Sensed { distance, local, senses: 0, fresh: false, expires });
        self.fight.was_hit();
        self.switch(state);
        true
    }

    /// Health comes back a little every frame, but not soon after a stun.
    pub(super) fn heal(&mut self) {
        let Some(combat) = self.combat() else { return };
        let gain = i64::from(combat.regain) * TIME_MULT_PER_TICK;
        if !self.mortal() && self.clock() > self.hurt.weak_until {
            self.hurt.lost = (self.hurt.lost - gain).max(0);
        }
    }

    /// Play the clip of the blow. One from the front turns it to the attacker
    /// and throws it back, one from behind throws it ahead.
    fn react(&mut self, position: [i32; 3], push: bool) {
        let Some(blow) = self.hurt.blow.take() else { return };
        let toward = perception::facing_toward(position, blow.from);
        let off = (self.facing() - toward) & 0xfff;
        let front = off.min(0x1000 - off) <= 0x400;
        if front {
            self.face(toward);
        }
        if push {
            let distance = if front { -blow.push_distance } else { blow.push_distance };
            self.hurt.push = (distance, blow.push_frames * 2, 0);
        }
        if !self.play_action(if front { HURT_FRONT } else { HURT_BACK }, false) {
            self.stand();
        }
    }

    /// The push of this tick: fast at first, at rest when it ends.
    pub(super) fn pushed(&mut self) -> [i32; 2] {
        let (distance, length, done) = self.hurt.push;
        if done >= length {
            return [0; 2];
        }
        let covered = |ticks: i64| distance * (length * length - (length - ticks).pow(2)) / (length * length);
        let step = covered(done + 1) - covered(done);
        self.hurt.push.2 += 1;
        // A monster looks along -y.
        let ahead = perception::turned([0, -step as i32, 0], self.facing());
        ahead.map(|axis| ((axis + 2048) >> 12) as i32)
    }

    /// The entries of the states a blow leads to.
    pub(super) fn enter_hurt(&mut self, position: [i32; 3]) {
        match self.state() {
            REELING => self.react(position, true),
            STUNNED => {
                let (stun, weak) = self.combat().map_or((0, 0), |combat| (ticks(combat.stun_ms), ticks(combat.weak_ms)));
                (self.hurt.stunned_until, self.hurt.weak_until) = (self.clock() + stun, self.clock() + weak);
                self.react(position, true);
            }
            _ => self.react(position, false),
        }
    }

    pub(super) fn fall_dead(&mut self) {
        self.hurt.dead_since = self.clock();
    }

    /// One tick of the hurt states.
    pub(super) fn tick_hurt(&mut self) {
        let shown = self.shown().map(|shown| shown.anim);
        let playing = self.fight.play.is_some_and(|play| !play.ended);
        match self.state() {
            REELING => {
                if self.hurt.push.2 >= self.hurt.push.1 {
                    self.switch(13);
                } else if !playing {
                    self.stand();
                }
            }
            STUNNED if self.clock() <= self.hurt.stunned_until => {
                if !playing && !self.play_action(STUN, false) {
                    self.stand();
                }
            }
            STUNNED => {
                let recovering = shown.is_some() && shown == self.action(RECOVER);
                if recovering && !playing || !recovering && !self.play_action(RECOVER, false) {
                    self.switch(13);
                }
            }
            DYING if !playing => {
                let fallen = shown.is_some() && shown == self.action(FALL);
                if fallen || !self.play_action(FALL, false) {
                    self.switch(DEAD);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::collision::CollisionMesh;
    use crate::engine::monster_fight::tests::fighter;
    use crate::engine::perception::Prey;

    /// A monster with 0x2000 health that is stunned 500 ms, does not heal for
    /// 1000 ms and then gets back 50 per frame.
    pub(crate) fn wounded(model_flags: u32) -> MonsterBrain {
        let mut brain = fighter(6);
        let moves = std::sync::Arc::make_mut(brain.setup.moves.as_mut().expect("moves"));
        let combat = moves.variants[0].combat.as_mut().expect("combat");
        (combat.health, combat.stun_ms, combat.weak_ms, combat.regain) = (0x2000, 500, 1000, 50);
        moves.variants[0].enums[FALL] = 1;
        moves.body = vec![([0, 0, 300], 100)];
        brain.setup.model_flags = model_flags;
        brain
    }

    fn blow(y: i32, damage: i64) -> Blow {
        Blow { from: [0, y, 0], damage, push_distance: 200, push_frames: 10 }
    }

    fn run(brain: &mut MonsterBrain, position: &mut [i32; 3], ticks: usize) -> Vec<i32> {
        let prey = Prey { position: [0, -9000, 0], sight_point: [0, -9000, 300], silent: true, moving: false, attacking: false, facing: 0 };
        let mut states = vec![brain.state()];
        for _ in 0..ticks {
            let act = brain.think(*position, &prey, None, &CollisionMesh::default());
            (position[0], position[1]) = (position[0] + act.step[0], position[1] + act.step[1]);
            if states.last() != Some(&brain.state()) {
                states.push(brain.state());
            }
        }
        states
    }

    #[test]
    fn a_blow_takes_health_and_pushes_the_monster_away_from_it() {
        for (from, facing) in [(-300, 0), (300, 0x800)] {
            let (mut brain, mut position) = (wounded(0x42), [0; 3]);
            brain.face(facing + 0x100);
            assert!(brain.take_blow(position, blow(from, 0x1000)));
            assert_eq!((brain.state(), brain.health()), (REELING, 0x1000));
            assert!(brain.sensed().is_some(), "it knows who it was");
            assert_eq!(run(&mut brain, &mut position, 20), [REELING, 13]);
            assert_eq!(brain.facing(), facing, "it turned to the attacker");
            // The hurt clip of the test model carries it 40 ahead.
            assert_eq!(position, [0, (200 - 40) * -from.signum(), 0]);
        }
    }

    #[test]
    fn a_blow_from_behind_throws_it_ahead() {
        let (mut brain, mut position) = (wounded(0x42), [0; 3]);
        brain.take_blow(position, blow(300, 0x1000));
        run(&mut brain, &mut position, 20);
        assert_eq!((brain.facing(), position), (0, [0, -240, 0]));
    }

    #[test]
    fn a_vampire_without_health_is_stunned_and_recovers() {
        let (mut brain, mut position) = (wounded(0x42), [0; 3]);
        brain.take_blow(position, blow(-300, 0x3000));
        assert_eq!((brain.state(), brain.health()), (STUNNED, 0));
        assert_eq!(run(&mut brain, &mut position, 30), [STUNNED], "500 ms");
        assert_eq!(run(&mut brain, &mut position, 20), [STUNNED, 13]);
        assert_eq!(brain.health(), 0, "it does not heal for 1000 ms");
        run(&mut brain, &mut position, 12 + 10);
        assert!((1..0x200).contains(&brain.health()), "{}", brain.health());
        assert!(brain.take_blow(position, blow(-300, 0x1000)));
        assert_eq!(brain.state(), STUNNED);
    }

    #[test]
    fn a_human_without_health_falls_dead_and_disappears() {
        let (mut brain, mut position) = (wounded(0x8008), [0; 3]);
        brain.take_blow(position, blow(-300, 0x3000));
        assert_eq!(run(&mut brain, &mut position, 20), [DYING, DEAD]);
        assert!(brain.defeated() && !brain.gone());
        assert!(!brain.take_blow(position, blow(-300, 0x1000)), "the dead take no blows");
        run(&mut brain, &mut position, 250);
        assert!(brain.gone());
        assert_eq!(brain.health(), 0);
    }
}
