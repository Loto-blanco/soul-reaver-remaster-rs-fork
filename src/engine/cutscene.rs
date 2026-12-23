//! A cutscene timeline built from the shipped voice files.
//!
//! The remaster names every voice line `FFFTTTNN.OGG` under `TRACKS/<lang>`:
//! `FFF` is the speaker token, `TTT` the scene token and `NN` the line number
//! inside that scene. The same base name appears as a subtitle under
//! `TEXT/<lang>` and, for some lines, as a facial animation under `OBJECT`.
//!
//! This module ports `tools/py/cutscene_timeline.py` without shelling out to
//! it: it groups the voices, orders them by line number, and reads each file's
//! real duration from its Ogg Vorbis page chain. Everything is read at runtime
//! from the player's install and nothing is committed.
//!
//! The dialogue order and timing are the shipped file names and Ogg durations.
//! The camera mapping onto the unit's campath chain is our own construction and
//! lives in `play.rs`; see `docs/notes/cutscene-player.md`.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::engine::settings::LANGUAGES;

/// Default voice/subtitle language.
pub const DEFAULT_LANG: &str = "EN";

/// Speaker token to the placed-object name that carries that actor.
///
/// The token is **not** a prefix of the object name: `KAN` is `Kain`, `MOB` is
/// `Moebius` and `ELD` is `undhost`, which is placed once in the whole archive
/// and only in `under1`. The mapping is therefore explicit, and a token that is
/// absent stays unresolved instead of being guessed.
pub const SPEAKER_ACTOR: [(&str, &str); 11] = [
    ("RAZ", "raziel"),
    ("KAN", "kain"),
    ("MOB", "moebius"),
    ("ELD", "undhost"),
    ("SKI", "skinner"),
    ("SLU", "sluagh"),
    ("MOR", "morlock"),
    ("WRA", "vwraith"),
    ("WAL", "wallcr"),
    ("RON", "ronin"),
    ("ARI", "ariel"),
];

/// The placed-object name of a speaker token, or the empty string.
pub fn actor_of(speaker: &str) -> &'static str {
    SPEAKER_ACTOR
        .iter()
        .find(|(token, _)| *token == speaker)
        .map(|(_, name)| *name)
        .unwrap_or("")
}

static LANGUAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// What the options chose since: the numbers of the texts' language and of the
/// voices', from 1. 0 is none.
static CHOSEN: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];

fn chosen(which: usize) -> &'static str {
    match CHOSEN[which].load(Ordering::Relaxed).checked_sub(1) {
        Some(language) => LANGUAGES[language],
        None => LANGUAGE.get().map_or(DEFAULT_LANG, String::as_str),
    }
}

/// Take the languages of the options from now on.
pub fn choose(texts: usize, voices: usize) {
    for (slot, language) in CHOSEN.iter().zip([texts, voices]) {
        slot.store(language.min(LANGUAGES.len() - 1) + 1, Ordering::Relaxed);
    }
}

/// Choose the language of the voices. Only the first choice of a run counts.
pub fn speak(lang: &str) {
    let _ = LANGUAGE.set(lang.to_string());
}

/// The language of the texts.
pub fn language() -> &'static str {
    chosen(0)
}

/// The language of the voices.
pub fn voice_language() -> &'static str {
    chosen(1)
}

/// One voice line of a scene, with its shipped subtitle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutsceneLine {
    /// The `NN` line number inside the scene.
    pub line: u16,
    /// The `FFF` speaker token.
    pub speaker: String,
    /// The voice file name, kept for the diagnostic and audio playback.
    pub voice: String,
    /// Absolute path of the voice file, read at runtime when audio is on.
    pub path: PathBuf,
    /// Exact Ogg duration in milliseconds, rounded to the nearest millisecond.
    pub duration_ms: u64,
    /// Subtitle text; an absent file is the empty string, never an error.
    pub subtitle: String,
    /// Authored subtitle cues parsed from `subtitle`, ordered by start time.
    /// Empty when the file carries no `[M:SS:mmm]` markers.
    pub cues: Vec<Cue>,
}

