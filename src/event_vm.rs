//! Read-only dry-run evaluator for armed event-script action records (EVENT VM).
//! See `docs/notes/event-vm.md`: value/action model and limits; no playback.
use std::fmt;
use crate::event_decode::{attr_kind_transform, attr_result_kind, Kind, Step, StepOp};
/// Each timer unit lasts two 60 Hz ticks (authored frame unit 0x1000, tick delta 0x800; INFERRED).
pub const TICKS_PER_TIMER_UNIT: u64 = 2;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum ObjId { Desc(u16), Player, Game, List(u16), None }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjRef { pub kind: Kind, pub id: ObjId }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Number(i32),
    Object(ObjRef),
    AttrRef { target: ObjRef, attr: u16, inline: Vec<i16>, kind: Kind },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventAction { pub tick: u64, pub target: ObjRef, pub attr: u16, pub inline: Vec<i16>, pub value: Option<Value> }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRun { pub signal_id: i16, pub actions: Vec<EventAction>, pub ticks: u64, pub ended: bool }
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventVmError {
    StackUnderflow { word: usize }, AttrNotOnObject { word: usize }, AssignTargetNotRef { word: usize },
    ApplyNotAction { word: usize }, CompareNeedsNumbers { word: usize }, BadTimer { word: usize },
    UnsupportedStep { word: usize, opcode: String },
}
impl fmt::Display for EventVmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StackUnderflow { word } => write!(f, "stack underflow at word {word}"),
            Self::AttrNotOnObject { word } => write!(f, "attr at word {word} needs an object, not a number"),
            Self::AssignTargetNotRef { word } => write!(f, "assign target at word {word} is not an attribute reference"),
            Self::ApplyNotAction { word } => write!(f, "apply at word {word} is not an attribute action"),
            Self::CompareNeedsNumbers { word } => write!(f, "compare at word {word} needs two numbers"),
            Self::BadTimer { word } => write!(f, "timer at word {word} has a missing or negative delay"),
            Self::UnsupportedStep { word, opcode } => write!(f, "unsupported step {opcode} at word {word}"),
        }
    }
}
impl std::error::Error for EventVmError {}
#[allow(dead_code)]
impl EventVmError { pub fn exit_code(&self) -> u8 { 1 } }
fn emit(action: EventAction, actions: &mut Vec<EventAction>, tick: &mut u64, word: usize) -> Result<(), EventVmError> {
    if action.target.kind == Kind::Game && action.attr == 0x31 {
        let delay = match action.inline.first() {
            Some(&n) if n >= 0 => n as u64,
            _ => return Err(EventVmError::BadTimer { word }),
        };
        *tick += TICKS_PER_TIMER_UNIT * delay;
    }
    actions.push(action);
    Ok(())
}
pub fn run(signal_id: i16, steps: &[Step]) -> Result<EventRun, EventVmError> {
    let (mut stack, mut actions, mut tick, mut ended): (Vec<Value>, Vec<EventAction>, u64, bool) = (Vec::new(), Vec::new(), 0, false);
    for step in steps {
        let word = step.word;
        match &step.op {
            StepOp::PushObj { index, kind } => stack.push(Value::Object(ObjRef { kind: *kind, id: ObjId::Desc(*index) })),
            StepOp::PushGame => stack.push(Value::Object(ObjRef { kind: Kind::Game, id: ObjId::Game })),
            StepOp::PushPlayer => stack.push(Value::Object(ObjRef { kind: Kind::Instance, id: ObjId::Player })),
            StepOp::PushList(i) => stack.push(Value::Object(ObjRef { kind: Kind::List, id: ObjId::List(*i) })),
            StepOp::PushConst(v) => stack.push(Value::Number(i32::from(*v))),
            StepOp::Attr { attr, inline, .. } => {
                let top = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let value = match top {
                    Value::Object(obj) => match attr_kind_transform(obj.kind, *attr) {
                        Some(next) => Value::Object(ObjRef { kind: next, id: obj.id }),
                        None => Value::AttrRef { target: obj, attr: *attr, inline: inline.clone(), kind: attr_result_kind(obj.kind, *attr) },
                    },
                    Value::AttrRef { target, kind, .. } => {
                        Value::AttrRef { target, attr: *attr, inline: inline.clone(), kind: attr_result_kind(kind, *attr) }
                    }
                    Value::Number(_) => return Err(EventVmError::AttrNotOnObject { word }),
                };
                stack.push(value);
            }
            StepOp::Assign => {
                let value = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let target = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let Value::AttrRef { target, attr, inline, .. } = target else {
                    return Err(EventVmError::AssignTargetNotRef { word });
                };
                emit(EventAction { tick, target, attr, inline, value: Some(value) }, &mut actions, &mut tick, word)?;
            }
            StepOp::Apply => {
                if let Some(top) = stack.pop() {
                    let Value::AttrRef { target, attr, inline, .. } = top else {
                        return Err(EventVmError::ApplyNotAction { word });
                    };
                    emit(EventAction { tick, target, attr, inline, value: None }, &mut actions, &mut tick, word)?;
                }
            }
            StepOp::Compare(op) => {
                let b = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let a = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let (Value::Number(a), Value::Number(b)) = (a, b) else {
                    return Err(EventVmError::CompareNeedsNumbers { word });
                };
                let result = match *op { "==" => a == b, "<" => a < b, "!=" => a != b, "&" => (a & b) != 0, _ => false };
                stack.push(Value::Number(i32::from(result)));
            }
            StepOp::End => { ended = true; break; }
            StepOp::Nop(_) => {}
            StepOp::Math { op } => {
                let b = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let a = stack.pop().ok_or(EventVmError::StackUnderflow { word })?;
                let (Value::Number(a), Value::Number(b)) = (a, b) else {
                    return Err(EventVmError::UnsupportedStep { word, opcode: format!("math {op} on non-numbers") });
                };
                let value = match *op {
                    1 => a.wrapping_add(b),
                    2 => a.wrapping_sub(b),
                    3 => a.wrapping_mul(b),
                    4 => if b == 0 { 0 } else { a / b },
                    5 => if b == 0 { 0 } else { a.rem_euclid(b) },
                    6 => i32::from(a > b),
                    7 => i32::from(a < b),
                    8 => i32::from(a >= b),
                    9 => i32::from(a <= b),
                    10 | 11 => i32::from((a == b) == (*op == 10)),
                    12 => i32::from(a & b != 0),
                    _ => return Err(EventVmError::UnsupportedStep { word, opcode: format!("math {op}") }),
                };
                stack.push(Value::Number(value));
            }
            StepOp::DupEq(opcode) => return Err(EventVmError::UnsupportedStep { word, opcode: format!("dupeq 0x{opcode:X}") }),
            StepOp::Block => return Err(EventVmError::UnsupportedStep { word, opcode: "block".to_string() }),
        }
    }
    Ok(EventRun { signal_id, actions, ticks: tick, ended })
}
fn render_obj(obj: ObjRef) -> String {
    match obj.id {
        ObjId::Desc(index) => format!("desc{index}"), ObjId::Player => "player".to_string(),
        ObjId::Game => "game".to_string(), ObjId::List(index) => format!("list{index}"), ObjId::None => "none".to_string(),
    }
}
fn render_value(value: &Value) -> String {
    match value {
        Value::Number(n) => n.to_string(),
        Value::Object(obj) => render_obj(*obj),
        Value::AttrRef { target, attr, .. } => format!("{}.0x{attr:X}", render_obj(*target)),
    }
}
fn fallback(action: &EventAction) -> String {
    let mut line = format!("{} 0x{:X}", action.target.kind.as_str(), action.attr);
    for word in &action.inline { line.push_str(&format!(" {word}")); }
    if let Some(value) = &action.value { line.push_str(&format!(" = {}", render_value(value))); }
    line
}
pub fn action_line(action: &EventAction) -> String {
    let value = || action.value.as_ref().map_or_else(|| "?".to_string(), render_value);
    match (action.target.kind, action.attr, &action.value) {
        (Kind::Game, 0x76, Some(Value::Number(n))) => format!("voice {n}"),
        (Kind::Game, 0x31, _) => format!("timer {}", action.inline.first().map_or_else(|| "?".to_string(), |n| n.to_string())),
        (Kind::Game, 0x96, Some(Value::Number(n))) => format!("movie {n}"),
        (Kind::Camera, 0x10, _) => format!("camera mode {}", value()),
        (Kind::Camera, 0x43, _) => format!("camera smooth {}", value()),
        (Kind::Camera, 0x44, _) => format!("camera focus1 {}", value()),
        (Kind::Camera, 0x45, _) => format!("camera focus2 {}", value()),
        (Kind::Camera, 0x47, _) => format!("camera distance {}", value()),
        (Kind::Camera, 0x48, _) => "camera restore".to_string(),
        (Kind::Camera, 0x09 | 0x46, _) => format!("camera tilt {}", value()),
        (Kind::Camera, 0x68 | 0x69, _) => format!("camera roll {}", value()),
        (Kind::Animate, 0x65, _) => format!("animate host {}", value()),
        (Kind::Animate, 0x1E, _) => format!("animate index {}", value()),
        (Kind::Animate, 0x66, _) => format!("animate end_frame {}", value()),
        (Kind::Animate, 0x0F | 0x28, _) => format!("animate start {}", value()),
        (Kind::Animate, 0x29, _) => "animate play".to_string(),
        (Kind::Animate, 0x2A, _) => "animate play_mode2".to_string(),
        (Kind::Animate, 0x6B, _) => "animate commit".to_string(),
        (Kind::Animate, 0x0E, _) => "animate stop".to_string(),
        _ => fallback(action),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn s(op: StepOp) -> Step { Step { word: 0, op } }
    fn attr(kind: Kind, attr: u16, inline: &[i16]) -> Step { s(StepOp::Attr { target: kind, attr, inline: inline.to_vec() }) }
    fn game() -> Step { s(StepOp::PushGame) }
    fn camera() -> Vec<Step> { vec![game(), attr(Kind::Game, 0x42, &[])] }
    fn camera_action(mode: i16) -> Vec<Step> {
        let mut steps = camera();
        steps.extend([attr(Kind::Camera, 0x10, &[]), s(StepOp::PushConst(mode)), s(StepOp::Assign), s(StepOp::Apply), s(StepOp::End)]);
        steps
    }
    #[test]
    fn camera_transform_assign_yields_one_camera_action() {
        let out = run(5, &camera_action(5)).expect("synthetic camera chain");
        assert_eq!(out.signal_id, 5);
        assert_eq!(out.actions.len(), 1);
        assert_eq!(out.actions[0].target.kind, Kind::Camera);
        assert_eq!(out.actions[0].attr, 0x10);
        assert_eq!(action_line(&out.actions[0]), "camera mode 5");
        assert!(out.ended && out.ticks == 0);
    }
    #[test]
    fn timer_advances_and_next_action_lands_at_180() {
        let steps = vec![
            game(), attr(Kind::Game, 0x31, &[90]), s(StepOp::Apply),
            game(), attr(Kind::Game, 0x42, &[]), attr(Kind::Camera, 0x10, &[]), s(StepOp::PushConst(5)), s(StepOp::Assign), s(StepOp::Apply), s(StepOp::End),
        ];
        let out = run(1, &steps).expect("timer then camera");
        assert_eq!(out.actions.len(), 2);
        assert_eq!((out.actions[0].tick, action_line(&out.actions[0]).as_str()), (0, "timer 90"));
        assert_eq!((out.actions[1].tick, action_line(&out.actions[1]).as_str()), (180, "camera mode 5"));
        assert_eq!(out.ticks, 180);
    }
    #[test]
    fn voice_does_not_advance_ticks() {
        let steps = vec![game(), attr(Kind::Game, 0x76, &[]), s(StepOp::PushConst(284)), s(StepOp::Assign), s(StepOp::Apply), s(StepOp::End)];
        let out = run(2, &steps).expect("voice action");
        assert_eq!(out.actions.len(), 1);
        assert_eq!(action_line(&out.actions[0]), "voice 284");
        assert_eq!(out.ticks, 0);
    }
    #[test]
    fn focus_assigns_object_value() {
        let mut steps = camera();
        steps.extend([attr(Kind::Camera, 0x44, &[]), s(StepOp::PushObj { index: 1, kind: Kind::Instance }), s(StepOp::Assign), s(StepOp::Apply), s(StepOp::End)]);
        let out = run(3, &steps).expect("focus action");
        assert_eq!(out.actions[0].value, Some(Value::Object(ObjRef { kind: Kind::Instance, id: ObjId::Desc(1) })));
        assert_eq!(action_line(&out.actions[0]), "camera focus1 desc1");
    }
    #[test]
    fn animate_play_and_attr_query_via_apply() {
        let steps = vec![
            s(StepOp::PushPlayer), attr(Kind::Instance, 0x1D, &[]), attr(Kind::Animate, 0x29, &[]), s(StepOp::Apply),
            s(StepOp::PushPlayer), attr(Kind::Instance, 0x4E, &[]), s(StepOp::Apply), s(StepOp::End),
        ];
        let out = run(4, &steps).expect("animate and query");
        assert_eq!(out.actions.len(), 2);
        assert_eq!(action_line(&out.actions[0]), "animate play");
        assert_eq!((out.actions[1].target.id, out.actions[1].value.clone()), (ObjId::Player, None));
        assert_eq!(action_line(&out.actions[1]), "Instance 0x4E");
    }
    #[test]
    fn read_to_write_keeps_target_and_attr_ref_value() {
        let steps = vec![
            s(StepOp::PushPlayer), attr(Kind::Instance, 0x4C, &[]),
            s(StepOp::PushObj { index: 0, kind: Kind::Instance }), attr(Kind::Instance, 5, &[]),
            s(StepOp::Assign), s(StepOp::Apply), s(StepOp::End),
        ];
        let out = run(6, &steps).expect("read to write");
        let action = &out.actions[0];
        assert_eq!((action.target.kind, action.target.id, action.attr), (Kind::Instance, ObjId::Player, 0x4C));
        assert_eq!(action.value, Some(Value::AttrRef {
            target: ObjRef { kind: Kind::Instance, id: ObjId::Desc(0) }, attr: 5, inline: Vec::new(), kind: Kind::Vec3,
        }));
        assert_eq!(action_line(action), "Instance 0x4C = desc0.0x5");
    }
    #[test]
    fn ended_flag_and_compare_numbers() {
        let done = run(1, &[s(StepOp::PushConst(2)), s(StepOp::PushConst(3)), s(StepOp::Compare("&")), s(StepOp::End)]).expect("compare");
        assert!(done.ended);
        assert_eq!(done.actions.len(), 0);
        let open = run(1, &[s(StepOp::PushList(3)), s(StepOp::Nop(6))]).expect("no end");
        assert!(!open.ended);
    }
    #[test]
    fn typed_errors_cover_bad_stacks_and_steps() {
        let underflow = run(0, &[attr(Kind::Game, 0x10, &[])]).unwrap_err();
        assert_eq!(underflow, EventVmError::StackUnderflow { word: 0 });
        let not_object = run(0, &[s(StepOp::PushConst(1)), attr(Kind::Instance, 5, &[])]).unwrap_err();
        assert_eq!(not_object, EventVmError::AttrNotOnObject { word: 0 });
        let not_ref = run(0, &[s(StepOp::PushConst(1)), s(StepOp::PushObj { index: 0, kind: Kind::Instance }), s(StepOp::Assign)]).unwrap_err();
        assert_eq!(not_ref, EventVmError::AssignTargetNotRef { word: 0 });
        let not_action = run(0, &[s(StepOp::PushConst(1)), s(StepOp::Apply)]).unwrap_err();
        assert_eq!(not_action, EventVmError::ApplyNotAction { word: 0 });
        let not_numbers = run(0, &[s(StepOp::PushConst(1)), s(StepOp::PushObj { index: 0, kind: Kind::Instance }), s(StepOp::Compare("=="))]).unwrap_err();
        assert_eq!(not_numbers, EventVmError::CompareNeedsNumbers { word: 0 });
        let timer = run(0, &[game(), attr(Kind::Game, 0x31, &[-3]), s(StepOp::Apply)]).unwrap_err();
        assert_eq!(timer, EventVmError::BadTimer { word: 0 });
        for op in [StepOp::Block, StepOp::DupEq(0x11)] {
            assert!(matches!(run(0, &[s(op)]).unwrap_err(), EventVmError::UnsupportedStep { word: 0, .. }));
        }
        assert_eq!(EventVmError::StackUnderflow { word: 4 }.exit_code(), 1);
        assert!(EventVmError::BadTimer { word: 4 }.to_string().contains("word 4"));
    }
}
