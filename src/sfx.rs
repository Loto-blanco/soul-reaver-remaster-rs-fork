//! The sound effects: the banks of the archive, the loose banks next to it,
//! and what the objects and the levels play from them (`docs/notes/sounds.md`).
//! Reads, never writes.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::bigfile::{self, BigfileError};
use crate::object;

const WAVES: [u8; 4] = *b"FMPa";
const BANK_HEADER: u64 = 16;
/// A sound's entry before its samples, and the bytes of it that its size counts.
const ENTRY: usize = 36;
const COUNTED: u32 = 12;
/// A wave whose rate in the archive is wrong, and the one that the remaster
/// plays it at.
const SLOW_WAVE: (u16, u32) = (0xd3, 0x1cbe);
const LONGEST: u32 = 1 << 26;

const MARK: [u8; 2] = [0xbe, 0xef];
const OBJECT_NOISES: usize = 0x28;
const SPOTS: usize = 0xe8;
const SPOT_SIZE: usize = 36;
const MAX_SPOTS: usize = 1024;

/// How a sound is played: its place in the archive, and its tone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tone {
    /// The file the samples are in: 0 is the archive, then the loose banks.
    file: u16,
    at: u64,
    bytes: u32,
    rate: u32,
    turns: (u32, u32),
    pub priority: u8,
    pub volume: u8,
    pub pan: u8,
    centre: u8,
    fine: i8,
    note: u8,
}

impl Tone {
    /// How fast it plays when `pitch` is asked of it, in samples a second.
    pub fn rate(&self, pitch: i32) -> f64 {
        let semitones = f64::from(self.note) - f64::from(self.centre) + f64::from(self.fine) / 128.0;
        let step = 4096.0 * (semitones / 12.0).exp2();
        (f64::from(self.rate) * (f64::from(pitch) / step + 1.0)).max(0.0)
    }
}

/// The samples of a sound, and where it starts over.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Wave {
    pub samples: Vec<i16>,
    pub turns: Option<(usize, usize)>,
}

/// Every sound of an archive by its number. The samples are read when asked.
#[derive(Debug, Default)]
pub struct Sounds {
    path: PathBuf,
    loose: Vec<PathBuf>,
    tones: HashMap<u16, Tone>,
    waves: HashMap<u16, Option<Arc<Wave>>>,
}

impl Sounds {
    /// The banks of the archive, then the loose banks beside it. As in the
    /// original, the first bank to bring a number keeps it.
    pub fn load(path: &Path) -> Result<Self, BigfileError> {
        let entries = bigfile::load_index(path)?;
        let mut sounds = Self { path: path.to_path_buf(), ..Self::default() };
        if let Ok(mut file) = File::open(path) {
            for entry in entries {
                read_bank(&mut file, 0, entry.offset, entry.length, &mut sounds.tones);
            }
        }
        for loose in loose_banks(path.parent().unwrap_or(Path::new("."))) {
            let Ok(mut file) = File::open(&loose) else { continue };
            let length = file.metadata().map_or(0, |meta| meta.len());
            sounds.loose.push(loose);
            read_bank(&mut file, sounds.loose.len() as u16, 0, length, &mut sounds.tones);
        }
        Ok(sounds)
    }


    pub fn tone(&self, sound: u16) -> Option<Tone> {
        self.tones.get(&sound).copied()
    }

    pub fn wave(&mut self, sound: u16) -> Option<Arc<Wave>> {
        let tone = self.tone(sound)?;
        let path = match tone.file {
            0 => &self.path,
            file => self.loose.get(usize::from(file) - 1)?,
        };
        self.waves.entry(sound).or_insert_with(|| read_wave(path, &tone).map(Arc::new)).clone()
    }
}

/// The loose banks beside the archive: `AREA\<area>\BIN\*.PMF` and
/// `OBJECT\<name>\*.PMF`, in name order. The original reads a bank from the
/// disk when the archive has no entry for it.
pub fn loose_banks(game: &Path) -> Vec<PathBuf> {
    let pmf = |path: &Path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pmf"));
    let children = |dir: &Path| -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
        found.sort();
        found
    };
    let named = |dir: &Path, name: &str| children(dir).into_iter().find(|path| path.file_name().is_some_and(|file| file.eq_ignore_ascii_case(name)));
    let mut banks = Vec::new();
    if let Some(areas) = named(game, "AREA") {
        for area in children(&areas) {
            if let Some(bin) = named(&area, "BIN") {
                banks.extend(children(&bin).into_iter().filter(|path| pmf(path)));
            }
        }
    }
    if let Some(objects) = named(game, "OBJECT") {
        for object in children(&objects).into_iter().filter(|path| path.is_dir()) {
            banks.extend(children(&object).into_iter().filter(|path| pmf(path)));
        }
    }
    banks
}