/// One authored subtitle cue: a start time inside the line and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    /// Milliseconds from the line's start.
    pub start_ms: u64,
    /// Cue text, already whitespace-collapsed and quote-escaped.
    pub text: String,
}

impl CutsceneLine {
    /// The cue text at `elapsed_in_line_ms`, or the empty string between cues.
    pub fn text_at(&self, elapsed_in_line_ms: u64) -> &str {
        let mut active = "";
        for cue in &self.cues {
            if cue.start_ms > elapsed_in_line_ms {
                break;
            }
            active = &cue.text;
        }
        active
    }
}

/// A scene's ordered dialogue and its derived clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cutscene {
    pub token: String,
    pub lang: String,
    pub lines: Vec<CutsceneLine>,
    /// Cumulative start of every line, in milliseconds.
    starts: Vec<u64>,
    total_ms: u64,
}

/// Why a cutscene timeline could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CutsceneError {
    /// `TRACKS/<lang>` does not exist beside the archive.
    MissingVoiceDir(PathBuf),
    /// The voice directory exists but could not be read.
    ReadVoiceDir { path: PathBuf, reason: String },
    /// No voice file carries the requested scene token.
    UnknownToken {
        token: String,
        lang: String,
        available: Vec<String>,
    },
    /// A matching voice file could not be read.
    ReadVoice { file: String, reason: String },
    /// A matching voice file is not a decodable Ogg Vorbis stream.
    NotOgg(String),
    /// The unit's armed event script could not drive a voice timeline.
    Script(String),
}

impl fmt::Display for CutsceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingVoiceDir(path) => {
                write!(f, "no voice directory at {}", path.display())
            }
            Self::ReadVoiceDir { path, reason } => {
                write!(f, "cannot read voice directory {}: {reason}", path.display())
            }
            Self::UnknownToken {
                token,
                lang,
                available,
            } => {
                let list = if available.is_empty() {
                    "none".to_string()
                } else {
                    available.join(", ")
                };
                write!(
                    f,
                    "cutscene token '{token}' has no voice lines in TRACKS/{lang}; available tokens: {list}"
                )
            }
            Self::ReadVoice { file, reason } => {
                write!(f, "cannot read voice file '{file}': {reason}")
            }
            Self::NotOgg(file) => {
                write!(f, "voice file '{file}' is not an Ogg Vorbis stream")
            }
            Self::Script(message) => write!(f, "script timeline: {message}"),
        }
    }
}

impl std::error::Error for CutsceneError {}

/// Engine ticks per second.
pub const TICKS_PER_SECOND: u64 = 60;

/// Milliseconds elapsed inside the scene at `tick`.
pub fn elapsed_ms(tick: u64) -> u64 {
    (u128::from(tick) * 1000 / u128::from(TICKS_PER_SECOND)) as u64
}

/// The first tick whose elapsed time reaches `ms`.
pub fn tick_at_ms(ms: u64) -> u64 {
    ((u128::from(ms) * u128::from(TICKS_PER_SECOND) + 999) / 1000) as u64
}

/// Parse a voice file base name into its speaker token, scene token and line.
///
/// Two families ship together. The primary one is `FFFTTTNN`: three uppercase
/// letters of speaker, three of scene and two digits. The second one has no
/// speaker and a longer name - `ALUKA01`, `MALEA01`, `RONIN13`, `KAININT` - so
/// its scene token is the whole name and its speaker is empty, which the
/// diagnostic reports as `NONE` instead of guessing one.
///
/// A lower-case name, a suffix longer than two digits, or a name longer than
/// eight letters belongs to neither family and is ignored.
pub(crate) fn parse_voice_name(base: &str) -> Option<(&str, &str, u16)> {
    let digits = base.len() - base.trim_end_matches(|character: char| character.is_ascii_digit()).len();
    let (name, number) = base.split_at(base.len() - digits);
    if name.is_empty() || name.len() > 8 || !name.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return None;
    }
    let line: u16 = match digits {
        0 => 1,
        1 | 2 => number.parse().ok()?,
        _ => return None,
    };
    if name.len() == 6 {
        if digits != 2 {
            return None;
        }
        Some((&name[..3], &name[3..6], line))
    } else if name.len() >= 2 {
        Some(("", name, line))
    } else {
        None
    }
}

