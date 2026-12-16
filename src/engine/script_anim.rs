//! Cutscene host animation cues driven by the unit's armed event script.
//!
//! The script sets an animate host (a type-1 placed descriptor), clip index,
//! end frame and play mode. In the original the host is the animation
//! **source**: its keylist plays on the player's (Raziel's) skeleton through
//! PuppetShow, and the player is placed at the marker (`docs/notes/event-binding.md`).
//! See `docs/notes/cutscene-script-animation.md`.

use std::collections::BTreeSet;
use std::path::Path;
use crate::engine::cutscene::{ogg_duration_ms, parse_voice_name};
use crate::engine::script_camera::descriptor_instance_id;
use crate::engine::script_voice::voice_files;
use crate::engine::world::World;
use crate::event_decode::Kind;
use crate::event_script::{self, EventSignal};
use crate::event_vm::{EventAction, ObjId, Value};
use crate::level::{self, ObjectReport};
use crate::voice_table::VoiceTable;

/// How an animate cue plays its clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimMode { Once, Loop }

/// One scheduled animate action: the engine tick it fires and the clip it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnimCue { pub tick: u64, pub clip: usize, pub mode: AnimMode, pub end_frame: i32 }

impl AnimCue {
    /// The exact headless diagnostic line for this cue.
    pub fn line(&self, host: &str) -> String {
        let mode = match self.mode { AnimMode::Once => "once", AnimMode::Loop => "loop" };
        format!("script-anim host={host} tick={} clip={} mode={mode} end_frame={}", self.tick, self.clip, self.end_frame)
    }
}

/// The player's PuppetShow window: the base clip, its blend and the leave tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PuppetShow { pub start_tick: u64, pub end_tick: Option<u64>, pub clip: usize, pub blend_frames: u8 }

/// One timed player placement update from a marker: position (`P 0x4C`) and/or
/// facing (`P 0x4D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceCue { pub tick: u64, pub position: Option<[i16; 3]>, pub yaw: Option<i16> }

/// One timed VMO enable/disable action (`VmObject 0xE` sets bit 2, `0x0D`
/// clears it in the original; the target is a type-7 descriptor name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VmObjectCue { pub tick: u64, pub object: String, pub enabled: bool }

impl VmObjectCue {
    pub fn line(&self) -> String {
        format!("script-vmo object={} tick={} enabled={}", self.object, self.tick, self.enabled)
    }
}

/// One timed Sound action (`0x0D` start, `0x0E` stop, `0x7F` volume,
/// `0x80` pitch) targeting a sound descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundCue { pub tick: u64, pub sound: u16, pub attr: u16, pub value: i32 }

impl SoundCue {
    pub fn action(&self) -> &'static str {
        match self.attr {
            0x0D => "start",
            0x0E => "stop",
            0x7F => "volume",
            0x80 => "pitch",
            _ => "other",
        }
    }

    pub fn line(&self) -> String {
        format!("script-sound sound={} tick={} action={} value={}", self.sound, self.tick, self.action(), self.value)
    }
}

/// The armed script's animate schedule, PuppetShow window and player placement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptAnim {
    pub host: String,
    pub cues: Vec<AnimCue>,
    pub puppet: Option<PuppetShow>,
    pub place: Vec<PlaceCue>,
    pub vmo: Vec<VmObjectCue>,
    pub sounds: Vec<SoundCue>,
}

struct Schedule { host_desc: Option<u16>, cues: Vec<AnimCue>, voices: Vec<i32>, puppet: Option<PuppetShow>, place_pos: Vec<(u64, u16)>, place_rot: Vec<(u64, u16)>, vmo: Vec<(u64, u16, u16)>, sounds: Vec<(u64, u16, u16, i32)> }

