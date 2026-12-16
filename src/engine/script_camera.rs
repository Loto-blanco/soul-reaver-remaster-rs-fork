//! Cutscene camera driven by the unit's armed event script (mode 5).
//!
//! The script sets `focus1` and `focus2` to type-1 descriptor objects, then
//! `mode 5`. In mode 5 the `focus1` spline is the eye path and the `focus2`
//! spline is the look-at target. Each descriptor instance id resolves to a
//! placed record's `+0x14` dword ([`level::authored_instance_id`]), which is a
//! `campath` in the same unit. See `docs/notes/cutscene-script-camera.md`.

use std::path::Path;

use crate::campath::Campath;
use crate::engine::world::World;
use crate::event_decode::Kind;
use crate::event_script::{self, EventSignal};
use crate::event_vm::{ObjId, Value};
use crate::level;

/// One mode-5 camera shot: its eye/look splines and the tick its mode-5 event
/// ran. Every mode-5 event in the script starts a new shot (a cut).
#[derive(Debug, Clone)]
pub struct CameraShot {
    pub start_tick: u64,
    eye: Campath,
    look: Campath,
    eye_fallback: [f32; 3],
    look_fallback: [f32; 3],
    pub focus1: u16,
    pub focus2: u16,
}

/// One roll action: a direct set (0x68) or a slew to `degrees` over
/// `duration` ticks (0x69, the inline argument).
#[derive(Debug, Clone, Copy)]
struct RollCue {
    tick: u64,
    degrees: f32,
    duration: Option<u32>,
}

/// One tilt action (0x09 direct, 0x46 negated mod 360) in degrees.
#[derive(Debug, Clone, Copy)]
struct TiltCue {
    tick: u64,
    degrees: f32,
}

fn shortest_degrees(delta: f32) -> f32 {
    let mut delta = delta % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    delta
}

/// The cutscene script camera: the sequence of mode-5 shots of the script.
pub struct ScriptCamera {
    shots: Vec<CameraShot>,
    pub start_tick: u64,
    pub freeze_tick: Option<u64>,
    rolls: Vec<RollCue>,
    tilts: Vec<TiltCue>,
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    data.get(at..at.checked_add(2)?).map(|s| i16::from_le_bytes([s[0], s[1]]))
}

/// The instance id of a type-1 descriptor: table entry, type word must be 1,
/// and the id is the `u32` at entry `+8`. Every access is bounds-checked.
pub(crate) fn descriptor_instance_id(data: &[u8], signal: &EventSignal, desc_index: u16) -> Option<u32> {
    let table = signal.descriptor_table as usize;
    if table == 0 {
        return None;
    }
    let entry_at = table.checked_add(usize::from(desc_index).checked_mul(4)?)?;
    let entry = u32_at(data, entry_at)?;
    if entry == 0 {
        return None;
    }
    let at = entry as usize;
    if i16_at(data, at)? != 1 {
        return None;
    }
    u32_at(data, at.checked_add(8)?)
}

/// Load the mode-5 script camera of `world`, or `Ok(None)` when the unit has
/// no armed script camera (callers fall back to the existing camera).
pub fn load(world: &World, bigfile: &Path, lang: &str) -> Result<Option<ScriptCamera>, String> {
    load_selected(world, bigfile, lang, None)
}

/// Camera of one specific armed signal (runtime-armed cutscene).
pub fn load_for_signal(world: &World, bigfile: &Path, lang: &str, signal_index: usize) -> Result<Option<ScriptCamera>, String> {
    load_selected(world, bigfile, lang, Some(signal_index))
}

