//! The sounds that objects and places make by themselves or when a script asks
//! (`docs/notes/sounds.md`). Presentation only: nothing here reaches the
//! simulation, and its chance is its own.

use std::collections::{HashMap, HashSet};

use crate::engine::daytime::Phase;
use crate::pose;
use crate::sfx::{About, Happening, Manner, Noise};

/// How many of them sound at the same time.
const CHANNELS: usize = 16;
const LOUDEST: i32 = 127;
const CENTRE: i32 = 64;

/// What the conditions of a sound ask: the hours of the day, the realm, and
/// whether its object is drawn or burns.
const HOURS: u8 = 0x0f;
const SPECTRAL: u8 = 0x10;
const MATERIAL: u8 = 0x20;
const DRAWN: u8 = 0x40;
const BURNING: u8 = 0x80;

/// How a sound reaches the player: volume and side go from 0 to 127, left first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    pub volume: i32,
    pub side: i32,
    pub pitch: i32,
}

/// What plays the sounds.
pub trait Ears {
    /// Start a sound. Returns what to call it by.
    fn play(&mut self, sound: u16, heard: Heard) -> Option<u32>;
    fn change(&mut self, voice: u32, heard: Heard);
    fn stop(&mut self, voice: u32);
    fn playing(&self, voice: u32) -> bool;
}

/// Where the sounds are heard from, and the way it looks, 4096 per turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Listener {
    pub at: [i32; 3],
    pub yaw: i32,
    pub spectral: bool,
    pub hour: Phase,
}

impl Listener {
    /// Its bit in what the conditions of a sound ask.
    fn hour_bit(&self) -> u8 {
        match self.hour {
            Phase::Dawn => 1,
            Phase::Day => 2,
            Phase::Dusk => 4,
            Phase::Night => 8,
        }
    }

    /// How a sound made at `from` arrives; `None` when it is out of `reach`.
    pub fn hears(&self, from: [i32; 3], reach: u16, volume: i32, pitch: i32) -> Option<Heard> {
        if volume <= 0 {
            return None;
        }
        if reach == 0 {
            return Some(Heard { volume: volume.min(LOUDEST), side: CENTRE, pitch });
        }
        let away = [0, 1, 2].map(|axis| f64::from(from[axis] - self.at[axis]));
        let (reach, far) = (i32::from(reach), away.iter().map(|part| part * part).sum::<f64>().sqrt() as i32);
        if far > reach {
            return None;
        }
        let loud = ((reach - far) / (reach / volume).max(1)).clamp(0, LOUDEST);
        let toward = pose::binary_yaw_from_direction(away[0] as f32, away[1] as f32).map_or(self.yaw, |yaw| yaw.round() as i32);
        // To the right and back again in half a turn, then to the left.
        let turn = (self.yaw - toward) & 0xfff;
        let side = match turn >> 10 {
            0 => CENTRE + (turn >> 4),
            1 => LOUDEST - ((turn & 0x3ff) >> 4),
            2 => CENTRE - 1 - ((turn & 0x3ff) >> 4),
            _ => (turn & 0x3ff) >> 4,
        };
        // What is near is heard on both sides.
        let near = (far << 8) / reach;
        let side = if side < CENTRE { CENTRE - 1 - ((CENTRE - 1 - side) * near >> 8) } else { CENTRE + ((side - CENTRE) * near >> 8) };
        Some(Heard { volume: loud, side, pitch })
    }
}

/// What a script asks of a sound. `Volume` and `Pitch` change it by the first
/// number over so many frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    On,
    Off,
    Volume(i32, i32),
    Pitch(i32, i32),
}

/// An object or a place, as it is now.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub noises: &'a [Noise],
    pub at: [i32; 3],
    /// The realm it is in, when it is only heard from there.
    pub realm: Option<bool>,
    pub drawn: bool,
    pub burns: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    /// It waits to be asked, or for its first time.
    #[default]
    Idle,
    On,
    /// Between two times.
    Rest,
}

/// A change that takes some frames.
#[derive(Debug, Clone, Copy, Default)]
struct Slide {
    from: i32,
    by: i32,
    frames: i32,
    done: i32,
}