/// The Ogg Vorbis duration in milliseconds, or `None` when the bytes are not
/// one. Ports the page walk from `tools/py/cutscene_timeline.py`: read the
/// sample rate from the identification packet and divide the last non-sentinel
/// granule by it.
pub fn ogg_duration_ms(data: &[u8]) -> Option<u64> {
    if data.get(0..4)? != b"OggS" {
        return None;
    }
    let mut sample_rate: Option<u32> = None;
    let mut last_granule = 0u64;
    let mut at = 0usize;
    let mut first_packet = true;
    while at + 27 <= data.len() {
        if data.get(at..at + 4)? != b"OggS" {
            break;
        }
        let granule = u64::from_le_bytes(data.get(at + 6..at + 14)?.try_into().ok()?);
        let segments = usize::from(*data.get(at + 26)?);
        let table = data.get(at + 27..at + 27 + segments)?;
        let length: usize = table.iter().map(|byte| usize::from(*byte)).sum();
        let body = at + 27 + segments;
        if first_packet {
            if let Some(packet) = data.get(body..body.checked_add(length)?)
                && packet.get(0..7) == Some(b"\x01vorbis")
            {
                let channels = *packet.get(11)?;
                let rate = u32::from_le_bytes(packet.get(12..16)?.try_into().ok()?);
                if channels != 0 && rate != 0 {
                    sample_rate = Some(rate);
                }
            }
            first_packet = false;
        }
        if granule != u64::MAX {
            last_granule = granule;
        }
        at = body + length;
    }
    let rate = sample_rate?;
    Some((last_granule as f64 * 1000.0 / f64::from(rate)).round() as u64)
}

impl Cutscene {
    /// Build a timeline from its lines and their absolute start times.
    ///
    /// `starts` must match `lines` in length and be non-decreasing; otherwise
    /// the pieces do not form a timeline and `None` is returned. `total_ms` is
    /// the end of the last line, `start + duration_ms` at its maximum.
    pub fn from_parts(
        token: &str,
        lang: &str,
        lines: Vec<CutsceneLine>,
        starts: Vec<u64>,
    ) -> Option<Self> {
        if starts.len() != lines.len() || starts.windows(2).any(|pair| pair[1] < pair[0]) {
            return None;
        }
        let total_ms = lines
            .iter()
            .zip(&starts)
            .map(|(line, start)| start.saturating_add(line.duration_ms))
            .max()
            .unwrap_or(0);
        Some(Self {
            token: token.to_string(),
            lang: lang.to_string(),
            lines,
            starts,
            total_ms,
        })
    }

    /// The absolute start of line `index`, in milliseconds.
    pub fn line_start_ms(&self, index: usize) -> Option<u64> {
        self.starts.get(index).copied()
    }

    /// The last line whose start is at or before `elapsed_ms`, or `None` when
    /// there are no lines or the scene has not reached its first line yet.
    pub fn started_line_index_at(&self, elapsed_ms: u64) -> Option<usize> {
        if elapsed_ms < *self.starts.first()? {
            return None;
        }
        let mut index = 0usize;
        for (candidate, start) in self.starts.iter().enumerate() {
            if elapsed_ms >= *start {
                index = candidate;
            } else {
                break;
            }
        }
        Some(index)
    }

