//! The PlayStation sound chip, as the original emulates it to play music
//! (`docs/notes/music.md`). A voice reads 16-byte ADPCM blocks from a sample
//! bank, steps through them at a pitch where 4096 plays 44100 samples a
//! second, smooths them with the chip's gaussian table and shapes them with
//! an ADSR envelope. Voices may also feed the reverb, which the chip adds to
//! what it plays.

use std::sync::Arc;

use crate::reverb::Reverb;

/// Samples a second the chip makes.
pub const RATE: u32 = 44_100;
pub const VOICES: usize = 24;
const BLOCK_BYTES: usize = 16;
const BLOCK_SAMPLES: usize = 28;
/// A block in pitch-counter units: 28 samples of 4096.
const BLOCK_SPAN: u32 = 0x1_C000;
/// The fastest a voice may step: four samples in one.
const FASTEST: u16 = 0x4000;
const FILTERS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];
const LOUDEST: i32 = 0x7FFF;
/// The chip's main volume as the game leaves it, and the reverb's.
const MAIN_VOLUME: i64 = 0x3FFF;
const REVERB_VOLUME: i64 = 10_000;

/// What an envelope is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    Off,
}

/// The chip's ADSR envelope: two 16-bit words of rates and a level up to 0x7FFF.
#[derive(Clone, Copy, Debug)]
pub struct Envelope {
    first: u16,
    second: u16,
    pub level: i32,
    pub stage: Stage,
    wait: u32,
}

impl Envelope {
    pub fn new(first: u16, second: u16) -> Self {
        Self { first, second, level: 0, stage: Stage::Attack, wait: 0 }
    }

    pub fn release(&mut self) {
        if self.stage != Stage::Off {
            self.stage = Stage::Release;
            self.wait = 0;
        }
    }

    /// Whether the level goes up and down by a share of itself, whether it
    /// goes down, and the rate: a shift in the high five bits and a step in the
    /// low two.
    fn rates(&self) -> (bool, bool, u16) {
        let [first, second] = [self.first, self.second];
        match self.stage {
            Stage::Attack => (first & 0x8000 != 0, false, (first >> 8) & 0x7F),
            Stage::Decay => (true, true, ((first >> 4) & 0xF) << 2),
            Stage::Sustain => (second & 0x8000 != 0, second & 0x4000 != 0, (second >> 6) & 0x7F),
            Stage::Release | Stage::Off => (second & 0x20 != 0, true, (second & 0x1F) << 2),
        }
    }

    /// One sample on.
    pub fn tick(&mut self) {
        if self.stage == Stage::Off {
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
        } else {
            let (exponential, falling, rate) = self.rates();
            let shift = i32::from(rate >> 2);
            let low = i32::from(rate & 3);
            let mut step = if falling { low - 8 } else { 7 - low } << (11 - shift).max(0);
            let mut cycles = 1u32 << (shift - 11).max(0);
            if exponential && !falling && self.level > 0x6000 {
                cycles *= 4;
            }
            // A shift, not a division: the step never rounds to nothing, so a
            // falling level always reaches 0.
            if exponential && falling {
                step = (step * self.level) >> 15;
            }
            self.level = (self.level + step).clamp(0, LOUDEST);
            self.wait = cycles - 1;
        }
        match self.stage {
            Stage::Attack if self.level >= LOUDEST => self.stage = Stage::Decay,
            Stage::Decay if (self.level >> 11) <= i32::from(self.first & 0xF) => self.stage = Stage::Sustain,
            Stage::Release if self.level == 0 => self.stage = Stage::Off,
            _ => {}
        }
    }
}

/// One sounding voice.
#[derive(Clone, Debug)]
pub struct Voice {
    bank: Arc<[u8]>,
    /// The next block to read, and where an end flag sends the voice.
    next: usize,
    repeat: usize,
    /// The flags of the block sounding now.
    flags: u8,
    /// The last three samples of the block before, then this block's 28.
    samples: [i32; 3 + BLOCK_SAMPLES],
    previous: (i32, i32),
    counter: u32,
    pub pitch: u16,
    /// Left and right, up to 0x3FFF.
    pub volume: [i32; 2],
    pub envelope: Envelope,
    /// Whether the voice also feeds the reverb.
    pub reverb: bool,
}

