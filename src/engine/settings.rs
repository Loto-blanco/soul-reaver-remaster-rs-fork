//! What the player sets in the options (`docs/notes/menus.md` §6), kept in a
//! file of their own folder. The simulation never reads it.

use std::path::{Path, PathBuf};

use crate::engine::keys::Keys;
use crate::engine::memory::SLOTS;

/// The languages in the original's order.
pub const LANGUAGES: [&str; 9] = ["EN", "DE", "FR", "IT", "ES", "JA", "CN", "RU", "PT"];
/// The one without voices.
const NO_VOICE: &str = "CN";
const MOST: u8 = 10;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// From 0 to 10.
    pub sound: u8,
    pub music: u8,
    pub speech: u8,
    /// From 1 to 10.
    pub sensitivity: u8,
    pub compass: bool,
    pub hints: bool,
    /// The mark over what Raziel could use.
    pub near_hints: bool,
    /// The days go by.
    pub days: bool,
    pub subtitles: bool,
    pub invert_across: bool,
    pub invert_up: bool,
    pub vibration: bool,
    /// Numbers of [`LANGUAGES`]: the texts' and the voices'.
    pub texts: usize,
    pub voices: usize,
    /// The saved game used last, from 0.
    pub slot: usize,
    pub keys: Keys,
    /// The buttons of the pad.
    pub pad: Keys,
}

/// One that the options change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    Sound,
    Music,
    Speech,
    Sensitivity,
    Compass,
    Hints,
    NearHints,
    Days,
    Subtitles,
    InvertAcross,
    InvertUp,
    Vibration,
    Texts,
    Voices,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sound: MOST,
            music: MOST,
            speech: MOST,
            sensitivity: 5,
            compass: true,
            hints: true,
            near_hints: true,
            days: true,
            subtitles: true,
            invert_across: false,
            invert_up: false,
            vibration: true,
            texts: 0,
            voices: 0,
            slot: 0,
            keys: Keys::default(),
            pad: Keys::pad(),
        }
    }
}

/// How loud a volume of the options is: the original squares it.
pub fn loudness(volume: u8) -> f32 {
    let volume = (i32::from(volume.min(MOST)) * 127 + 9) / 10;
    ((volume + 1) * (volume + 1) - 1) as f32 / 16383.0
}

fn stepped(value: &mut u8, up: bool, least: u8) -> bool {
    let next = if up { (*value + 1).min(MOST) } else { value.saturating_sub(1).max(least) };
    std::mem::replace(value, next) != next
}

fn turned(language: &mut usize, up: bool) {
    let all = LANGUAGES.len();
    *language = (*language + if up { 1 } else { all - 1 }) % all;
}

impl Settings {
    /// One step to the right or to the left. False when it is at its end.
    pub fn change(&mut self, setting: Setting, up: bool) -> bool {
        match setting {
            Setting::Sound => stepped(&mut self.sound, up, 0),
            Setting::Music => stepped(&mut self.music, up, 0),
            Setting::Speech => stepped(&mut self.speech, up, 0),
            Setting::Sensitivity => stepped(&mut self.sensitivity, up, 1),
            Setting::Compass => flipped(&mut self.compass),
            Setting::Hints => flipped(&mut self.hints),
            Setting::NearHints => flipped(&mut self.near_hints),
            Setting::Days => flipped(&mut self.days),
            Setting::Subtitles => flipped(&mut self.subtitles),
            Setting::InvertAcross => flipped(&mut self.invert_across),
            Setting::InvertUp => flipped(&mut self.invert_up),
            Setting::Vibration => flipped(&mut self.vibration),
            Setting::Texts => {
                turned(&mut self.texts, up);
                true
            }
            Setting::Voices => {
                turned(&mut self.voices, up);
                if LANGUAGES[self.voices] == NO_VOICE {
                    turned(&mut self.voices, up);
                }
                true
            }
        }
    }

    /// The languages that `--lang` asks for.
    pub fn speak(&mut self, language: &str) {
        if let Some(known) = LANGUAGES.iter().position(|known| *known == language) {
            (self.texts, self.voices) = (known, if language == NO_VOICE { 0 } else { known });
        }
    }

    /// Where the player's are kept.
    pub fn file() -> PathBuf {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
        home.map_or_else(|| PathBuf::from("."), PathBuf::from).join(".sr1_settings.txt")
    }

