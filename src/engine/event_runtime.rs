//! Live event-script runtime for one loaded unit.
//!
//! Positive-control signals are per-tick monitors: each slot evaluates its
//! condition record and, when true, runs its action record. Actions supported
//! here are the gameplay trigger subset: arming a type-3 Event target through
//! attribute `0x1A` (`current_stream 0 -> 1`) and reading/writing its five
//! saved `i16` variables through attribute `3`. The armed signal is reported
//! to the caller, which starts its cutscene (if its script has a mode-5
//! camera). See `docs/notes/event-runtime.md`.

use std::collections::HashMap;
use std::path::Path;

use crate::engine::frame::FrameState;
use crate::engine::input::InputButton;
use crate::engine::world::World;
use crate::event_decode::{self, Kind, Step, StepOp};
use crate::event_script::{self, EventScript};
use crate::level;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Id {
    Desc(u16),
    Player,
    Game,
    List(u16),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Val {
    Num(i32),
    Vec3([i32; 3]),
    Obj(Kind, Id),
    Attr { target: Box<Val>, attr: u16, inline: Vec<i16> },
}

#[derive(Debug, Clone)]
struct SignalState {
    current_stream: u8,
    vars: [i16; 5],
}

/// A monitor slot suspended by a timer action: resume at `pc` when `wake_tick`
/// is reached.
#[derive(Debug, Clone)]
struct Pending {
    steps: Vec<Step>,
    pc: usize,
    wake_tick: u64,
}

/// Per-unit event monitor/arm state.
pub struct EventRuntime {
    data: Vec<u8>,
    script: EventScript,
    states: Vec<SignalState>,
    /// Authored instance id -> placed record position.
    positions: Vec<(u32, [i32; 3])>,
    pending: Vec<Vec<Option<Pending>>>,
    ticks: u64,
    game_values: HashMap<(u16, Vec<i16>), i32>,
    /// Per-instance numeric attributes written by script actions and later
    /// readable by conditions (`Instance.attr` other than position).
    instance_values: HashMap<(u16, u16, Vec<i16>), i32>,
    /// Per-instance spline state written/read through `Spline.attr`.
    spline_values: HashMap<(u16, u16, Vec<i16>), i32>,
    /// Per-descriptor Signal attribute state (e.g. attr 0x32 once written).
    signal_values: HashMap<(u16, u16, Vec<i16>), i32>,
    /// Room signal command block flags (`id -> block[+6] & 1`).
    signal_blocks: HashMap<u16, i32>,
    /// Trigger-face signal offsets and triangles (room signal table byte offset).
    trigger_faces: Vec<(u16, [[i32; 3]; 3])>,
    signal_table: usize,
    previous_player: Option<[i32; 3]>,
    camera_mode: i32,
    camera_saved: Vec<i32>,
    camera_smooth: i32,
    camera_tilt: i32,
    camera_roll: i32,
    camera_distance: i32,
}

fn instance_key(id: Id) -> Option<u16> {
    match id {
        Id::Player => Some(u16::MAX),
        Id::Desc(desc) => Some(desc),
        _ => None,
    }
}

/// Segment from `from` to `to` crossing the front-to-back of `face`.
fn crosses_face(face: &[[i32; 3]; 3], from: [i32; 3], to: [i32; 3]) -> bool {
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let [a, b, c] = face.map(|p| p.map(f64::from));
    let (from, to) = (from.map(f64::from), to.map(f64::from));
    let normal = cross(sub(b, a), sub(c, a));
    let before = dot(normal, sub(from, a));
    let after = dot(normal, sub(to, a));
    if before < 0.0 || after >= 0.0 {
        return false;
    }
    let part = before / (before - after);
    let hit: [f64; 3] = std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * part);
    [(a, b), (b, c), (c, a)].into_iter().all(|(p, q)| dot(normal, cross(sub(q, p), sub(hit, p))) >= 0.0)
}

/// Map room signal block ids to `block[+6] & 1`, using the signal table
/// pointer at `room + 0x50` and the trigger-face signal offsets.
fn signal_block_flags(data: &[u8]) -> HashMap<u16, i32> {
    let mut flags = HashMap::new();
    let Some(room) = read_u32(data, 0).filter(|room| *room != 0).map(|room| room as usize) else {
        return flags;
    };
    let Some(table) = read_u32(data, room + 0x50).filter(|table| *table != 0).map(|table| table as usize) else {
        return flags;
    };
    let Ok(triggers) = level::trigger_faces(data) else { return flags; };
    for (offset, _) in triggers {
        let block = table.saturating_add(usize::from(offset));
        if let Some(id) = read_u32(data, block + 4) {
            let flag = i32::from(data.get(block + 6).copied().unwrap_or(0) & 1);
            flags.entry((id & 0xFFFF) as u16).or_insert(flag);
        }
    }
    flags
}