fn load_selected(world: &World, bigfile: &Path, lang: &str, selected: Option<usize>) -> Result<Option<ScriptCamera>, String> {
    let bytes = world.level.source.bytes(bigfile).map_err(|e| e.to_string())?;
    let unit = level::parse_pcm_bytes(&bytes).map_err(|e| e.to_string())?;
    let data = &bytes[unit.structure.data_base..];
    let report = level::unit_world(&bytes).map_err(|e| e.to_string())?.1;
    let script = match event_script::parse(data) {
        Ok(script) => script,
        Err(_) => return Ok(None),
    };
    let signal = match selected {
        Some(index) => script.signals.get(index),
        None => crate::event_arm::armed_action(data, &script).map(|(signal, _)| signal),
    };
    let Some(signal) = signal else {
        return Ok(None);
    };
    let Some(actions) = crate::event_arm::armed_actions(data, signal) else {
        return Ok(None);
    };
    let root = bigfile.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let mut voice_info: Option<(crate::voice_table::VoiceTable, std::collections::BTreeMap<String, std::path::PathBuf>)> = None;
    let mut voice_ticks = |id: i32| -> Option<u64> {
        if voice_info.is_none() {
            let table = crate::voice_table::VoiceTable::from_dll(&root.join("sr1.dll")).ok()?;
            let files = crate::engine::script_voice::voice_files(&root.join("TRACKS").join(lang)).ok()?;
            voice_info = Some((table, files));
        }
        let (table, files) = voice_info.as_ref()?;
        let name = table.name(i64::from(id))?;
        let path = files.get(&name.to_ascii_lowercase())?;
        let bytes = std::fs::read(path).ok()?;
        let ms = crate::engine::cutscene::ogg_duration_ms(&bytes)?;
        Some((ms.saturating_mul(60) + 999) / 1000)
    };
    let Some(scheduled) = crate::engine::script_clock::schedule(&actions, &mut voice_ticks)
        .or_else(|| crate::engine::script_clock::schedule(&actions, |_| Some(0)))
    else {
        return Ok(None);
    };
    let (mut focus1, mut focus2): (Option<u16>, Option<u16>) = (None, None);
    let mut definitions: Vec<(u64, u16, u16)> = Vec::new();
    let mut freeze: Option<u64> = None;
    let mut rolls: Vec<RollCue> = Vec::new();
    let mut tilts: Vec<TiltCue> = Vec::new();
    for item in &scheduled {
        let action = item.action;
        let tick = item.tick;
        if action.target.kind != Kind::Camera {
            continue;
        }
        match (action.attr, &action.value) {
            (0x44, Some(Value::Object(obj))) => if let ObjId::Desc(index) = obj.id { focus1 = Some(index); },
            (0x45, Some(Value::Object(obj))) => if let ObjId::Desc(index) = obj.id { focus2 = Some(index); },
            // 0x68 sets the roll directly; 0x69 slews to the value angle over
            // the inline duration in ticks (original _CAMERA_Adjust_roll).
            (0x68, Some(Value::Number(angle))) => rolls.push(RollCue { tick, degrees: *angle as f32, duration: None }),
            (0x69, Some(Value::Number(angle))) => {
                let duration = action.inline.first().copied().filter(|&n| n > 0).map(|n| n as u32);
                rolls.push(RollCue { tick, degrees: *angle as f32, duration });
            }
            // 0x09 sets tilt directly; 0x46 negates modulo 360. Tilt is read by
            // the follow camera, not by the mode-5 eye/look splines.
            (0x09, Some(Value::Number(angle))) => tilts.push(TiltCue { tick, degrees: *angle as f32 }),
            (0x46, Some(Value::Number(angle))) => tilts.push(TiltCue { tick, degrees: (-(*angle as f32)).rem_euclid(360.0) }),
            // Every mode-5 event starts a shot from its own pair of splines.
            (0x10, Some(Value::Number(5))) if freeze.is_none() => if let (Some(f1), Some(f2)) = (focus1, focus2) {
                definitions.push((tick, f1, f2));
            },
            (0x10, Some(Value::Number(_))) if !definitions.is_empty() => {
                freeze.get_or_insert(tick);
            }
            (0x48, _) if !definitions.is_empty() => {
                freeze.get_or_insert(tick);
            }
            _ => {}
        }
    }
    let resolve = |desc: u16| -> Option<(Campath, [f32; 3])> {
        let instance = descriptor_instance_id(data, signal, desc)?;
        let slot = (0..report.objects.len())
            .find(|&slot| level::authored_instance_id(data, &report, slot) == Some(instance))?;
        let placement = world.campaths.iter().find(|placement| placement.index == slot)?;
        let campath = Campath::parse(data, placement.spline_offset).ok()?;
        Some((campath, placement.position.map(f32::from)))
    };
    let mut shots = Vec::with_capacity(definitions.len());
    for (start_tick, focus1, focus2) in definitions {
        let Some((eye, eye_fallback)) = resolve(focus1) else {
            return Ok(None);
        };
        let Some((look, look_fallback)) = resolve(focus2) else {
            return Ok(None);
        };
        shots.push(CameraShot { start_tick, eye, look, eye_fallback, look_fallback, focus1, focus2 });
    }
    let Some(first) = shots.first() else {
        return Ok(None);
    };
    let start_tick = first.start_tick;
    Ok(Some(ScriptCamera { shots, start_tick, freeze_tick: freeze, rolls, tilts }))
}