/// What a loose bank holds: each sound's number, wave, rate, loop, tone
/// fields and samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankSound {
    pub number: u16,
    pub wave: u16,
    pub rate: u32,
    pub volume: u8,
    pub pan: u8,
    pub samples: Vec<i16>,
    pub turns: Option<(usize, usize)>,
}

/// Every sound of one bank's bytes, or why it is no bank.
pub fn bank_sounds(bytes: &[u8]) -> Result<Vec<BankSound>, String> {
    if bytes.get(..4) != Some(&WAVES[..]) {
        return Err("not a sound bank: no FMPa mark".into());
    }
    let count = half(bytes, 8).ok_or("bank header cut short")?;
    let mut at = BANK_HEADER as usize;
    let mut sounds = Vec::with_capacity(usize::from(count));
    for index in 0..count {
        let entry = bytes.get(at..at + ENTRY).ok_or(format!("sound {index} cut short"))?;
        let (number, tone) = parse_entry(entry, at as u64).ok_or(format!("sound {index} has a bad size"))?;
        let start = tone.at as usize;
        let data = bytes.get(start..start + tone.bytes as usize).ok_or(format!("sound {index} runs past the end"))?;
        let samples: Vec<i16> = data.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        let (first, last) = (tone.turns.0 as usize, (tone.turns.1 as usize).min(samples.len()));
        sounds.push(BankSound {
            number,
            wave: half(entry, 2).unwrap_or_default(),
            rate: tone.rate,
            volume: tone.volume,
            pan: tone.pan,
            turns: (first < last).then_some((first, last)),
            samples,
        });
        at = start + tone.bytes as usize;
    }
    Ok(sounds)
}

fn read_at<const N: usize>(file: &mut File, at: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok().map(|()| bytes)
}

/// Note the sounds of one bank. The first one of a number stays.
fn read_bank(file: &mut File, source: u16, start: u64, length: u64, tones: &mut HashMap<u16, Tone>) {
    let Some(header) = read_at::<{ BANK_HEADER as usize }>(file, start).filter(|header| header[..4] == WAVES) else { return };
    let mut at = start + BANK_HEADER;
    for _ in 0..half(&header, 8).unwrap_or(0) {
        let Some((sound, mut tone)) = read_at::<ENTRY>(file, at).and_then(|entry| parse_entry(&entry, at)) else { return };
        tone.file = source;
        at = tone.at + u64::from(tone.bytes);
        if at > start + length {
            return;
        }
        tones.entry(sound).or_insert(tone);
    }
}

fn parse_entry(entry: &[u8], at: u64) -> Option<(u16, Tone)> {
    let bytes = word(entry, 20)?.checked_sub(COUNTED).filter(|&bytes| bytes <= LONGEST)?;
    let rate = if half(entry, 2)? == SLOW_WAVE.0 { SLOW_WAVE.1 } else { word(entry, 24)? };
    let tone = Tone {
        file: 0,
        at: at + ENTRY as u64,
        bytes,
        rate,
        turns: (word(entry, 28)?, word(entry, 32)?),
        priority: entry[4],
        volume: entry[6],
        pan: entry[7],
        centre: entry[8],
        fine: entry[9] as i8,
        note: entry[10],
    };
    Some((half(entry, 0)?, tone))
}

fn read_wave(path: &Path, tone: &Tone) -> Option<Wave> {
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(tone.at)).ok()?;
    let mut bytes = vec![0; tone.bytes as usize];
    file.read_exact(&mut bytes).ok()?;
    let samples: Vec<i16> = bytes.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
    let (first, last) = (tone.turns.0 as usize, (tone.turns.1 as usize).min(samples.len()));
    Some(Wave { turns: (first < last).then_some((first, last)), samples })
}

/// A number of frames, and how far from it one can be.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct About(pub u8, pub u8);

/// What can happen to an object that sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happening {
    Destroyed,
    /// It falls to the floor, or flies into something.
    Hit,
    Thrown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manner {
    /// By itself: after `first`, it plays for `on` and is silent for `off`. With
    /// no `off` it never stops, and `on` is how often it changes a little.
    Always { first: About, on: About, off: About },
    /// Only when a script asks.
    Asked,
    /// Once, when something happens to the object or a script asks.
    Once { upon: Happening, wait: About },
}