/// Walk the VM actions on the shared 60 Hz clock (`script_clock`): timers add
/// `2 * n`, a voice reserves one tick and waits for a previous voice, and
/// animate play attributes emit cues at the scheduled tick.
fn schedule(actions: &[EventAction], blocking: impl FnMut(i32) -> Option<u64>) -> Option<Schedule> {
    let scheduled = crate::engine::script_clock::schedule(actions, blocking)?;
    let (mut host_desc, mut clip, mut end_frame) = (None, None, 0i32);
    let (mut cues, mut voices) = (Vec::new(), Vec::new());
    let (mut puppet_start, mut puppet_end, mut puppet_blend) = (None, None, 0u8);
    let (mut place_pos, mut place_rot) = (Vec::new(), Vec::new());
    let mut vmo = Vec::new();
    let mut sounds = Vec::new();
    for item in &scheduled {
        let action = item.action;
        match action.target.kind {
            Kind::Game => if let (0x76, Some(Value::Number(id))) = (action.attr, &action.value) {
                voices.push(*id);
            },
            Kind::Animate => match (action.attr, &action.value) {
                (0x65, Some(Value::Object(obj))) => if let ObjId::Desc(index) = obj.id { host_desc = Some(index); },
                (0x1E, Some(Value::Number(index))) => clip = usize::try_from(*index).ok(),
                (0x66, Some(Value::Number(frame))) => end_frame = *frame,
                // 0x29 = play once (clamps on the last frame), 0x2A = play looped;
                // 0x6B (commit, mode 0) only holds the section at its start in
                // the original, so it emits no cue.
                (0x29 | 0x2A, _) => if let Some(clip) = clip {
                    let mode = if action.attr == 0x2A { AnimMode::Loop } else { AnimMode::Once };
                    cues.push(AnimCue { tick: item.tick, clip, mode, end_frame });
                },
                _ => {}
            },
            Kind::Sound if matches!(action.attr, 0x0D | 0x0E | 0x7F | 0x80) => {
                if let ObjId::Desc(sound) = action.target.id {
                    let value = match &action.value {
                        Some(Value::Number(number)) => *number,
                        _ => action.inline.first().map_or(0, |word| i32::from(*word)),
                    };
                    sounds.push((item.tick, sound, action.attr, value));
                }
            }
            Kind::VmObject => match (action.attr, action.target.id) {
                (0x0D | 0x0E, ObjId::Desc(index)) => vmo.push((item.tick, index, action.attr)),
                _ => {}
            },
            // Player instance actions: PuppetShow and marker placement.
            Kind::Instance if action.target.id == ObjId::Player => match (action.attr, &action.value) {
                (0x4E, _) => { puppet_start.get_or_insert(item.tick); }
                (0x4F, _) => { puppet_end = Some(item.tick); }
                (0x20, Some(Value::Number(value))) => {
                    puppet_blend = u8::try_from(*value).unwrap_or(0);
                    puppet_start.get_or_insert(item.tick);
                }
                (0x4C, Some(Value::AttrRef { target, .. })) => {
                    if let ObjId::Desc(index) = target.id { place_pos.push((item.tick, index)); }
                }
                (0x4D, Some(Value::AttrRef { target, .. })) => {
                    if let ObjId::Desc(index) = target.id { place_rot.push((item.tick, index)); }
                }
                _ => {}
            },
            _ => {}
        }
    }
    let puppet = puppet_start.map(|start_tick| PuppetShow { start_tick, end_tick: puppet_end, clip: 0, blend_frames: puppet_blend });
    Some(Schedule { host_desc, cues, voices, puppet, place_pos, place_rot, vmo, sounds })
}

/// The name of a type-7 (VmObject) descriptor: entry `+8` holds a C string.
fn vmo_object_name(data: &[u8], signal: &EventSignal, desc: u16) -> Option<String> {
    let table = signal.descriptor_table as usize;
    if table == 0 {
        return None;
    }
    let at = table.checked_add(usize::from(desc).checked_mul(4)?)?;
    let raw = data.get(at..at.checked_add(4)?)?;
    let entry = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    if entry == 0 {
        return None;
    }
    let kind = data.get(entry..entry.checked_add(2)?)?;
    if i16::from_le_bytes([kind[0], kind[1]]) != 7 {
        return None;
    }
    let name = data.get(entry.checked_add(8)?..)?;
    let end = name.iter().position(|&byte| byte == 0).unwrap_or(name.len()).min(32);
    Some(String::from_utf8_lossy(&name[..end]).into_owned())
}

/// The placed name of the descriptor's instance id, when one matches.
fn host_name(data: &[u8], signal: &EventSignal, report: &ObjectReport, desc: u16) -> Option<String> {
    let instance = descriptor_instance_id(data, signal, desc)?;
    let slot = (0..report.objects.len())
        .find(|&slot| level::authored_instance_id(data, report, slot) == Some(instance))?;
    report.objects.get(slot).map(|object| object.name.clone())
}

/// Build the animate cue timeline of `world`'s armed script, or `Ok(None)`
/// when there is no host, no cues or any part fails to resolve.
pub fn load(root: &Path, world: &World, bigfile: &Path, token: &str, lang: &str) -> Result<Option<ScriptAnim>, String> {
    load_selected(root, world, bigfile, token, lang, None)
}

/// Host animation timeline of one specific armed signal (runtime-armed scene).
pub fn load_for_signal(root: &Path, world: &World, bigfile: &Path, token: &str, lang: &str, signal_index: usize) -> Result<Option<ScriptAnim>, String> {
    load_selected(root, world, bigfile, token, lang, Some(signal_index))
}

