//! Clean-room decoder for area event-script bytecode words (read-only).
//! See `docs/notes/event-decode.md`: shapes and stack kinds only; no playback.

use std::fmt;
use crate::event_script::{EventRecord, EventScript, EventSignal};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(dead_code)]
pub enum Kind { Instance, Game, Ins1, Intro, Raw, Number, Vec3, ShortPtr, U32Ptr, CharPtr, Rot3d, Spline, Event, Signal, SubList, Animate, AnimateTexture, SavedEvent, List, TGroup, Camera, VmObject, Sound }
const KIND_NAMES: [&str; 23] = ["Instance", "Game", "Ins1", "Intro", "Raw", "Number", "Vec3", "ShortPtr", "U32Ptr", "CharPtr", "Rot3d", "Spline", "Event", "Signal", "SubList", "Animate", "AnimateTexture", "SavedEvent", "List", "TGroup", "Camera", "VmObject", "Sound"];
impl Kind { pub fn as_str(self) -> &'static str { KIND_NAMES[self as usize] } }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOp {
    PushObj { index: u16, kind: Kind }, Attr { target: Kind, attr: u16, inline: Vec<i16> }, Assign, Compare(&'static str), Apply,
    PushConst(i16), Math { op: u8 }, DupEq(u16), PushGame, PushPlayer, PushList(u16), Block, Nop(u16), End,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step { pub word: usize, pub op: StepOp }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventDecodeError {
    BytecodeOutOfRange(u32), TruncatedInline { word: usize, opcode: u16, needed: usize },
    StackUnderflow { word: usize, opcode: u16, needed: usize, have: usize }, DescriptorTableOutOfRange(u32),
    DescriptorEntryOutOfRange { index: u16, offset: u32 }, DescriptorEntryZero(u16),
    UnknownDescriptorType { index: u16, value: i16 },
    UnknownOpcode { word: usize, opcode: u16 }, MissingEnd,
}

impl fmt::Display for EventDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BytecodeOutOfRange(o) => write!(f, "bytecode range from 0x{o:X} runs past the unit data"),
            Self::TruncatedInline { word, opcode, needed } => write!(f, "opcode 0x{opcode:04X} at word {word} needs {needed} inline word(s) past the record end"),
            Self::StackUnderflow { word, opcode, needed, have } => write!(f, "opcode 0x{opcode:04X} at word {word} underflows the stack (needs {needed}, has {have})"),
            Self::DescriptorTableOutOfRange(o) => write!(f, "descriptor table offset 0x{o:X} is zero or out of range"),
            Self::DescriptorEntryOutOfRange { index, offset } => write!(f, "descriptor entry {index} at 0x{offset:X} is out of range"),
            Self::DescriptorEntryZero(index) => write!(f, "descriptor entry {index} is zero"),
            Self::UnknownDescriptorType { index, value } => write!(f, "descriptor {index} has unknown type {value}"),
            Self::UnknownOpcode { word, opcode } => write!(f, "unknown opcode 0x{opcode:04X} at word {word}"),
            Self::MissingEnd => f.write_str("bytecode ends without an END word"),
        }
    }
}

impl std::error::Error for EventDecodeError {}
#[allow(dead_code)]
impl EventDecodeError { pub fn exit_code(&self) -> u8 { 1 } }

fn i16_at(data: &[u8], at: usize) -> Option<i16> { data.get(at..at.checked_add(2)?).map(|s| i16::from_le_bytes([s[0], s[1]])) }
fn u32_at(data: &[u8], at: usize) -> Option<u32> { data.get(at..at.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])) }

fn descriptor_kind(data: &[u8], signal: &EventSignal, index: u16) -> Result<Kind, EventDecodeError> {
    let table = signal.descriptor_table;
    if table == 0 || table as usize >= data.len() { return Err(EventDecodeError::DescriptorTableOutOfRange(table)); }
    let entry_at = (table as usize).checked_add(usize::from(index) * 4).ok_or(EventDecodeError::DescriptorEntryOutOfRange { index, offset: table })?;
    let entry = u32_at(data, entry_at).ok_or(EventDecodeError::DescriptorEntryOutOfRange { index, offset: table })?;
    if entry == 0 { return Err(EventDecodeError::DescriptorEntryZero(index)); }
    let at = entry as usize;
    let ty = i16_at(data, at).ok_or(EventDecodeError::DescriptorEntryOutOfRange { index, offset: entry })?;
    match ty {
        1 => Ok(Kind::Instance), 2 => Ok(Kind::SubList), 4 => Ok(Kind::TGroup), 5 => Ok(Kind::Ins1),
        6 => Ok(Kind::Signal), 7 => Ok(Kind::VmObject),
        // Type 3 is an Event (event-signal) reference: control value i16 at
        // +2, area id u32 at +4; attr 0x1A arms the signal, attr 3 its vars.
        3 => Ok(Kind::Event),
        value => Err(EventDecodeError::UnknownDescriptorType { index, value }),
    }
}

