//! What Raziel's blows touch, and what a script breaks (`docs/notes/struck-things.md`).

use crate::engine::live::LiveId;
use crate::engine::movers::Shape;
use crate::engine::shatter::Splinters;
use crate::object;
use crate::pose;

/// How an object can be touched and broken.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Touch {
    /// Its spheres that do not strike, in the resting model: middle and radius.
    pub spheres: Vec<([i32; 3], i32)>,
    /// What it is solid with.
    pub shape: Shape,
    pub splinters: Option<Splinters>,
    /// It goes to pieces even when a script only takes it away.
    pub fragile: bool,
    /// The glyph of fire burns it: an egg.
    pub burns: bool,
}

/// What was struck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Struck {
    Object(LiveId),
    /// A terrain group, by its place among the groups.
    Group(usize),
}

/// The flag of an object header behind [`Touch::fragile`].
const FRAGILE: u32 = 0x8000;
/// Its tuning, and the mark of a physical one, whose tuning says other things.
const TUNING: usize = 0x1C;
const PHYSICAL: u16 = 0xB00B;
/// The flag at `+6` of a physical one that is behind [`Touch::burns`].
const BURNS: u16 = 0x4000;
/// A record that lasts longer than this many frames is not one.
const LONGEST: u64 = 600;

impl Touch {
    /// Of the container `bytes` of an object.
    pub fn of(bytes: &[u8], model: &object::ObjectModel) -> Self {
        let spheres = object::spheres(bytes);
        let spheres = spheres.iter().filter(|sphere| sphere.id != object::STRIKES).filter_map(|sphere| {
            let bone = object::bone_rest_position(model, sphere.bone)?;
            Some(([0, 1, 2].map(|axis| bone[axis] + sphere.centre[axis]), sphere.radius))
        });
        let splinters = object::object_view(bytes).and_then(|(data, _)| splinters(data));
        Self { spheres: spheres.collect(), shape: object::solid_triangles(bytes).into(), splinters, fragile: object::header_flags(bytes) & FRAGILE != 0, burns: object::object_view(bytes).is_some_and(|(data, _)| burns(data) == Some(true)) }
    }

    /// Whether one of `hands` touches it where it is.
    pub fn meets(&self, at: [i32; 3], rotation: [i16; 3], hands: &[([i32; 3], i32)]) -> bool {
        let turn = pose::placed_turn(rotation);
        self.spheres.iter().any(|&(centre, radius)| {
            let centre = [0, 1, 2].map(|row| at[row] + (0..3).map(|axis| turn[row][axis] * centre[axis] as f32).sum::<f32>().round() as i32);
            hands.iter().any(|&(hand, reach)| {
                let gap: i64 = (0..3).map(|axis| i64::from(hand[axis] - centre[axis]).pow(2)).sum();
                gap <= i64::from(reach + radius).pow(2)
            })
        })
    }
}

fn burns(data: &[u8]) -> Option<bool> {
    let tuning = u32::from_le_bytes(data.get(TUNING..TUNING + 4)?.try_into().ok()?) as usize;
    let word = |at: usize| Some(u16::from_le_bytes(data.get(tuning + at..tuning + at + 2)?.try_into().ok()?));
    Some(tuning != 0 && word(4)? == PHYSICAL && word(6)? & BURNS != 0)
}

/// The way an object breaks: the second word of its tuning.
fn splinters(data: &[u8]) -> Option<Splinters> {
    let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize);
    let tuning = word(TUNING).filter(|&at| at != 0)?;
    let mark = data.get(tuning + 4..tuning + 6)?;
    if u16::from_le_bytes([mark[0], mark[1]]) == PHYSICAL {
        return None;
    }
    let at = word(tuning + 4).filter(|&at| at != 0)?;
    Splinters::read(data, at).filter(|splinters| (1..=LONGEST).contains(&splinters.life))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_touches_a_turned_sphere() {
        let bell = Touch { spheres: vec![([1000, 0, 0], 200)], ..Touch::default() };
        let hand = |at| [(at, 50)];
        assert!(bell.meets([0, 0, 500], [0; 3], &hand([760, 0, 500])));
        assert!(!bell.meets([0, 0, 500], [0; 3], &hand([740, 0, 500])));
        assert!(bell.meets([0, 0, 500], [0, 0, 1024], &hand([0, 1000, 500])), "a quarter turn");
        assert!(!bell.meets([0, 0, 500], [0, 0, 1024], &[]));
    }

    #[test]
    fn the_tuning_says_how_it_breaks_unless_it_is_physical() {
        let mut data = vec![0u8; 0x80];
        data[0x1C] = 0x40;
        data[0x40] = 2;
        data[0x44] = 0x48;
        for (field, value) in [(4, 45), (6, 10), (8, 4), (0xA, 30), (0xC, 30), (0xE, 1000), (0x10, 7), (0x12, -9i16)] {
            data[0x48 + field..0x4A + field].copy_from_slice(&value.to_le_bytes());
        }
        let found = splinters(&data).expect("pieces");
        assert_eq!((found.speed, found.rise, found.spread, found.scatter, found.life, found.turn, found.fall), (45, 10, 4, 30, 30, 7, -9));
        data[0x44..0x46].copy_from_slice(&PHYSICAL.to_le_bytes());
        assert_eq!(splinters(&data), None);
        data[0x1C] = 0;
        assert_eq!(splinters(&data), None);
    }
}