fn load_selected(root: &Path, world: &World, bigfile: &Path, token: &str, lang: &str, selected: Option<usize>) -> Result<Option<ScriptAnim>, String> {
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
    let mut voice_info = None;
    let Some(schedule) = schedule(&actions, |id| -> Option<u64> {
        if voice_info.is_none() {
            let table = VoiceTable::from_dll(&root.join("sr1.dll")).ok()?;
            let files = voice_files(&root.join("TRACKS").join(lang)).ok()?;
            voice_info = Some((table, files));
        }
        let (table, files) = voice_info.as_ref()?;
        let name = table.name(i64::from(id))?;
        let path = files.get(&name.to_ascii_lowercase())?;
        let bytes = std::fs::read(path).ok()?;
        let duration_ms = ogg_duration_ms(&bytes)?;
        Some((duration_ms.saturating_mul(60) + 999) / 1000)
    }) else { return Ok(None); };
    if !schedule.voices.is_empty() && !token.is_empty() {
        let Some((table, _)) = voice_info.as_ref() else { return Ok(None); };
        let mut scenes = BTreeSet::new();
        for &id in &schedule.voices {
            let Some(name) = table.name(i64::from(id)) else { continue; };
            let upper = name.to_ascii_uppercase();
            if let Some((_, scene, _)) = parse_voice_name(&upper) { scenes.insert(scene.to_ascii_uppercase()); }
        }
        if !scenes.contains(&token.to_ascii_uppercase()) { return Ok(None); }
    }
    if schedule.cues.is_empty() { return Ok(None); }
    let Some(host_desc) = schedule.host_desc else { return Ok(None); };
    let Ok((_, report, _, _, _)) = level::unit_world(&bytes) else { return Ok(None); };
    let Some(host) = host_name(data, signal, &report, host_desc) else { return Ok(None); };
    let descriptor_slot = |desc: u16| -> Option<usize> {
        let instance = descriptor_instance_id(data, signal, desc)?;
        (0..report.objects.len()).find(|&slot| level::authored_instance_id(data, &report, slot) == Some(instance))
    };
    let mut place: Vec<PlaceCue> = Vec::new();
    for &(tick, desc) in &schedule.place_pos {
        if let Some(slot) = descriptor_slot(desc)
            && let Some(object) = report.objects.get(slot)
        {
            place.push(PlaceCue { tick, position: Some(object.position), yaw: None });
        }
    }
    for &(tick, desc) in &schedule.place_rot {
        if let Some(slot) = descriptor_slot(desc)
            && let Some(object) = report.objects.get(slot)
        {
            place.push(PlaceCue { tick, position: None, yaw: Some(object.rotation[2]) });
        }
    }
    place.sort_by_key(|cue| cue.tick);
    let vmo = schedule
        .vmo
        .iter()
        .map(|&(tick, desc, attr)| VmObjectCue {
            tick,
            object: vmo_object_name(data, signal, desc).unwrap_or_else(|| format!("desc{desc}")),
            enabled: attr == 0x0E,
        })
        .collect();
    let sounds = schedule
        .sounds
        .iter()
        .map(|&(tick, sound, attr, value)| SoundCue { tick, sound, attr, value })
        .collect();
    Ok(Some(ScriptAnim { host, cues: schedule.cues, puppet: schedule.puppet, place, vmo, sounds }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_vm::ObjRef;
    use crate::level::ObjectRecord;

    fn action(kind: Kind, attr: u16, inline: &[i16], value: Option<Value>) -> EventAction {
        EventAction { tick: 0, target: ObjRef { kind, id: ObjId::None }, attr, inline: inline.to_vec(), value }
    }

    #[test]
    fn vm_object_actions_resolve_type_seven_names_and_states() {
        let action = |attr| EventAction {
            tick: 0,
            target: ObjRef { kind: Kind::VmObject, id: ObjId::Desc(11) },
            attr,
            inline: Vec::new(),
            value: None,
        };
        let plan = schedule(&[action(0x0D), action(0x0E)], |_| None).expect("schedule");
        assert_eq!(plan.vmo, vec![(0, 11, 0x0D), (0, 11, 0x0E)]);
        let mut data = vec![0u8; 0x100];
        let table = 0x20usize;
        data[table..table + 4].copy_from_slice(&0x40u32.to_le_bytes());
        data[0x40..0x42].copy_from_slice(&7i16.to_le_bytes());
        data[0x48..0x52].copy_from_slice(b"vmoface05\0");
        let signal = EventSignal {
            signal_offset: 0, control: -1, id: 0, current_stream: 1,
            descriptor_table: table as u32, conditions: Vec::new(), actions: Vec::new(),
        };
        assert_eq!(vmo_object_name(&data, &signal, 0).as_deref(), Some("vmoface05"));
        let cue = VmObjectCue { tick: 1038, object: "vmoface05".to_string(), enabled: false };
        assert_eq!(cue.line(), "script-vmo object=vmoface05 tick=1038 enabled=false");
    }

    #[test]
    fn sound_actions_become_timeline_cues() {
        let sound = EventAction {
            tick: 0,
            target: ObjRef { kind: Kind::Sound, id: ObjId::Desc(2) },
            attr: 0x0D,
            inline: Vec::new(),
            value: None,
        };
        let volume = EventAction { attr: 0x7F, value: Some(Value::Number(80)), ..sound.clone() };
        let plan = schedule(&[sound, volume], |_| None).expect("schedule");
        assert_eq!(plan.sounds, vec![(0, 2, 0x0D, 0), (0, 2, 0x7F, 80)]);
        assert_eq!(
            SoundCue { tick: 0, sound: 2, attr: 0x0D, value: 0 }.line(),
            "script-sound sound=2 tick=0 action=start value=0"
        );
    }

    #[test]
    fn cues_follow_timers_voices_and_play_attributes() {
        let host = Value::Object(ObjRef { kind: Kind::Instance, id: ObjId::Desc(3) });
        let number = |n| Some(Value::Number(n));
        let actions = vec![
            action(Kind::Game, 0x31, &[90], None),
            action(Kind::Animate, 0x65, &[], Some(host)),
            action(Kind::Animate, 0x1E, &[], number(2)),
            action(Kind::Animate, 0x66, &[], number(12)),
            action(Kind::Animate, 0x28, &[], number(0)),
            action(Kind::Animate, 0x29, &[], None),
            action(Kind::Game, 0x76, &[], number(284)),
            action(Kind::Animate, 0x1E, &[], number(3)),
            action(Kind::Animate, 0x29, &[], None),
            action(Kind::Animate, 0x1E, &[], number(12)),
            action(Kind::Animate, 0x2A, &[], None),
            action(Kind::Animate, 0x1E, &[], number(0)),
            action(Kind::Animate, 0x6B, &[], None),
            action(Kind::Camera, 0x10, &[], number(5)),
            action(Kind::Animate, 0x1E, &[], number(-1)),
            action(Kind::Animate, 0x29, &[], None),
        ];
        let plan = schedule(&actions, |id| (id == 284).then_some(100)).expect("schedule");
        assert_eq!(plan.host_desc, Some(3));
        assert_eq!(plan.voices, vec![284]);
        let once = AnimMode::Once;
        assert_eq!(plan.cues, vec![
            AnimCue { tick: 180, clip: 2, mode: once, end_frame: 12 },
            AnimCue { tick: 181, clip: 3, mode: once, end_frame: 12 },
            AnimCue { tick: 181, clip: 12, mode: AnimMode::Loop, end_frame: 12 },
        ]);
        let voice = [action(Kind::Game, 0x76, &[], number(1))];
        assert!(schedule(&voice, |_| None).is_none(), "an unresolved voice fails");
    }

    #[test]
    fn a_cue_prints_the_exact_diagnostic_line() {
        let cue = AnimCue { tick: 180, clip: 2, mode: AnimMode::Once, end_frame: 12 };
        assert_eq!(cue.line("undhost"), "script-anim host=undhost tick=180 clip=2 mode=once end_frame=12");
        let looped = AnimCue { mode: AnimMode::Loop, ..cue };
        assert_eq!(looped.line("undhost"), "script-anim host=undhost tick=180 clip=2 mode=loop end_frame=12");
    }

    #[test]
    fn the_host_descriptor_resolves_to_the_placed_object_name() {
        let mut data = vec![0u8; 0x400];
        let table = 0x20usize;
        data[table..table + 4].copy_from_slice(&0x100u32.to_le_bytes());
        data[0x100..0x102].copy_from_slice(&1i16.to_le_bytes());
        data[0x108..0x10C].copy_from_slice(&65u32.to_le_bytes());
        let array = 0x200usize;
        data[array + 0x4C + 0x14..array + 0x4C + 0x18].copy_from_slice(&65u32.to_le_bytes());
        let signal = EventSignal {
            signal_offset: 0, control: -1, id: 0, current_stream: 1,
            descriptor_table: table as u32, conditions: Vec::new(), actions: Vec::new(),
        };
        let report = ObjectReport {
            room_offset: 0, count: 1, array_offset: array as u32,
            objects: vec![
                ObjectRecord { name: "other".to_string(), ..ObjectRecord::default() },
                ObjectRecord { name: "undhost".to_string(), ..ObjectRecord::default() },
            ],
            unit_id: None,
        };
        assert_eq!(host_name(&data, &signal, &report, 0).as_deref(), Some("undhost"));
        assert_eq!(host_name(&data, &signal, &report, 1), None);
    }
}