impl Slide {
    fn now(&self) -> i32 {
        if self.frames == 0 { self.from + self.by } else { self.from + self.by * self.done / self.frames }
    }

    fn tick(&mut self) {
        self.done = (self.done + 1).min(self.frames);
    }

    fn change(&mut self, by: i32, frames: i32) {
        *self = Self { from: self.now(), by, frames: frames.abs(), done: 0 };
    }

    fn still(at: i32) -> Self {
        Self { from: at, ..Self::default() }
    }
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    name: u32,
    volume: Slide,
    pitch: Slide,
}

#[derive(Debug, Clone, Copy, Default)]
struct State {
    stage: Stage,
    frames: i32,
    started: bool,
    voice: Option<Voice>,
    /// It follows its object every second frame.
    follows: bool,
}

/// The sounds of everything around, by what makes them and their number.
#[derive(Debug)]
pub struct Noises<K> {
    states: HashMap<(K, usize), State>,
    seen: HashSet<K>,
    chance: u32,
}

impl<K> Default for Noises<K> {
    fn default() -> Self {
        Self { states: HashMap::new(), seen: HashSet::new(), chance: 0x2545_f491 }
    }
}

fn random(chance: &mut u32, below: u32) -> i32 {
    *chance ^= *chance << 13;
    *chance ^= *chance >> 17;
    *chance ^= *chance << 5;
    if below == 0 { 0 } else { (*chance % below) as i32 }
}

fn spread(chance: &mut u32, middle: i32, spread: u32) -> i32 {
    if spread == 0 { middle } else { middle + spread as i32 - random(chance, 2 * spread) }
}

fn frames(chance: &mut u32, about: About) -> i32 {
    spread(chance, i32::from(about.0), u32::from(about.1)).max(0)
}

impl<K: Copy + Eq + std::hash::Hash> Noises<K> {
    /// Do what a script asks of sound `number` of `who`.
    pub fn ask(&mut self, who: K, number: usize, change: Change, ears: &mut impl Ears) {
        let state = self.states.entry((who, number)).or_default();
        match (change, &mut state.voice) {
            (Change::On, _) => {
                if state.stage == Stage::Idle {
                    (state.stage, state.started) = (Stage::On, true);
                }
            }
            (Change::Off, voice) => {
                if let Some(voice) = voice.take() {
                    ears.stop(voice.name);
                }
                (state.stage, state.started) = (Stage::Idle, true);
            }
            (Change::Volume(by, frames), Some(voice)) => {
                let now = voice.volume.now();
                voice.volume.change(by.clamp(-now, (LOUDEST - now).max(0)), frames);
            }
            (Change::Pitch(by, frames), Some(voice)) => voice.pitch.change(by, frames),
            (Change::Volume(..) | Change::Pitch(..), None) => {}
        }
    }

    /// Something happened to `who`: start the sounds it has for that.
    pub fn happens(&mut self, who: K, noises: &[Noise], what: Happening, ears: &mut impl Ears) {
        for (number, noise) in noises.iter().enumerate() {
            if matches!(noise.manner, Manner::Once { upon, .. } if upon == what) {
                self.ask(who, number, Change::On, ears);
            }
        }
    }

    /// It broke: what it has for a hit and for its end sounds once, where it was.
    pub fn breaks(&mut self, source: &Source, listener: &Listener, ears: &mut impl Ears) {
        for noise in source.noises.iter().filter(|noise| allowed(noise, source, listener)) {
            if matches!(noise.manner, Manner::Once { upon: Happening::Hit | Happening::Destroyed, .. }) {
                State::default().start(noise, source, listener, &mut self.chance, ears);
            }
        }
    }

    /// One frame of the sounds of `who`.
    pub fn tick(&mut self, who: K, source: &Source, listener: &Listener, ears: &mut impl Ears) {
        self.seen.insert(who);
        let mut voices = self.states.values().filter(|state| state.voice.is_some()).count();
        for (number, noise) in source.noises.iter().enumerate() {
            let state = self.states.entry((who, number)).or_default();
            let had = state.voice.is_some();
            state.tick(noise, source, listener, voices < CHANNELS, &mut self.chance, ears);
            voices = voices + usize::from(state.voice.is_some()) - usize::from(had);
        }
    }

