//! What the scripts of a level do to the whole picture: fades and a camera
//! that shakes (`docs/notes/live-scenes.md`). Times are ticks, two to a frame.

/// The kind of a fade that only hides the health display.
const HIDE_DISPLAY: i32 = 11;
const FADE: i32 = 10;

/// A fade between the picture and black.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Fade {
    to_black: bool,
    left: u32,
    length: u32,
    /// The health display is away.
    hides: bool,
}

impl Fade {
    /// Below 0 frames it goes to black and stays, over 0 it comes from black.
    /// The other kind draws nothing, but takes the place of a fade.
    pub fn set(&mut self, kind: i32, frames: i32) {
        match kind {
            FADE => {
                let length = frames.unsigned_abs() * 2;
                *self = Self { to_black: frames < 0, left: length, length, ..*self };
            }
            HIDE_DISPLAY => *self = Self { hides: frames < 0, ..Self::default() },
            _ => {}
        }
    }

    /// How a game begins: its first scene has no display.
    pub fn first(unit: &str) -> Self {
        Self { hides: unit.eq_ignore_ascii_case("under1"), ..Self::default() }
    }

    pub fn hides_display(&self) -> bool {
        self.hides
    }

    pub fn tick(&mut self) {
        self.left = self.left.saturating_sub(1);
    }

    /// How much is taken from each colour, 0 to 1.
    pub fn black(&self) -> f32 {
        let left = self.left as f32 / self.length.max(1) as f32;
        if self.to_black { 1.0 - left } else { left }
    }
}

const SHAKES: usize = 16;

/// Where the eye goes while it shakes: -128 to 127 on each axis. The original
/// draws them when it starts, from the generator of its library.
fn offsets() -> [[f32; 3]; SHAKES] {
    let mut seed = 1u32;
    std::array::from_fn(|_| {
        std::array::from_fn(|_| {
            seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
            f32::from((seed >> 16) as u8) - 128.0
        })
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shake {
    left: u32,
    percent: i32,
    ticks: usize,
}

impl Shake {
    /// The longer time and the larger strength stay.
    pub fn set(&mut self, frames: i32, percent: i32) {
        let strength = if self.left > 0 { self.percent.max(percent) } else { percent };
        let left = self.left.max(frames.max(0) as u32 * 2);
        *self = Self { left, percent: strength, ticks: 0 };
    }

    /// The frames left and the strength in percent.
    pub fn now(&self) -> (i32, i32) {
        ((self.left / 2) as i32, self.percent)
    }

    pub fn tick(&mut self) {
        self.left = self.left.saturating_sub(1);
        self.ticks += 1;
    }

    /// How far the eye is from its place.
    pub fn offset(&self) -> [f32; 3] {
        if self.left == 0 {
            return [0.0; 3];
        }
        let offsets = offsets();
        // Between two frames it is halfway.
        let [from, to] = [self.ticks / 2, self.ticks.div_ceil(2)].map(|frame| offsets[frame % SHAKES]);
        std::array::from_fn(|axis| (from[axis] + to[axis]) / 2.0 * self.percent as f32 / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_to_black_stays_and_comes_back() {
        let mut fade = Fade::default();
        assert_eq!(fade.black(), 0.0);
        fade.set(10, -2);
        let mut seen = vec![fade.black()];
        for _ in 0..5 {
            fade.tick();
            seen.push(fade.black());
        }
        assert_eq!(seen, [0.0, 0.25, 0.5, 0.75, 1.0, 1.0]);
        fade.set(10, 1);
        assert_eq!(fade.black(), 1.0);
        fade.tick();
        fade.tick();
        assert_eq!(fade.black(), 0.0);
        fade.set(10, -1);
        (0..4).for_each(|_| fade.tick());
        fade.set(11, 15);
        assert_eq!(fade.black(), 0.0, "the other kind ends it");
    }

    #[test]
    fn it_shakes_for_its_time_and_keeps_the_stronger() {
        let mut shake = Shake::default();
        assert_eq!(shake.offset(), [0.0; 3]);
        shake.set(2, 50);
        let first = shake.offset();
        assert!(first != [0.0; 3] && first.iter().all(|value| value.abs() <= 64.0));
        shake.set(1, 100);
        assert_eq!(shake.offset(), first.map(|value| value * 2.0));
        (0..3).for_each(|_| shake.tick());
        assert_ne!(shake.offset(), [0.0; 3]);
        shake.tick();
        assert_eq!(shake.offset(), [0.0; 3]);
    }
}