    /// Build the timeline for `token` from `root`, the directory holding
    /// `BIGFILE.DAT`.
    ///
    /// Voices come from `TRACKS/<lang>`, subtitles from `TEXT/<lang>`. A
    /// `TRACKS` file that does not match `FFFTTTNN` is ignored; a missing
    /// subtitle is empty text; an unknown token names the tokens that exist.
    pub fn load(root: &Path, token: &str, lang: &str) -> Result<Self, CutsceneError> {
        let voice_dir = root.join("TRACKS").join(lang);
        let text_dir = root.join("TEXT").join(lang);
        let entries = std::fs::read_dir(&voice_dir).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                CutsceneError::MissingVoiceDir(voice_dir.clone())
            } else {
                CutsceneError::ReadVoiceDir {
                    path: voice_dir.clone(),
                    reason: error.to_string(),
                }
            }
        })?;

        let mut available = BTreeSet::new();
        let mut candidates = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| CutsceneError::ReadVoiceDir {
                path: voice_dir.clone(),
                reason: error.to_string(),
            })?;
            if !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) {
                continue;
            }
            let filename = entry.file_name().to_string_lossy().into_owned();
            let Some(base) = filename
                .to_ascii_lowercase()
                .ends_with(".ogg")
                .then(|| filename.get(..filename.len() - 4))
                .flatten()
            else {
                continue;
            };
            let Some((speaker, scene, line)) = parse_voice_name(base) else {
                continue;
            };
            available.insert(scene.to_string());
            if scene == token {
                candidates.push((
                    line,
                    speaker.to_string(),
                    filename.clone(),
                    entry.path(),
                ));
            }
        }

        if candidates.is_empty() {
            return Err(CutsceneError::UnknownToken {
                token: token.to_string(),
                lang: lang.to_string(),
                available: available.into_iter().collect(),
            });
        }

        // Order by line number, then speaker, then file name. Duplicated line
        // numbers are normal (two speakers on the same beat), so the speaker
        // token is the deterministic tie-breaker.
        candidates.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });

        let mut lines = Vec::with_capacity(candidates.len());
        for (line, speaker, voice, path) in candidates {
            let bytes = std::fs::read(&path).map_err(|error| CutsceneError::ReadVoice {
                file: voice.clone(),
                reason: error.to_string(),
            })?;
            let duration_ms =
                ogg_duration_ms(&bytes).ok_or_else(|| CutsceneError::NotOgg(voice.clone()))?;
            let base = voice.get(..voice.len().saturating_sub(4)).unwrap_or(&voice);
            let subtitle = std::fs::read(text_dir.join(format!("{base}.TXT")))
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default();
            lines.push(CutsceneLine {
                line,
                speaker,
                voice: voice.clone(),
                path,
                duration_ms,
                cues: parse_cues(&subtitle),
                subtitle,
            });
        }

        let mut starts = Vec::with_capacity(lines.len());
        let mut total_ms = 0u64;
        for line in &lines {
            starts.push(total_ms);
            total_ms = total_ms.saturating_add(line.duration_ms);
        }
        Ok(Self {
            token: token.to_string(),
            lang: lang.to_string(),
            lines,
            starts,
            total_ms,
        })
    }

    /// The number of dialogue lines in the scene.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// The sum of every line's real duration, in milliseconds.
    pub fn total_ms(&self) -> u64 {
        self.total_ms
    }

    /// Whether `elapsed_ms` is at or past the end of the dialogue.
    pub fn ended(&self, elapsed_ms: u64) -> bool {
        elapsed_ms >= self.total_ms
    }

    /// The active line index at `elapsed_ms`.
    ///
    /// A line owns `[start, start + duration)`, so the exact boundary
    /// millisecond belongs to the next line. At or past the end the last line
    /// stays selected and the caller uses [`Self::ended`] to stop playback.
    pub fn line_index_at(&self, elapsed_ms: u64) -> usize {
        let mut index = 0usize;
        for (candidate, start) in self.starts.iter().enumerate() {
            if elapsed_ms >= *start {
                index = candidate;
            } else {
                break;
            }
        }
        index
    }

    /// The line active at `elapsed_ms`.
    pub fn active_line(&self, elapsed_ms: u64) -> &CutsceneLine {
        &self.lines[self.line_index_at(elapsed_ms)]
    }

    /// The subtitle cue active at `elapsed_ms`, already whitespace-collapsed.
    ///
    /// The cue clock is relative to the line, so the time inside the line is the
    /// scene time minus that line's start.
    pub fn active_text(&self, elapsed_ms: u64) -> &str {
        let index = self.line_index_at(elapsed_ms);
        let within = elapsed_ms.saturating_sub(self.starts[index]);
        self.lines[index].text_at(within)
    }

    /// The exact headless diagnostic line.
    ///
    /// `line` is the `NN` line number from the file name and `speaker` its
    /// `FFF` token; together they name the shipped voice file. The subtitle is
    /// whitespace-collapsed and its quotes are escaped.
    pub fn diagnostic(&self, tick: u64, elapsed_ms: u64) -> String {
        let line = self.active_line(elapsed_ms);
        format!(
            "cutscene token={} lang={} lines={} total={} tick={} line={} speaker={} actor={} elapsed={} text=\"{}\"",
            self.token,
            self.lang,
            self.lines.len(),
            self.total_ms,
            tick,
            line.line,
            if line.speaker.is_empty() { "NONE" } else { &line.speaker },
            {
                let actor = actor_of(&line.speaker);
                if actor.is_empty() { "NONE" } else { actor }
            },
            elapsed_ms,
            self.active_text(elapsed_ms),
        )
    }
}