    pub fn load(file: &Path) -> Self {
        std::fs::read_to_string(file).map(|text| Self::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        std::fs::write(file, self.text())
    }

    /// Lines of `name=value`. What is missing or wrong stays as it comes.
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let (name, value) = (name.trim(), value.trim());
            let language = LANGUAGES.iter().position(|known| *known == value);
            let number = |old: u8, least: u8| value.parse().map_or(old, |value: u8| value.clamp(least, MOST));
            let flag = |old: bool| value.parse().unwrap_or(old);
            match name {
                "sound" => settings.sound = number(settings.sound, 0),
                "music" => settings.music = number(settings.music, 0),
                "speech" => settings.speech = number(settings.speech, 0),
                "sensitivity" => settings.sensitivity = number(settings.sensitivity, 1),
                "compass" => settings.compass = flag(settings.compass),
                "hints" => settings.hints = flag(settings.hints),
                "near_hints" => settings.near_hints = flag(settings.near_hints),
                "days" => settings.days = flag(settings.days),
                "subtitles" => settings.subtitles = flag(settings.subtitles),
                "invert_across" => settings.invert_across = flag(settings.invert_across),
                "invert_up" => settings.invert_up = flag(settings.invert_up),
                "vibration" => settings.vibration = flag(settings.vibration),
                "slot" => settings.slot = value.parse().ok().filter(|slot| *slot < SLOTS).unwrap_or(settings.slot),
                "texts" => settings.texts = language.unwrap_or(settings.texts),
                "voices" if value != NO_VOICE => settings.voices = language.unwrap_or(settings.voices),
                name => {
                    if let Some(action) = name.strip_prefix("key_") {
                        settings.keys.read(action, value);
                    } else if let Some(action) = name.strip_prefix("pad_") {
                        settings.pad.read(action, value);
                    }
                }
            }
        }
        settings
    }

    fn text(&self) -> String {
        format!(
            "sound={}\nmusic={}\nspeech={}\nsensitivity={}\ncompass={}\nhints={}\nnear_hints={}\ndays={}\nsubtitles={}\ninvert_across={}\ninvert_up={}\nvibration={}\ntexts={}\nvoices={}\nslot={}\n{}{}",
            self.sound,
            self.music,
            self.speech,
            self.sensitivity,
            self.compass,
            self.hints,
            self.near_hints,
            self.days,
            self.subtitles,
            self.invert_across,
            self.invert_up,
            self.vibration,
            LANGUAGES[self.texts],
            LANGUAGES[self.voices],
            self.slot,
            self.keys.text("key"),
            self.pad.text("pad"),
        )
    }
}

fn flipped(value: &mut bool) -> bool {
    *value = !*value;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_comes_back_and_what_is_wrong_does_not_break_it() {
        let mut settings = Settings { music: 3, slot: 31, hints: false, near_hints: false, days: false, invert_up: true, vibration: false, ..Settings::default() };
        settings.speak("ES");
        settings.pad.read("4", "joy-x");
        assert_ne!(settings.pad, Keys::pad());
        assert_eq!(Settings::parse(&settings.text()), settings);
        let odd = Settings::parse("sound=99\nmusic=loud\nvoices=CN\ntexts=XX\nrubbish\nsensitivity=0\nslot=32");
        assert_eq!(odd, Settings { sensitivity: 1, ..Settings::default() });
    }

    #[test]
    fn volumes_stop_at_their_ends_and_languages_go_round() {
        let mut settings = Settings::default();
        assert!(!settings.change(Setting::Sound, true) && settings.change(Setting::Sound, false));
        settings.sensitivity = 1;
        assert!(!settings.change(Setting::Sensitivity, false));
        settings.change(Setting::Texts, false);
        assert_eq!(LANGUAGES[settings.texts], "PT");
        settings.voices = 5;
        settings.change(Setting::Voices, true);
        assert_eq!(LANGUAGES[settings.voices], "RU", "there are no voices in Chinese");
    }

    #[test]
    fn the_loudness_is_squared() {
        assert_eq!((loudness(10), loudness(0)), (1.0, 0.0));
        assert!((loudness(5) - 0.25).abs() < 0.01);
    }
}