    /// Silence whatever had no tick since the last call: it is not near any more.
    pub fn settle(&mut self, ears: &mut impl Ears) {
        for ((who, _), state) in &mut self.states {
            if !self.seen.contains(who)
                && let Some(voice) = state.voice.take()
            {
                ears.stop(voice.name);
            }
        }
        self.seen.clear();
    }
}

/// Whether `noise` can be heard at all now.
fn allowed(noise: &Noise, source: &Source, listener: &Listener) -> bool {
    let is = |flag: u8| noise.when & flag != 0;
    (noise.when & HOURS == 0 || is(listener.hour_bit()))
        && (!is(SPECTRAL) || listener.spectral)
        && (!is(MATERIAL) || !listener.spectral)
        && (!is(DRAWN) || source.drawn)
        && (!is(BURNING) || source.burns)
}

impl State {
    fn tick(&mut self, noise: &Noise, source: &Source, listener: &Listener, room: bool, chance: &mut u32, ears: &mut impl Ears) {
        let allowed = allowed(noise, source, listener);
        match noise.manner {
            Manner::Always { first, on, off } => {
                let here = source.realm.is_none_or(|spectral| spectral == listener.spectral);
                if !self.started {
                    (self.started, self.frames) = (true, frames(chance, first));
                } else if self.stage == Stage::On {
                    let Some(voice) = &mut self.voice else { return };
                    if !ears.playing(voice.name) {
                        self.rest(off, chance, ears);
                    } else if !here || !allowed {
                        self.rest(off, chance, ears);
                    } else if self.frames > 0 {
                        self.frames -= 1;
                        self.follow(noise, source, listener, ears, (off, chance));
                    } else if off.0 != 0 {
                        self.rest(off, chance, ears);
                    } else {
                        self.frames = frames(chance, on);
                        if noise.volume.1 != 0 {
                            voice.volume = Slide::still(spread(chance, i32::from(noise.volume.0), u32::from(noise.volume.1)));
                        }
                        if noise.pitch.1 != 0 {
                            voice.pitch = Slide::still(spread(chance, i32::from(noise.pitch.0), u32::from(noise.pitch.1)));
                        }
                        self.follow(noise, source, listener, ears, (off, chance));
                    }
                } else if here && allowed {
                    if self.frames > 0 {
                        self.frames -= 1;
                    } else if room && self.start(noise, source, listener, chance, ears) {
                        (self.stage, self.frames) = (Stage::On, frames(chance, on));
                    }
                }
            }
            Manner::Asked => {
                if self.stage != Stage::On {
                    return;
                }
                let Some(voice) = &mut self.voice else {
                    if allowed && room {
                        self.start(noise, source, listener, chance, ears);
                    }
                    return;
                };
                if !ears.playing(voice.name) {
                    (self.stage, self.voice) = (Stage::Idle, None);
                    return;
                }
                voice.volume.tick();
                voice.pitch.tick();
                if allowed {
                    self.follow(noise, source, listener, ears, (About::default(), chance));
                } else {
                    self.silence(ears);
                }
            }
            Manner::Once { wait, .. } => match self.stage {
                Stage::Idle => {}
                Stage::On if !allowed => self.stage = Stage::Idle,
                Stage::On => (self.stage, self.frames) = (Stage::Rest, frames(chance, wait)),
                Stage::Rest if self.frames > 0 => self.frames -= 1,
                Stage::Rest => match self.voice {
                    None if room => _ = self.start(noise, source, listener, chance, ears),
                    Some(voice) if !ears.playing(voice.name) => (self.stage, self.voice) = (Stage::Idle, None),
                    _ => {}
                },
            },
        }
    }

    fn silence(&mut self, ears: &mut impl Ears) {
        if let Some(voice) = self.voice.take() {
            ears.stop(voice.name);
        }
    }

    fn rest(&mut self, off: About, chance: &mut u32, ears: &mut impl Ears) {
        self.silence(ears);
        (self.stage, self.frames) = (Stage::Rest, frames(chance, off));
    }