/// Split a `[M:SS:mmm] text` line into its start time and its text.
///
/// Returns `None` when the line carries no well-formed marker. The middle field
/// is seconds (never above 59 in the shipped files) and the last milliseconds.
fn split_cue(line: &str) -> Option<(u64, &str)> {
    let rest = line.strip_prefix('[')?;
    let end = rest.find(']')?;
    let inner = &rest[..end];
    let mut parts = inner.split(':');
    let minutes = parts.next()?.parse::<u64>().ok()?;
    let seconds = parts.next()?.parse::<u64>().ok()?;
    let millis = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() || seconds > 59 || millis > 999 {
        return None;
    }
    Some(((minutes * 60 + seconds) * 1000 + millis, rest[end + 1..].trim()))
}

/// Parse a shipped subtitle file into its authored cues.
///
/// A file without markers becomes one cue at zero, so every line has text to
/// show. A marker with no text is kept as an empty cue, which is how the files
/// close a sentence before the next one starts.
pub(crate) fn parse_cues(raw: &str) -> Vec<Cue> {
    let mut cues: Vec<Cue> = Vec::new();
    let mut open: Option<Cue> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match split_cue(trimmed) {
            Some((start_ms, text)) => {
                if let Some(done) = open.take() {
                    cues.push(done);
                }
                open = Some(Cue { start_ms, text: text.to_string() });
            }
            None => match open.as_mut() {
                Some(cue) => {
                    if !cue.text.is_empty() {
                        cue.text.push(' ');
                    }
                    cue.text.push_str(trimmed);
                }
                None => open = Some(Cue { start_ms: 0, text: trimmed.to_string() }),
            },
        }
    }
    if let Some(done) = open {
        cues.push(done);
    }
    for cue in &mut cues {
        cue.text = diagnostic_text(&cue.text);
    }
    cues
}