impl Voice {
    /// Key on at byte `at` of `bank`.
    pub fn start(bank: Arc<[u8]>, at: usize, pitch: u16, volume: [i32; 2], adsr: [u16; 2]) -> Self {
        Self {
            bank,
            next: at,
            repeat: at,
            flags: 0,
            samples: [0; 3 + BLOCK_SAMPLES],
            previous: (0, 0),
            counter: BLOCK_SPAN,
            pitch,
            volume,
            envelope: Envelope::new(adsr[0], adsr[1]),
            reverb: false,
        }
    }

    pub fn sounding(&self) -> bool {
        self.envelope.stage != Stage::Off
    }

    fn silence(&mut self) {
        self.envelope.level = 0;
        self.envelope.stage = Stage::Off;
    }

    /// Read the next block. The block that just ended may send the voice back
    /// to its repeat point, or end it.
    fn read_block(&mut self) {
        if self.flags & 1 != 0 {
            if self.flags & 2 == 0 {
                return self.silence();
            }
            self.next = self.repeat;
        }
        let Some(block) = self.bank.get(self.next..self.next + BLOCK_BYTES) else {
            return self.silence();
        };
        self.flags = block[1];
        if self.flags & 4 != 0 {
            self.repeat = self.next;
        }
        let shift = match i32::from(block[0] & 0xF) {
            13.. => 9,
            shift => shift,
        };
        let (old, older) = FILTERS.get(usize::from(block[0] >> 4)).copied().unwrap_or((0, 0));
        self.samples.copy_within(BLOCK_SAMPLES.., 0);
        let (mut last, mut before) = self.previous;
        for index in 0..BLOCK_SAMPLES {
            let byte = block[2 + index / 2];
            let nibble = if index % 2 == 0 { byte & 0xF } else { byte >> 4 };
            let value = ((i32::from(nibble) << 28) >> 16) >> shift;
            let sample = (value + ((last * old + before * older) >> 6)).clamp(-0x8000, 0x7FFF);
            self.samples[3 + index] = sample;
            (last, before) = (sample, last);
        }
        self.previous = (last, before);
        self.next += BLOCK_BYTES;
    }

    /// The next sample, left and right.
    pub fn next(&mut self) -> [i32; 2] {
        if !self.sounding() {
            return [0; 2];
        }
        if self.counter >= BLOCK_SPAN {
            self.counter -= BLOCK_SPAN;
            self.read_block();
            if !self.sounding() {
                return [0; 2];
            }
        }
        let index = (self.counter >> 12) as usize;
        let phase = ((self.counter >> 4) & 0xFF) as usize;
        let taps = &self.samples[index..index + 4];
        let value = [0xFF - phase, 0x1FF - phase, 0x100 + phase, phase]
            .iter()
            .zip(taps)
            .map(|(&weight, &sample)| (i32::from(GAUSS[weight]) * sample) >> 15)
            .sum::<i32>();
        self.counter += u32::from(self.pitch.min(FASTEST));
        let value = (value * self.envelope.level) >> 15;
        self.envelope.tick();
        // The chip keeps a volume doubled and takes the top half of the product.
        self.volume.map(|side| value.wrapping_mul(side * 2) >> 16)
    }
}

/// Up to 24 voices, added up, and the reverb of those that feed it.
#[derive(Clone, Debug, Default)]
pub struct Spu {
    pub voices: [Option<Voice>; VOICES],
    reverb: Reverb,
}

impl Spu {
    /// The next sample of every voice together, left and right: the voices
    /// at the main volume and the reverb at its own, each `>> 13`.
    pub fn next(&mut self) -> [i16; 2] {
        let mut dry = [0i32; 2];
        let mut send = [0i32; 2];
        for voice in self.voices.iter_mut().flatten() {
            let [left, right] = voice.next();
            dry[0] += left;
            dry[1] += right;
            if voice.reverb {
                send[0] += left;
                send[1] += right;
            }
        }
        let wet = self.reverb.next(send);
        [0, 1].map(|side| {
            let mixed = ((i64::from(wet[side]) * REVERB_VOLUME) >> 13) + ((i64::from(dry[side]) * (MAIN_VOLUME * 2)) >> 13);
            mixed.clamp(-0x7FFF, 0x7FFF) as i16
        })
    }
}