    /// Start one of the sounds. `false` when it is too far to be heard.
    fn start(&mut self, noise: &Noise, source: &Source, listener: &Listener, chance: &mut u32, ears: &mut impl Ears) -> bool {
        let volume = spread(chance, i32::from(noise.volume.0), u32::from(noise.volume.1));
        let pitch = spread(chance, i32::from(noise.pitch.0), u32::from(noise.pitch.1));
        let sound = noise.sounds.get(random(chance, noise.sounds.len() as u32) as usize);
        let heard = listener.hears(source.at, noise.reach, volume, pitch);
        let name = sound.zip(heard).and_then(|(&sound, heard)| ears.play(sound, heard));
        self.voice = name.map(|name| Voice { name, volume: Slide::still(volume), pitch: Slide::still(pitch) });
        self.voice.is_some()
    }

    /// Every second frame the sound follows where its object is.
    fn follow(&mut self, noise: &Noise, source: &Source, listener: &Listener, ears: &mut impl Ears, (off, chance): (About, &mut u32)) {
        self.follows = !self.follows;
        let Some(voice) = self.voice.filter(|_| !self.follows) else { return };
        match listener.hears(source.at, noise.reach, voice.volume.now(), voice.pitch.now()) {
            Some(heard) => ears.change(voice.name, heard),
            None if noise.manner == Manner::Asked => self.silence(ears),
            None => self.rest(off, chance, ears),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Deaf {
        played: Vec<(u16, Heard)>,
        on: HashSet<u32>,
        last: Option<Heard>,
    }

    impl Ears for Deaf {
        fn play(&mut self, sound: u16, heard: Heard) -> Option<u32> {
            self.played.push((sound, heard));
            let name = self.played.len() as u32;
            self.on.insert(name);
            Some(name)
        }
        fn change(&mut self, _: u32, heard: Heard) {
            self.last = Some(heard);
        }
        fn stop(&mut self, voice: u32) {
            self.on.remove(&voice);
        }
        fn playing(&self, voice: u32) -> bool {
            self.on.contains(&voice)
        }
    }

    fn noise(manner: Manner) -> Noise {
        Noise { manner, when: 0, reach: 10000, pitch: (0, 0), volume: (100, 0), sounds: vec![7] }
    }

    fn source(noises: &[Noise]) -> Source<'_> {
        Source { noises, at: [0; 3], realm: None, drawn: true, burns: false }
    }

    /// Looking along `+Y`.
    const NORTH: Listener = Listener { at: [0; 3], yaw: 1024, spectral: false, hour: Phase::Day };

    #[test]
    fn a_sound_fades_with_distance_and_comes_from_its_side() {
        let hears = |from| NORTH.hears(from, 10000, 100, 0).map(|heard| (heard.volume, heard.side));
        assert_eq!(hears([0; 3]), Some((100, 64)));
        assert_eq!(hears([0, 5000, 0]), Some((50, 64)), "ahead it is on both sides");
        assert_eq!(hears([10000, 0, 0]), Some((0, 127)), "east is to the right");
        assert_eq!(hears([-10000, 0, 0]), Some((0, 0)));
        assert!(hears([5000, 0, 0]).is_some_and(|(_, side)| (90..100).contains(&side)), "nearer, less to one side");
        assert_eq!(hears([0, 0, 10001]), None);
        assert_eq!(NORTH.hears([1 << 20, 0, 0], 0, 90, 5), Some(Heard { volume: 90, side: 64, pitch: 5 }));
    }

    #[test]
    fn a_sound_by_itself_plays_rests_and_plays_again() {
        let noises = [noise(Manner::Always { first: About(2, 0), on: About(3, 0), off: About(4, 0) })];
        let (mut all, mut ears) = (Noises::default(), Deaf::default());
        let on: Vec<bool> = (0..14)
            .map(|_| {
                all.tick(1, &source(&noises), &NORTH, &mut ears);
                !ears.on.is_empty()
            })
            .collect();
        assert_eq!(on.iter().position(|on| *on), Some(3), "after its first wait");
        assert_eq!(on[3..].iter().position(|on| !on), Some(4));
        assert_eq!(ears.played.len(), 2);
    }

    #[test]
    fn an_endless_sound_stops_out_of_its_realm_and_out_of_reach() {
        let noises = [Noise { when: MATERIAL, ..noise(Manner::Always { first: About(0, 0), on: About(1, 0), off: About(0, 0) }) }];
        let (mut all, mut ears) = (Noises::default(), Deaf::default());
        let mut run = |listener: Listener, ears: &mut Deaf| {
            (0..6).for_each(|_| all.tick(1, &source(&noises), &listener, ears));
            !ears.on.is_empty()
        };
        assert!(run(NORTH, &mut ears));
        assert!(!run(Listener { spectral: true, ..NORTH }, &mut ears));
        assert!(run(NORTH, &mut ears));
        assert!(!run(Listener { at: [0, 20000, 0], ..NORTH }, &mut ears));
        all.tick(1, &source(&noises), &NORTH, &mut ears);
        all.settle(&mut ears);
        assert!(!ears.on.is_empty(), "it had its tick");
        all.settle(&mut ears);
        assert!(ears.on.is_empty(), "nothing near makes it any more");
    }

    #[test]
    fn a_sound_of_the_night_is_not_heard_by_day() {
        let hears = |when, hour| {
            let noise = Noise { when, ..noise(Manner::Asked) };
            allowed(&noise, &source(&[]), &Listener { hour, ..NORTH })
        };
        let hours = [Phase::Dawn, Phase::Day, Phase::Dusk, Phase::Night];
        assert_eq!(hours.map(|hour| hears(8, hour)), [false, false, false, true]);
        assert_eq!(hours.map(|hour| hears(1 | 4, hour)), [true, false, true, false]);
        assert_eq!(hours.map(|hour| hears(0, hour)), [true; 4]);
    }

    #[test]
    fn a_script_starts_fades_and_stops_a_sound() {
        let noises = [noise(Manner::Asked), noise(Manner::Once { upon: Happening::Hit, wait: About(0, 0) })];
        let (mut all, mut ears) = (Noises::default(), Deaf::default());
        let tick = |all: &mut Noises<i32>, ears: &mut Deaf| all.tick(1, &source(&noises), &NORTH, ears);
        tick(&mut all, &mut ears);
        assert!(ears.played.is_empty(), "it waits to be asked");
        all.ask(1, 0, Change::On, &mut ears);
        tick(&mut all, &mut ears);
        assert_eq!(ears.on.len(), 1);
        all.ask(1, 0, Change::Volume(-60, 10), &mut ears);
        (0..10).for_each(|_| tick(&mut all, &mut ears));
        assert_eq!(ears.last.map(|heard| heard.volume), Some(40));
        all.ask(1, 0, Change::Off, &mut ears);
        assert!(ears.on.is_empty());
        all.ask(1, 1, Change::On, &mut ears);
        (0..5).for_each(|_| tick(&mut all, &mut ears));
        ears.on.clear();
        (0..5).for_each(|_| tick(&mut all, &mut ears));
        assert_eq!(ears.played.len(), 2, "once is once");
    }

    #[test]
    fn a_torch_sounds_when_it_falls_and_whistles_only_while_it_burns() {
        let once = |upon| noise(Manner::Once { upon, wait: About(0, 0) });
        let noises = [once(Happening::Hit), Noise { when: BURNING, ..once(Happening::Thrown) }];
        let played = |what, burns| {
            let (mut all, mut ears) = (Noises::default(), Deaf::default());
            all.happens(1, &noises, what, &mut ears);
            (0..5).for_each(|_| all.tick(1, &Source { burns, ..source(&noises) }, &NORTH, &mut ears));
            ears.played.len()
        };
        assert_eq!((played(Happening::Hit, false), played(Happening::Destroyed, false)), (1, 0));
        assert_eq!((played(Happening::Thrown, true), played(Happening::Thrown, false)), (1, 0));
        let mut ears = Deaf::default();
        Noises::<i32>::default().breaks(&source(&[once(Happening::Destroyed), once(Happening::Thrown)]), &NORTH, &mut ears);
        assert_eq!(ears.played.len(), 1, "an urn that breaks");
    }
}
