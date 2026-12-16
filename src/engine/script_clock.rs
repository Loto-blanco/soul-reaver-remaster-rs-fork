//! The cutscene script's action schedule on the 60 Hz engine clock.
//!
//! Confirmed against the original (`docs/notes/event-binding.md`): a timer `n`
//! resumes `2n` ticks later; a voice statement reserves one tick for the start
//! confirmation and only waits when a previous voice is still playing. Timers
//! therefore keep running while a voice plays.

use crate::event_decode::Kind;
use crate::event_vm::{EventAction, Value};

/// One action with the tick at which the original runs it.
pub struct Scheduled<'a> {
    pub tick: u64,
    pub action: &'a EventAction,
}

/// Walk `actions` in order. `voice_ticks(id)` returns the number of 60 Hz ticks
/// the voice lasts (`ceil(duration_ms * 60 / 1000)`); `None` fails the schedule.
pub fn schedule<'a>(
    actions: &'a [EventAction],
    mut voice_ticks: impl FnMut(i32) -> Option<u64>,
) -> Option<Vec<Scheduled<'a>>> {
    let mut out = Vec::with_capacity(actions.len());
    let (mut clock, mut voice_end) = (0u64, 0u64);
    for action in actions {
        if action.target.kind == Kind::Game {
            match (action.attr, &action.value) {
                (0x31, _) => {
                    let delay = action.inline.first().copied().unwrap_or(-1);
                    if delay >= 0 {
                        out.push(Scheduled { tick: clock, action });
                        clock = clock.saturating_add(2 * delay as u64);
                        continue;
                    }
                }
                (0x76, Some(Value::Number(id))) => {
                    let start = clock.max(voice_end);
                    let duration = voice_ticks(*id)?;
                    out.push(Scheduled { tick: start, action });
                    voice_end = start.saturating_add(duration);
                    clock = start.saturating_add(1);
                    continue;
                }
                _ => {}
            }
        }
        out.push(Scheduled { tick: clock, action });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event_decode::Kind;
    use crate::event_vm::{ObjId, ObjRef};

    fn action(attr: u16, inline: &[i16], value: Option<Value>) -> EventAction {
        EventAction { tick: 0, target: ObjRef { kind: Kind::Game, id: ObjId::Game }, attr, inline: inline.to_vec(), value }
    }

    #[test]
    fn timers_run_with_voices_and_a_later_voice_waits_for_the_previous_one() {
        let actions = vec![
            action(0x31, &[90], None),
            action(0x31, &[100], None),
            action(0x76, &[], Some(Value::Number(1))),
            action(0x31, &[100], None),
            action(0x76, &[], Some(Value::Number(2))),
            action(0x76, &[], Some(Value::Number(3))),
        ];
        let ticks = |id: i32| match id { 1 => Some(100), 2 => Some(200), _ => Some(50) };
        let planned: Vec<u64> = schedule(&actions, ticks).expect("schedule").iter().map(|item| item.tick).collect();
        assert_eq!(planned, vec![0, 180, 380, 381, 581, 781]);
        assert!(schedule(&[action(0x76, &[], Some(Value::Number(1)))], |_| None).is_none());
    }
}
