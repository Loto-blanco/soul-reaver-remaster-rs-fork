//! Which armed event signal a unit's script starts (`docs/notes/event-binding.md`).
//!
//! An armed signal (`control < 0`) is idle while its `current stream` byte is
//! zero. A positive-control monitor signal arms it from its own script: an
//! Event reference (descriptor type 3) names the target by its control value,
//! and attribute `0x1A` on that Event object sets the target's stream byte to
//! one. This module reads that link and returns the armed signal and its first
//! action record; when no monitor resolves, the first armed signal is used.
//! Read-only: nothing is written.

use crate::event_decode::{self, Kind};
use crate::event_script::{EventRecord, EventScript, EventSignal};
use crate::event_vm::{self, ObjId};

/// The control value stored in a type-3 (Event) descriptor at `index`.
fn event_control_value(data: &[u8], signal: &EventSignal, index: u16) -> Option<i16> {
    let table = signal.descriptor_table as usize;
    if table == 0 {
        return None;
    }
    let entry_at = table.checked_add(usize::from(index) * 4)?;
    let entry = data.get(entry_at..entry_at.checked_add(4)?)?;
    let offset = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
    if offset == 0 {
        return None;
    }
    let kind = i16::from_le_bytes([*data.get(offset)?, *data.get(offset.checked_add(1)?)?]);
    if kind != 3 {
        return None;
    }
    let word = [*data.get(offset.checked_add(2)?)?, *data.get(offset.checked_add(3)?)?];
    Some(i16::from_le_bytes(word))
}

/// Whether `name` is a movie unit (`movie` + digits, e.g. `MOVIE1`), which the
/// remaster movie loader auto-arms for signals with `control == -1`.
fn is_movie_unit(name: &str) -> bool {
    name.len() > 5
        && name.is_char_boundary(5)
        && name[..5].eq_ignore_ascii_case("movie")
        && name[5..].bytes().all(|byte| byte.is_ascii_digit())
}

/// The signal and first action record the unit's script starts. For a movie
/// unit (`movie<digits>`) the remaster movie loader arms every `control == -1`
/// signal on load, so the first such signal wins. Otherwise the armed signal
/// a positive-control monitor arms through an Event object (descriptor type 3)
/// and attribute `0x1A` wins, or the first armed signal with an action record.
pub fn armed_action<'a>(data: &[u8], script: &'a EventScript, unit_name: &str) -> Option<(&'a EventSignal, &'a EventRecord)> {
    let armed = |signal: &'a EventSignal| -> Option<(&'a EventSignal, &'a EventRecord)> {
        if !signal.is_armed() {
            return None;
        }
        signal.actions.iter().flatten().next().map(|record| (signal, record))
    };
    if is_movie_unit(unit_name)
        && let Some(found) = script
            .signals
            .iter()
            .filter(|signal| signal.control == -1)
            .find_map(armed)
    {
        return Some(found);
    }
    for monitor in script.signals.iter().filter(|signal| signal.control > 0) {
        let Some(record) = monitor.actions.iter().flatten().next() else { continue; };
        let Ok(steps) = event_decode::decode(data, monitor, record) else { continue; };
        let Ok(run) = event_vm::run(monitor.id, &steps) else { continue; };
        for action in &run.actions {
            if action.target.kind != Kind::Event || action.attr != 0x1A {
                continue;
            }
            let ObjId::Desc(index) = action.target.id else { continue; };
            let Some(control) = event_control_value(data, monitor, index) else { continue; };
            if let Some(found) = script
                .signals
                .iter()
                .filter(|signal| signal.control == control)
                .find_map(armed)
            {
                return Some(found);
            }
        }
    }
    script.signals.iter().find_map(armed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(offset: u32, words: u16) -> Option<EventRecord> {
        Some(EventRecord { record_offset: 0, length_words: words, flags: 0, bytecode_offset: offset })
    }

    fn signal(control: i16, id: i16, table: u32, record: Option<EventRecord>) -> EventSignal {
        EventSignal {
            signal_offset: 0,
            control,
            id,
            current_stream: 0,
            descriptor_table: table,
            conditions: Vec::new(),
            actions: vec![record],
        }
    }

    fn put_i16(data: &mut [u8], at: usize, value: i16) {
        data[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(data: &mut [u8], at: usize, value: u32) {
        data[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    /// A unit slice with one type-3 Event descriptor for `control` (table at
    /// 0x20, descriptor at 0x40, armed bytecode at 0x200, monitor bytecode at
    /// 0x210: `pushobj 0; attr 0x1A; apply; end`).
    fn unit(control: i16) -> Vec<u8> {
        let mut data = vec![0u8; 0x240];
        put_u32(&mut data, 0x20, 0x40);
        put_i16(&mut data, 0x40, 3);
        put_i16(&mut data, 0x42, control);
        put_u32(&mut data, 0x44, 5613);
        put_i16(&mut data, 0x200, 7);
        for (index, word) in [1u16, 0, 2, 0x1A, 5, 0xA].into_iter().enumerate() {
            put_i16(&mut data, 0x210 + 2 * index, word as i16);
        }
        data
    }

    fn script(control: i16) -> EventScript {
        EventScript {
            signals: vec![
                signal(-1, 5, 0, record(0x200, 1)),
                signal(-2, 6, 0, record(0x200, 1)),
                signal(1, 2, 0x20, record(0x210, 6)),
            ],
        }
    }

    #[test]
    fn a_monitor_event_arm_selects_its_target_signal() {
        let data = unit(-2);
        let script = script(-2);
        let (picked, record) = armed_action(&data, &script, "train2").expect("armed action");
        assert_eq!((picked.control, picked.id, record.bytecode_offset), (-2, 6, 0x200));
    }

    #[test]
    fn a_movie_unit_prefers_the_control_minus_one_signal() {
        let data = unit(-2);
        let movie = EventScript {
            signals: vec![
                signal(-2, 6, 0, record(0x200, 1)),
                signal(1, 2, 0x20, record(0x210, 6)),
                signal(-1, 7, 0, record(0x200, 1)),
            ],
        };
        let (picked, _) = armed_action(&data, &movie, "MOVIE2").expect("movie unit");
        assert_eq!((picked.control, picked.id), (-1, 7));
        let (picked, _) = armed_action(&data, &movie, "train2").expect("non movie unit");
        assert_eq!((picked.control, picked.id), (-2, 6));
    }

    #[test]
    fn unresolved_or_missing_monitor_falls_back_to_the_first_armed_signal() {
        let data = unit(99);
        let monitor = script(99);
        let (picked, _) = armed_action(&data, &monitor, "train2").expect("fallback");
        assert_eq!((picked.control, picked.id), (-1, 5));
        let mut only_armed = script(-1);
        only_armed.signals.retain(|signal| signal.control < 0);
        let data = unit(-1);
        let (picked, _) = armed_action(&data, &only_armed, "train2").expect("first armed");
        assert_eq!(picked.id, 5);
        assert!(armed_action(&data, &EventScript { signals: Vec::new() }, "train2").is_none());
    }
}
