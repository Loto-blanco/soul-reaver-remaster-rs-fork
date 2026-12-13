//! The authored camera spline of a placed `campath` object.
//!
//! A placed record named `campath` carries a data-base-relative offset at
//! `+0x38` to a self-contained position-key block. The block layout, its
//! pointer identities, the `0x20`-byte key stride and the field roles are
//! CONFIRMED from `docs/notes/campath-format.md` section 4.
//!
//! Playback treats one unit of the accumulated frame deltas as one engine tick.
//! The authored time unit is **UNKNOWN**; that mapping is INFERRED, not
//! CONFIRMED. The evaluation below uses the keys as a cubic Hermite spline, the
//! interpolation the same key shape uses in `spline-animation`.

/// One `0x20`-byte source position key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CampathKey {
    /// Duration of the segment that starts at this key, in authored time units.
    pub frame_delta: i16,
    pub position: [i16; 3],
    /// Outgoing tangent, the derivative leaving this key.
    pub outgoing: [i32; 3],
    /// Incoming tangent, the derivative arriving at the next key.
    pub incoming: [i32; 3],
}

/// A decoded campath position spline.
///
/// `keys` is the authored order. The type also keeps the cumulative start tick
/// of every key, so evaluation never has to rebuild the prefix sums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Campath {
    pub keys: Vec<CampathKey>,
    /// Start tick of each key; `times[0]` is always `0`.
    times: Vec<u32>,
    /// Sum of every key's frame delta.
    duration: u32,
}

/// Why a campath block could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampathError {
    /// The placed record has no block (`+0x38` is zero).
    NoBlock,
    /// The block header runs past the end of the unit data.
    BlockPastEnd { offset: u32 },
    /// The self pointer at `block + 0x00` is not `block + 0x30`.
    SelfPointer { found: u32, expected: u32 },
    /// The key pointer at `block + 0x30` is not `block + 0x38`.
    KeyPointer { found: u32, expected: u32 },
    /// The stride flag is not `0` (position keys).
    Stride { found: u8 },
    /// A non-empty block's behaviour flag is not `1`.
    Behaviour { found: u8 },
    /// The key count runs past the end of the unit data.
    KeyCountPastEnd { offset: u32, numkeys: u16 },
    /// The frame deltas sum to zero or less.
    DurationZero,
    /// The frame deltas sum past [`MAX_TOTAL_TICKS`].
    DurationTooLong { ticks: u32 },
}

impl std::fmt::Display for CampathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBlock => write!(f, "the placed record has no campath block (+0x38 is zero)"),
            Self::BlockPastEnd { offset } => {
                write!(
                    f,
                    "campath block at offset {offset} runs past the unit data"
                )
            }
            Self::SelfPointer { found, expected } => write!(
                f,
                "campath self pointer is {found}, expected {expected} (block + 0x30)"
            ),
            Self::KeyPointer { found, expected } => write!(
                f,
                "campath key pointer is {found}, expected {expected} (block + 0x38)"
            ),
            Self::Stride { found } => write!(
                f,
                "campath stride flag is {found}, expected 0 (position keys)"
            ),
            Self::Behaviour { found } => write!(
                f,
                "campath behaviour flag is {found}, expected 1 for a non-empty block"
            ),
            Self::KeyCountPastEnd { offset, numkeys } => write!(
                f,
                "campath block at offset {offset} names {numkeys} keys that run past the unit data"
            ),
            Self::DurationZero => write!(f, "campath frame deltas sum to zero or less"),
            Self::DurationTooLong { ticks } => write!(
                f,
                "campath duration {ticks} exceeds the {MAX_TOTAL_TICKS}-tick limit"
            ),
        }
    }
}

impl std::error::Error for CampathError {}

/// Block header size; the first key starts here.
const HEADER_LEN: usize = 0x38;
/// One source position key.
const KEY_STRIDE: usize = 0x20;
/// Self pointer target inside the block, relative to its start.
const SELF_POINTER: usize = 0x30;
/// Key pointer field inside the block, relative to its start.
const KEY_POINTER: usize = 0x30;
/// Key count inside the block, relative to its start.
const KEY_COUNT: usize = 0x34;
/// Stride flag inside the block, relative to its start.
const STRIDE_FLAG: usize = 0x36;
/// Behaviour flag inside the block, relative to its start.
const BEHAVIOUR_FLAG: usize = 0x37;

