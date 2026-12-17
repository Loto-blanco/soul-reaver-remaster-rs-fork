//! The reverb of the original's music chip (`docs/notes/music.md` §6): the
//! PlayStation's reverb, run at half rate between a 39-tap filter that halves
//! the send and a 4-tap one that doubles the result back. The music starts it
//! with the "studio medium" preset of the PlayStation library.

/// The work area ends where the chip's memory ends, in bytes.
const END: i32 = 0x8_0000;
/// Where "studio medium" starts its work area, in 8-byte units.
const STUDIO_MEDIUM_START: i32 = 0xF6F8;
/// The "studio medium" registers, in the chip's order.
const STUDIO_MEDIUM: [u16; 32] = [
    0x00B1, 0x007F, 0x70F0, 0x4FA8, 0xBCE0, 0x4510, 0xBEF0, 0xB4C0, 0x5280, 0x4EC0, 0x0904, 0x076B, 0x0824, 0x065F, 0x07A2, 0x0616,
    0x076C, 0x05ED, 0x05EC, 0x042E, 0x050F, 0x0305, 0x0462, 0x02B7, 0x042F, 0x0265, 0x0264, 0x01B2, 0x0100, 0x0080, 0x8000, 0x8000,
];

/// The registers by name. Offsets are in bytes, volumes are signed.
#[derive(Clone, Copy, Debug)]
struct Preset {
    apf_offset: [i32; 2],
    iir_volume: i32,
    comb_volume: [i32; 4],
    wall_volume: i32,
    apf_volume: [i32; 2],
    same: [i32; 2],
    comb: [[i32; 2]; 4],
    same_from: [i32; 2],
    diff: [i32; 2],
    diff_from: [i32; 2],
    apf: [[i32; 2]; 2],
    input_volume: [i32; 2],
}

impl Preset {
    fn new(registers: [u16; 32]) -> Self {
        let offset = |at: usize| i32::from(registers[at]) * 8;
        let volume = |at: usize| i32::from(registers[at] as i16);
        let pair = |at: usize| [offset(at), offset(at + 1)];
        Self {
            apf_offset: pair(0),
            iir_volume: volume(2),
            comb_volume: [volume(3), volume(4), volume(5), volume(6)],
            wall_volume: volume(7),
            apf_volume: [volume(8), volume(9)],
            same: pair(10),
            comb: [pair(12), pair(14), pair(20), pair(22)],
            same_from: pair(16),
            diff: pair(18),
            diff_from: pair(24),
            apf: [pair(26), pair(28)],
            input_volume: [volume(30), volume(31)],
        }
    }
}

/// A product cut to 32 bits, then shifted.
fn scaled(value: i64, shift: u32) -> i32 {
    (value as i32) >> shift
}

fn clip(value: i32) -> i32 {
    value.clamp(-0x7FFF, 0x7FFF)
}

#[derive(Clone, Debug)]
pub struct Reverb {
    preset: Preset,
    start: i32,
    /// The work area, in 16-bit words from `start`.
    work: Vec<i16>,
    /// The byte address the taps are read from.
    at: i32,
    /// The send of the last 64 samples, and the result of the last 16.
    sent: [[i32; 64]; 2],
    made: [[i32; 16]; 2],
    count: u32,
}

impl Default for Reverb {
    fn default() -> Self {
        Self::new(STUDIO_MEDIUM, STUDIO_MEDIUM_START)
    }
}

impl Reverb {
    fn new(registers: [u16; 32], start: i32) -> Self {
        let start = start * 8;
        Self {
            preset: Preset::new(registers),
            start,
            work: vec![0; ((END - start) / 2) as usize],
            at: start,
            sent: [[0; 64]; 2],
            made: [[0; 16]; 2],
            count: 0,
        }
    }

    /// A byte address `offset` past the read point, kept in the work area.
    fn wrap(&self, address: i32) -> i32 {
        self.start + (address - self.start).rem_euclid(END - self.start)
    }

    fn tap(&self, offset: i32) -> i32 {
        self.wrap(offset + self.at)
    }

    /// The word `offset` past the read point.
    fn peek(&self, offset: i32) -> i32 {
        self.read(self.tap(offset))
    }

    fn read(&self, address: i32) -> i32 {
        i32::from(self.work[((address - self.start) / 2) as usize])
    }

    fn write(&mut self, address: i32, value: i32) {
        let index = ((address - self.start) / 2) as usize;
        self.work[index] = value as i16;
    }