fn read_u32(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_i16(data: &[u8], at: usize) -> Option<i16> {
    data.get(at..at.checked_add(2)?).map(|s| i16::from_le_bytes([s[0], s[1]]))
}

/// The P1 controller command word read by `Game attr 0x1B`, mapped from the
/// port's held buttons. The original strips bits `0x10|0x80` only when both
/// are set, so `== 144` can never be true.
fn controller_word(frame: &FrameState) -> i32 {
    let held = frame.current_input().held();
    let mut word = 0i32;
    let mut set = |button: InputButton, bit: i32| {
        if held & button.bit() != 0 {
            word |= bit;
        }
    };
    set(InputButton::Action, 0x20);
    set(InputButton::Jump, 0x80);
    set(InputButton::Shift, 0x10);
    set(InputButton::Crouch, 0x40);
    set(InputButton::Forward, 0x1000);
    set(InputButton::Back, 0x4000);
    set(InputButton::Left, 0x8000);
    set(InputButton::Right, 0x2000);
    if word & 0x90 == 0x90 {
        word &= !0x90;
    }
    word
}

impl EventRuntime {
    /// Load the unit's event runtime; `None` when it has no signals.
    pub fn load(world: &World, bigfile: &Path) -> Option<Self> {
        let bytes = world.level.source.bytes(bigfile).ok()?;
        let unit = level::parse_pcm_bytes(&bytes).ok()?;
        let data = bytes.get(unit.structure.data_base..)?.to_vec();
        let script = event_script::parse(&data).ok()?;
        if script.signals.is_empty() {
            return None;
        }
        let (_, report, _, _, _) = level::unit_world(&bytes).ok()?;
        let mut positions = Vec::new();
        for slot in 0..report.objects.len() {
            if let Some(id) = level::authored_instance_id(&data, &report, slot)
                && let Some(object) = report.objects.get(slot)
            {
                positions.push((id, object.position.map(i32::from)));
            }
        }
        let states = script
            .signals
            .iter()
            .map(|signal| {
                let mut vars = [0i16; 5];
                let at = signal.signal_offset as usize + 6;
                for (index, var) in vars.iter_mut().enumerate() {
                    if let Some(value) = read_i16(&data, at + index * 2) {
                        *var = value;
                    }
                }
                SignalState { current_stream: signal.current_stream, vars }
            })
            .collect();
        let pending = script
            .signals
            .iter()
            .map(|signal| vec![None; signal.slot_count()])
            .collect();
        let signal_blocks = signal_block_flags(&data);
        let room = read_u32(&data, 0).filter(|room| *room != 0).map(|room| room as usize).unwrap_or(0);
        let signal_table = if room == 0 { 0 } else { read_u32(&data, room + 0x50).unwrap_or(0) as usize };
        let trigger_faces = level::trigger_faces(&data).unwrap_or_default();
        Some(Self { data, script, states, positions, pending, ticks: 0, game_values: HashMap::new(), instance_values: HashMap::new(), spline_values: HashMap::new(), signal_values: HashMap::new(), signal_blocks, trigger_faces, signal_table, previous_player: None, camera_mode: 0, camera_saved: Vec::new(), camera_smooth: 0, camera_tilt: 0, camera_roll: 0, camera_distance: 0 })
    }

    /// Evaluate every positive-control monitor and return the signals newly
    /// armed this tick (in slot order).
    pub fn poll(&mut self, frame: &FrameState) -> Vec<usize> {
        self.ticks = self.ticks.saturating_add(1);
        self.advance_splines();
        let word = controller_word(frame);
        let pos = frame.player_position().unwrap_or([0; 3]);
        self.update_trigger_faces(pos);
        let monitors: Vec<usize> = self
            .script
            .signals
            .iter()
            .enumerate()
            .filter(|(_, signal)| signal.control > 0)
            .map(|(index, _)| index)
            .collect();
        let mut armed = Vec::new();
        for signal_index in monitors {
            let slots = self.script.signals[signal_index].slot_count();
            for slot in 0..slots {
                if let Some(pending) = self.pending[signal_index][slot].take() {
                    if pending.wake_tick > self.ticks {
                        self.pending[signal_index][slot] = Some(pending);
                        continue;
                    }
                    if let Some((delay, next_pc)) = self.exec_action(
                        &pending.steps,
                        pending.pc,
                        signal_index,
                        word,
                        pos,
                        &mut armed,
                    ) {
                        self.schedule(signal_index, slot, pending.steps, next_pc, delay);
                    }
                    continue;
                }
                let condition = self.script.signals[signal_index].conditions.get(slot).and_then(|r| r.as_ref()).cloned();
                let passes = match condition {
                    None => true,
                    Some(record) => {
                        let signal = self.script.signals[signal_index].clone();
                        match event_decode::decode(&self.data, &signal, &record) {
                            Ok(steps) => self.eval_condition(&steps, signal_index, word, pos),
                            Err(_) => false,
                        }
                    }
                };
                if !passes {
                    continue;
                }
                let action = self.script.signals[signal_index].actions.get(slot).and_then(|r| r.as_ref()).cloned();
                let Some(record) = action else { continue; };
                let signal = self.script.signals[signal_index].clone();
                if let Ok(steps) = event_decode::decode(&self.data, &signal, &record) {
                    if let Some((delay, next_pc)) =
                        self.exec_action(&steps, 0, signal_index, word, pos, &mut armed)
                    {
                        self.schedule(signal_index, slot, steps, next_pc, delay);
                    }
                }
            }
        }
        armed
    }

    /// Mark room signal blocks whose trigger face the player crossed this step.
    fn update_trigger_faces(&mut self, position: [i32; 3]) {
        let Some(previous) = self.previous_player.replace(position) else { return; };
        if previous == position || self.trigger_faces.is_empty() {
            return;
        }
        let mut hit = Vec::new();
        for (offset, face) in &self.trigger_faces {
            if crosses_face(face, previous, position) {
                let block = self.signal_table.saturating_add(usize::from(*offset));
                if let Some(id) = read_u32(&self.data, block + 4) {
                    hit.push((id & 0xFFFF) as u16);
                }
            }
        }
        for id in hit {
            self.signal_blocks.insert(id, 1);
        }
    }

    /// Advance the key time of every spline marked playing (one key unit per
    /// poll; script writes to `0x0F/0x28` and play/stop actions `0x10/0x2A`,
    /// `0x0D/0x29`, `0x0E` are honoured).
    fn advance_splines(&mut self) {
        let mut playing: Vec<u16> = self
            .spline_values
            .iter()
            .filter(|((_, attr, inline), value)| {
                inline.is_empty() && (*attr == 0x0D || *attr == 0x29) && **value != 0
            })
            .map(|((desc, _, _), _)| *desc)
            .collect();
        playing.sort_unstable();
        playing.dedup();
        for desc in playing {
            let key = self.spline_values.get(&(desc, 0x0F, Vec::new())).copied().unwrap_or(0);
            self.spline_values.insert((desc, 0x0F, Vec::new()), key.wrapping_add(1));
        }
    }

    fn schedule(&mut self, signal_index: usize, slot: usize, steps: Vec<Step>, pc: usize, delay: u64) {
        self.pending[signal_index][slot] = Some(Pending {
            steps,
            pc,
            wake_tick: self.ticks.saturating_add(delay),
        });
    }

    /// Current camera mode recorded from script camera actions.
    pub fn camera_mode(&self) -> i32 {
        self.camera_mode
    }

    /// Current camera tilt angle in degrees recorded from script actions.
    pub fn camera_tilt(&self) -> i32 {
        self.camera_tilt
    }

    /// A runtime-armed signal's cutscene ended (or could not start): clear its
    /// stream so a later monitor condition may arm it again.
    pub fn finish(&mut self, signal_index: usize) {
        if let Some(state) = self.states.get_mut(signal_index) {
            state.current_stream = 0;
        }
    }

    /// Resolve a type-3 Event descriptor of `signal_index`: the target signal
    /// whose file `control` word matches the descriptor's `+2` value.
    fn event_target(&self, signal_index: usize, desc: u16) -> Option<usize> {
        let signal = &self.script.signals[signal_index];
        let table = signal.descriptor_table as usize;
        if table == 0 {
            return None;
        }
        let entry = read_u32(&self.data, table.checked_add(usize::from(desc) * 4)?)? as usize;
        if entry == 0 || read_i16(&self.data, entry)? != 3 {
            return None;
        }
        let control = read_i16(&self.data, entry.checked_add(2)?)?;
        self.script
            .signals
            .iter()
            .position(|candidate| candidate.control == control && candidate.signal_offset != signal.signal_offset)
            .or_else(|| self.script.signals.iter().position(|candidate| candidate.control == control))
    }

    fn instance_position(&self, signal_index: usize, desc: u16) -> Option<[i32; 3]> {
        let signal = &self.script.signals[signal_index];
        let table = signal.descriptor_table as usize;
        if table == 0 {
            return None;
        }
        let entry = read_u32(&self.data, table.checked_add(usize::from(desc) * 4)?)? as usize;
        if entry == 0 || read_i16(&self.data, entry)? != 1 {
            return None;
        }
        let instance = read_u32(&self.data, entry.checked_add(8)?)?;
        self.positions.iter().find(|(id, _)| *id == instance).map(|(_, position)| *position)
    }

    fn resolve(&self, val: &Val, signal_index: usize, word: i32, player_pos: [i32; 3]) -> Option<Val> {
        match val {
            Val::Num(_) | Val::Vec3(_) | Val::Obj(_, _) => Some(val.clone()),
            Val::Attr { target, attr, inline } => {
                let base = self.resolve(target, signal_index, word, player_pos)?;
                let Val::Obj(kind, id) = base else { return None; };
                match (kind, *attr, id) {
                    (Kind::Game, 0x1B, _) => Some(Val::Num(word)),
                    (Kind::Camera, 0x10, _) => Some(Val::Num(self.camera_mode)),
                    (Kind::Camera, 0x43, _) => Some(Val::Num(self.camera_smooth)),
                    (Kind::Camera, 0x09 | 0x46, _) => Some(Val::Num(self.camera_tilt)),
                    (Kind::Camera, 0x68 | 0x69, _) => Some(Val::Num(self.camera_roll)),
                    (Kind::Camera, 0x47, _) => Some(Val::Num(self.camera_distance)),
                    (Kind::Game, attr, _) if attr != 0x42 => {
                        let key = (attr, inline.clone());
                        Some(Val::Num(self.game_values.get(&key).copied().unwrap_or(0)))
                    }
                    (Kind::Instance, 5, Id::Player) => Some(Val::Vec3(player_pos)),
                    (Kind::Instance, 5, Id::Desc(desc)) => self.instance_position(signal_index, desc).map(Val::Vec3),
                    (Kind::Instance, attr, id) => {
                        let key = instance_key(id)?;
                        self.instance_values.get(&(key, attr, inline.clone())).map(|value| Val::Num(*value))
                    }
                    (Kind::Event, 3, Id::Desc(desc)) => {
                        let index = usize::try_from(*inline.first()?).ok()?;
                        if index >= 5 {
                            return None;
                        }
                        let target = self.event_target(signal_index, desc)?;
                        Some(Val::Num(i32::from(self.states[target].vars[index])))
                    }
                    (Kind::Spline, attr, Id::Desc(desc)) => {
                        let key = (desc, if attr == 0x28 { 0x0F } else { attr }, inline.clone());
                        self.spline_values.get(&key).map(|value| Val::Num(*value))
                    }
                    (Kind::Signal, 0x32, Id::Desc(desc)) => {
                        let key = (desc, 0x32, inline.clone());
                        if let Some(value) = self.signal_values.get(&key) {
                            return Some(Val::Num(*value));
                        }
                        let signal = &self.script.signals[signal_index];
                        let table = signal.descriptor_table as usize;
                        let entry = read_u32(&self.data, table.checked_add(usize::from(desc) * 4)?)? as usize;
                        if entry == 0 || read_i16(&self.data, entry)? != 6 {
                            return None;
                        }
                        let id = read_i16(&self.data, entry.checked_add(2)?)? as u16;
                        self.signal_blocks.get(&id).map(|flag| Val::Num(*flag))
                    }
                    (Kind::Signal, attr, Id::Desc(desc)) => {
                        let key = (desc, attr, inline.clone());
                        self.signal_values.get(&key).map(|value| Val::Num(*value))
                    }
                    _ => None,
                }
            }
        }
    }

    /// Binary stack math (operation ids from the original handler: 1 add,
    /// 2 sub, 3 mul, 4 div, 5 mod, 6 gt, 7 lt, 8 ge, 9 le, 10 eq, 11 ne,
    /// 12 bit-and).
    fn math(&self, op: u8, a: &Val, b: &Val, signal_index: usize, word: i32, player_pos: [i32; 3]) -> Option<Val> {
        let a = self.resolve(a, signal_index, word, player_pos)?;
        let b = self.resolve(b, signal_index, word, player_pos)?;
        match (a, b) {
            (Val::Num(a), Val::Num(b)) => Some(Val::Num(match op {
                1 => a.wrapping_add(b),
                2 => a.wrapping_sub(b),
                3 => a.wrapping_mul(b),
                4 => if b == 0 { 0 } else { a / b },
                5 => if b == 0 { 0 } else { a.rem_euclid(b) },
                6 => i32::from(a > b),
                7 => i32::from(a < b),
                8 => i32::from(a >= b),
                9 => i32::from(a <= b),
                10 | 11 => i32::from((a == b) == (op == 10)),
                12 => i32::from(a & b != 0),
                _ => return None,
            })),
            (Val::Vec3(a), Val::Vec3(b)) if op == 1 => Some(Val::Vec3([0, 1, 2].map(|i| a[i].wrapping_add(b[i])))),
            (Val::Vec3(a), Val::Vec3(b)) if op == 2 => Some(Val::Vec3([0, 1, 2].map(|i| a[i].wrapping_sub(b[i])))),
            _ => None,
        }
    }

    /// Evaluate a condition record: its `apply` comparisons are ANDed. Any
    /// unsupported attribute/comparison fails closed (`false`).
    fn eval_condition(&self, steps: &[Step], signal_index: usize, word: i32, player_pos: [i32; 3]) -> bool {
        let mut stack: Vec<Val> = Vec::new();
        let mut result = true;
        for step in steps {
            match &step.op {
                StepOp::PushObj { index, kind } => stack.push(Val::Obj(*kind, Id::Desc(*index))),
                StepOp::PushGame => stack.push(Val::Obj(Kind::Game, Id::Game)),
                StepOp::PushPlayer => stack.push(Val::Obj(Kind::Instance, Id::Player)),
                StepOp::PushList(index) => stack.push(Val::Obj(Kind::List, Id::List(*index))),
                StepOp::PushConst(value) => stack.push(Val::Num(i32::from(*value))),
                StepOp::Attr { attr, inline, .. } => {
                    let Some(top) = stack.pop() else { return false; };
                    if let Val::Obj(kind, id) = top
                        && let Some(next) = crate::event_decode::attr_kind_transform(kind, *attr)
                    {
                        stack.push(Val::Obj(next, id));
                    } else {
                        stack.push(Val::Attr { target: Box::new(top), attr: *attr, inline: inline.clone() });
                    }
                }
                StepOp::Compare(op) => {
                    let (Some(b), Some(a)) = (stack.pop(), stack.pop()) else { return false; };
                    let (Some(a), Some(b)) = (
                        self.resolve(&a, signal_index, word, player_pos),
                        self.resolve(&b, signal_index, word, player_pos),
                    ) else { return false; };
                    let value = match (*op, a, b) {
                        ("==", Val::Num(a), Val::Num(b)) => a == b,
                        ("!=", Val::Num(a), Val::Num(b)) => a != b,
                        ("<", Val::Num(a), Val::Num(b)) => a < b,
                        ("&", Val::Num(a), Val::Num(b)) => a & b != 0,
                        ("==", Val::Vec3(a), Val::Vec3(b)) => a == b,
                        ("!=", Val::Vec3(a), Val::Vec3(b)) => a != b,
                        _ => return false,
                    };
                    stack.push(Val::Num(i32::from(value)));
                }
                StepOp::Math { op } => {
                    let (Some(b), Some(a)) = (stack.pop(), stack.pop()) else { return false; };
                    let Some(value) = self.math(*op, &a, &b, signal_index, word, player_pos) else { return false; };
                    stack.push(value);
                }
                StepOp::Apply => {
                    if let Some(top) = stack.pop() {
                        match top {
                            Val::Num(0) => result = false,
                            Val::Num(_) => {}
                            _ => return false,
                        }
                    }
                }
                StepOp::End => break,
                StepOp::Block => return false,
                StepOp::Nop(_) => {}
                _ => return false,
            }
        }
        result
    }

    /// Assign a resolved value to an attribute target (Event vars, Game /
    /// Instance / Spline state, camera state).
    fn assign_target(&mut self, target: &Val, value: Val, signal_index: usize, word: i32, player_pos: [i32; 3]) {
        if let Val::Attr { target, attr, inline } = target {
            match &**target {
                Val::Obj(Kind::Event, Id::Desc(desc)) if *attr == 3 => {
                    if let Some(index) = inline.first().and_then(|index| usize::try_from(*index).ok())
                        && index < 5
                        && let Some(Val::Num(value)) = self.resolve(&value, signal_index, word, player_pos)
                        && let Some(target_signal) = self.event_target(signal_index, *desc)
                    {
                        self.states[target_signal].vars[index] = value as i16;
                    }
                }
                Val::Obj(Kind::Game, Id::Game) => {
                    if let Some(Val::Num(value)) = self.resolve(&value, signal_index, word, player_pos) {
                        self.game_values.insert((*attr, inline.clone()), value);
                    }
                }
                Val::Obj(Kind::Instance, id) => {
                    if let Some(key) = instance_key(*id)
                        && let Some(Val::Num(value)) = self.resolve(&value, signal_index, word, player_pos)
                    {
                        self.instance_values.insert((key, *attr, inline.clone()), value);
                    }
                }
                Val::Obj(Kind::Spline, Id::Desc(desc)) => {
                    if let Some(Val::Num(value)) = self.resolve(&value, signal_index, word, player_pos) {
                        let attr = if *attr == 0x28 { 0x0F } else { *attr };
                        self.spline_values.insert((*desc, attr, inline.clone()), value);
                    }
                }
                Val::Obj(Kind::Signal, Id::Desc(desc)) => {
                    if let Some(Val::Num(value)) = self.resolve(&value, signal_index, word, player_pos) {
                        self.signal_values.insert((*desc, *attr, inline.clone()), value);
                    }
                }
                Val::Obj(Kind::Camera, _) => {
                    if let Some(Val::Num(value)) = self.resolve(&value, signal_index, word, player_pos) {
                        match *attr {
                            0x10 => {
                                self.camera_saved.push(self.camera_mode);
                                self.camera_mode = value;
                            }
                            0x43 => self.camera_smooth = value,
                            0x09 | 0x46 => self.camera_tilt = value,
                            0x68 | 0x69 => self.camera_roll = value,
                            0x47 => self.camera_distance = value,
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Run one monitor action record from `start`; when a Game timer
    /// (`attr 0x31`, inline delay `n`) is applied, stop and return
    /// `(2 * n ticks, next step index)` so the slot resumes after the delay.
    fn exec_action(
        &mut self,
        steps: &[Step],
        start: usize,
        signal_index: usize,
        word: i32,
        player_pos: [i32; 3],
        armed: &mut Vec<usize>,
    ) -> Option<(u64, usize)> {
        let mut stack: Vec<Val> = Vec::new();
        for (pc, step) in steps.iter().enumerate().skip(start) {
            match &step.op {
                StepOp::PushObj { index, kind } => stack.push(Val::Obj(*kind, Id::Desc(*index))),
                StepOp::PushGame => stack.push(Val::Obj(Kind::Game, Id::Game)),
                StepOp::PushPlayer => stack.push(Val::Obj(Kind::Instance, Id::Player)),
                StepOp::PushList(index) => stack.push(Val::Obj(Kind::List, Id::List(*index))),
                StepOp::PushConst(value) => stack.push(Val::Num(i32::from(*value))),
                StepOp::Attr { attr, inline, .. } => {
                    let Some(top) = stack.pop() else { break; };
                    if let Val::Obj(kind, id) = top
                        && let Some(next) = crate::event_decode::attr_kind_transform(kind, *attr)
                    {
                        stack.push(Val::Obj(next, id));
                    } else {
                        stack.push(Val::Attr { target: Box::new(top), attr: *attr, inline: inline.clone() });
                    }
                }
                StepOp::Assign => {
                    let (Some(value), Some(target)) = (stack.pop(), stack.pop()) else { break; };
                    self.assign_target(&target, value, signal_index, word, player_pos);
                }
                StepOp::DupEq(opcode) => {
                    let Some(target) = stack.pop() else { break; };
                    let Some(Val::Num(current)) = self.resolve(&target, signal_index, word, player_pos) else { break; };
                    let value = if *opcode == 0x11 { current.wrapping_add(1) } else { current.wrapping_sub(1) };
                    self.assign_target(&target, Val::Num(value), signal_index, word, player_pos);
                }
                StepOp::Math { op } => {
                    let (Some(b), Some(a)) = (stack.pop(), stack.pop()) else { break; };
                    let Some(value) = self.math(*op, &a, &b, signal_index, word, player_pos) else { break; };
                    stack.push(value);
                }
                StepOp::Apply => {
                    let Some(top) = stack.pop() else { continue; };
                    match top {
                        Val::Attr { target, attr: 0x1A, .. } => {
                            if let Val::Obj(Kind::Event, Id::Desc(desc)) = *target
                                && let Some(target_signal) = self.event_target(signal_index, desc)
                                && self.states[target_signal].current_stream == 0
                            {
                                self.states[target_signal].current_stream = 1;
                                armed.push(target_signal);
                            }
                        }
                        Val::Attr { target, attr: 0x31, inline } => {
                            if let Val::Obj(Kind::Game, Id::Game) = *target
                                && let Some(&delay) = inline.first()
                                && delay >= 0
                            {
                                return Some((2 * delay as u64, pc + 1));
                            }
                        }
                        Val::Attr { target, attr: 0x48, .. } => {
                            if let Val::Obj(Kind::Camera, _) = *target {
                                self.camera_mode = self.camera_saved.pop().unwrap_or(13);
                            }
                        }
                        Val::Attr { target, attr, .. } if matches!(attr, 0x0D | 0x29 | 0x10 | 0x2A | 0x0E) => {
                            if let Val::Obj(Kind::Spline, Id::Desc(desc)) = *target {
                                let playing = match attr {
                                    0x0E => {
                                        let current = self.spline_values.get(&(desc, 0x0D, Vec::new())).copied().unwrap_or(0);
                                        i32::from(current == 0)
                                    }
                                    _ => 1,
                                };
                                if matches!(attr, 0x10 | 0x2A) && !self.spline_values.contains_key(&(desc, 0x0F, Vec::new())) {
                                    self.spline_values.insert((desc, 0x0F, Vec::new()), 0);
                                }
                                self.spline_values.insert((desc, 0x0D, Vec::new()), playing);
                            }
                        }
                        Val::Attr { target, attr, inline } => {
                            if let Val::Obj(Kind::Instance, id) = *target
                                && let Some(key) = instance_key(id)
                            {
                                let value = if attr == 0x4F { 0 } else { 1 };
                                self.instance_values.insert((key, attr, inline), value);
                            }
                        }
                        _ => {}
                    }
                }
                StepOp::End => break,
                StepOp::Block => break,
                StepOp::Nop(_) => {}
                _ => break,
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runtime() -> EventRuntime {
        let mut data = vec![0u8; 0x100];
        data[0x20..0x24].copy_from_slice(&0x40u32.to_le_bytes());
        data[0x40..0x42].copy_from_slice(&3i16.to_le_bytes());
        data[0x42..0x44].copy_from_slice(&(-2i16).to_le_bytes());
        data[0x24..0x28].copy_from_slice(&0x50u32.to_le_bytes());
        data[0x50..0x52].copy_from_slice(&6i16.to_le_bytes());
        data[0x52..0x54].copy_from_slice(&4i16.to_le_bytes());
        let script = EventScript {
            signals: vec![
                crate::event_script::EventSignal {
                    signal_offset: 0, control: 1, id: 2, current_stream: 0, descriptor_table: 0x20,
                    conditions: Vec::new(), actions: Vec::new(),
                },
                crate::event_script::EventSignal {
                    signal_offset: 0, control: -2, id: 6, current_stream: 0, descriptor_table: 0,
                    conditions: Vec::new(), actions: Vec::new(),
                },
            ],
        };
        EventRuntime {
            data,
            script,
            states: vec![
                SignalState { current_stream: 0, vars: [0; 5] },
                SignalState { current_stream: 0, vars: [7, 0, 0, 0, 0] },
            ],
            positions: Vec::new(),
            pending: vec![vec![None; 1], vec![None; 1]],
            ticks: 0,
            game_values: HashMap::new(),
            instance_values: HashMap::new(),
            spline_values: HashMap::new(),
            signal_values: HashMap::new(),
            signal_blocks: HashMap::new(),
            trigger_faces: Vec::new(),
            signal_table: 0,
            previous_player: None,
            camera_mode: 0,
            camera_saved: Vec::new(),
            camera_smooth: 0,
            camera_tilt: 0,
            camera_roll: 0,
            camera_distance: 0,
        }
    }

    #[test]
    fn numeric_math_feeds_conditions_and_variables() {
        let mut rt = runtime();
        let condition = vec![
            Step { word: 0, op: StepOp::PushConst(7) },
            Step { word: 1, op: StepOp::PushConst(4) },
            Step { word: 2, op: StepOp::Math { op: 2 } },
            Step { word: 3, op: StepOp::PushConst(3) },
            Step { word: 4, op: StepOp::Compare("==") },
            Step { word: 5, op: StepOp::Apply },
        ];
        assert!(rt.eval_condition(&condition, 0, 0, [0; 3]));
        let action = vec![
            Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Event, attr: 3, inline: vec![0] } },
            Step { word: 2, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 3, op: StepOp::Attr { target: Kind::Event, attr: 3, inline: vec![0] } },
            Step { word: 4, op: StepOp::PushConst(4) },
            Step { word: 5, op: StepOp::Math { op: 3 } },
            Step { word: 6, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&action, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.states[1].vars[0], 28);
    }

    #[test]
    fn event_variable_condition_and_arm_action_work() {
        let mut rt = runtime();
        let condition = vec![
            Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Event, attr: 3, inline: vec![0] } },
            Step { word: 2, op: StepOp::PushConst(7) },
            Step { word: 3, op: StepOp::Compare("==") },
            Step { word: 4, op: StepOp::Apply },
        ];
        assert!(rt.eval_condition(&condition, 0, 0, [0; 3]));
        let action = vec![
            Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Event, attr: 0x1A, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Apply },
            Step { word: 3, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 4, op: StepOp::Attr { target: Kind::Event, attr: 3, inline: vec![0] } },
            Step { word: 5, op: StepOp::PushConst(9) },
            Step { word: 6, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&action, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(armed, vec![1]);
        assert_eq!(rt.states[1].current_stream, 1);
        assert_eq!(rt.states[1].vars[0], 9);
    }

    #[test]
    fn game_camera_transform_records_and_restores_modes() {
        let mut rt = runtime();
        let set = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0x42, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Attr { target: Kind::Camera, attr: 0x10, inline: Vec::new() } },
            Step { word: 3, op: StepOp::PushConst(5) },
            Step { word: 4, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&set, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.camera_mode, 5);
        assert_eq!(rt.camera_mode(), 5);
        assert_eq!(rt.camera_saved, vec![0]);
        let tilt = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0x42, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Attr { target: Kind::Camera, attr: 0x09, inline: Vec::new() } },
            Step { word: 3, op: StepOp::PushConst(75) },
            Step { word: 4, op: StepOp::Assign },
        ];
        assert_eq!(rt.exec_action(&tilt, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.camera_tilt(), 75);
        let restore = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0x42, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Attr { target: Kind::Camera, attr: 0x48, inline: Vec::new() } },
            Step { word: 3, op: StepOp::Apply },
        ];
        assert_eq!(rt.exec_action(&restore, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.camera_mode, 0);
        let read = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0x42, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Attr { target: Kind::Camera, attr: 0x10, inline: Vec::new() } },
            Step { word: 3, op: StepOp::PushConst(0) },
            Step { word: 4, op: StepOp::Compare("==") },
            Step { word: 5, op: StepOp::Apply },
        ];
        assert!(rt.eval_condition(&read, 0, 0, [0; 3]));
    }

    #[test]
    fn instance_apply_flags_toggle_on_player_and_are_readable() {
        let mut rt = runtime();
        let enter = vec![
            Step { word: 0, op: StepOp::PushPlayer },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr: 0x4E, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Apply },
        ];
        let leave = vec![
            Step { word: 0, op: StepOp::PushPlayer },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr: 0x4F, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Apply },
        ];
        let read = |attr| vec![
            Step { word: 0, op: StepOp::PushPlayer },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(1) },
            Step { word: 3, op: StepOp::Compare("==") },
            Step { word: 4, op: StepOp::Apply },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&enter, 0, 0, 0, [0; 3], &mut armed), None);
        assert!(rt.eval_condition(&read(0x4E), 0, 0, [0; 3]));
        assert_eq!(rt.exec_action(&leave, 0, 0, 0, [0; 3], &mut armed), None);
        assert!(!rt.eval_condition(&read(0x4F), 0, 0, [0; 3]));
    }

    #[test]
    fn instance_numeric_attributes_fail_closed_until_written() {
        let mut rt = runtime();
        let read = |attr| vec![
            Step { word: 0, op: StepOp::PushObj { index: 1, kind: Kind::Instance } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(1) },
            Step { word: 3, op: StepOp::Compare("==") },
            Step { word: 4, op: StepOp::Apply },
        ];
        assert!(!rt.eval_condition(&read(0x24), 0, 0, [0; 3]));
        let write = vec![
            Step { word: 0, op: StepOp::PushObj { index: 1, kind: Kind::Instance } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr: 0x24, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(1) },
            Step { word: 3, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&write, 0, 0, 0, [0; 3], &mut armed), None);
        assert!(rt.eval_condition(&read(0x24), 0, 0, [0; 3]));
    }

    #[test]
    fn block_stops_an_action_and_fails_a_condition_closed() {
        let mut rt = runtime();
        let action = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0xA8, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(7) },
            Step { word: 3, op: StepOp::Assign },
            Step { word: 4, op: StepOp::Block },
            Step { word: 5, op: StepOp::PushGame },
            Step { word: 6, op: StepOp::Attr { target: Kind::Game, attr: 0xA8, inline: Vec::new() } },
            Step { word: 7, op: StepOp::PushConst(9) },
            Step { word: 8, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&action, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.game_values.get(&(0xA8, Vec::new())), Some(&7));
        let condition = vec![
            Step { word: 0, op: StepOp::PushConst(1) },
            Step { word: 1, op: StepOp::Apply },
            Step { word: 2, op: StepOp::Block },
        ];
        assert!(!rt.eval_condition(&condition, 0, 0, [0; 3]));
    }

    #[test]
    fn crossing_a_trigger_face_sets_its_signal_block_flag() {
        let mut rt = runtime();
        rt.signal_table = 0x90;
        rt.data[0x94..0x98].copy_from_slice(&7u32.to_le_bytes());
        rt.trigger_faces = vec![(0, [[100, 0, 0], [100, 0, 100], [100, 100, 0]])];
        rt.signal_blocks.clear();
        rt.update_trigger_faces([90, 20, 10]);
        assert!(rt.signal_blocks.is_empty());
        rt.update_trigger_faces([110, 20, 10]);
        assert_eq!(rt.signal_blocks.get(&7), Some(&1));
    }

    #[test]
    fn signal_attr_32_reads_the_room_block_flag_when_present() {
        let mut rt = runtime();
        let read = vec![
            Step { word: 0, op: StepOp::PushObj { index: 1, kind: Kind::Signal } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Signal, attr: 0x32, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(1) },
            Step { word: 3, op: StepOp::Compare("==") },
            Step { word: 4, op: StepOp::Apply },
        ];
        assert!(!rt.eval_condition(&read, 0, 0, [0; 3]));
        rt.signal_blocks.insert(4, 1);
        assert!(rt.eval_condition(&read, 0, 0, [0; 3]));
    }

    #[test]
    fn signal_attributes_round_trip_after_assignment() {
        let mut rt = runtime();
        let read = vec![
            Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Signal } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Signal, attr: 0x32, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(1) },
            Step { word: 3, op: StepOp::Compare("==") },
            Step { word: 4, op: StepOp::Apply },
        ];
        assert!(!rt.eval_condition(&read, 0, 0, [0; 3]));
        let write = vec![
            Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Signal } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Signal, attr: 0x32, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(1) },
            Step { word: 3, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&write, 0, 0, 0, [0; 3], &mut armed), None);
        assert!(rt.eval_condition(&read, 0, 0, [0; 3]));
    }

    #[test]
    fn spline_state_fails_closed_then_round_trips_key_values() {
        let mut rt = runtime();
        let read = vec![
            Step { word: 0, op: StepOp::PushObj { index: 1, kind: Kind::Instance } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr: 0x0C, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Attr { target: Kind::Spline, attr: 0x0F, inline: Vec::new() } },
            Step { word: 3, op: StepOp::PushConst(200) },
            Step { word: 4, op: StepOp::Compare("<") },
            Step { word: 5, op: StepOp::Apply },
        ];
        assert!(!rt.eval_condition(&read, 0, 0, [0; 3]));
        let write = vec![
            Step { word: 0, op: StepOp::PushObj { index: 1, kind: Kind::Instance } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Instance, attr: 0x0C, inline: Vec::new() } },
            Step { word: 2, op: StepOp::Attr { target: Kind::Spline, attr: 0x0F, inline: Vec::new() } },
            Step { word: 3, op: StepOp::PushConst(150) },
            Step { word: 4, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&write, 0, 0, 0, [0; 3], &mut armed), None);
        assert!(rt.eval_condition(&read, 0, 0, [0; 3]));
    }

    #[test]
    fn dupeq_increments_and_decrements_the_top_attribute() {
        let mut rt = runtime();
        rt.states[1].vars[0] = 5;
        let target = vec![
            Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 1, op: StepOp::Attr { target: Kind::Event, attr: 3, inline: vec![0] } },
        ];
        let mut inc = target.clone();
        inc.push(Step { word: 2, op: StepOp::DupEq(0x11) });
        let mut dec = target;
        dec.push(Step { word: 2, op: StepOp::DupEq(0x12) });
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&inc, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.states[1].vars[0], 6);
        assert_eq!(rt.exec_action(&dec, 0, 0, 0, [0; 3], &mut armed), None);
        assert_eq!(rt.states[1].vars[0], 5);
    }

    #[test]
    fn playing_spline_advances_its_key_per_poll() {
        let mut rt = runtime();
        rt.spline_values.insert((1, 0x0F, Vec::new()), 10);
        rt.spline_values.insert((1, 0x0D, Vec::new()), 1);
        rt.advance_splines();
        rt.advance_splines();
        assert_eq!(rt.spline_values.get(&(1, 0x0F, Vec::new())), Some(&12));
        rt.spline_values.insert((1, 0x0D, Vec::new()), 0);
        rt.advance_splines();
        assert_eq!(rt.spline_values.get(&(1, 0x0F, Vec::new())), Some(&12));
    }

    #[test]
    fn game_flags_round_trip_through_assignments_and_conditions() {
        let mut rt = runtime();
        let action = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0xA8, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(7) },
            Step { word: 3, op: StepOp::Assign },
        ];
        let mut armed = Vec::new();
        assert_eq!(rt.exec_action(&action, 0, 0, 0, [0; 3], &mut armed), None);
        let condition = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0xA8, inline: Vec::new() } },
            Step { word: 2, op: StepOp::PushConst(7) },
            Step { word: 3, op: StepOp::Compare("==") },
            Step { word: 4, op: StepOp::Apply },
        ];
        assert!(rt.eval_condition(&condition, 0, 0, [0; 3]));
    }

    #[test]
    fn monitor_timer_suspends_and_resumes_the_action() {
        let mut rt = runtime();
        let action = vec![
            Step { word: 0, op: StepOp::PushGame },
            Step { word: 1, op: StepOp::Attr { target: Kind::Game, attr: 0x31, inline: vec![10] } },
            Step { word: 2, op: StepOp::Apply },
            Step { word: 3, op: StepOp::PushObj { index: 0, kind: Kind::Event } },
            Step { word: 4, op: StepOp::Attr { target: Kind::Event, attr: 0x1A, inline: Vec::new() } },
            Step { word: 5, op: StepOp::Apply },
        ];
        let mut armed = Vec::new();
        let paused = rt.exec_action(&action, 0, 0, 0, [0; 3], &mut armed).expect("timer");
        assert_eq!(paused, (20, 3));
        assert!(armed.is_empty());
        let resumed = rt.exec_action(&action, paused.1, 0, 0, [0; 3], &mut armed);
        assert_eq!(resumed, None);
        assert_eq!(armed, vec![1]);
    }
}

