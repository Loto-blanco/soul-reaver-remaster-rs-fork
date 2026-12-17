//! Chooses and changes the music as the original does (`docs/notes/music.md`
//! §7): every 30 frames it reads the level's track, adds `ma` or `sp` for the
//! realm, and when the track changes asks the piece to end, bridges with the
//! transition track and starts the new one. A realm shift fades the music out
//! and starts the other realm's version.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use crate::music::{Music, Song};
use crate::spu;

/// Frames between two looks at the level's track.
const LOOK_EVERY: u32 = 30;
/// The header pointer to the level's two-letter track.
const TRACK_AT: usize = 0xF4;
/// The track that bridges two others.
const BRIDGE: &str = "uwtr";
/// The variable that asks a conductor to end its piece.
const END_PIECE: usize = 0x7F;
/// Realm shifts waiting at most.
const SHIFTS: usize = 3;
const AREA_BANK: usize = 0;
const BRIDGE_BANK: usize = 1;

/// The music as the speakers take it: the driver, and the samples on both
/// sides of the device's next one.
pub struct Tune {
    pub music: Music,
    at: f64,
    before: [i16; 2],
    after: [i16; 2],
}

impl Default for Tune {
    fn default() -> Self {
        Self { music: Music::default(), at: 1.0, before: [0; 2], after: [0; 2] }
    }
}

impl Tune {
    /// Add the music to `out`, `channels` interleaved samples at `rate`.
    pub fn add_to(&mut self, out: &mut [f32], channels: usize, rate: u32) {
        let step = f64::from(spu::RATE) / f64::from(rate.max(1));
        for frame in out.chunks_exact_mut(channels.max(1)) {
            while self.at >= 1.0 {
                (self.before, self.after) = (self.after, self.music.next());
                self.at -= 1.0;
            }
            let [left, right] = [0, 1].map(|side| {
                let (before, after) = (f64::from(self.before[side]), f64::from(self.after[side]));
                ((before + (after - before) * self.at) / 32768.0) as f32
            });
            if let [first, second, ..] = frame {
                *first += left;
                *second += right;
            } else {
                frame[0] += (left + right) / 2.0;
            }
            self.at += step;
        }
    }
}

