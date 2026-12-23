//! Raziel's health on the screen: a spiral of light in the corner
//! (`docs/notes/player-health.md` §5). Only its shape and its colours; what it
//! shows comes from [`crate::engine::player_health`].

/// How many pieces the band has.
pub const PIECES: usize = 64;

/// Angles go 4096 to a turn, radii 4096 to a point.
const UNIT: f32 = 4096.0;
const FIRST_RADIUS: f32 = 8192.0;
const PIECE_RADIUS: f32 = 1088.0;
/// From the middle of the band to its edge.
const HALF_BAND: f32 = 7168.0;

/// The turn from one piece to the next: with one bar and for each more.
const TURN: i32 = 0x80;
const TURN_PER_BAR: i32 = 0x20;
const TURN_SPEED: i32 = 4;
/// Pieces to a side while the spiral has corners.
const SIDE: i32 = 6;

/// Red, green, blue and how much of the picture they hide.
pub type Colour = [f32; 4];

const HIDES: f32 = 58.0 / 255.0;

/// The colours are doubled when they are drawn.
const fn doubled(r: u8, g: u8, b: u8) -> Colour {
    [r as f32 * 2.0 / 255.0, g as f32 * 2.0 / 255.0, b as f32 * 2.0 / 255.0, HIDES]
}

/// A strong, a middle and a weak light follow each other along the band.
const FULL: [Colour; 3] = [doubled(105, 127, 126), doubled(93, 112, 110), doubled(78, 96, 93)];
const FULL_EDGE: Colour = doubled(11, 24, 36);
const WEAK: [Colour; 3] = [doubled(0, 127, 0), doubled(0, 112, 0), doubled(0, 95, 0)];
const WEAK_EDGE: Colour = doubled(0, 34, 0);
const EMPTY_MATERIAL: Colour = doubled(10, 21, 0);
const EMPTY_SPECTRAL: Colour = doubled(5, 10, 0);

/// What a realm's bar holds: how many bars it is long (0 in the spectral realm),
/// its value and its full value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bar {
    pub bars: i32,
    pub value: i64,
    pub full: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spiral {
    bar: Bar,
    turn: i32,
    side: i32,
    wave: usize,
}

/// A cut through the band, in points from the middle of the spiral, and the
/// colour of its middle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rib {
    pub inner: [f32; 2],
    pub middle: [f32; 2],
    pub outer: [f32; 2],
    pub colour: Colour,
}

impl Default for Spiral {
    fn default() -> Self {
        Self { bar: Bar { bars: 0, value: 100, full: 100_000 }, turn: TURN, side: SIDE, wave: 0 }
    }
}

fn point(radius: f32, angle: f32) -> [f32; 2] {
    let (sine, cosine) = (angle * std::f32::consts::TAU / UNIT).sin_cos();
    // The original rounds as if it dropped the fraction, but keeps it.
    [-cosine * radius, sine * radius].map(|part| (part + if part < 0.0 { -UNIT / 2.0 } else { UNIT / 2.0 }) / UNIT)
}

fn between(from: [f32; 2], to: [f32; 2], part: f32) -> [f32; 2] {
    [0, 1].map(|axis| from[axis] + (to[axis] - from[axis]) * part)
}

impl Spiral {
    /// One frame of the game, 30 in a second. The spiral gets corners in the
    /// spectral realm and loses them in the material one, a step each frame, and
    /// only then shows the new bar.
    pub fn tick(&mut self, bar: Bar) {
        if self.bar.bars != 0 || self.whole() {
            self.wave += 1;
        }
        if bar.bars == 0 && self.side < SIDE {
            self.side += 1;
            self.bar.bars = 0;
        } else if bar.bars != 0 && self.side > 1 {
            self.side -= 1;
        } else {
            let turn = TURN + TURN_PER_BAR * (bar.bars - 1).clamp(0, 3);
            self.turn += (turn - self.turn).clamp(-TURN_SPEED, TURN_SPEED);
            self.bar = bar;
        }
    }

    fn whole(&self) -> bool {
        self.bar.value == self.bar.full
    }

    /// Whether light shines behind it.
    pub fn glows(&self) -> bool {
        self.bar.bars != 0 || self.whole()
    }

    pub fn edge(&self) -> Colour {
        if self.glows() { FULL_EDGE } else { WEAK_EDGE }
    }

