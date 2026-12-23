//! What Raziel takes by walking up to it, of the kinds that touch his health
//! (`docs/notes/player-health.md` §5b).

use crate::engine::frame::FrameState;
use crate::engine::live::LiveId;
use crate::object;

const TUNING: usize = 0x1C;
const PHYSICAL: u16 = 0xB00B;
const PICKUP_FAMILY: u16 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gift {
    /// `healthu`: a fifth of one more material bar. It is gone afterwards.
    Piece,
    /// `healthr`: a full bar. It stays.
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pickup {
    pub gift: Gift,
    /// How near him it is taken.
    pub reach: i64,
}

impl Pickup {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        Self::read(object::object_view(bytes)?.0)
    }

    fn read(data: &[u8]) -> Option<Self> {
        let at = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
        let record = data.get(at..at.checked_add(16)?).filter(|_| at != 0)?;
        let word = |at: usize| u16::from_le_bytes([record[at], record[at + 1]]);
        if word(4) != PHYSICAL || word(2) != PICKUP_FAMILY {
            return None;
        }
        let gift = match word(8) {
            1 => Gift::Piece,
            6 => Gift::Fill,
            _ => return None,
        };
        Some(Self { gift, reach: i64::from(word(0xC)) })
    }
}

impl FrameState {
    /// He takes what lies within reach of his feet or his hips.
    pub(super) fn tick_pickups(&mut self) {
        let Some(feet) = self.player_position() else { return };
        let hips = std::array::from_fn(|axis| feet[axis] + self.sight_point()[axis]);
        let near = |at: [i32; 3], reach: i64| {
            [feet, hips].iter().any(|point: &[i32; 3]| {
                (0..3).map(|axis| i64::from(at[axis] - point[axis]).pow(2)).sum::<i64>() < reach.pow(2)
            })
        };
        let there = |id: LiveId| self.live().get(id).ok().filter(|object| object.visible).map(|object| object.position);
        let taken: Vec<_> = self
            .pickups()
            .filter(|&(id, pickup)| !self.cast().away(id) && there(id).is_some_and(|at| near(at, pickup.reach)))
            .collect();
        for (id, pickup) in taken {
            self.take_pickup(id, pickup.gift);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_kinds_that_touch_his_health_are_read() {
        let object = |family: u16, kind: u16| {
            let mut data = vec![0u8; 0x40];
            data[TUNING] = 0x20;
            for (at, value) in [(0x22, family), (0x24, PHYSICAL), (0x28, kind), (0x2C, 165)] {
                data[at..at + 2].copy_from_slice(&value.to_le_bytes());
            }
            Pickup::read(&data)
        };
        assert_eq!(object(5, 1), Some(Pickup { gift: Gift::Piece, reach: 165 }));
        assert_eq!(object(5, 6), Some(Pickup { gift: Gift::Fill, reach: 165 }));
        assert_eq!(object(5, 2), None, "the energy of the glyphs");
        assert_eq!(object(3, 1), None);
    }
}