/// One of the sounds of an object or a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noise {
    pub manner: Manner,
    /// When it can be heard.
    pub when: u8,
    /// From how far, and `0` from everywhere.
    pub reach: u16,
    pub pitch: (i16, u16),
    pub volume: (u8, u8),
    /// One of these, at random.
    pub sounds: Vec<u16>,
}

/// A place of a level with sounds of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spot {
    pub id: u32,
    pub position: [i32; 3],
    /// Only heard in one realm, and whether that is the spectral one.
    pub one_realm: bool,
    pub spectral: bool,
    pub noises: Vec<Noise>,
}

fn half(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

/// The sounds written at `at`; none when there is no mark.
pub fn noises(data: &[u8], at: usize) -> Vec<Noise> {
    let Some(header) = data.get(at..at + 4).filter(|header| header[..2] == MARK) else { return Vec::new() };
    let mut next = at + 4;
    (0..header[2]).map_while(|_| read_noise(data, &mut next)).collect()
}

fn read_noise(data: &[u8], at: &mut usize) -> Option<Noise> {
    let entry = data.get(*at..)?;
    let list = match entry.first()? {
        0 => 18,
        1..=4 => 14,
        _ => return None,
    };
    let about = |at: usize| Some(About(*entry.get(at)?, *entry.get(at + 1)?));
    let manner = match entry[0] {
        0 => Manner::Always { first: about(12)?, on: about(14)?, off: about(16)? },
        1 => Manner::Asked,
        2 => Manner::Once { upon: Happening::Destroyed, wait: about(12)? },
        3 => Manner::Once { upon: Happening::Hit, wait: about(12)? },
        _ => Manner::Once { upon: Happening::Thrown, wait: about(12)? },
    };
    let count = usize::from(*entry.get(1)?);
    let sounds = (0..count).map(|index| half(entry, list + 2 * index)).collect::<Option<_>>()?;
    *at += list + 2 * count;
    Some(Noise {
        manner,
        when: *entry.get(3)?,
        reach: half(entry, 4)?,
        pitch: (half(entry, 6)? as i16, half(entry, 8)?),
        volume: (*entry.get(10)?, *entry.get(11)?),
        sounds,
    })
}

/// The sounds of an object, from its file.
pub fn object_noises(bytes: &[u8]) -> Vec<Noise> {
    let Some((data, _)) = object::object_view(bytes) else { return Vec::new() };
    word(data, OBJECT_NOISES).filter(|&at| at != 0).map_or_else(Vec::new, |at| noises(data, at as usize))
}

/// The places of a level with sounds, from its data.
pub fn spots(data: &[u8]) -> Vec<Spot> {
    let Some((count, start)) = word(data, SPOTS).zip(word(data, SPOTS + 4)) else { return Vec::new() };
    let (count, start) = (count as usize, start as usize);
    if start == 0 || count > MAX_SPOTS {
        return Vec::new();
    }
    let read = |index: usize| {
        let at = start + index * SPOT_SIZE;
        let place = |axis: usize| half(data, at + 20 + 2 * axis).map(|value| i32::from(value as i16));
        Some(Spot {
            noises: noises(data, word(data, at)? as usize),
            id: word(data, at + 4)?,
            position: [place(0)?, place(1)?, place(2)?],
            one_realm: word(data, at + 28)? != 0,
            spectral: word(data, at + 32)? != 0,
        })
    };
    (0..count).map_while(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise_bytes() -> Vec<u8> {
        let mut bytes = vec![0xbe, 0xef, 3, 0];
        bytes.extend([0, 2, 0, 0x40, 0x10, 0x27, 0xf6, 0xff, 5, 0, 100, 3, 1, 2, 3, 4, 5, 6, 7, 0, 9, 0]);
        bytes.extend([1, 1, 0, 0x20, 0, 0, 0, 0, 0, 0, 50, 0, 0, 0, 11, 0]);
        bytes.extend([3, 1, 0, 0, 0, 0, 0, 0, 0, 0, 60, 0, 8, 1, 12, 0]);
        bytes
    }

    /// A bank of two sounds: number 7 with a loop, number 9 without.
    fn bank_bytes() -> Vec<u8> {
        let mut bytes = b"FMPa".to_vec();
        bytes.extend_from_slice(&[0, 1, 0, 0]);
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&[0; 6]);
        for (number, samples, turns) in [(7u16, [1i16, -2, 3, -4], (1u32, 3u32)), (9, [5, 6, 7, 8], (0, 0))] {
            bytes.extend_from_slice(&number.to_le_bytes());
            bytes.extend_from_slice(&0x40u16.to_le_bytes());
            bytes.extend_from_slice(&[0, 0, 100, 64, 60, 0, 60, 127, 0, 0, 0, 0, 0, 0, 0, 0]);
            bytes.extend_from_slice(&(12 + 2 * samples.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&11_025u32.to_le_bytes());
            bytes.extend_from_slice(&turns.0.to_le_bytes());
            bytes.extend_from_slice(&turns.1.to_le_bytes());
            samples.iter().for_each(|sample| bytes.extend_from_slice(&sample.to_le_bytes()));
        }
        bytes
    }

    #[test]
    fn a_bank_lists_its_sounds_with_their_samples() {
        let sounds = bank_sounds(&bank_bytes()).expect("bank");
        assert_eq!(sounds.len(), 2);
        assert_eq!((sounds[0].number, sounds[0].wave, sounds[0].rate, sounds[0].volume, sounds[0].pan), (7, 0x40, 11_025, 100, 64));
        assert_eq!((sounds[0].samples.as_slice(), sounds[0].turns), (&[1, -2, 3, -4][..], Some((1, 3))));
        assert_eq!((sounds[1].number, sounds[1].samples.as_slice(), sounds[1].turns), (9, &[5, 6, 7, 8][..], None));
        assert!(bank_sounds(b"FNPa\0\0\0\0").is_err());
        assert!(bank_sounds(&bank_bytes()[..60]).is_err());
    }

    #[test]
    fn loose_banks_are_found_in_area_bin_and_object_folders() {
        let root = std::env::temp_dir().join(format!("sr-loose-{}", std::process::id()));
        let make = |path: &str| {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bank_bytes()).unwrap();
        };
        make("AREA/LAIR/BIN/LAIR10.PMF");
        make("AREA/LAIR/BIN/LAIR10.PNF");
        make("AREA/CITY/BIN/city4.pmf");
        make("OBJECT/BOX/BOX.PMF");
        let names: Vec<String> = loose_banks(&root).iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(names, ["city4.pmf", "LAIR10.PMF", "BOX.PMF"]);
    }

    #[test]
    fn the_three_kinds_of_sounds_are_read_one_after_the_other() {
        let found = noises(&noise_bytes(), 0);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].manner, Manner::Always { first: About(1, 2), on: About(3, 4), off: About(5, 6) });
        assert_eq!((found[0].reach, found[0].pitch, found[0].volume, found[0].when), (10000, (-10, 5), (100, 3), 0x40));
        assert_eq!(found[0].sounds, [7, 9]);
        assert_eq!((found[1].manner, found[1].sounds[0]), (Manner::Asked, 11));
        assert_eq!((found[2].manner, found[2].sounds[0]), (Manner::Once { upon: Happening::Hit, wait: About(8, 1) }, 12));
        assert!(noises(&noise_bytes(), 1).is_empty(), "without its mark it is nothing");
        assert_eq!(noises(&noise_bytes()[..30], 0).len(), 1, "a cut list keeps what is whole");
    }

    #[test]
    fn a_level_lists_its_places_with_sounds() {
        let mut data = vec![0; 0x100];
        let start = data.len() as u32;
        data[SPOTS..SPOTS + 4].copy_from_slice(&1u32.to_le_bytes());
        data[SPOTS + 4..SPOTS + 8].copy_from_slice(&start.to_le_bytes());
        let mut spot = vec![0; SPOT_SIZE];
        spot[0..4].copy_from_slice(&(start + SPOT_SIZE as u32).to_le_bytes());
        spot[4] = 77;
        spot[20..26].copy_from_slice(&[10, 0, 0xff, 0xff, 30, 0]);
        spot[28] = 1;
        data.extend(spot);
        data.extend(noise_bytes());
        let found = spots(&data);
        assert_eq!((found.len(), found[0].id, found[0].position), (1, 77, [10, -1, 30]));
        assert!(found[0].one_realm && !found[0].spectral && found[0].noises.len() == 3);
        assert!(spots(&[0; 16]).is_empty());
    }

    #[test]
    fn a_higher_pitch_plays_faster_by_the_step_of_its_note() {
        let mut entry = [0; ENTRY];
        entry[0] = 5;
        entry[8..11].copy_from_slice(&[84, 0, 60]);
        entry[20] = 112;
        entry[24..28].copy_from_slice(&22050u32.to_le_bytes());
        let (sound, tone) = parse_entry(&entry, 1000).unwrap();
        assert_eq!((sound, tone.at, tone.bytes), (5, 1036, 100));
        assert_eq!(tone.rate(0), 22050.0);
        assert_eq!(tone.rate(1024), 44100.0, "two octaves under its centre, a step is 1024");
        assert_eq!(tone.rate(-5000), 0.0);
    }
}