fn attr_cc(kind: Kind, attr: u16) -> usize {
    match (kind, attr) {
        (Kind::Instance, 0x7E) | (Kind::Game, 0x31) | (Kind::Camera, 0x69)
        | (Kind::Event | Kind::SavedEvent, 3) | (Kind::TGroup, 0x2D | 0x2F) => 1,
        (Kind::Game, 0x4A | 0x5A) | (Kind::Spline, 0x1F) | (Kind::Camera, 0x5D) | (Kind::TGroup, 0x2C | 0x2E)
        // A sound goes to a volume or a pitch in so many ticks.
        | (Kind::Sound, 0x7F | 0x80) => 2,
        (Kind::Game, 0xA2) => 4,
        // How near counts as the same place: a radius, a cylinder or a box.
        (Kind::Vec3, 0x17) => 1, (Kind::Vec3, 0x18) => 2, (Kind::Vec3, 0x19) => 3,
        _ => 0,
    }
}

pub(crate) fn attr_result(kind: Kind, attr: u16) -> Option<Kind> {
    let numeric_instance = matches!(attr, 0x12 | 0x13 | 0x2B | 0x38 | 0x3C | 0x3F | 0x6A | 0x79 | 0x7A | 0x7D | 0x89 | 0x8B | 0x92 | 0x97 | 0x99 | 0x9F | 0xA0 | 0xA1 | 0xA6 | 0xA7 | 0xA9 | 0xAA);
    let numeric_game = matches!(attr, 0x1B | 0x31 | 0x02 | 0x14 | 0x15 | 0x3D | 0x5A | 0x78 | 0x76 | 0x86 | 0x9A | 0x9B | 0x9D | 0x9E);
    match kind {
        Kind::Game => match attr {
            0x42 => Some(Kind::Camera), 0x4A | 0x51 | 0x52 => None, 0x91 => Some(Kind::ShortPtr),
            _ if numeric_game => Some(Kind::Number), _ => Some(Kind::Game),
        },
        Kind::Instance => match attr {
            0x0C => Some(Kind::Spline), 0x1D => Some(Kind::Animate), 0x21 => Some(Kind::AnimateTexture),
            0x7E => Some(Kind::Sound), 5 => Some(Kind::Vec3), 9 => Some(Kind::Rot3d),
            _ if numeric_instance => Some(Kind::Number), _ => Some(Kind::Instance),
        },
        Kind::Event | Kind::SavedEvent if attr == 3 => Some(Kind::ShortPtr),
        Kind::Vec3 if matches!(attr, 6..=8) => Some(Kind::Number),
        _ => Some(kind),
    }
}

pub(crate) fn attr_result_kind(kind: Kind, attr: u16) -> Kind {
    attr_result(kind, attr).unwrap_or(kind)
}

pub(crate) fn attr_kind_transform(kind: Kind, attr: u16) -> Option<Kind> {
    let next = attr_result(kind, attr)?;
    (next != kind && matches!(next, Kind::Camera | Kind::Spline | Kind::Animate | Kind::AnimateTexture | Kind::Sound)).then_some(next)
}

fn take<'a>(words: &'a [i16], at: &mut usize, word: usize, opcode: u16, count: usize) -> Result<&'a [i16], EventDecodeError> {
    if *at + count > words.len() { return Err(EventDecodeError::TruncatedInline { word, opcode, needed: count }); }
    let slice = &words[*at..*at + count]; *at += count; Ok(slice)
}
fn pop(stack: &mut Vec<Kind>, count: usize, word: usize, opcode: u16) -> Result<(), EventDecodeError> {
    if stack.len() < count { return Err(EventDecodeError::StackUnderflow { word, opcode, needed: count, have: stack.len() }); }
    stack.truncate(stack.len() - count); Ok(())
}