impl ScriptCamera {
    /// The tick fed to the splines: clamped at the restore / mode change.
    pub fn active_tick(&self, tick: u64) -> u64 {
        match self.freeze_tick {
            Some(freeze) => tick.min(freeze),
            None => tick,
        }
    }

    /// `true` once the script has set mode 5 and before its restore / mode
    /// change hands the view back to the gameplay camera.
    pub fn active(&self, tick: u64) -> bool {
        tick >= self.start_tick && self.freeze_tick.is_none_or(|freeze| tick < freeze)
    }

    /// The roll angle in degrees in effect at `tick` (0 before any roll).
    /// A 0x69 action slews linearly from the current angle to its value over
    /// its inline duration in ticks; a 0x68 action snaps directly.
    pub fn roll(&self, tick: u64) -> f32 {
        let active = self.active_tick(tick);
        let (mut current, mut target, mut slew) = (0.0f32, 0.0f32, 0.0f32);
        let mut next = 0usize;
        for now in 0..=active {
            while let Some(cue) = self.rolls.get(next) {
                if cue.tick > now {
                    break;
                }
                next += 1;
                match cue.duration {
                    None => {
                        current = cue.degrees;
                        target = current;
                        slew = 0.0;
                    }
                    Some(duration) => {
                        target = cue.degrees;
                        slew = shortest_degrees(target - current) / duration as f32;
                        if slew == 0.0 {
                            current = target;
                        }
                    }
                }
            }
            if slew != 0.0 {
                let delta = shortest_degrees(target - current);
                if delta == 0.0 || delta.abs() <= slew.abs() {
                    current = target;
                    slew = 0.0;
                } else if delta.signum() == slew.signum() {
                    current += slew;
                } else {
                    current = target;
                    slew = 0.0;
                }
            }
        }
        current
    }

    /// The tilt angle in degrees in effect at `tick` (0 before any tilt).
    pub fn tilt(&self, tick: u64) -> f32 {
        let active = self.active_tick(tick);
        let mut degrees = 0.0;
        for cue in &self.tilts {
            if cue.tick > active {
                break;
            }
            degrees = cue.degrees;
        }
        degrees
    }

    /// The shot active at `tick`: the last mode-5 event that has started.
    fn shot_at(&self, tick: u64) -> &CameraShot {
        let active = self.active_tick(tick);
        let mut index = 0;
        for (candidate, shot) in self.shots.iter().enumerate() {
            if shot.start_tick <= active { index = candidate; } else { break; }
        }
        &self.shots[index]
    }

    /// The authored spline frame of the active shot at `tick`: two engine ticks
    /// per frame since that shot's mode-5 event.
    pub fn frame_at(&self, tick: u64) -> u32 {
        let shot = self.shot_at(tick);
        let local = self.active_tick(tick).saturating_sub(shot.start_tick);
        u32::try_from(local / 2).unwrap_or(u32::MAX)
    }