/// Collapse internal whitespace to one space, trim the ends and escape quotes.
fn diagnostic_text(raw: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for character in raw.chars() {
        if character.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            if character == '"' {
                out.push('\\');
            }
            out.push(character);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        Cutscene, CutsceneError, actor_of, elapsed_ms, ogg_duration_ms, parse_voice_name,
        tick_at_ms,
    };
    use std::path::Path;

    #[test]
    fn a_speaker_token_maps_to_its_placed_object_name() {
        // The token is not a prefix of the object name.
        assert_eq!(actor_of("KAN"), "kain");
        assert_eq!(actor_of("MOB"), "moebius");
        assert_eq!(
            actor_of("ELD"),
            "undhost",
            "the Elder God is a placed object, in under1 only"
        );
        assert_eq!(actor_of("RAZ"), "raziel");
        assert_eq!(actor_of("XXX"), "", "an unknown token resolves to nothing");
    }

    /// One Ogg page: the identification packet and a granule that carries the
    /// total sample count. Byte by byte, exactly what the parser reads.
    fn synthetic_ogg(sample_rate: u32, samples: u64) -> Vec<u8> {
        let mut packet = Vec::new();
        packet.extend_from_slice(b"\x01vorbis");
        packet.extend_from_slice(&0u32.to_le_bytes());
        packet.push(1);
        packet.extend_from_slice(&sample_rate.to_le_bytes());
        packet.extend_from_slice(&[0u8; 12]);
        assert!(packet.len() < 255, "a one-segment page must fit a byte count");

        let mut page = Vec::new();
        page.extend_from_slice(b"OggS");
        page.push(0);
        page.push(0);
        page.extend_from_slice(&samples.to_le_bytes());
        page.extend_from_slice(&1u32.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes());
        page.push(1);
        page.push(packet.len() as u8);
        page.extend_from_slice(&packet);
        page
    }

    fn write_voice(root: &Path, name: &str, samples: u64) {
        let dir = root.join("TRACKS").join("EN");
        std::fs::create_dir_all(&dir).expect("voice dir");
        std::fs::write(dir.join(name), synthetic_ogg(1000, samples)).expect("voice file");
    }

    fn write_text(root: &Path, name: &str, text: &str) {
        let dir = root.join("TEXT").join("EN");
        std::fs::create_dir_all(&dir).expect("text dir");
        std::fs::write(dir.join(name), text).expect("subtitle file");
    }

    #[test]
    fn a_two_line_scene_orders_lines_by_number_and_speaker() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "KANORC02.OGG", 2500);
        write_voice(dir.path(), "RAZORC01.OGG", 1000);

        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        assert_eq!(scene.line_count(), 2);
        let lines: Vec<(u16, &str, u64)> = scene
            .lines
            .iter()
            .map(|line| (line.line, line.speaker.as_str(), line.duration_ms))
            .collect();
        assert_eq!(
            lines,
            vec![(1, "RAZ", 1000), (2, "KAN", 2500)],
            "line number orders the timeline and the speaker token stays with its line"
        );
        assert_eq!(scene.total_ms(), 3500);
    }

    #[test]
    fn the_active_line_advances_at_the_exact_millisecond_boundary() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_voice(dir.path(), "KANORC02.OGG", 2000);
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");

        assert_eq!(scene.line_index_at(0), 0);
        assert_eq!(scene.line_index_at(999), 0, "the last millisecond is line 0");
        assert_eq!(
            scene.line_index_at(1000),
            1,
            "the boundary millisecond is the next line's start"
        );
        assert_eq!(scene.line_index_at(2999), 1);
        assert!(!scene.ended(2999));
        assert!(scene.ended(3000));
    }

    #[test]
    fn a_missing_subtitle_file_yields_empty_text_without_error() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("a missing subtitle is fine");
        assert_eq!(scene.lines[0].subtitle, "");
        assert!(scene.diagnostic(0, 0).ends_with("text=\"\""));
    }

    #[test]
    fn authored_cues_split_a_line_into_timed_phrases() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_text(
            dir.path(),
            "RAZORC01.TXT",
            "[0:00:000] First phrase.\n[0:00:400] Second phrase.\n",
        );
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        assert_eq!(scene.active_text(0), "First phrase.");
        assert_eq!(scene.active_text(399), "First phrase.", "the cue boundary is exact");
        assert_eq!(scene.active_text(400), "Second phrase.");
    }

    #[test]
    fn cue_times_are_minutes_seconds_and_milliseconds() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_text(dir.path(), "RAZORC01.TXT", "[1:29:300] Late line.\n");
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        assert_eq!(
            scene.lines[0].cues[0].start_ms, 89_300,
            "one minute twenty-nine seconds and three hundred milliseconds"
        );
    }

    #[test]
    fn a_subtitle_without_markers_is_one_cue_at_zero() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_text(dir.path(), "RAZORC01.TXT", "Raziel...\n");
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        assert_eq!(scene.lines[0].cues.len(), 1);
        assert_eq!(scene.active_text(0), "Raziel...");
        assert_eq!(scene.active_text(900), "Raziel...");
    }

    #[test]
    fn an_empty_marker_closes_the_sentence() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_text(dir.path(), "RAZORC01.TXT", "[0:00:000] Spoken.\n[0:00:500]\n");
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        assert_eq!(scene.active_text(0), "Spoken.");
        assert_eq!(scene.active_text(500), "", "an empty cue clears the subtitle");
    }

    #[test]
    fn files_that_do_not_match_the_pattern_are_ignored() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_voice(dir.path(), "ALUKA01.OGG", 5000);
        write_voice(dir.path(), "kanorc02.OGG", 5000);
        write_voice(dir.path(), "RAZORC03.WAV", 5000);
        std::fs::write(dir.path().join("TRACKS").join("EN").join("NOTES.TXT"), "x")
            .expect("unrelated file");

        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        assert_eq!(scene.line_count(), 1, "only the ORC lines belong to this scene");
        assert_eq!(scene.lines[0].voice, "RAZORC01.OGG");

        // The second family carries a scene token and no speaker.
        let aluka = Cutscene::load(dir.path(), "ALUKA", "EN").expect("second family loads");
        assert_eq!(aluka.line_count(), 1);
        assert_eq!(aluka.lines[0].speaker, "", "no speaker token is guessed");
        assert!(
            aluka.diagnostic(0, 0).contains("speaker=NONE"),
            "an absent speaker is reported, not invented"
        );
    }

    #[test]
    fn an_unknown_token_is_an_error_that_names_the_available_tokens() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_voice(dir.path(), "KANPIL01.OGG", 1000);

        let error = Cutscene::load(dir.path(), "XXX", "EN").expect_err("unknown token");
        match &error {
            CutsceneError::UnknownToken {
                token, available, ..
            } => {
                assert_eq!(token, "XXX");
                assert_eq!(available, &["ORC".to_string(), "PIL".to_string()]);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        let message = error.to_string();
        assert!(message.contains("available tokens"), "{message}");
        assert!(message.contains("ORC") && message.contains("PIL"), "{message}");
    }

    #[test]
    fn the_ogg_walk_reads_the_rate_and_the_last_granule() {
        assert_eq!(ogg_duration_ms(&synthetic_ogg(1000, 2500)), Some(2500));
        assert_eq!(ogg_duration_ms(&synthetic_ogg(44100, 44100)), Some(1000));
        assert_eq!(ogg_duration_ms(b"not an ogg"), None);
    }

    #[test]
    fn the_name_parser_accepts_both_shipped_families() {
        assert_eq!(parse_voice_name("KANORC01"), Some(("KAN", "ORC", 1)));
        // The second family carries a scene token and a line, but no speaker.
        assert_eq!(parse_voice_name("ALUKA01"), Some(("", "ALUKA", 1)));
        assert_eq!(parse_voice_name("KAININT"), Some(("", "KAININT", 1)));
        assert_eq!(parse_voice_name("kanorc01"), None);
        assert_eq!(parse_voice_name("KANORC1"), None, "the speaker form needs two digits");
        assert_eq!(parse_voice_name("TOOLONGNAME01"), None);
    }

    #[test]
    fn ticks_and_milliseconds_round_trip_on_the_dialogue_clock() {
        assert_eq!(elapsed_ms(0), 0);
        assert_eq!(elapsed_ms(1), 16);
        assert_eq!(elapsed_ms(60), 1000);
        assert_eq!(elapsed_ms(3000), 50000);
        assert_eq!(tick_at_ms(0), 0);
        assert_eq!(tick_at_ms(1000), 60);
        assert_eq!(tick_at_ms(1001), 61);
    }

    #[test]
    fn the_diagnostic_collapses_whitespace_and_escapes_quotes() {
        let dir = tempfile::tempdir().expect("temp dir");
        write_voice(dir.path(), "RAZORC01.OGG", 1000);
        write_text(
            dir.path(),
            "RAZORC01.TXT",
            "  hello \n\t \"world\"  again  ",
        );
        let scene = Cutscene::load(dir.path(), "ORC", "EN").expect("scene loads");
        let line = scene.diagnostic(60, 1000);
        assert!(
            line.contains("tick=60 line=1 speaker=RAZ actor=raziel elapsed=1000"),
            "{line}"
        );
        assert!(line.contains("text=\"hello \\\"world\\\" again\""), "{line}");
    }
}
