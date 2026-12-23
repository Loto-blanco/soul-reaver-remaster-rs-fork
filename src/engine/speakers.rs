//! Plays the sound effects, up to 24 at a time and mixed as the original does
//! (`docs/notes/sounds.md`), and the music over them (`docs/notes/music.md`).
//! Only the window opens an output device.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::engine::noises::{Ears, Heard};
use crate::engine::score::Tune;
use crate::engine::voice::open_output;
use crate::sfx::{Sounds, Tone, Wave};

const VOICES: usize = 24;

#[derive(Debug)]
struct Sounding {
    name: u32,
    tone: Tone,
    wave: Arc<Wave>,
    at: f64,
    /// Samples a second, and how loud it is left and right.
    rate: f64,
    gains: [f32; 2],
    /// It sounds while the game is held.
    menu: bool,
}

/// How loud the options have the sounds, and whether the game is held.
#[derive(Debug, Clone, Copy)]
struct Level {
    gain: f32,
    held: bool,
}

const FULL: Level = Level { gain: 1.0, held: false };

impl Sounding {
    /// The next value, or `None` at the end.
    fn next(&mut self, device_rate: u32) -> Option<f32> {
        let samples = &self.wave.samples;
        let index = self.at as usize;
        let first = f32::from(*samples.get(index)?);
        let following = match self.wave.turns {
            Some((start, end)) if index + 1 >= end => start,
            _ => index + 1,
        };
        let second = samples.get(following).copied().map_or(first, f32::from);
        let value = first + (second - first) * self.at.fract() as f32;
        self.at += self.rate / f64::from(device_rate.max(1));
        if let Some((start, end)) = self.wave.turns
            && self.at >= end as f64
        {
            self.at = start as f64 + (self.at - end as f64) % (end - start) as f64;
        }
        Some(value / 32768.0)
    }
}

/// Every voice in `out`, interleaved by `channels`.
#[cfg(test)]
fn mix(voices: &mut Vec<Sounding>, out: &mut [f32], channels: usize, rate: u32) {
    out.fill(0.0);
    add(voices, FULL, out, channels, rate);
    out.iter_mut().for_each(|value| *value = value.clamp(-1.0, 1.0));
}

/// Add every voice to `out`, interleaved by `channels`.
fn add(voices: &mut Vec<Sounding>, level: Level, out: &mut [f32], channels: usize, rate: u32) {
    voices.retain_mut(|voice| {
        if level.held && !voice.menu {
            return true;
        }
        for frame in out.chunks_exact_mut(channels.max(1)) {
            let Some(value) = voice.next(rate) else { return false };
            let value = value * level.gain;
            if let [left, right, ..] = frame {
                *left += value * voice.gains[0];
                *right += value * voice.gains[1];
            } else {
                frame[0] += value * (voice.gains[0] + voice.gains[1]) / 2.0;
            }
        }
        true
    });
}

/// Volumes go by squares: 127 is all and 63 a quarter.
fn square(volume: i32) -> i32 {
    (volume + 1) * (volume + 1) - 1
}

/// The share of both sides that a pan from 0 to 127 leaves; 63 and 64 are the middle.
fn panned([left, right]: [i32; 2], pan: i32) -> [i32; 2] {
    match pan {
        65.. => [left * ((128 - pan) * (128 - pan) - 1) >> 12, right],
        ..63 => [left, right * ((pan + 1) * (pan + 1) + 1) >> 12],
        _ => [left, right],
    }
}

fn gains(tone: &Tone, heard: Heard) -> [f32; 2] {
    let both = panned([square(127); 2], heard.side.clamp(0, 127));
    let both = both.map(|side| side * square(i32::from(tone.volume)) >> 14);
    let both = match i32::from(tone.pan) {
        63 | 64 => both,
        pan => panned(both, pan),
    };
    both.map(|side| (side * square(heard.volume.clamp(0, 127)) >> 14) as f32 / 16384.0)
}

pub struct Speakers {
    sounds: Sounds,
    /// Dropping it closes the device. Without one nothing sounds.
    output: Option<cpal::Stream>,
    voices: Arc<Mutex<Vec<Sounding>>>,
    level: Arc<Mutex<Level>>,
    names: u32,
}

impl Speakers {
    /// The sounds of an archive and the music on the default device, and why
    /// there is none.
    pub fn open(bigfile: &Path, tune: Arc<Mutex<Tune>>) -> (Self, Option<String>) {
        let voices: Arc<Mutex<Vec<Sounding>>> = Arc::default();
        let level = Arc::new(Mutex::new(FULL));
        let (sounds, output) = match Sounds::load(bigfile) {
            Ok(sounds) => {
                let (shared, level) = (voices.clone(), level.clone());
                let fill = move |out: &mut [f32], channels: usize, rate: u32| {
                    out.fill(0.0);
                    let level = *level.lock().unwrap_or_else(PoisonError::into_inner);
                    add(&mut shared.lock().unwrap_or_else(PoisonError::into_inner), level, out, channels, rate);
                    tune.lock().unwrap_or_else(PoisonError::into_inner).add_to(out, channels, rate);
                    out.iter_mut().for_each(|value| *value = value.clamp(-1.0, 1.0));
                };
                (sounds, open_output(fill))
            }
            Err(error) => (Sounds::default(), Err(error.to_string())),
        };
        let (output, reason) = match output {
            Ok((stream, ..)) => (Some(stream), None),
            Err(reason) => (None, Some(reason)),
        };
        (Self { sounds, output, voices, level, names: 0 }, reason)
    }