/// Largest accepted total duration. The shipped corpus is far below it; the
/// cap exists so a corrupt count cannot request an absurd playback span.
pub const MAX_TOTAL_TICKS: u32 = 1_000_000;

fn read_u8(data: &[u8], at: usize) -> Option<u8> {
    data.get(at).copied()
}

fn read_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn read_i16(data: &[u8], at: usize) -> Option<i16> {
    Some(i16::from_le_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn read_i32(data: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        data.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

impl Campath {
    /// Read the block at data-base-relative `offset` in `unit`.
    ///
    /// `unit` is the data-base-relative slice of the unit's bytes, the same
    /// slice the placed-object reader uses. Empty blocks decode to an empty
    /// spline; every other malformed shape is an error.
    pub fn parse(unit: &[u8], offset: u32) -> Result<Self, CampathError> {
        if offset == 0 {
            return Err(CampathError::NoBlock);
        }
        let block = offset as usize;
        let header_end = block
            .checked_add(HEADER_LEN)
            .ok_or(CampathError::BlockPastEnd { offset })?;
        if header_end > unit.len() {
            return Err(CampathError::BlockPastEnd { offset });
        }
        let stride =
            read_u8(unit, block + STRIDE_FLAG).ok_or(CampathError::BlockPastEnd { offset })?;
        if stride != 0 {
            return Err(CampathError::Stride { found: stride });
        }
        let numkeys =
            read_u16(unit, block + KEY_COUNT).ok_or(CampathError::BlockPastEnd { offset })?;
        if numkeys == 0 {
            return Ok(Self {
                keys: Vec::new(),
                times: Vec::new(),
                duration: 0,
            });
        }

        let self_pointer = read_u32(unit, block).ok_or(CampathError::BlockPastEnd { offset })?;
        let expected_self = offset
            .checked_add(SELF_POINTER as u32)
            .ok_or(CampathError::BlockPastEnd { offset })?;
        if self_pointer != expected_self {
            return Err(CampathError::SelfPointer {
                found: self_pointer,
                expected: expected_self,
            });
        }

        let key_pointer =
            read_u32(unit, block + KEY_POINTER).ok_or(CampathError::BlockPastEnd { offset })?;
        let expected_key = offset
            .checked_add(HEADER_LEN as u32)
            .ok_or(CampathError::BlockPastEnd { offset })?;
        if key_pointer != expected_key {
            return Err(CampathError::KeyPointer {
                found: key_pointer,
                expected: expected_key,
            });
        }

        let behaviour =
            read_u8(unit, block + BEHAVIOUR_FLAG).ok_or(CampathError::BlockPastEnd { offset })?;
        if behaviour != 1 {
            return Err(CampathError::Behaviour { found: behaviour });
        }

        let keys_len = usize::from(numkeys)
            .checked_mul(KEY_STRIDE)
            .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?;
        let keys_end = header_end
            .checked_add(keys_len)
            .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?;
        if keys_end > unit.len() {
            return Err(CampathError::KeyCountPastEnd { offset, numkeys });
        }

        let mut keys = Vec::with_capacity(usize::from(numkeys));
        for index in 0..usize::from(numkeys) {
            let at = header_end + index * KEY_STRIDE;
            keys.push(CampathKey {
                frame_delta: read_i16(unit, at)
                    .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                position: [
                    read_i16(unit, at + 0x02)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                    read_i16(unit, at + 0x04)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                    read_i16(unit, at + 0x06)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                ],
                outgoing: [
                    read_i32(unit, at + 0x08)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                    read_i32(unit, at + 0x0C)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                    read_i32(unit, at + 0x10)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                ],
                incoming: [
                    read_i32(unit, at + 0x14)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                    read_i32(unit, at + 0x18)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                    read_i32(unit, at + 0x1C)
                        .ok_or(CampathError::KeyCountPastEnd { offset, numkeys })?,
                ],
            });
        }

        let mut times = Vec::with_capacity(keys.len());
        let mut cursor = 0u32;
        let mut total = 0i64;
        for key in &keys {
            times.push(cursor);
            total += i64::from(key.frame_delta);
            cursor = cursor.saturating_add(u32::from(key.frame_delta.max(0) as u16));
        }
        if total <= 0 {
            return Err(CampathError::DurationZero);
        }
        let duration = u32::try_from(total).unwrap_or(u32::MAX);
        if duration > MAX_TOTAL_TICKS {
            return Err(CampathError::DurationTooLong { ticks: duration });
        }
        Ok(Self {
            keys,
            times,
            duration,
        })
    }

    /// The summed authored duration, in ticks (INFERRED mapping).
    pub fn duration(&self) -> u32 {
        self.duration
    }

    /// The cubic Hermite position at `time`.
    ///
    /// The segment that contains `time` uses its start key's frame delta as the
    /// segment duration and the two keys' out/in tangents as the Hermite
    /// tangents. Before the start the first key is returned; at or past the end
    /// the last key is returned. An empty spline has no position.
    pub fn position_at(&self, time: u32) -> Option<[f32; 3]> {
        let first = self.keys.first()?;
        if self.keys.len() == 1 {
            return Some(first.position.map(f32::from));
        }
        // A zero-length first segment may jump; time zero still means the
        // first authored key, as the contract states.
        if time == 0 {
            return Some(first.position.map(f32::from));
        }
        if time >= self.duration {
            return Some(self.keys.last()?.position.map(f32::from));
        }
        let last_start = *self.times.last()?;
        if time >= last_start {
            return Some(self.keys.last()?.position.map(f32::from));
        }
        let mut segment = 0usize;
        for index in 1..self.times.len() {
            if time < self.times[index] {
                segment = index - 1;
                break;
            }
        }
        let start = self.times[segment];
        let span = self.times[segment + 1] - start;
        let s = if span == 0 {
            0.0
        } else {
            ((time - start) as f32 / span as f32).clamp(0.0, 1.0)
        };
        let p0 = self.keys[segment].position.map(f32::from);
        let p1 = self.keys[segment + 1].position.map(f32::from);
        let m0 = self.keys[segment].outgoing.map(|value| value as f32);
        let m1 = self.keys[segment + 1].incoming.map(|value| value as f32);
        Some(hermite(p0, m0, p1, m1, s))
    }
}

/// Cubic Hermite basis: `s` is the normalized segment parameter, the tangents
/// are the derivatives with respect to it.
fn hermite(p0: [f32; 3], m0: [f32; 3], p1: [f32; 3], m1: [f32; 3], s: f32) -> [f32; 3] {
    let s2 = s * s;
    let s3 = s2 * s;
    let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
    let h10 = s3 - 2.0 * s2 + s;
    let h01 = -2.0 * s3 + 3.0 * s2;
    let h11 = s3 - s2;
    [0, 1, 2].map(|axis| h00 * p0[axis] + h10 * m0[axis] + h01 * p1[axis] + h11 * m1[axis])
}

#[cfg(test)]
mod tests {
    use super::{Campath, CampathError, KEY_STRIDE, MAX_TOTAL_TICKS};

    /// Offset of the synthetic block inside the synthetic unit.
    const BLOCK: u32 = 0x40;

    struct Key {
        delta: i16,
        position: [i16; 3],
        outgoing: [i32; 3],
        incoming: [i32; 3],
    }

    impl Key {
        fn new(delta: i16, position: [i16; 3]) -> Self {
            Self {
                delta,
                position,
                outgoing: [0; 3],
                incoming: [0; 3],
            }
        }
    }

    fn put_u16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_i16(bytes: &mut [u8], at: usize, value: i16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_i32(bytes: &mut [u8], at: usize, value: i32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// A unit whose block at [`BLOCK`] is well formed for `keys`.
    fn unit(keys: &[Key]) -> Vec<u8> {
        let count = keys.len();
        let mut bytes = vec![0u8; BLOCK as usize + 0x38 + count * KEY_STRIDE];
        let block = BLOCK as usize;
        put_u32(&mut bytes, block, BLOCK + 0x30);
        put_u32(&mut bytes, block + 0x30, BLOCK + 0x38);
        put_u16(&mut bytes, block + 0x34, count as u16);
        bytes[block + 0x36] = 0;
        bytes[block + 0x37] = 1;
        for (index, key) in keys.iter().enumerate() {
            let at = block + 0x38 + index * KEY_STRIDE;
            put_i16(&mut bytes, at, key.delta);
            for axis in 0..3 {
                put_i16(&mut bytes, at + 0x02 + 2 * axis, key.position[axis]);
                put_i32(&mut bytes, at + 0x08 + 4 * axis, key.outgoing[axis]);
                put_i32(&mut bytes, at + 0x14 + 4 * axis, key.incoming[axis]);
            }
        }
        bytes
    }

    fn parse(keys: &[Key]) -> Result<Campath, CampathError> {
        let bytes = unit(keys);
        Campath::parse(&bytes, BLOCK)
    }

    #[test]
    fn the_reader_rejects_a_zero_offset_because_there_is_no_block() {
        assert_eq!(Campath::parse(&[], 0).err(), Some(CampathError::NoBlock));
    }

    #[test]
    fn the_reader_rejects_a_self_pointer_that_is_not_the_block_plus_thirty() {
        let mut bytes = unit(&[Key::new(10, [0, 0, 0])]);
        put_u32(&mut bytes, BLOCK as usize, BLOCK + 0x31);
        assert_eq!(
            Campath::parse(&bytes, BLOCK).err(),
            Some(CampathError::SelfPointer {
                found: BLOCK + 0x31,
                expected: BLOCK + 0x30
            })
        );
    }

    #[test]
    fn the_reader_rejects_a_key_pointer_that_is_not_the_block_plus_thirty_eight() {
        let mut bytes = unit(&[Key::new(10, [0, 0, 0])]);
        put_u32(&mut bytes, BLOCK as usize + 0x30, BLOCK + 0x39);
        assert_eq!(
            Campath::parse(&bytes, BLOCK).err(),
            Some(CampathError::KeyPointer {
                found: BLOCK + 0x39,
                expected: BLOCK + 0x38
            })
        );
    }

    #[test]
    fn the_reader_rejects_a_stride_that_is_not_position_keys() {
        let mut bytes = unit(&[Key::new(10, [0, 0, 0])]);
        bytes[BLOCK as usize + 0x36] = 1;
        assert_eq!(
            Campath::parse(&bytes, BLOCK).err(),
            Some(CampathError::Stride { found: 1 })
        );
    }

    #[test]
    fn the_reader_rejects_a_non_empty_block_whose_behaviour_is_not_one() {
        let mut bytes = unit(&[Key::new(10, [0, 0, 0])]);
        bytes[BLOCK as usize + 0x37] = 2;
        assert_eq!(
            Campath::parse(&bytes, BLOCK).err(),
            Some(CampathError::Behaviour { found: 2 })
        );
    }

    #[test]
    fn the_reader_rejects_a_key_count_that_runs_off_the_data() {
        let mut bytes = unit(&[Key::new(10, [0, 0, 0])]);
        put_u16(&mut bytes, BLOCK as usize + 0x34, 2);
        assert_eq!(
            Campath::parse(&bytes, BLOCK).err(),
            Some(CampathError::KeyCountPastEnd {
                offset: BLOCK,
                numkeys: 2
            })
        );
    }

    #[test]
    fn the_reader_rejects_a_non_positive_total_time() {
        let keys = [Key::new(0, [0, 0, 0]), Key::new(0, [1, 0, 0])];
        assert_eq!(parse(&keys).err(), Some(CampathError::DurationZero));
        let keys = [Key::new(-5, [0, 0, 0]), Key::new(5, [1, 0, 0])];
        assert_eq!(parse(&keys).err(), Some(CampathError::DurationZero));
    }

    #[test]
    fn the_reader_rejects_an_absurd_total_time() {
        let keys: Vec<Key> = (0..=MAX_TOTAL_TICKS / 4000)
            .map(|index| Key::new(4000, [index as i16, 0, 0]))
            .collect();
        assert!(matches!(
            parse(&keys).err(),
            Some(CampathError::DurationTooLong { .. })
        ));
    }

    #[test]
    fn an_empty_block_decodes_with_no_keys() {
        let mut bytes = unit(&[]);
        put_u16(&mut bytes, BLOCK as usize + 0x34, 0);
        let campath = Campath::parse(&bytes, BLOCK).expect("an empty block is valid");
        assert!(campath.keys.is_empty());
        assert_eq!(campath.duration(), 0);
        assert_eq!(campath.position_at(0), None);
    }

    #[test]
    fn a_well_formed_block_decodes_the_deltas_positions_and_tangents() {
        let keys = [
            Key {
                delta: 30,
                position: [10, -20, 30],
                outgoing: [1, 2, 3],
                incoming: [-1, -2, -3],
            },
            Key {
                delta: 70,
                position: [40, 50, 60],
                outgoing: [4, 5, 6],
                incoming: [-4, -5, -6],
            },
        ];
        let campath = parse(&keys).expect("well formed");
        assert_eq!(campath.keys.len(), 2);
        assert_eq!(campath.keys[0].frame_delta, 30);
        assert_eq!(campath.keys[0].position, [10, -20, 30]);
        assert_eq!(campath.keys[0].outgoing, [1, 2, 3]);
        assert_eq!(campath.keys[0].incoming, [-1, -2, -3]);
        assert_eq!(campath.keys[1].frame_delta, 70);
        assert_eq!(campath.keys[1].position, [40, 50, 60]);
        assert_eq!(campath.keys[1].outgoing, [4, 5, 6]);
        assert_eq!(campath.keys[1].incoming, [-4, -5, -6]);
    }

    #[test]
    fn the_duration_is_the_sum_of_every_frame_delta() {
        let keys = [
            Key::new(30, [0, 0, 0]),
            Key::new(70, [1, 0, 0]),
            Key::new(25, [2, 0, 0]),
        ];
        assert_eq!(parse(&keys).expect("well formed").duration(), 125);
    }

    #[test]
    fn time_zero_lands_on_the_first_key_and_the_duration_on_the_last() {
        let keys = [Key::new(30, [10, -20, 30]), Key::new(70, [40, 50, 60])];
        let campath = parse(&keys).expect("well formed");
        assert_eq!(campath.position_at(0), Some([10.0, -20.0, 30.0]));
        assert_eq!(campath.position_at(100), Some([40.0, 50.0, 60.0]));
    }

    #[test]
    fn tangents_bend_the_midpoint_away_from_the_linear_midpoint() {
        let mut keys = [Key::new(100, [0, 0, 0]), Key::new(100, [100, 0, 0])];
        keys[0].outgoing = [400, 0, 0];
        keys[1].incoming = [0, 0, 0];
        let campath = parse(&keys).expect("well formed");
        let midpoint = campath.position_at(50).expect("inside the first segment");
        assert_ne!(midpoint, [50.0, 0.0, 0.0]);
        assert!(midpoint[0] > 50.0, "the tangents must lift the curve");
    }

    #[test]
    fn a_tangent_spans_the_whole_segment_instead_of_scaling_with_its_duration() {
        // With p0 = 0, p1 = 100 and an outgoing tangent of 80 across a 10-tick
        // segment, the normalized Hermite gives 60 at the midpoint. Scaling the
        // tangent by the segment duration would give 150 instead, which the
        // shipped paths rule out (`docs/notes/campath-playback.md`, "Tangent
        // scale").
        let mut keys = [Key::new(10, [0, 0, 0]), Key::new(10, [100, 0, 0])];
        keys[0].outgoing = [80, 0, 0];
        keys[1].incoming = [0, 0, 0];
        let campath = parse(&keys).expect("well formed");
        let midpoint = campath.position_at(5).expect("inside the first segment");
        assert!(
            (midpoint[0] - 60.0).abs() < 1e-3,
            "the tangent is not scaled by the delta, got {midpoint:?}"
        );
    }

    #[test]
    fn time_at_zero_clamps_to_the_first_key_and_past_the_end_to_the_last() {
        let keys = [Key::new(30, [5, 6, 7]), Key::new(70, [8, 9, 10])];
        let campath = parse(&keys).expect("well formed");
        assert_eq!(campath.position_at(0), Some([5.0, 6.0, 7.0]));
        assert_eq!(campath.position_at(1_000_000), Some([8.0, 9.0, 10.0]));
    }
}