    fn colour(&self, piece: usize) -> Colour {
        let lights = if self.glows() { FULL } else { WEAK };
        let empty = if self.bar.bars == 0 { EMPTY_SPECTRAL } else { EMPTY_MATERIAL };
        let light = lights[[0, 1, 2, 1][(self.wave + piece) / 4 % 4]];
        let step = (self.bar.full / PIECES as i64).max(1);
        let (last, rest) = (self.bar.value.max(0) / step, self.bar.value.max(0) % step);
        match (piece as i64).cmp(&last) {
            std::cmp::Ordering::Less => light,
            std::cmp::Ordering::Greater => empty,
            std::cmp::Ordering::Equal => {
                let part = rest as f32 / step as f32;
                let mut mixed = [0, 1, 2, 3].map(|at| light[at] * part + empty[at] * (1.0 - part));
                mixed[3] = HIDES;
                mixed
            }
        }
    }

    /// The band from the middle of the spiral to its end.
    pub fn ribs(&self) -> Vec<Rib> {
        let start = point(FIRST_RADIUS, 0.0);
        let empty = if self.bar.bars == 0 { EMPTY_SPECTRAL } else { EMPTY_MATERIAL };
        let mut ribs = vec![Rib { inner: start, middle: start, outer: start, colour: empty }];
        for piece in 0..PIECES {
            let at = |aside: f32| {
                let on = |piece: usize| point(FIRST_RADIUS + PIECE_RADIUS * piece as f32 + aside, (self.turn * piece as i32) as f32);
                if self.bar.bars != 0 {
                    return on(piece + 1);
                }
                let side = self.side as usize;
                let corner = piece / side * side;
                between(on(corner), on(corner + side), (piece % side) as f32 / side as f32)
            };
            let middle = at(0.0);
            let last = piece + 1 == PIECES;
            let edge = |aside: f32| if last { middle } else { at(aside) };
            ribs.push(Rib { inner: edge(-HALF_BAND), middle, outer: edge(HALF_BAND), colour: self.colour(piece) });
        }
        ribs
    }
}

/// The light behind a spiral: its middle and its radius.
pub fn glow(ribs: &[Rib]) -> ([f32; 2], f32) {
    let reach = |axis: usize| {
        let of = ribs.iter().skip(1).map(|rib| rib.outer[axis]);
        (of.clone().fold(f32::MAX, f32::min), of.fold(f32::MIN, f32::max))
    };
    let ((left, right), (top, bottom)) = (reach(0), reach(1));
    // 320 points of the first game's screen to 512 of this one.
    let half = ((right - left) * 0.5 * 320.0 / 512.0 + 2.0).trunc();
    ([(left + right) / 2.0, (top + bottom) / 2.0], half * 1.8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled(bar: Bar) -> Spiral {
        let mut spiral = Spiral::default();
        (0..60).for_each(|_| spiral.tick(bar));
        spiral
    }

    #[test]
    fn the_band_lights_up_to_the_value() {
        let spiral = settled(Bar { bars: 1, value: 50_000, full: 100_000 });
        assert!(spiral.glows());
        let ribs = spiral.ribs();
        assert_eq!(ribs.len(), PIECES + 1);
        let lit = ribs.iter().skip(1).take_while(|rib| rib.colour[2] > 0.3).count();
        assert_eq!(lit, 32);
        assert_eq!(ribs[PIECES].colour, EMPTY_MATERIAL);
        assert_eq!(ribs[PIECES].inner, ribs[PIECES].outer, "it ends in a point");
    }

    #[test]
    fn a_weak_soul_is_green_and_does_not_shine() {
        let weak = settled(Bar { bars: 0, value: 99_999, full: 100_000 });
        assert!(!weak.glows() && weak.colour(3)[0] == 0.0);
        let whole = settled(Bar { bars: 0, value: 100_000, full: 100_000 });
        assert!(whole.glows() && whole.colour(3)[0] > 0.0);
    }

    #[test]
    fn the_corners_go_before_the_new_bar_shows() {
        let mut spiral = Spiral::default();
        let bar = Bar { bars: 1, value: 100_000, full: 100_000 };
        (0..5).for_each(|_| spiral.tick(bar));
        assert_eq!((spiral.side, spiral.bar.bars), (1, 0));
        spiral.tick(bar);
        assert_eq!(spiral.bar, bar);
        spiral.tick(Bar { bars: 0, ..bar });
        assert_eq!((spiral.side, spiral.bar.bars), (2, 0));
    }

    #[test]
    fn more_bars_wind_it_tighter() {
        assert_eq!(settled(Bar { bars: 1, value: 1, full: 100_000 }).turn, 0x80);
        assert_eq!(settled(Bar { bars: 4, value: 1, full: 400_000 }).turn, 0xE0);
        let (middle, radius) = glow(&settled(Bar { bars: 1, value: 1, full: 100_000 }).ribs());
        assert!(middle[0].abs() < 4.0 && (20.0..30.0).contains(&radius));
    }
}
