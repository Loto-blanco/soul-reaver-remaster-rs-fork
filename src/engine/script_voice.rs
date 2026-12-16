//! Cutscene dialogue timeline driven by the unit's armed event script:
//! voice ids resolve through the runtime voice table and timers/durations pace
//! the lines. See `docs/notes/cutscene-script-voice.md`.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use crate::engine::cutscene::{Cutscene, CutsceneError, CutsceneLine, ogg_duration_ms, parse_cues, parse_voice_name};
use crate::engine::world::World;
use crate::event_decode::Kind;
use crate::event_script;
use crate::event_vm::Value;
use crate::level;
use crate::voice_table::VoiceTable;
pub(crate) fn voice_files(voice_dir: &Path) -> Result<BTreeMap<String, PathBuf>, CutsceneError> {
    let entries = std::fs::read_dir(voice_dir).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound { CutsceneError::MissingVoiceDir(voice_dir.to_path_buf()) }
        else { CutsceneError::ReadVoiceDir { path: voice_dir.to_path_buf(), reason: error.to_string() } }
    })?;
    let mut files = BTreeMap::new();
    for entry in entries {
        let entry = entry.map_err(|error| CutsceneError::ReadVoiceDir { path: voice_dir.to_path_buf(), reason: error.to_string() })?;
        if !entry.file_type().map(|kind| kind.is_file()).unwrap_or(false) { continue; }
        let filename = entry.file_name().to_string_lossy().into_owned();
        if !filename.to_ascii_lowercase().ends_with(".ogg") { continue; }
        let stem = filename.get(..filename.len() - 4).unwrap_or(&filename);
        files.entry(stem.to_ascii_lowercase()).or_insert_with(|| entry.path());
    }
    Ok(files)
}
/// Build the timeline of `world`'s armed script voices, or `Ok(None)` when the
/// unit has no armed script with voice actions (callers fall back to the token
/// timeline).
pub fn load(
    root: &Path,
    world: &World,
    bigfile: &Path,
    token: &str,
    lang: &str,
) -> Result<Option<Cutscene>, CutsceneError> {
    load_selected(root, world, bigfile, token, lang, None)
}

/// Voice timeline of one specific armed signal (runtime-armed cutscene).
pub fn load_for_signal(
    root: &Path,
    world: &World,
    bigfile: &Path,
    token: &str,
    lang: &str,
    signal_index: usize,
) -> Result<Option<Cutscene>, CutsceneError> {
    load_selected(root, world, bigfile, token, lang, Some(signal_index))
}