pub fn decode(data: &[u8], signal: &EventSignal, record: &EventRecord) -> Result<Vec<Step>, EventDecodeError> {
    let start = record.bytecode_offset as usize; let len = usize::from(record.length_words);
    len.checked_mul(2).and_then(|n| start.checked_add(n)).filter(|&end| start < data.len() && end <= data.len())
        .ok_or(EventDecodeError::BytecodeOutOfRange(record.bytecode_offset))?;
    let words: Vec<i16> = (0..len).map(|i| i16::from_le_bytes([data[start + i * 2], data[start + i * 2 + 1]])).collect();
    let (mut stack, mut steps, mut at): (Vec<Kind>, Vec<Step>, usize) = (Vec::new(), Vec::new(), 0);
    while at < len {
        let pos = at; let opcode = words[at] as u16; at += 1;
        let op = match opcode {
            1 => { let index = take(&words, &mut at, pos, opcode, 1)?[0] as u16; let kind = descriptor_kind(data, signal, index)?; stack.push(kind); StepOp::PushObj { index, kind } }
            2 => {
                if stack.is_empty() { return Err(EventDecodeError::StackUnderflow { word: pos, opcode, needed: 1, have: 0 }); }
                let target = *stack.last().expect("non-empty"); let attr = take(&words, &mut at, pos, opcode, 1)?[0] as u16;
                let inline = take(&words, &mut at, pos, opcode, attr_cc(target, attr))?.to_vec();
                match attr_result(target, attr) { None => { stack.pop(); }, Some(kind) => *stack.last_mut().expect("non-empty") = kind }
                StepOp::Attr { target, attr, inline }
            }
            3 => { pop(&mut stack, 2, pos, opcode)?; StepOp::Assign }
            4 | 0x17 | 0x20 => { pop(&mut stack, 2, pos, opcode)?; stack.push(Kind::Number); StepOp::Compare(match opcode { 4 => "==", 0x17 => "!=", _ => "&" }) }
            5 => { if !stack.is_empty() { stack.pop(); } StepOp::Apply }
            6 | 8 | 0xB | 0x19 | 0x1A | 0x1B => StepOp::Nop(opcode),
            7 | 9 | 0xA => { steps.push(Step { word: pos, op: StepOp::End }); return Ok(steps); }
            0xC => { let value = take(&words, &mut at, pos, opcode, 1)?[0]; stack.push(Kind::Number); StepOp::PushConst(value) }
            0xD | 0xE | 0xF | 0x10 | 0x13 | 0x14 | 0x15 | 0x16 | 0x18 => {
                let op = match opcode { 0xD => 1, 0xE => 2, 0xF => 3, 0x10 => 4, 0x13 => 6, 0x14 => 8, 0x15 => 7, 0x16 => 9, _ => 5 };
                pop(&mut stack, 2, pos, opcode)?; stack.push(Kind::Number); StepOp::Math { op }
            }
            // One more, one less: what is on top takes the new value.
            0x11 | 0x12 => { pop(&mut stack, 1, pos, opcode)?; StepOp::DupEq(opcode) }
            0x1C => { stack.push(Kind::Game); StepOp::PushGame }
            0x1D => { stack.push(Kind::Instance); StepOp::PushPlayer }
            0x1E => { let index = take(&words, &mut at, pos, opcode, 1)?[0] as u16; stack.push(Kind::List); StepOp::PushList(index) }
            0x1F => StepOp::Block,
            _ => return Err(EventDecodeError::UnknownOpcode { word: pos, opcode }),
        };
        steps.push(Step { word: pos, op });
    }
    Err(EventDecodeError::MissingEnd)
}

fn format_step(step: &Step) -> String {
    let text = match &step.op {
        StepOp::PushObj { index, kind } => format!("pushobj {index} {}", kind.as_str()),
        StepOp::Attr { target, attr, inline } => { let mut s = format!("attr {} 0x{attr:X}", target.as_str()); for value in inline { s.push_str(&format!(" {value}")); } s }
        StepOp::Assign => "assign".to_string(), StepOp::Compare(op) => format!("compare {op}"), StepOp::Apply => "apply".to_string(),
        StepOp::PushConst(value) => format!("pushconst {value}"), StepOp::Math { op } => format!("math {op}"),
        StepOp::DupEq(opcode) => format!("dupeq {opcode}"), StepOp::PushGame => "pushgame".to_string(),
        StepOp::PushPlayer => "pushplayer".to_string(), StepOp::PushList(index) => format!("pushlist {index}"),
        StepOp::Block => "block".to_string(), StepOp::Nop(opcode) => format!("nop {opcode}"), StepOp::End => "end".to_string(),
    };
    format!("  [{}] {text}", step.word)
}