    /// How loud everything is from now on, and whether it waits.
    pub fn set_level(&self, gain: f32, held: bool) {
        *self.level.lock().unwrap_or_else(PoisonError::into_inner) = Level { gain, held };
    }

    /// Start a sound of the menus.
    pub fn play_menu(&mut self, sound: u16, heard: Heard) {
        if let Some(name) = self.play(sound, heard)
            && let Some(voice) = self.voices().iter_mut().find(|voice| voice.name == name)
        {
            voice.menu = true;
        }
    }

    /// Whether a device plays what is asked.
    pub fn sounding(&self) -> bool {
        self.output.is_some()
    }

    fn voices(&self) -> MutexGuard<'_, Vec<Sounding>> {
        self.voices.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Make room for a voice: one that is over, or the least important one that is
/// not above it.
fn make_room(voices: &mut Vec<Sounding>, priority: u8) -> bool {
    if voices.len() < VOICES {
        return true;
    }
    let least = voices.iter().enumerate().min_by_key(|(_, voice)| voice.tone.priority).map(|(index, voice)| (index, voice.tone.priority));
    match least {
        Some((index, least)) if least <= priority => {
            voices.remove(index);
            true
        }
        _ => false,
    }
}

impl Ears for Speakers {
    fn play(&mut self, sound: u16, heard: Heard) -> Option<u32> {
        self.output.as_ref()?;
        let tone = self.sounds.tone(sound)?;
        let wave = self.sounds.wave(sound)?;
        self.names = self.names.wrapping_add(1);
        let name = self.names;
        let mut voices = self.voices();
        make_room(&mut voices, tone.priority).then(|| {
            voices.push(Sounding { name, tone, wave, at: 0.0, rate: tone.rate(heard.pitch), gains: gains(&tone, heard), menu: false });
            name
        })
    }

    fn change(&mut self, voice: u32, heard: Heard) {
        if let Some(sounding) = self.voices().iter_mut().find(|sounding| sounding.name == voice) {
            (sounding.rate, sounding.gains) = (sounding.tone.rate(heard.pitch), gains(&sounding.tone, heard));
        }
    }

    fn stop(&mut self, voice: u32) {
        self.voices().retain(|sounding| sounding.name != voice);
    }

    fn playing(&self, voice: u32) -> bool {
        self.voices().iter().any(|sounding| sounding.name == voice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_game_is_silent_but_for_its_menu() {
        let mut voices = vec![sounding(&[16384; 8], None, [1.0; 2]), sounding(&[16384; 8], None, [1.0; 2])];
        voices[1].menu = true;
        let mut out = [0.0; 4];
        add(&mut voices, Level { gain: 0.5, held: true }, &mut out, 2, 100);
        assert_eq!((out, voices[0].at, voices[1].at), ([0.25; 4], 0.0, 2.0));
    }

    fn sounding(samples: &[i16], turns: Option<(usize, usize)>, gains: [f32; 2]) -> Sounding {
        Sounding { name: 1, tone: Tone::default(), wave: Arc::new(Wave { samples: samples.to_vec(), turns }), at: 0.0, rate: 100.0, gains, menu: false }
    }

    #[test]
    fn voices_add_up_on_both_sides_and_end() {
        let mut voices = vec![sounding(&[16384; 4], None, [1.0, 0.5]), sounding(&[-8192; 2], None, [1.0, 0.0])];
        let mut out = [9.0; 8];
        mix(&mut voices, &mut out, 2, 100);
        assert_eq!(out, [0.25, 0.25, 0.25, 0.25, 0.5, 0.25, 0.5, 0.25]);
        mix(&mut voices, &mut out, 2, 100);
        assert!(voices.is_empty() && out == [0.0; 8]);
    }

    #[test]
    fn a_sound_with_turns_starts_over_inside() {
        let mut voices = vec![sounding(&[0, 8192, 16384], Some((1, 3)), [1.0; 2])];
        let mut out = [0.0; 6];
        mix(&mut voices, &mut out, 1, 100);
        assert_eq!(out, [0.0, 0.25, 0.5, 0.25, 0.5, 0.25]);
    }

    #[test]
    fn the_side_takes_from_the_other_one() {
        assert_eq!(panned([square(127); 2], 64), [16383; 2]);
        assert_eq!(panned([square(127); 2], 0)[0], 16383);
        assert!(panned([square(127); 2], 0)[1] < 10 && panned([square(127); 2], 127)[0] < 10);
        assert_eq!(panned([0, 16383], 0)[0], 0, "a side that is silent stays so");
        assert!(panned([100, 16383], 32)[1] > 100);
        assert_eq!(square(63), 4095);
    }

    #[test]
    fn an_important_sound_takes_the_place_of_a_lesser_one() {
        let mut voices: Vec<_> = (0..VOICES).map(|_| sounding(&[0], None, [0.0; 2])).collect();
        (10..).zip(&mut voices).for_each(|(priority, voice)| voice.tone.priority = priority);
        assert!(!make_room(&mut voices, 5) && voices.len() == VOICES);
        assert!(make_room(&mut voices, 10) && voices.iter().all(|voice| voice.tone.priority > 10));
    }
}
