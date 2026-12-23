//! Travelling by warp gate (`docs/notes/warp-level-selection.md`): fourteen
//! rooms in a ring. In the middle of a gate the action button looks through it,
//! left and right choose the room behind and forward walks there.

use super::{FrameState, InputButton, LiveId, PlayerClip, near};
use crate::engine::doorway::{Doorway, WARP_GATE};
use crate::engine::realm::Plane;
use crate::engine::soundscape::Cue;
use crate::engine::switches::{WALK_BLEND, WALK_CLIP, WALK_SPEED};

const ROOMS: [&str; 14] = [
    "under3", "clfpil3", "huba8", "out10", "city6", "cathy58", "cathy62", "stone15", "add6", "aluka43", "fill3", "hubb4",
    "oracle1", "chrono17",
];

/// The old room fades out and the new one in: 15 frames each.
const FADE_TICKS: u32 = 30;
/// He walks for 75 frames.
const WALK_TICKS: u32 = 150;

/// What the unit behind the gate answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beyond {
    /// It is not loaded.
    Unknown,
    /// Its own gate was never switched on.
    Asleep,
    Awake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gate {
    /// The room behind it, as an index of [`ROOMS`].
    room: usize,
    ticks: u32,
    beyond: Beyond,
    /// How much longer he walks through it.
    walk: Option<u32>,
    /// This tick he pushes at a closed room, for the first time.
    refused: bool,
}

impl Gate {
    fn to(room: usize) -> Self {
        Self { room, ticks: 0, beyond: Beyond::Unknown, walk: None, refused: false }
    }

    /// The other room is there, all of it.
    fn open(&self) -> bool {
        self.ticks >= 2 * FADE_TICKS
    }
}

/// The room `by` places on from `room`, without `here`.
fn turned(room: usize, by: usize, here: usize) -> usize {
    let next = (room + by) % ROOMS.len();
    if next == here { (next + by) % ROOMS.len() } else { next }
}

fn aim(doorways: &mut [Doorway], target: &str) {
    for door in doorways.iter_mut().filter(|door| door.warp) {
        door.target = target.to_string();
    }
}

impl FrameState {
    pub fn gate(&self) -> Option<&Gate> {
        self.gate.as_ref()
    }

    /// The room that he looks at through the gate. Each tick it is told what is
    /// there.
    pub fn gate_target(&self) -> Option<&'static str> {
        self.gate.as_ref().filter(|gate| gate.walk.is_none() && gate.ticks >= FADE_TICKS).map(|gate| ROOMS[gate.room])
    }

    pub fn look_through_gate(&mut self, beyond: Beyond) {
        if let Some(gate) = &mut self.gate {
            gate.beyond = beyond;
        }
    }

    /// Whether a script has switched on the gate of this unit.
    pub fn gate_awake(&self) -> bool {
        self.gate_awake
    }

    /// Whether he has just pushed at a closed room, never before.
    pub fn gate_refused(&self) -> bool {
        self.gate.is_some_and(|gate| gate.refused)
    }

    /// Let go of the gate.
    pub(super) fn leave_gate(&mut self) {
        if self.gate.take().is_some() {
            aim(&mut self.world.doorways, WARP_GATE);
        }
    }

    /// He came out in the other room: the gate he left closes, and he walks on.
    pub(super) fn through_gate(&mut self, left: &mut Self) {
        aim(&mut left.world.doorways, WARP_GATE);
        if self.gate.is_some_and(|gate| gate.walk.is_none()) {
            self.gate = None;
        }
    }

    /// One tick of it. Returns the world step while he is at it.
    pub(super) fn tick_gate(&mut self, player: LiveId) -> Option<[i32; 2]> {
        let Some(mut gate) = self.gate else { return self.enter_gate(player) };
        if let Some(left) = gate.walk {
            if left == 0 {
                self.leave_gate();
                return Some([0; 2]);
            }
            gate.walk = Some(left - 1);
            self.gate = Some(gate);
            return Some(self.carry([0, -WALK_SPEED, 0]));
        }
        gate.refused = false;
        let held = |button| self.current_input.is_held(button);
        if self.current_input.is_pressed(InputButton::Action) || self.current_input.is_pressed(InputButton::Crouch) {
            self.leave_gate();
            self.cue(self.player_position().map(Cue::gate_left));
            return Some([0; 2]);
        }
        if gate.ticks == FADE_TICKS {
            aim(&mut self.world.doorways, ROOMS[gate.room]);
        }
        // The new room fades in once it is loaded.
        if gate.ticks != FADE_TICKS || gate.beyond != Beyond::Unknown {
            gate.ticks = (gate.ticks + 1).min(2 * FADE_TICKS);
        }
        if gate.open() {
            let by = if held(InputButton::Right) {
                1
            } else if held(InputButton::Left) {
                ROOMS.len() - 1
            } else {
                0
            };
            if by != 0 {
                let here = self.warp_room().unwrap_or(gate.room);
                gate = Gate::to(turned(gate.room, by, here));
                aim(&mut self.world.doorways, WARP_GATE);
                self.cue(self.player_position().map(Cue::gate_turned));
            } else if held(InputButton::Forward) {
                // Both gates have to be on.
                if gate.beyond == Beyond::Awake && self.gate_awake {
                    gate.walk = Some(WALK_TICKS);
                    self.player_carry = [0; 2];
                    if ROOMS[gate.room] == ROOMS[0] && self.realm.player_plane() == Plane::Material {
                        self.realm.request_shift();
                        self.player_health.shifted_from(Plane::Material);
                        self.cue(self.player_position().map(Cue::shift));
                    }
                } else {
                    // He is told so once.
                    gate.refused = self.player_deeds & near::REFUSED == 0;
                    self.player_deeds |= near::REFUSED;
                }
            }
        }
        self.gate = Some(gate);
        Some([0; 2])
    }

    fn enter_gate(&mut self, player: LiveId) -> Option<[i32; 2]> {
        if !self.current_input.is_pressed(InputButton::Action) || self.near() & near::GATE == 0 || self.player_crouching || self.player_swing.is_some() {
            return None;
        }
        let here = self.warp_room()?;
        let at = self.player_position()?;
        let (place, yaw) = self.warp_mark(at)?;
        self.player_facing = Some((i64::from(yaw) - 0x400) & 0xfff);
        if let Ok(object) = self.live.get_mut(player) {
            object.position = [place[0], place[1], at[2]];
        }
        self.gate = Some(Gate::to(turned(here, 1, here)));
        self.climb_plays += 1;
        self.cue(self.player_position().map(Cue::gate_entered));
        Some([0; 2])
    }

    /// The number of this unit among the rooms.
    fn warp_room(&self) -> Option<usize> {
        ROOMS.iter().position(|room| room.eq_ignore_ascii_case(&self.world.level.name))
    }

    pub(super) fn gate_clip(&self) -> Option<PlayerClip> {
        self.gate?.walk?;
        Some(PlayerClip { serial: self.climb_plays, ..PlayerClip::looped(WALK_CLIP, WALK_BLEND) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rooms_go_round_without_the_one_he_is_in() {
        assert_eq!(turned(0, 1, 0), 1);
        assert_eq!(turned(1, 13, 0), 13, "over his own");
        assert_eq!(turned(13, 1, 0), 1);
        assert_eq!(turned(5, 13, 0), 4);
    }
}