    pub fn eye(&self, tick: u64) -> [f32; 3] {
        let shot = self.shot_at(tick);
        shot.eye.position_at(self.frame_at(tick)).unwrap_or(shot.eye_fallback)
    }

    /// The look-at point of the active shot through the original's mode-5
    /// look-focus filter: the shot's first tick snaps to its look spline's
    /// first sample, then each 60 Hz tick moves 1/8 of the remaining distance
    /// toward the sample (`(T-L)>>2` scaled by `f60 = 0x800`). A static look
    /// spline equals its key exactly.
    pub fn target(&self, tick: u64) -> [f32; 3] {
        let shot = self.shot_at(tick);
        let first = shot.look.position_at(0).unwrap_or(shot.look_fallback);
        let local = self.active_tick(tick).saturating_sub(shot.start_tick);
        if local == 0 {
            return first;
        }
        let mut look = first;
        for step in 1..=local {
            let wanted = shot.look
                .position_at(u32::try_from(step / 2).unwrap_or(u32::MAX))
                .unwrap_or(shot.look_fallback);
            look = [0, 1, 2].map(|axis| look[axis] + (wanted[axis] - look[axis]) / 8.0);
        }
        look
    }

    pub fn line(&self, tick: u64) -> String {
        let shot = self.shot_at(tick);
        let eye = self.eye(tick);
        let target = self.target(tick);
        format!(
            "script-camera mode=5 start={} focus1={} focus2={} tick={} eye={},{},{} target={},{},{}",
            self.start_tick, shot.focus1, shot.focus2, tick,
            eye[0].round() as i64, eye[1].round() as i64, eye[2].round() as i64,
            target[0].round() as i64, target[1].round() as i64, target[2].round() as i64,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_script::EventSignal;

    const EYE_AT: u32 = 0x40;
    const LOOK_AT: u32 = 0x100;

    fn spline_bytes(at: u32, keys: &[(i16, [i16; 3])]) -> Vec<u8> {
        let mut bytes = vec![0u8; at as usize + 0x38 + keys.len() * 0x20];
        let block = at as usize;
        bytes[block..block + 4].copy_from_slice(&(at + 0x30).to_le_bytes());
        bytes[block + 0x30..block + 0x34].copy_from_slice(&(at + 0x38).to_le_bytes());
        bytes[block + 0x34..block + 0x36].copy_from_slice(&(keys.len() as u16).to_le_bytes());
        bytes[block + 0x37] = 1;
        for (index, &(delta, position)) in keys.iter().enumerate() {
            let key = block + 0x38 + index * 0x20;
            bytes[key..key + 2].copy_from_slice(&delta.to_le_bytes());
            for axis in 0..3 {
                let field = key + 0x02 + 2 * axis;
                bytes[field..field + 2].copy_from_slice(&position[axis].to_le_bytes());
            }
        }
        bytes
    }

    fn camera() -> ScriptCamera {
        let eye_bytes = spline_bytes(EYE_AT, &[(10, [0, 0, 0]), (0, [100, 0, 0])]);
        let look_bytes = spline_bytes(LOOK_AT, &[(10, [-99, 355, -17])]);
        ScriptCamera {
            shots: vec![CameraShot {
                start_tick: 180,
                eye: Campath::parse(&eye_bytes, EYE_AT).expect("eye spline"),
                look: Campath::parse(&look_bytes, LOOK_AT).expect("look spline"),
                eye_fallback: [0.0; 3],
                look_fallback: [0.0; 3],
                focus1: 1,
                focus2: 2,
            }],
            start_tick: 180,
            freeze_tick: Some(1800),
            rolls: Vec::new(),
            tilts: Vec::new(),
        }
    }

    #[test]
    fn roll_slews_over_the_inline_duration_and_snaps_directly() {
        let mut camera = camera();
        camera.rolls = vec![
            RollCue { tick: 200, degrees: 20.0, duration: None },
            RollCue { tick: 300, degrees: 80.0, duration: Some(40) },
            RollCue { tick: 500, degrees: 0.0, duration: None },
        ];
        assert_eq!(camera.roll(199), 0.0);
        assert_eq!(camera.roll(200), 20.0);
        assert!((camera.roll(320) - 51.5).abs() < 0.01);
        assert!((camera.roll(340) - 80.0).abs() < 0.01);
        assert!((camera.roll(450) - 80.0).abs() < 0.01);
        assert_eq!(camera.roll(500), 0.0);
    }

    #[test]
    fn tilt_follows_the_latest_tilt_action_and_0x46_negates() {
        let mut camera = camera();
        camera.tilts = vec![
            TiltCue { tick: 52, degrees: 75.0 },
            TiltCue { tick: 500, degrees: (-5.0f32).rem_euclid(360.0) },
        ];
        assert_eq!(camera.tilt(51), 0.0);
        assert_eq!(camera.tilt(52), 75.0);
        assert_eq!(camera.tilt(600), 355.0);
    }

    #[test]
    fn active_hands_the_view_back_after_the_restore_tick() {
        let camera = camera();
        assert!(!camera.active(179));
        assert!(camera.active(180));
        assert!(camera.active(1799));
        assert!(!camera.active(1800));
    }

    #[test]
    fn frames_advance_every_two_ticks_and_freeze_at_restore() {
        let camera = camera();
        assert_eq!(camera.frame_at(0), 0);
        assert_eq!(camera.frame_at(180), 0);
        assert_eq!(camera.frame_at(181), 0);
        assert_eq!(camera.frame_at(182), 1);
        assert_eq!(camera.frame_at(2000), 810);
        assert_eq!(camera.active_tick(2000), 1800);
    }

    #[test]
    fn eye_and_target_follow_the_splines_and_clamp_to_the_last_key() {
        let camera = camera();
        assert_eq!(camera.eye(180), [0.0, 0.0, 0.0]);
        assert_eq!(camera.eye(200), [100.0, 0.0, 0.0]);
        assert_eq!(camera.target(180), [-99.0, 355.0, -17.0]);
        assert_eq!(camera.target(2000), [-99.0, 355.0, -17.0]);
    }

    #[test]
    fn line_prints_the_mode_start_focus_tick_and_rounded_positions() {
        let camera = camera();
        assert_eq!(
            camera.line(182),
            "script-camera mode=5 start=180 focus1=1 focus2=2 tick=182 eye=3,0,0 target=-99,355,-17"
        );
    }

    #[test]
    fn descriptor_instance_id_accepts_type_one_and_refuses_other_entries() {
        let mut data = vec![0u8; 0x200];
        let table = 0x20usize;
        for (index, entry) in [0x100u32, 0x120, 0, 0xFFFF].iter().enumerate() {
            let at = table + index * 4;
            data[at..at + 4].copy_from_slice(&entry.to_le_bytes());
        }
        data[0x100..0x102].copy_from_slice(&1i16.to_le_bytes());
        data[0x108..0x10C].copy_from_slice(&65u32.to_le_bytes());
        data[0x120..0x122].copy_from_slice(&3i16.to_le_bytes());
        let signal = EventSignal {
            signal_offset: 0, control: -1, id: 5, current_stream: 0,
            descriptor_table: table as u32, conditions: Vec::new(), actions: Vec::new(),
        };
        assert_eq!(descriptor_instance_id(&data, &signal, 0), Some(65));
        assert_eq!(descriptor_instance_id(&data, &signal, 1), None);
        assert_eq!(descriptor_instance_id(&data, &signal, 2), None);
        assert_eq!(descriptor_instance_id(&data, &signal, 3), None);
        assert_eq!(descriptor_instance_id(&data, &signal, 100), None);
    }
}