fn load_selected(
    root: &Path,
    world: &World,
    bigfile: &Path,
    token: &str,
    lang: &str,
    selected: Option<usize>,
) -> Result<Option<Cutscene>, CutsceneError> {
    let Ok(bytes) = world.level.source.bytes(bigfile) else { return Ok(None); };
    let Ok(unit) = level::parse_pcm_bytes(&bytes) else { return Ok(None); };
    let data = &bytes[unit.structure.data_base..];
    let Ok(script) = event_script::parse(data) else { return Ok(None); };
    let signal = match selected {
        Some(index) => script.signals.get(index),
        None => crate::event_arm::armed_action(data, &script).map(|(signal, _)| signal),
    };
    let Some(signal) = signal else { return Ok(None); };
    let Some(actions) = crate::event_arm::armed_actions(data, signal) else { return Ok(None); };
    let has_voice = actions.iter().any(|action| {
        action.target.kind == Kind::Game && action.attr == 0x76 && matches!(action.value, Some(Value::Number(_)))
    });
    if !has_voice { return Ok(None); }
    let table = VoiceTable::from_dll(&root.join("sr1.dll")).map_err(|error| CutsceneError::Script(format!("cannot load voice table: {error}")))?;
    let files = voice_files(&root.join("TRACKS").join(lang))?;
    let text_dir = root.join("TEXT").join(lang);
    let (mut lines, mut starts) = (Vec::new(), Vec::new());
    let (mut clock_ticks, mut voice_end, mut position) = (0u64, 0u64, 0usize);
    let mut scenes = BTreeSet::new();
    for action in &actions {
        if action.target.kind != Kind::Game { continue; }
        match (action.attr, &action.value) {
            (0x31, _) => if let Some(&delay) = action.inline.first() && delay >= 0 {
                clock_ticks = clock_ticks.saturating_add(2 * delay as u64);
            },
            (0x76, Some(Value::Number(id))) => {
                // A voice statement blocks one tick to confirm playback starts;
                // it only waits when an earlier line is still playing.
                let start_ticks = clock_ticks.max(voice_end);
                let id = *id;
                let name = table.name(i64::from(id)).ok_or_else(|| CutsceneError::Script(format!(
                    "voice id {id} is out of range (table has {} entries)", table.len()
                )))?;
                let Some(path) = files.get(&name.to_ascii_lowercase()) else {
                    return Err(CutsceneError::ReadVoice { file: format!("{}.OGG", name.to_ascii_uppercase()), reason: format!("not found in TRACKS/{lang}") });
                };
                let filename = path.file_name().map_or_else(|| format!("{}.OGG", name.to_ascii_uppercase()), |name| name.to_string_lossy().into_owned());
                let bytes = std::fs::read(path).map_err(|error| CutsceneError::ReadVoice { file: filename.clone(), reason: error.to_string() })?;
                let duration_ms = ogg_duration_ms(&bytes).ok_or_else(|| CutsceneError::NotOgg(filename.clone()))?;
                let base = filename.get(..filename.len().saturating_sub(4)).unwrap_or(&filename);
                let subtitle = std::fs::read(text_dir.join(format!("{base}.TXT")))
                    .map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
                let upper = base.to_ascii_uppercase();
                let parsed = parse_voice_name(&upper);
                if let Some((_, scene, _)) = &parsed { scenes.insert(scene.to_ascii_uppercase()); }
                let (speaker, line) = match parsed {
                    Some((speaker, _, line)) => (speaker.to_string(), line),
                    None => (String::new(), u16::try_from(position + 1).unwrap_or(u16::MAX)),
                };
                starts.push(start_ticks * 1000 / 60);
                lines.push(CutsceneLine { line, speaker, voice: filename, path: path.clone(), duration_ms, cues: parse_cues(&subtitle), subtitle });
                let duration_ticks = (duration_ms.saturating_mul(60) + 999) / 1000;
                voice_end = start_ticks.saturating_add(duration_ticks);
                clock_ticks = start_ticks.saturating_add(1);
                position += 1;
            }
            _ => {}
        }
    }
    if !token.is_empty() && !scenes.contains(&token.to_ascii_uppercase()) { return Ok(None); }
    Cutscene::from_parts(token, lang, lines, starts).map(Some).ok_or_else(|| CutsceneError::Script("invalid script timeline".to_string()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::cinematic_header::{MAGIC, MAGIC_OFFSET, NAME_POINTER_OFFSET};
    use crate::event_script::{ACTION_TABLE_OFFSET, CONDITION_TABLE_OFFSET, CONTROL_OFFSET, CURRENT_STREAM_OFFSET, DESCRIPTOR_TABLE_OFFSET, SIGNAL_ARRAY_OFFSET, STREAM_COUNT_OFFSET};
    use crate::level::ObjectReport;
    use crate::level_edit::UnitSource;
    fn put_u32(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at + 4].copy_from_slice(&value.to_le_bytes()); }
    fn timer(n: i16) -> [i16; 5] { [0x1C, 2, 0x31, n, 5] }
    fn voice(id: i16) -> [i16; 7] { [0x1C, 2, 0x76, 0x0C, id, 3, 5] }
    fn pcm(words: &[i16]) -> Vec<u8> {
        let (records, name_at, base) = (2u32, 0x100usize, crate::level::data_base(2));
        let mut data = vec![0u8; 0x400];
        for (at, value) in [
            (SIGNAL_ARRAY_OFFSET, 0x200), (0x200, 1), (0x204, 0x220),
            (0x220 + DESCRIPTOR_TABLE_OFFSET, 0x2A0), (0x220 + CONDITION_TABLE_OFFSET, 0x240),
            (0x220 + ACTION_TABLE_OFFSET, 0x250), (0x250, 0x260), (0x260, words.len() as u32), (0x264, 0x300),
        ] { put_u32(&mut data, at, value); }
        data[0x220 + CONTROL_OFFSET..0x222 + CONTROL_OFFSET].copy_from_slice(&(-1i16).to_le_bytes());
        data[0x220 + STREAM_COUNT_OFFSET] = 1;
        data[0x220 + CURRENT_STREAM_OFFSET] = 1;
        for (index, word) in words.iter().enumerate() {
            data[0x300 + index * 2..0x302 + index * 2].copy_from_slice(&word.to_le_bytes());
        }
        let mut bytes = vec![0u8; base + data.len()];
        bytes[base..base + data.len()].copy_from_slice(&data);
        for (at, value) in [(0, records), (4, 0), (8, 4), (base + MAGIC_OFFSET, MAGIC), (base + NAME_POINTER_OFFSET, name_at as u32)] {
            put_u32(&mut bytes, at, value);
        }
        bytes[base + name_at..base + name_at + 5].copy_from_slice(b"test1");
        bytes
    }
    fn pe(names: &[&str]) -> Vec<u8> {
        let (base, raw, rva, size) = (0x1_8000_0000u64, 0x200usize, 0x1000u64, 0x400usize);
        let mut bytes = vec![0u8; raw + size];
        bytes[0..2].copy_from_slice(b"MZ");
        put_u32(&mut bytes, 0x3C, 0x40);
        bytes[0x40..0x44].copy_from_slice(b"PE\0\0");
        bytes[0x46..0x48].copy_from_slice(&1u16.to_le_bytes());
        bytes[0x54..0x56].copy_from_slice(&240u16.to_le_bytes());
        bytes[0x58..0x5A].copy_from_slice(&0x20Bu16.to_le_bytes());
        bytes[0x70..0x78].copy_from_slice(&base.to_le_bytes());
        let table = 0x40 + 24 + 0xF0;
        for (offset, value) in [(8, size as u32), (12, rva as u32), (16, size as u32), (20, raw as u32)] {
            put_u32(&mut bytes, table + offset, value);
        }
        for (index, name) in names.iter().enumerate() {
            let name_rva = 0x1100u64 + index as u64 * 0x20;
            let cell = raw + (name_rva as usize - rva as usize);
            bytes[cell..cell + name.len()].copy_from_slice(name.as_bytes());
            bytes[raw + index * 8..raw + index * 8 + 8].copy_from_slice(&(base + name_rva).to_le_bytes());
        }
        bytes
    }
    fn ogg(samples: u64) -> Vec<u8> {
        let mut packet = b"\x01vorbis".to_vec();
        packet.extend_from_slice(&[0, 0, 0, 0, 1]);
        packet.extend_from_slice(&1000u32.to_le_bytes());
        packet.extend_from_slice(&[0u8; 12]);
        let mut page = b"OggS".to_vec();
        page.extend_from_slice(&[0, 0]);
        page.extend_from_slice(&samples.to_le_bytes());
        page.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        page.push(packet.len() as u8);
        page.extend_from_slice(&packet);
        page
    }
    fn world(pcm_path: &Path) -> World {
        let report = ObjectReport { room_offset: 0, count: 0, array_offset: 0, objects: Vec::new(), unit_id: None };
        let mut world = World::from_report("test1".to_string(), 0, &report);
        world.level.source = UnitSource { file: Some(pcm_path.to_path_buf()), entry: 0, shipped: "test1".to_string(), edits: Vec::new() };
        world
    }
    #[test]
    fn script_voice_timeline_uses_voice_ids_timers_and_concurrent_voices() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("sr1.dll"), pe(&["Razorc34", "Eldorc31"])).expect("dll");
        let tracks = dir.path().join("TRACKS").join("EN");
        let text = dir.path().join("TEXT").join("EN");
        std::fs::create_dir_all(&tracks).expect("tracks"); std::fs::create_dir_all(&text).expect("text");
        for (name, samples) in [("RAZORC34.OGG", 1500), ("ELDORC31.OGG", 2500)] {
            std::fs::write(tracks.join(name), ogg(samples)).expect("voice");
        }
        std::fs::write(text.join("RAZORC34.TXT"), "[0:00:000] First.\n[0:00:500] Second.\n").expect("text");
        let mut script: Vec<i16> = [&timer(90)[..], &voice(0), &timer(100), &voice(1)].concat(); script.push(7);
        let pcm_path = dir.path().join("test1.pcm");
        std::fs::write(&pcm_path, pcm(&script)).expect("pcm");
        let world = world(&pcm_path);
        let scene = load(dir.path(), &world, Path::new("unused.dat"), "ORC", "EN").expect("no error").expect("script timeline");
        assert_eq!((scene.token.as_str(), scene.line_count()), ("ORC", 2));
        assert_eq!((scene.lines[0].speaker.as_str(), scene.lines[0].line), ("RAZ", 34));
        assert_eq!((scene.lines[0].voice.as_str(), scene.lines[0].duration_ms), ("RAZORC34.OGG", 1500));
        assert_eq!(scene.lines[0].cues.len(), 2);
        assert_eq!((scene.lines[1].speaker.as_str(), scene.lines[1].line, scene.lines[1].duration_ms), ("ELD", 31, 2500));
        assert_eq!(scene.line_start_ms(0), Some(3000));
        assert_eq!(scene.line_start_ms(1), Some(6350));
        assert_eq!(scene.total_ms(), 8850);
        assert_eq!(scene.started_line_index_at(2999), None);
        assert_eq!(scene.started_line_index_at(3000), Some(0));
        assert_eq!(scene.started_line_index_at(6349), Some(0));
        assert_eq!(scene.started_line_index_at(6350), Some(1));
        assert_eq!(scene.active_text(3000), "First.");
        assert_eq!(scene.active_text(3500), "Second.");
    }

    #[test]
    fn a_script_without_voices_falls_back() {
        let dir = tempfile::tempdir().expect("temp dir");
        let pcm_path = dir.path().join("test1.pcm");
        let mut script: Vec<i16> = timer(10).to_vec();
        script.push(7);
        std::fs::write(&pcm_path, pcm(&script)).expect("pcm");
        let world = world(&pcm_path);
        assert!(load(dir.path(), &world, Path::new("unused.dat"), "ORC", "EN").expect("no error").is_none());
        std::fs::write(&pcm_path, b"not a unit").expect("pcm");
        assert!(load(dir.path(), &world, Path::new("unused.dat"), "ORC", "EN").expect("no error").is_none());
    }

    #[test]
    fn the_script_timeline_gate_requires_a_matching_scene_token() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("sr1.dll"), pe(&["Razorc34", "Eldhnt10"])).expect("dll");
        let tracks = dir.path().join("TRACKS").join("EN");
        std::fs::create_dir_all(&tracks).expect("tracks");
        for name in ["RAZORC34.OGG", "ELDHNT10.OGG"] { std::fs::write(tracks.join(name), ogg(500)).expect("voice"); }
        let (pcm_path, mut script) = (dir.path().join("test1.pcm"), voice(1).to_vec());
        script.push(7);
        std::fs::write(&pcm_path, pcm(&script)).expect("pcm");
        let world = world(&pcm_path);
        assert!(load(dir.path(), &world, Path::new("unused.dat"), "UND", "EN").expect("no error").is_none(), "ELDHNT10 is HNT, not UND");
        let matched = load(dir.path(), &world, Path::new("unused.dat"), "HNT", "EN").expect("no error").expect("matching scene");
        assert_eq!((matched.line_count(), matched.lines[0].speaker.as_str(), matched.lines[0].line), (1, "ELD", 10));
        assert_eq!(matched.total_ms(), 500);
    }

    #[test]
    fn missing_voice_table_or_file_is_a_typed_failure() {
        let dir = tempfile::tempdir().expect("temp dir");
        let pcm_path = dir.path().join("test1.pcm");
        let mut script: Vec<i16> = voice(0).to_vec();
        script.push(7);
        std::fs::write(&pcm_path, pcm(&script)).expect("pcm");
        let world = world(&pcm_path);
        let error = load(dir.path(), &world, Path::new("unused.dat"), "ORC", "EN").expect_err("no voice table");
        assert!(matches!(error, CutsceneError::Script(_)) && error.to_string().starts_with("script timeline:"));
        std::fs::write(dir.path().join("sr1.dll"), pe(&["Razorc34", "Eldorc31"])).expect("dll");
        std::fs::create_dir_all(dir.path().join("TRACKS").join("EN")).expect("tracks");
        let error = load(dir.path(), &world, Path::new("unused.dat"), "ORC", "EN").expect_err("voice file missing");
        assert!(matches!(error, CutsceneError::ReadVoice { .. }));
        std::fs::write(dir.path().join("TRACKS").join("EN").join("RAZORC34.OGG"), b"not ogg").expect("voice");
        let error = load(dir.path(), &world, Path::new("unused.dat"), "ORC", "EN").expect_err("not ogg");
        assert!(matches!(error, CutsceneError::NotOgg(_)));
    }
}