pub fn render(file_stem: &str, data: &[u8], script: &EventScript) -> (Vec<String>, usize, usize) {
    let mut lines = vec![format!("event decode: file={file_stem} signals={}", script.signals.len())];
    let (mut decoded, mut failed) = (0usize, 0usize);
    for (si, signal) in script.signals.iter().enumerate() {
        lines.push(format!("signal={si} id={} ctrl={} slots={}", signal.id, signal.control, signal.slot_count()));
        for slot in 0..signal.slot_count() {
            for (source, records) in [("condition", &signal.conditions), ("action", &signal.actions)] {
                let Some(Some(record)) = records.get(slot) else { continue; };
                lines.push(format!("slot={slot} source={source} record=0x{:X} words={}", record.record_offset, record.length_words));
                match decode(data, signal, record) {
                    Ok(steps) => { decoded += 1; lines.extend(steps.iter().map(format_step)); }
                    Err(error) => { failed += 1; lines.push(format!("  error: {error}")); }
                }
            }
        }
    }
    (lines, decoded, failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_script::EventScript;

    const DESC_TABLE: usize = 0x100; const DESC_BASE: usize = 0x200; const BC_AT: usize = 0x40;
    fn put_u32(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at + 4].copy_from_slice(&value.to_le_bytes()); }
    fn base(types: &[i16]) -> Vec<u8> {
        let mut data = vec![0u8; 0x300];
        for (i, &ty) in types.iter().enumerate() { let at = DESC_BASE + i * 0x10; put_u32(&mut data, DESC_TABLE + i * 4, at as u32); data[at..at + 2].copy_from_slice(&ty.to_le_bytes()); }
        data
    }
    fn put_words(data: &mut [u8], at: usize, words: &[i16]) { for (i, w) in words.iter().enumerate() { data[at + i * 2..at + i * 2 + 2].copy_from_slice(&w.to_le_bytes()); } }
    fn signal(descriptor_table: u32) -> EventSignal { EventSignal { signal_offset: 0x20, control: -1, id: 7, current_stream: 0, descriptor_table, conditions: Vec::new(), actions: Vec::new() } }
    fn record(length_words: u16) -> EventRecord { EventRecord { record_offset: 0, length_words, flags: 0, bytecode_offset: BC_AT as u32 } }
    fn run_data(mut data: Vec<u8>, words: &[i16]) -> Result<Vec<Step>, EventDecodeError> { put_words(&mut data, BC_AT, words); decode(&data, &signal(DESC_TABLE as u32), &record(words.len() as u16)) }
    fn run(types: &[i16], words: &[i16]) -> Result<Vec<Step>, EventDecodeError> { run_data(base(types), words) }

    #[test]
    fn decodes_all_opcode_groups_through_end() {
        let words = [1,0, 0x1C, 0x1D, 0x1E,2, 0x1F, 0x0C,7, 0x0C,8, 4, 0xD, 0x17, 0x20, 3, 0x1C, 0x11, 0x1C, 0x12, 5, 7];
        let steps = run(&[1], &words).expect("synthetic stream");
        assert_eq!(steps.len(), 18);
        assert_eq!(steps[0], Step { word: 0, op: StepOp::PushObj { index: 0, kind: Kind::Instance } });
        assert_eq!(steps[1].op, StepOp::PushGame); assert_eq!(steps[2].op, StepOp::PushPlayer);
        assert_eq!(steps[3].op, StepOp::PushList(2)); assert_eq!(steps[4].op, StepOp::Block);
        assert_eq!(steps[5].op, StepOp::PushConst(7)); assert_eq!(steps[6].op, StepOp::PushConst(8));
        assert_eq!(steps[7].op, StepOp::Compare("==")); assert_eq!(steps[8].op, StepOp::Math { op: 1 });
        assert_eq!(steps[9].op, StepOp::Compare("!=")); assert_eq!(steps[10].op, StepOp::Compare("&"));
        assert_eq!(steps[11].op, StepOp::Assign); assert_eq!(steps[13].op, StepOp::DupEq(0x11));
        assert_eq!(steps[15].op, StepOp::DupEq(0x12)); assert_eq!(steps[16].op, StepOp::Apply);
        assert_eq!(steps[17], Step { word: 21, op: StepOp::End });
    }

    #[test]
    fn nops_math_ops_and_empty_apply() {
        for op in [6u16, 8, 0xB, 0x19, 0x1A, 0x1B] {
            assert_eq!(run(&[], &[op as i16, 7]).expect("nop"), vec![Step { word: 0, op: StepOp::Nop(op) }, Step { word: 1, op: StepOp::End }]);
        }
        for (opcode, op) in [(0xD, 1u8), (0xE, 2), (0xF, 3), (0x10, 4), (0x13, 6), (0x14, 8), (0x15, 7), (0x16, 9), (0x18, 5)] {
            let words = [0x0C, 1, 0x0C, 2, opcode as i16, 7];
            let steps = run(&[], &words).expect("math"); assert_eq!(steps[steps.len() - 2].op, StepOp::Math { op });
        }
        assert_eq!(run(&[], &[5, 7]).expect("empty apply").first().map(|s| &s.op), Some(&StepOp::Apply));
    }

    #[test]
    fn a_sound_fades_with_two_words_and_one_more_takes_its_target() {
        let steps = run(&[1], &[1,0, 2,0x7E,0, 2,0x80,100,40, 5, 7]).expect("pitch");
        assert_eq!(steps[2].op, StepOp::Attr { target: Kind::Sound, attr: 0x80, inline: vec![100, 40] });
        let steps = run(&[3], &[1,0, 2,3,1, 0x11, 1,0, 2,3,1, 0x12, 7]).expect("one more and one less");
        assert_eq!((&steps[2].op, &steps[5].op), (&StepOp::DupEq(0x11), &StepOp::DupEq(0x12)));
    }

    #[test]
    fn attr_cc_and_kind_transforms() {
        let steps = run(&[1], &[1,0, 2,0x7E, 0x1234, 7]).expect("instance attr");
        assert_eq!(steps[1].op, StepOp::Attr { target: Kind::Instance, attr: 0x7E, inline: vec![0x1234] });
        let steps = run(&[1], &[1,0, 2,0x7E, 1, 2,0x7E, 7]).expect("instance to sound");
        assert_eq!(steps[2].op, StepOp::Attr { target: Kind::Sound, attr: 0x7E, inline: vec![] });
        let steps = run(&[], &[0x1C, 2,0x4A, 11,22, 7]).expect("game pop attr");
        assert_eq!(steps[1].op, StepOp::Attr { target: Kind::Game, attr: 0x4A, inline: vec![11,22] });
        let steps = run(&[], &[0x1C, 2,0x42, 2,0x5D, 2,3, 7]).expect("game to camera");
        assert_eq!(steps[1].op, StepOp::Attr { target: Kind::Game, attr: 0x42, inline: vec![] });
        assert_eq!(steps[2].op, StepOp::Attr { target: Kind::Camera, attr: 0x5D, inline: vec![2,3] });
        let steps = run(&[], &[0x1C, 2,0x76, 2,0x7E, 7]).expect("game to number");
        assert_eq!(steps[2].op, StepOp::Attr { target: Kind::Number, attr: 0x7E, inline: vec![] });
        let steps = run(&[3], &[1,0, 2,3,9, 2,0x99, 7]).expect("event var attr");
        assert_eq!(steps[1].op, StepOp::Attr { target: Kind::Event, attr: 3, inline: vec![9] });
        assert_eq!(steps[2].op, StepOp::Attr { target: Kind::ShortPtr, attr: 0x99, inline: vec![] });
        let steps = run(&[1], &[1,0, 2,5, 2,0x19, 640,1280,1280, 0x1D, 2,5, 4, 5, 7]).expect("a box around a place");
        assert_eq!(steps[2].op, StepOp::Attr { target: Kind::Vec3, attr: 0x19, inline: vec![640, 1280, 1280] });
        assert_eq!((&steps[5].op, steps.len()), (&StepOp::Compare("=="), 8));
        let steps = run(&[3], &[1,0, 2,0x1A, 5, 7]).expect("event arm attr");
        assert_eq!(steps[1].op, StepOp::Attr { target: Kind::Event, attr: 0x1A, inline: vec![] });
    }

    #[test]
    fn descriptor_kinds_and_malformed_inputs_are_typed_errors() {
        let types = [1i16, 2, 3, 4, 5, 6, 7]; let mut words = Vec::new();
        for i in 0..types.len() as i16 { words.push(1); words.push(i); } words.push(7);
        let steps = run(&types, &words).expect("typed descriptors");
        let kinds: Vec<Kind> = steps[..types.len()].iter().map(|s| match s.op { StepOp::PushObj { kind, .. } => kind, _ => panic!("pushobj") }).collect();
        assert_eq!(kinds, vec![Kind::Instance, Kind::SubList, Kind::Event, Kind::TGroup, Kind::Ins1, Kind::Signal, Kind::VmObject]);
        let unknown = run(&[], &[0x33, 7]).unwrap_err();
        assert_eq!(unknown, EventDecodeError::UnknownOpcode { word: 0, opcode: 0x33 });
        assert!(unknown.to_string().contains("0x0033") && unknown.to_string().contains("word 0"));
        assert_eq!(run(&[], &[0x0C]).unwrap_err(), EventDecodeError::TruncatedInline { word: 0, opcode: 0x0C, needed: 1 });
        assert_eq!(run(&[], &[6]).unwrap_err(), EventDecodeError::MissingEnd);
        assert!(matches!(run(&[], &[3, 7]).unwrap_err(), EventDecodeError::StackUnderflow { word: 0, opcode: 3, needed: 2, have: 0 }));
        assert!(matches!(run(&[], &[2, 0x7E, 7]).unwrap_err(), EventDecodeError::StackUnderflow { word: 0, opcode: 2, needed: 1, have: 0 }));
        assert!(matches!(run(&[], &[4, 7]).unwrap_err(), EventDecodeError::StackUnderflow { word: 0, opcode: 4, needed: 2, have: 0 }));
        assert_eq!(run(&[9], &[1, 0, 7]).unwrap_err(), EventDecodeError::UnknownDescriptorType { index: 0, value: 9 });
        let mut data = base(&[1]); put_u32(&mut data, DESC_TABLE, 0);
        assert_eq!(run_data(data, &[1, 0, 7]).unwrap_err(), EventDecodeError::DescriptorEntryZero(0));
        assert!(matches!(run(&[1], &[1, 1000, 7]).unwrap_err(), EventDecodeError::DescriptorEntryOutOfRange { index: 1000, .. }));
        let mut data = base(&[1]); put_words(&mut data, BC_AT, &[1, 0, 7]);
        assert_eq!(decode(&data, &signal(0), &record(3)).unwrap_err(), EventDecodeError::DescriptorTableOutOfRange(0));
        let far = EventRecord { record_offset: 0, length_words: 3, flags: 0, bytecode_offset: 0x3FFF };
        assert_eq!(decode(&data, &signal(DESC_TABLE as u32), &far).unwrap_err(), EventDecodeError::BytecodeOutOfRange(0x3FFF));
    }

    #[test]
    fn render_prints_headers_slots_steps_and_failures() {
        let mut data = base(&[]); put_words(&mut data, BC_AT, &[0x0C, 5, 7]); put_words(&mut data, BC_AT + 0x20, &[0x33, 7]);
        let good = EventRecord { record_offset: 0x100, length_words: 3, flags: 0, bytecode_offset: BC_AT as u32 };
        let bad = EventRecord { record_offset: 0x108, length_words: 2, flags: 0, bytecode_offset: (BC_AT + 0x20) as u32 };
        let script = EventScript { signals: vec![EventSignal { signal_offset: 0x20, control: -3, id: 42, current_stream: 0, descriptor_table: DESC_TABLE as u32, conditions: vec![Some(good), None], actions: vec![Some(bad), None] }] };
        let (lines, decoded, failed) = render("TEST1", &data, &script);
        assert_eq!((decoded, failed), (1, 1));
        assert_eq!(lines, vec![
            "event decode: file=TEST1 signals=1", "signal=0 id=42 ctrl=-3 slots=2",
            "slot=0 source=condition record=0x100 words=3", "  [0] pushconst 5", "  [2] end",
            "slot=0 source=action record=0x108 words=2", "  error: unknown opcode 0x0033 at word 0",
        ].into_iter().map(String::from).collect::<Vec<_>>());
    }
}