/// The chip's interpolation weights.
const GAUSS: [i16; 512] = [
    -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
    0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 3, 3,
    3, 4, 4, 5, 5, 6, 7, 7, 8, 9, 9, 10, 11, 12, 13, 14,
    15, 16, 17, 18, 19, 21, 22, 24, 25, 27, 28, 30, 32, 33, 35, 37,
    39, 41, 44, 46, 48, 51, 53, 56, 58, 61, 64, 67, 70, 73, 77, 80,
    84, 87, 91, 95, 99, 103, 107, 111, 116, 120, 125, 130, 135, 140, 145, 150,
    156, 161, 167, 173, 179, 186, 192, 199, 205, 212, 219, 227, 234, 242, 250, 257,
    266, 274, 283, 291, 300, 309, 319, 328, 338, 348, 358, 369, 379, 390, 401, 412,
    424, 436, 448, 460, 473, 485, 498, 512, 525, 539, 553, 567, 582, 597, 612, 627,
    643, 659, 675, 692, 708, 726, 743, 761, 779, 797, 816, 835, 854, 874, 894, 914,
    935, 956, 977, 999, 1020, 1043, 1066, 1089, 1112, 1136, 1160, 1184, 1209, 1234, 1260, 1286,
    1312, 1339, 1366, 1394, 1422, 1450, 1479, 1508, 1537, 1567, 1598, 1628, 1660, 1691, 1723, 1756,
    1789, 1822, 1856, 1890, 1924, 1959, 1995, 2031, 2067, 2104, 2141, 2179, 2217, 2256, 2295, 2334,
    2374, 2415, 2456, 2497, 2539, 2582, 2624, 2668, 2712, 2756, 2801, 2846, 2892, 2938, 2985, 3032,
    3079, 3128, 3176, 3225, 3275, 3325, 3376, 3427, 3479, 3531, 3584, 3637, 3691, 3745, 3799, 3855,
    3910, 3967, 4023, 4081, 4138, 4197, 4255, 4315, 4374, 4435, 4495, 4557, 4619, 4681, 4744, 4807,
    4871, 4935, 5000, 5065, 5131, 5197, 5264, 5332, 5399, 5468, 5536, 5606, 5676, 5746, 5817, 5888,
    5959, 6032, 6104, 6177, 6251, 6325, 6400, 6475, 6550, 6626, 6702, 6779, 6856, 6934, 7012, 7091,
    7170, 7249, 7329, 7409, 7490, 7571, 7653, 7735, 7817, 7900, 7983, 8066, 8150, 8234, 8319, 8404,
    8489, 8575, 8661, 8748, 8834, 8922, 9009, 9097, 9185, 9273, 9362, 9451, 9541, 9630, 9720, 9811,
    9901, 9992, 10083, 10174, 10266, 10358, 10450, 10542, 10635, 10727, 10820, 10913, 11007, 11100, 11194, 11288,
    11382, 11476, 11571, 11665, 11760, 11855, 11950, 12045, 12140, 12236, 12331, 12427, 12522, 12618, 12714, 12809,
    12905, 13001, 13097, 13193, 13289, 13385, 13481, 13577, 13673, 13769, 13865, 13961, 14056, 14152, 14248, 14343,
    14439, 14534, 14630, 14725, 14820, 14915, 15010, 15104, 15199, 15293, 15387, 15481, 15575, 15669, 15762, 15855,
    15948, 16041, 16133, 16226, 16317, 16409, 16500, 16592, 16682, 16773, 16863, 16953, 17042, 17131, 17220, 17308,
    17396, 17484, 17571, 17658, 17744, 17830, 17916, 18001, 18086, 18170, 18254, 18337, 18420, 18502, 18584, 18665,
    18746, 18826, 18905, 18985, 19063, 19141, 19219, 19295, 19372, 19447, 19522, 19597, 19671, 19744, 19816, 19888,
    19959, 20030, 20100, 20169, 20238, 20306, 20373, 20439, 20505, 20570, 20634, 20698, 20760, 20822, 20884, 20944,
    21004, 21063, 21121, 21178, 21235, 21290, 21345, 21399, 21452, 21505, 21556, 21607, 21657, 21706, 21754, 21801,
    21848, 21893, 21938, 21982, 22025, 22066, 22107, 22148, 22187, 22225, 22262, 22299, 22334, 22369, 22402, 22435,
    22467, 22498, 22527, 22556, 22584, 22611, 22637, 22662, 22686, 22709, 22731, 22752, 22772, 22791, 22809, 22826,
    22842, 22857, 22872, 22885, 22897, 22908, 22918, 22927, 22935, 22942, 22948, 22953, 22957, 22960, 22962, 22963,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// One block of the same nibble, filter 0 and shift 0.
    fn block(nibble: u8, flags: u8) -> [u8; 16] {
        let mut block = [nibble | nibble << 4; 16];
        (block[0], block[1]) = (0, flags);
        block
    }

    fn bank(blocks: &[[u8; 16]]) -> Arc<[u8]> {
        blocks.concat().into()
    }

    #[test]
    fn the_weights_add_up_to_almost_one_at_every_phase() {
        for phase in 0..256 {
            let sum: i32 = [0xFF - phase, 0x1FF - phase, 0x100 + phase, phase].iter().map(|&at| i32::from(GAUSS[at])).sum();
            assert!((0x7F7F..=0x7F81).contains(&sum), "phase {phase}: {sum:#x}");
        }
    }

    #[test]
    fn the_attack_climbs_to_the_top_then_decays_to_the_sustain_level() {
        // Fastest linear attack, fastest decay, sustain level 8 of 16.
        let mut envelope = Envelope::new(0x0007, 0x0000);
        envelope.tick();
        assert_eq!((envelope.stage, envelope.level), (Stage::Attack, 7 << 11));
        while envelope.stage == Stage::Attack {
            envelope.tick();
        }
        assert_eq!(envelope.level, LOUDEST);
        while envelope.stage == Stage::Decay {
            envelope.tick();
        }
        assert!(envelope.level >> 11 <= 7, "{:#x}", envelope.level);
        envelope.release();
        while envelope.stage == Stage::Release {
            envelope.tick();
        }
        assert_eq!((envelope.stage, envelope.level), (Stage::Off, 0));
    }

    #[test]
    fn a_slow_exponential_release_still_reaches_silence() {
        // Exponential release at shift 20: one step of -8 a 512 samples, scaled down by the level.
        let mut envelope = Envelope { level: 300, stage: Stage::Release, ..Envelope::new(0, 0x20 | 20) };
        for _ in 0..512 * 400 {
            envelope.tick();
        }
        assert_eq!(envelope.stage, Stage::Off);
    }

    #[test]
    fn a_slow_rate_waits_between_steps() {
        // Attack shift 13: one step of +7 every four samples.
        let mut envelope = Envelope::new(13 << 10, 0);
        let levels: Vec<i32> = (0..8).map(|_| { envelope.tick(); envelope.level }).collect();
        assert_eq!(levels, [7, 7, 7, 7, 14, 14, 14, 14]);
    }

    #[test]
    fn a_block_without_repeat_ends_the_voice_after_it_plays() {
        let mut voice = Voice::start(bank(&[block(1, 0), block(1, 1)]), 0, 0x1000, [0x3FFF; 2], [0x000F, 0]);
        let heard = (0..56).filter(|_| voice.next() != [0, 0]).count();
        assert!(heard > 40, "{heard}");
        assert!(voice.sounding());
        voice.next();
        assert!(!voice.sounding());
    }

    #[test]
    fn an_end_with_repeat_goes_back_to_the_marked_block() {
        let mut voice = Voice::start(bank(&[block(1, 0), block(2, 6), block(3, 3)]), 0, 0x1000, [0x3FFF; 2], [0x000F, 0]);
        for _ in 0..28 * 5 {
            voice.next();
        }
        assert!(voice.sounding());
        assert_eq!((voice.next, voice.repeat), (48, 16));
    }

    #[test]
    fn pitch_4096_takes_one_sample_a_step_and_8192_two() {
        let mut slow = Voice::start(bank(&[block(1, 0); 4]), 0, 0x1000, [0x3FFF; 2], [0x000F, 0]);
        let mut fast = Voice::start(bank(&[block(1, 0); 4]), 0, 0x2000, [0x3FFF; 2], [0x000F, 0]);
        for _ in 0..28 {
            slow.next();
            fast.next();
        }
        assert_eq!((slow.next, fast.next), (16, 32));
    }

    #[test]
    fn the_sides_follow_the_volumes() {
        let mut voice = Voice::start(bank(&[block(4, 0); 2]), 0, 0x1000, [0x3FFF, 0], [0x000F, 0]);
        let [left, right] = (0..20).map(|_| voice.next()).last().unwrap();
        assert!(left > 0 && right == 0, "{left} {right}");
    }

    #[test]
    fn only_voices_that_feed_the_reverb_echo() {
        let echo = |reverb: bool| {
            let mut spu = Spu::default();
            let mut voice = Voice::start(bank(&[block(4, 1)]), 0, 0x1000, [0x3FFF, 0x3FFF], [0x000F, 0]);
            voice.reverb = reverb;
            spu.voices[0] = Some(voice);
            // The voice is long gone after its one block; what is left is the echo.
            (0..4000).map(|_| spu.next()).skip(200).filter(|side| *side != [0, 0]).count()
        };
        assert_eq!(echo(false), 0);
        assert!(echo(true) > 100, "{}", echo(true));
    }
}