    /// One step at half rate: the send in, the taps moved on.
    fn taps(&mut self, send: [i32; 2]) {
        let p = self.preset;
        let input = [0, 1].map(|side| clip(send[side]) as i64 * p.input_volume[side] as i64);
        let wall = |from: i32, side: usize| clip(scaled(self.peek(from) as i64 * p.wall_volume as i64 + input[side], 15));
        let walls = [wall(p.same_from[0], 0), wall(p.same_from[1], 1), wall(p.diff_from[1], 0), wall(p.diff_from[0], 1)];
        let keep = 0x8000 - p.iir_volume;
        let targets = [p.same[0], p.same[1], p.diff[0], p.diff[1]];
        let filtered = std::array::from_fn::<i32, 4, _>(|k| {
            clip(scaled(self.peek(targets[k]) as i64 * keep as i64 + walls[k] as i64 * p.iir_volume as i64, 15))
        });
        for (target, value) in targets.into_iter().zip(filtered) {
            let address = self.wrap(self.tap(target) + 2);
            self.write(address, value);
        }
        let combs = [0, 1].map(|side| {
            let term = |k: usize| (self.peek(p.comb[k][side]) * p.comb_volume[k]) >> 15;
            clip(term(3) + term(2) + term(1) + term(0))
        });
        let apf = |stage: usize, side: usize| self.read(self.wrap(self.tap(p.apf[stage][side]) - p.apf_offset[stage]));
        let first = [apf(0, 0), apf(0, 1)];
        let second = [apf(1, 0), apf(1, 1)];
        let [volume, other] = p.apf_volume;
        let flipped = volume ^ -0x8000;
        let ones = [0, 1].map(|side| clip(combs[side] - scaled(first[side] as i64 * volume as i64, 15)));
        let twos = [0, 1].map(|side| {
            let value = combs[side] as i64 * volume as i64 - second[side] as i64 * other as i64 - first[side] as i64 * flipped as i64;
            clip(scaled(value, 15))
        });
        for (stage, values) in [ones, twos].into_iter().enumerate() {
            for side in 0..2 {
                let address = self.tap(p.apf[stage][side]);
                self.write(address, values[side]);
            }
        }
    }

    /// The reverb at half rate: the send in, what it makes out.
    fn half(&mut self, send: [i32; 2]) -> [i32; 2] {
        self.taps(send.map(|side| side * 2 / 3));
        let p = self.preset;
        let made = [0, 1].map(|side| self.read(self.tap(p.apf[1][side])) + self.read(self.tap(p.apf[0][side])));
        self.at += 2;
        if self.at >= END {
            self.at = self.start;
        }
        made
    }

    /// The reverb of one sample of send, before its volume.
    pub fn next(&mut self, send: [i32; 2]) -> [i32; 2] {
        let count = self.count;
        self.count = self.count.wrapping_add(1);
        let slot = |back: i32, size: u32| (count.wrapping_add(back as u32) & (size - 1)) as usize;
        for side in 0..2 {
            self.sent[side][slot(0, 64)] = send[side];
        }
        if count & 1 == 0 {
            return [0, 1].map(|side| {
                let made = |back: i32| i64::from(self.made[side][slot(back, 16)]);
                scaled(made(-5) * 0x3DEF + made(-3) * 0x3E4C + made(-7) * 0x19C + made(-1) * 0x1A8, 15)
            });
        }
        let down = [0, 1].map(|side| {
            let s = |back: i32| i64::from(self.sent[side][slot(back, 64)]);
            let inner = (s(-12) + s(-26)) * -0x134
                + ((s(-16) + s(-22)) * 0x128 + s(-4) + s(30)) * -5
                + (s(-18) + s(-20)) * 0x1403
                + (s(-10) + s(-28)) * 0x85
                + (s(-14) + s(-24)) * 0x29A
                + s(-19) * 0x2000
                + s(-2)
                + s(28);
            scaled(inner * 2 + (s(-8) + s(-30)) * -0x67 + (s(-6) + s(-32)) * 0x23 - s(26) - i64::from(send[side]), 15)
        });
        let made = self.half(down);
        for side in 0..2 {
            self.made[side][slot(0, 16)] = made[side];
        }
        [0, 1].map(|side| {
            let made = |back: i32| i64::from(self.made[side][slot(back, 16)]);
            scaled(made(-4) * 0x59B3 - made(0) + made(-6) * 0x12C7 + made(-2) * 0x1307, 15)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An impulse at sample 2: what the original's chip gives back, checked
    /// against it sample by sample (`docs/notes/music.md` §6).
    #[test]
    fn an_impulse_comes_back_as_the_original_makes_it() {
        let mut reverb = Reverb::default();
        let out: Vec<[i32; 2]> = (0..2400).map(|n| reverb.next(if n == 2 { [20_000, -12_000] } else { [0, 0] })).collect();
        let first = out.iter().position(|side| *side != [0, 0]).expect("an echo");
        assert_eq!(first, 1792);
        assert_eq!(out[1792..1800].iter().map(|side| side[0]).collect::<Vec<_>>(), [-68, -776, -2549, -3750, -2827, -1209, -401, -145]);
    }

    #[test]
    fn silence_stays_silent() {
        let mut reverb = Reverb::default();
        assert!((0..40_000).all(|_| reverb.next([0, 0]) == [0, 0]));
    }

    #[test]
    fn the_work_area_wraps_and_keeps_going() {
        let mut reverb = Reverb::default();
        let span = (END - STUDIO_MEDIUM_START * 8) / 2;
        let mut heard = 0;
        for n in 0..(4 * span) {
            let send = if n % 3000 == 0 { [10_000, 10_000] } else { [0, 0] };
            heard += i32::from(reverb.next(send) != [0, 0]);
        }
        assert!(reverb.at >= reverb.start && reverb.at < END);
        assert!(heard > span, "{heard}");
    }
}
