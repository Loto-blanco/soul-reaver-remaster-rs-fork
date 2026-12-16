//! Automatic cutscene trigger for a loaded unit.
//!
//! In the original the remaster's movie loader arms the unit's `control == -1`
//! signal when the unit loads. The port uses the same rule for every unit: a
//! primary `control == -1` armed script whose camera sets mode 5 is a cutscene
//! and starts automatically on load, warp or doorway crossing. The dialogue
//! token is the scene prefix of the script's first voice name (`ELDEGL01` ->
//! `EGL`). Explicit `--cutscene <TOKEN>` keeps its own token and bypasses this.

use std::path::Path;

use crate::engine::cutscene::{parse_voice_name, Cutscene};
use crate::engine::script_anim::{self, ScriptAnim};
use crate::engine::script_camera::{self, ScriptCamera};
use crate::engine::script_voice;
use crate::engine::world::World;
use crate::event_decode::Kind;
use crate::event_vm::Value;
use crate::level;
use crate::voice_table::VoiceTable;

/// A cutscene the loaded unit starts by itself.
pub struct AutoCutscene {
    pub token: String,
    pub timeline: Cutscene,
    pub camera: ScriptCamera,
    pub script_anim: Option<ScriptAnim>,
}

/// Detect the loaded unit's primary `control == -1` cutscene script.
pub fn for_world(root: &Path, world: &World, bigfile: &Path, lang: &str) -> Option<AutoCutscene> {
    let bytes = world.level.source.bytes(bigfile).ok()?;
    let unit = level::parse_pcm_bytes(&bytes).ok()?;
    let data = &bytes[unit.structure.data_base..];
    let script = crate::event_script::parse(data).ok()?;
    let (signal, _record) = crate::event_arm::armed_action(data, &script)?;
    if signal.control != -1 {
        return None;
    }
    let index = script
        .signals
        .iter()
        .position(|candidate| candidate.signal_offset == signal.signal_offset)?;
    for_signal(root, world, bigfile, lang, index)
}

/// Voice/animation-only cutscene media of a signal without a mode-5 camera.
pub struct ArmedMedia {
    pub token: String,
    pub timeline: Cutscene,
    pub script_anim: Option<ScriptAnim>,
}

/// Build the voice timeline and host animation of one signal without
/// requiring a mode-5 camera (gameplay hints/popups play over the player
/// camera).
pub fn media_for_signal(
    root: &Path,
    world: &World,
    bigfile: &Path,
    lang: &str,
    signal_index: usize,
) -> Option<ArmedMedia> {
    let bytes = world.level.source.bytes(bigfile).ok()?;
    let unit = level::parse_pcm_bytes(&bytes).ok()?;
    let data = &bytes[unit.structure.data_base..];
    let script = crate::event_script::parse(data).ok()?;
    let signal = script.signals.get(signal_index)?;
    let actions = crate::event_arm::armed_actions(data, signal)?;
    let has_voice = actions.iter().any(|action| {
        action.target.kind == Kind::Game
            && action.attr == 0x76
            && matches!(&action.value, Some(Value::Number(_)))
    });
    let mut token = String::new();
    if has_voice {
        let table = VoiceTable::from_dll(&root.join("sr1.dll")).ok()?;
        for action in &actions {
            if action.target.kind == Kind::Game
                && action.attr == 0x76
                && let Some(Value::Number(id)) = &action.value
            {
                let Some(name) = table.name(i64::from(*id)) else { continue; };
                if let Some((_, scene, _)) = parse_voice_name(&name.to_ascii_uppercase()) {
                    token = scene.to_ascii_uppercase();
                    break;
                }
            }
        }
    }
    if has_voice && token.is_empty() {
        return None;
    }
    let timeline = if has_voice {
        script_voice::load_for_signal(root, world, bigfile, &token, lang, signal_index).ok().flatten()?
    } else {
        Cutscene::from_parts("", lang, Vec::new(), Vec::new())?
    };
    let script_anim = script_anim::load_for_signal(root, world, bigfile, &token, lang, signal_index).ok().flatten();
    Some(ArmedMedia { token, timeline, script_anim })
}

/// Build the cutscene of one specific signal index (primary auto-trigger or
/// an event-runtime monitor arming a `control < 0` signal).
pub fn for_signal(
    root: &Path,
    world: &World,
    bigfile: &Path,
    lang: &str,
    signal_index: usize,
) -> Option<AutoCutscene> {
    let bytes = world.level.source.bytes(bigfile).ok()?;
    let unit = level::parse_pcm_bytes(&bytes).ok()?;
    let data = &bytes[unit.structure.data_base..];
    let script = crate::event_script::parse(data).ok()?;
    let signal = script.signals.get(signal_index)?;
    let actions = crate::event_arm::armed_actions(data, signal)?;
    let has_voice = actions.iter().any(|action| {
        action.target.kind == Kind::Game
            && action.attr == 0x76
            && matches!(&action.value, Some(Value::Number(_)))
    });
    let mut token = String::new();
    if has_voice {
        let table = VoiceTable::from_dll(&root.join("sr1.dll")).ok()?;
        for action in &actions {
            if action.target.kind == Kind::Game
                && action.attr == 0x76
                && let Some(Value::Number(id)) = &action.value
            {
                let Some(name) = table.name(i64::from(*id)) else { continue; };
                if let Some((_, scene, _)) = parse_voice_name(&name.to_ascii_uppercase()) {
                    token = scene.to_ascii_uppercase();
                    break;
                }
            }
        }
        if token.is_empty() {
            return None;
        }
    }
    // Mode-5 script camera is the cutscene marker; a signal whose action
    // script only drives gameplay camera modes is not played as a cutscene.
    let camera = script_camera::load_for_signal(world, bigfile, lang, signal_index).ok().flatten()?;
    let timeline = if has_voice {
        script_voice::load_for_signal(root, world, bigfile, &token, lang, signal_index).ok().flatten()?
    } else {
        Cutscene::from_parts("", lang, Vec::new(), Vec::new())?
    };
    let script_anim = script_anim::load_for_signal(root, world, bigfile, &token, lang, signal_index).ok().flatten();
    Some(AutoCutscene { token, timeline, camera, script_anim })
}

