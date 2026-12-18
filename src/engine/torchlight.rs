//! The light a torch throws on the rooms and the bodies around it
//! (`docs/notes/torch-light.md`).

use std::sync::Arc;

use crate::engine::live::LiveId;

const ONE: i32 = 0x1000;
/// What a torch gains or loses each tick, half of `0x88` a frame, while it
/// lights up or goes out: 30 frames from nothing to full.
pub const FADE: i32 = 0x44;

/// The light in a weapon's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Light {
    /// The bone it comes from.
    pub bone: usize,
    /// How much of a key, of 4096, passes each tick.
    speed: i32,
    /// Red, green, blue and radius.
    keys: Arc<[[i16; 4]]>,
}

impl Light {
    pub fn read(data: &[u8], at: usize) -> Option<Self> {
        let half = |at: usize| Some(i16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
        let keys = u32::from_le_bytes(data.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let count = usize::from(*data.get(at)?);
        let keys = (0..count)
            .map(|key| {
                let [r, g, b, radius] = [0, 2, 4, 6].map(|part| half(keys + 8 * key + part));
                Some([r?, g?, b?, radius?])
            })
            .collect::<Option<Arc<[_]>>>()?;
        (!keys.is_empty()).then_some(Self { bone: usize::from(data[at + 1]), speed: i32::from(half(at + 2)?), keys })
    }

    /// The light at `tick`, `strength` of 4096, from a torch whose bone is at `at`.
    pub fn glow(&self, owner: LiveId, at: [i32; 3], tick: u64, strength: i32) -> Glow {
        let time = (self.speed * i32::from(tick as u16)).rem_euclid((self.keys.len() as i32) << 12);
        let (key, part) = ((time >> 12) as usize, time & (ONE - 1));
        let (from, to) = (self.keys[key].map(i32::from), self.keys[(key + 1) % self.keys.len()].map(i32::from));
        let radius = ((((to[3] - from[3]) * part >> 12) + from[3]) * strength >> 12).max(1);
        // The colour is not scaled, so a weak light is small, not dim.
        let colour = [0, 1, 2].map(|c| i32::from((((to[c] - from[c]) * part + from[c] * ONE) / radius) as i16));
        Glow { owner: Some(owner), at, radius, colour }
    }
}

/// The one light that shines now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glow {
    /// The torch, which does not light itself, if it is in the player's unit.
    pub owner: Option<LiveId>,
    pub at: [i32; 3],
    radius: i32,
    /// The colour for each unit of distance inside the radius, of 4096.
    colour: [i32; 3],
}

impl Glow {
    /// What it adds at a point. It reaches as far in a cube, not in a ball.
    pub fn shed(&self, point: [i32; 3]) -> [i32; 3] {
        let far = (0..3).map(|axis| (self.at[axis] - point[axis]).abs()).max().unwrap_or(i32::MAX);
        if far >= self.radius { [0; 3] } else { self.colour.map(|colour| (self.radius - far) * colour >> 12) }
    }

    /// The light of a unit that lies `shift` away, in the player's.
    pub fn from_beside(self, shift: [i32; 3]) -> Self {
        Self { owner: None, at: [0, 1, 2].map(|axis| self.at[axis] + shift[axis]), ..self }
    }

    /// The same light in a unit that lies `shift` away.
    pub fn beside(self, shift: [i32; 3]) -> Self {
        Self { at: [0, 1, 2].map(|axis| self.at[axis] - shift[axis]), ..self }
    }
}

/// A colour with the light on it.
pub fn under(colour: [u8; 3], shed: [i32; 3]) -> [u8; 3] {
    [0, 1, 2].map(|c| (i32::from(colour[c]) + shed[c]).clamp(0, 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TORCH: LiveId = LiveId { index: 0, generation: 0 };

    /// Two keys, one unit of the clock a quarter of a key.
    fn light() -> Light {
        let mut data = vec![2, 0];
        data.extend(0x400i16.to_le_bytes());
        data.extend(8u32.to_le_bytes());
        for value in [80i16, 40, 0, 1000, 40, 80, 0, 2000] {
            data.extend(value.to_le_bytes());
        }
        Light::read(&data, 0).expect("a light")
    }

    #[test]
    fn the_light_goes_from_key_to_key_and_around() {
        let at = |tick| light().glow(TORCH, [0; 3], tick, ONE);
        assert_eq!((at(0).radius, at(2).radius, at(4).radius), (1000, 1500, 2000));
        assert_eq!((at(6).radius, at(8)), (1500, at(0)), "the last key goes back to the first");
        assert_eq!(at(2).colour[0], 60 * ONE / 1500);
    }

    #[test]
    fn it_falls_off_to_the_sides_of_a_cube() {
        let glow = light().glow(TORCH, [100, 0, 0], 0, ONE);
        assert_eq!(glow.shed([600, 499, -300]), [39, 19, 0], "half way");
        assert_eq!(glow.shed([1100, 0, 0]), [0; 3]);
        assert_eq!(under([250, 10, 0], [39, 19, 0]), [255, 29, 0]);
        assert_eq!(glow.beside([1000, 0, 0]).shed([-900, 0, 0]), glow.shed([100, 0, 0]));
        let from = glow.from_beside([1000, 0, 0]);
        assert_eq!((from.owner, from.at), (None, [1100, 0, 0]));
        assert_eq!(from.beside([1000, 0, 0]).at, glow.at, "there and back");
    }

    #[test]
    fn a_weak_one_is_smaller_and_as_bright_at_its_heart() {
        let glow = light().glow(TORCH, [0; 3], 0, ONE / 2);
        assert_eq!(glow.radius, 500);
        assert_eq!(glow.shed([0; 3])[0], 79);
        assert_eq!(light().glow(TORCH, [0; 3], 0, 0).radius, 1);
    }

    #[test]
    fn a_light_past_the_end_is_none() {
        assert_eq!(Light::read(&[2, 0, 0, 4, 8, 0, 0, 0], 0), None);
    }
}
