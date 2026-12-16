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
use crate::event_decode::{self, Kind};
use crate::event_script::{self, EventSignal};
use crate::event_vm::{self, ObjId, Value};
use crate::level;

/// The cutscene script camera: two position splines and the mode-5 window.
pub struct ScriptCamera {
    eye: Campath,
    look: Campath,
    eye_fallback: [f32; 3],
    look_fallback: [f32; 3],
    pub start_tick: u64,
    pub freeze_tick: Option<u64>,
    pub focus1: u16,
    pub focus2: u16,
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
    let bytes = world.level.source.bytes(bigfile).map_err(|e| e.to_string())?;
    let unit = level::parse_pcm_bytes(&bytes).map_err(|e| e.to_string())?;
    let data = &bytes[unit.structure.data_base..];
    let report = level::unit_world(&bytes).map_err(|e| e.to_string())?.1;
    let script = match event_script::parse(data) {
        Ok(script) => script,
        Err(_) => return Ok(None),
    };
    let Some((signal, record)) = crate::event_arm::armed_action(data, &script, &world.level.name) else {
        return Ok(None);
    };
    let Ok(steps) = event_decode::decode(data, signal, record) else {
        return Ok(None);
    };
    let Ok(run) = event_vm::run(signal.id, &steps) else {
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
    let Some(scheduled) = crate::engine::script_clock::schedule(&run.actions, &mut voice_ticks)
        .or_else(|| crate::engine::script_clock::schedule(&run.actions, |_| Some(0)))
    else {
        return Ok(None);
    };
    let (mut focus1, mut focus2): (Option<u16>, Option<u16>) = (None, None);
    let mut start: Option<(u64, u16, u16)> = None;
    let mut freeze: Option<u64> = None;
    for item in &scheduled {
        let action = item.action;
        let tick = item.tick;
        if action.target.kind != Kind::Camera {
            continue;
        }
        if start.is_some() {
            if action.attr == 0x48 {
                freeze = Some(tick);
                break;
            }
            if let (0x10, Some(Value::Number(mode))) = (action.attr, &action.value) {
                if *mode != 5 {
                    freeze = Some(tick);
                    break;
                }
            }
            continue;
        }
        match action.attr {
            0x44 => if let Some(Value::Object(obj)) = &action.value {
                if let ObjId::Desc(index) = obj.id { focus1 = Some(index); }
            },
            0x45 => if let Some(Value::Object(obj)) = &action.value {
                if let ObjId::Desc(index) = obj.id { focus2 = Some(index); }
            },
            0x10 => if let (Some(Value::Number(5)), Some(f1), Some(f2)) = (&action.value, focus1, focus2) {
                start = Some((tick, f1, f2));
            },
            _ => {}
        }
    }
    let Some((start_tick, focus1, focus2)) = start else {
        return Ok(None);
    };
    let resolve = |desc: u16| -> Option<(Campath, [f32; 3])> {
        let instance = descriptor_instance_id(data, signal, desc)?;
        let slot = (0..report.objects.len())
            .find(|&slot| level::authored_instance_id(data, &report, slot) == Some(instance))?;
        let placement = world.campaths.iter().find(|placement| placement.index == slot)?;
        let campath = Campath::parse(data, placement.spline_offset).ok()?;
        Some((campath, placement.position.map(f32::from)))
    };
    let Some((eye, eye_fallback)) = resolve(focus1) else {
        return Ok(None);
    };
    let Some((look, look_fallback)) = resolve(focus2) else {
        return Ok(None);
    };
    Ok(Some(ScriptCamera { eye, look, eye_fallback, look_fallback, start_tick, freeze_tick: freeze, focus1, focus2 }))
}

impl ScriptCamera {
    /// The tick fed to the splines: clamped at the restore / mode change.
    pub fn active_tick(&self, tick: u64) -> u64 {
        match self.freeze_tick {
            Some(freeze) => tick.min(freeze),
            None => tick,
        }
    }

    /// `true` once the script has set mode 5; before that the cutscene camera
    /// is not in charge and the caller keeps its normal camera.
    pub fn active(&self, tick: u64) -> bool {
        tick >= self.start_tick
    }

    /// The authored spline frame at `tick`: two engine ticks per frame.
    pub fn frame_at(&self, tick: u64) -> u32 {
        let local = self.active_tick(tick).saturating_sub(self.start_tick);
        u32::try_from(local / 2).unwrap_or(u32::MAX)
    }

    pub fn eye(&self, tick: u64) -> [f32; 3] {
        self.eye.position_at(self.frame_at(tick)).unwrap_or(self.eye_fallback)
    }

    /// The look-at point through the original's mode-5 look-focus filter: the
    /// first active tick snaps to the spline's first sample, then each 60 Hz
    /// tick moves 1/8 of the remaining distance toward the sample (`(T-L)>>2`
    /// scaled by `f60 = 0x800`). A static look spline equals its key exactly.
    pub fn target(&self, tick: u64) -> [f32; 3] {
        let first = self.look.position_at(0).unwrap_or(self.look_fallback);
        let active = self.active_tick(tick);
        if active <= self.start_tick {
            return first;
        }
        let mut look = first;
        for step in 1..=active - self.start_tick {
            let wanted = self.look
                .position_at(u32::try_from(step / 2).unwrap_or(u32::MAX))
                .unwrap_or(self.look_fallback);
            look = [0, 1, 2].map(|axis| look[axis] + (wanted[axis] - look[axis]) / 8.0);
        }
        look
    }

    pub fn line(&self, tick: u64) -> String {
        let eye = self.eye(tick);
        let target = self.target(tick);
        format!(
            "script-camera mode=5 start={} focus1={} focus2={} tick={} eye={},{},{} target={},{},{}",
            self.start_tick, self.focus1, self.focus2, tick,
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
            eye: Campath::parse(&eye_bytes, EYE_AT).expect("eye spline"),
            look: Campath::parse(&look_bytes, LOOK_AT).expect("look spline"),
            eye_fallback: [0.0; 3],
            look_fallback: [0.0; 3],
            start_tick: 180,
            freeze_tick: Some(1800),
            focus1: 1,
            focus2: 2,
        }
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