/// The level's two-letter track, lower case.
pub fn level_track(level: &[u8]) -> Option<String> {
    let at = u32::from_le_bytes(level.get(TRACK_AT..TRACK_AT + 4)?.try_into().ok()?) as usize;
    let name = level.get(at..at + 3)?;
    (at > 0 && name[..2].iter().all(u8::is_ascii_alphabetic) && name[2] == 0).then(|| String::from_utf8_lossy(&name[..2]).to_ascii_lowercase())
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum After {
    /// Stop and empty everything: the level has no track.
    Silence,
    /// Stop and empty everything, then start the other realm's version.
    Realm,
    /// The old piece ended and the bridge plays: load the new track.
    Bridge(String),
    /// The bridge ended and the new track plays: drop the bridge.
    Settle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Stage {
    Idle,
    Fading(After),
    Ending(After),
}

type Loader = Box<dyn Fn(&str) -> Option<Arc<Song>> + Send>;

pub struct Score {
    tune: Arc<Mutex<Tune>>,
    load: Loader,
    stage: Stage,
    wait: u32,
    /// The track loaded in the area bank, with its realm letters.
    loaded: Option<String>,
    /// The realm the music is for; the first look takes the player's.
    realm: Option<bool>,
    seen: Option<bool>,
    shifts: VecDeque<bool>,
    next_bank: usize,
    tracks: HashMap<String, Option<String>>,
}

impl Score {
    /// Music from the `MUSIC` folder next to the archive.
    pub fn open(bigfile: &Path, tune: Arc<Mutex<Tune>>) -> Self {
        let folder: PathBuf = bigfile.parent().unwrap_or(Path::new(".")).join("MUSIC");
        let load = move |name: &str| {
            let name = name.to_ascii_uppercase();
            let base = folder.join(&name).join(&name);
            let snd = std::fs::read(base.with_extension("SND")).ok()?;
            let smp = std::fs::read(base.with_extension("SMP")).ok()?;
            Song::parse(snd, &smp).ok().map(Arc::new)
        };
        Self::with_loader(tune, Box::new(load))
    }

    fn with_loader(tune: Arc<Mutex<Tune>>, load: Loader) -> Self {
        Self {
            tune,
            load,
            stage: Stage::Idle,
            wait: 0,
            loaded: None,
            realm: None,
            seen: None,
            shifts: VecDeque::new(),
            next_bank: AREA_BANK,
            tracks: HashMap::new(),
        }
    }

    /// The track of a unit, read once.
    pub fn track_of(&mut self, unit: &str, level: impl FnOnce() -> Option<Vec<u8>>) -> Option<String> {
        self.tracks.entry(unit.to_string()).or_insert_with(|| level().as_deref().and_then(level_track)).clone()
    }

    fn with_music<T>(&self, work: impl FnOnce(&mut Music) -> T) -> T {
        work(&mut self.tune.lock().unwrap_or_else(PoisonError::into_inner).music)
    }

    /// Load a track into a bank; false when it is not there.
    fn load_bank(&self, bank: usize, name: &str) -> bool {
        let Some(song) = (self.load)(name) else { return false };
        self.with_music(|music| music.load(bank, song));
        true
    }

    /// Start sequence 0 of a bank in slot 0.
    fn begin(&self, bank: usize) -> bool {
        self.with_music(|music| {
            let started = music.start(bank, 0, 0);
            if started {
                music.play(0);
            }
            started
        })
    }

    /// One frame: the level's track now, and the realm the player is in.
    pub fn tick(&mut self, track: Option<&str>, spectral: bool) {
        if self.seen.is_some_and(|seen| seen != spectral) && self.shifts.len() < SHIFTS {
            self.shifts.push_back(spectral);
        }
        self.seen = Some(spectral);
        match self.stage.clone() {
            Stage::Idle => self.look(track, spectral),
            Stage::Fading(after) => {
                if self.with_music(Music::take_faded) {
                    self.with_music(|music| {
                        music.stop_all();
                        music.unload(AREA_BANK);
                        music.fade(127, 1);
                    });
                    if after == After::Realm {
                        // The bank is empty: the next look loads the other realm's version.
                        (self.loaded, self.wait) = (None, 0);
                    }
                    self.stage = Stage::Idle;
                }
            }
            Stage::Ending(after) => {
                if self.with_music(Music::take_ended) & 1 == 0 {
                    return;
                }
                if !self.begin(self.next_bank) {
                    self.stage = Stage::Idle;
                    return;
                }
                self.stage = match after {
                    After::Bridge(name) => {
                        self.load_bank(AREA_BANK, &name);
                        self.next_bank = AREA_BANK;
                        self.with_music(|music| music.variables[END_PIECE] = 1);
                        Stage::Ending(After::Settle)
                    }
                    _ => {
                        self.with_music(|music| music.unload(BRIDGE_BANK));
                        Stage::Idle
                    }
                };
            }
        }
    }

    fn look(&mut self, track: Option<&str>, spectral: bool) {
        if let Some(realm) = self.shifts.pop_front() {
            self.realm = Some(realm);
            self.with_music(|music| music.fade(0, -3));
            self.stage = Stage::Fading(After::Realm);
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        self.wait = LOOK_EVERY;
        let Some(track) = track else {
            if self.loaded.take().is_some() {
                self.with_music(|music| music.fade(0, -1));
                self.stage = Stage::Fading(After::Silence);
            }
            return;
        };
        let realm = *self.realm.get_or_insert(spectral);
        let name = format!("{track}{}", if realm { "sp" } else { "ma" });
        if self.loaded.as_deref() == Some(name.as_str()) {
            return;
        }
        if self.loaded.is_none() {
            if self.load_bank(AREA_BANK, &name) && self.begin(AREA_BANK) {
                self.loaded = Some(name);
            }
            return;
        }
        if self.load_bank(BRIDGE_BANK, BRIDGE) {
            self.loaded = Some(name.clone());
            self.next_bank = BRIDGE_BANK;
            self.with_music(|music| music.variables[END_PIECE] = 1);
            self.stage = Stage::Ending(After::Bridge(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music::testing::{sequence, song};
    use std::sync::Mutex as StdMutex;

    /// A conductor that plays a note, then waits until asked to end, clears
    /// the ask and ends. Label 0 is the check, label 1 the end.
    fn conductor(key: u8) -> Vec<u8> {
        let mut track = vec![0, 0xC0, 0, 0, 0x90, key, 100];
        // Label 0, at 7: if var[0x7F] != 0 jump to label 1; wait 10 ticks; jump to label 0.
        track.extend_from_slice(&[0, 0xFF, 0x3A, 3, 0x7F, 0, 1, 10, 0xFF, 0x32, 1, 0]);
        // Label 1, at 19: var[0x7F] = 0, end.
        track.extend_from_slice(&[0, 0xFF, 0x33, 2, 0, 0x7F, 0, 0xFF, 0x44, 0]);
        sequence(&track)
    }

    fn score(log: Arc<StdMutex<Vec<String>>>) -> (Score, Arc<Mutex<Tune>>) {
        let tune = Arc::new(Mutex::new(Tune::default()));
        let load = move |name: &str| {
            log.lock().unwrap().push(name.to_string());
            let key = 40 + name.len() as u8;
            Some(song(&[conductor(key)], &[7, 19]))
        };
        (Score::with_loader(tune.clone(), Box::new(load)), tune)
    }

    /// Frames of the window with the music played between them.
    fn frames(score: &mut Score, tune: &Arc<Mutex<Tune>>, track: Option<&str>, spectral: bool, count: u32) {
        for _ in 0..count {
            score.tick(track, spectral);
            let mut out = vec![0.0; 2 * 735];
            tune.lock().unwrap().add_to(&mut out, 2, 44_100);
        }
    }

    #[test]
    fn the_track_is_read_from_the_level_header() {
        let mut level = vec![0u8; 0x200];
        level[TRACK_AT..TRACK_AT + 4].copy_from_slice(&0x100u32.to_le_bytes());
        level[0x100..0x103].copy_from_slice(b"UW\0");
        assert_eq!(level_track(&level).as_deref(), Some("uw"));
        level[0x102] = b'x';
        assert_eq!(level_track(&level), None);
        assert_eq!(level_track(&[0; 8]), None);
    }

    #[test]
    fn the_first_look_loads_the_track_of_the_realm_and_plays_it() {
        let log = Arc::new(StdMutex::new(Vec::new()));
        let (mut score, tune) = score(log.clone());
        frames(&mut score, &tune, Some("uw"), true, 1);
        assert_eq!(*log.lock().unwrap(), ["uwsp"]);
        assert!(tune.lock().unwrap().music.playing(0));
    }

    #[test]
    fn a_new_track_ends_the_piece_bridges_and_starts() {
        let log = Arc::new(StdMutex::new(Vec::new()));
        let (mut score, tune) = score(log.clone());
        frames(&mut score, &tune, Some("al"), false, 1);
        frames(&mut score, &tune, Some("sk"), false, 40);
        assert_eq!(*log.lock().unwrap(), ["alma", "uwtr", "skma"]);
        assert_eq!(score.stage, Stage::Idle);
        let music = &tune.lock().unwrap().music;
        assert!(music.playing(0));
        assert_eq!(music.variables[END_PIECE], 0);
    }

    #[test]
    fn a_realm_shift_fades_out_and_starts_the_other_version() {
        let log = Arc::new(StdMutex::new(Vec::new()));
        let (mut score, tune) = score(log.clone());
        frames(&mut score, &tune, Some("al"), false, 1);
        frames(&mut score, &tune, Some("al"), true, 200);
        assert_eq!(*log.lock().unwrap(), ["alma", "alsp"]);
        assert!(tune.lock().unwrap().music.playing(0));
    }

    #[test]
    fn a_level_without_a_track_fades_the_music_away() {
        let log = Arc::new(StdMutex::new(Vec::new()));
        let (mut score, tune) = score(log);
        frames(&mut score, &tune, Some("al"), false, 1);
        frames(&mut score, &tune, None, false, 400);
        let music = &tune.lock().unwrap().music;
        assert!(!music.playing(0));
        assert_eq!(score.loaded, None);
    }
}
