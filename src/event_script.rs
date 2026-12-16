//! Read-only area event-script container reader and census. Clean-room, shapes
//! only; see `docs/notes/event-script.md`. Input is the base-relative unit slice
//! (`bytes[header.base..]`): a signal array, tables and records bounding bytecode.

use std::fmt;
use std::path::Path;

pub const SIGNAL_ARRAY_OFFSET: usize = 0xDC;
/// Reader bound on the signal count, not a format fact.
pub const MAX_SIGNALS: usize = 4096;
pub const CONTROL_OFFSET: usize = 0x00; pub const ID_OFFSET: usize = 0x02;
pub const STREAM_COUNT_OFFSET: usize = 0x04; pub const CURRENT_STREAM_OFFSET: usize = 0x05;
pub const DESCRIPTOR_TABLE_OFFSET: usize = 0x10;
pub const CONDITION_TABLE_OFFSET: usize = 0x14; pub const ACTION_TABLE_OFFSET: usize = 0x18;
pub const SIGNAL_SIZE: usize = 0x1C;
pub const RECORD_SIZE: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)] #[allow(dead_code)]
pub struct EventScript {
    pub signals: Vec<EventSignal>,
}

#[derive(Debug, Clone, PartialEq, Eq)] #[allow(dead_code)]
pub struct EventSignal {
    pub signal_offset: u32,
    pub control: i16,
    pub id: i16,
    pub current_stream: u8,
    pub descriptor_table: u32,
    pub conditions: Vec<Option<EventRecord>>,
    pub actions: Vec<Option<EventRecord>>,
}

#[allow(dead_code)]
impl EventSignal {
    pub fn is_armed(&self) -> bool { self.control < 0 }
    pub fn slot_count(&self) -> usize { self.conditions.len() }
}

#[derive(Debug, Clone, PartialEq, Eq)] #[allow(dead_code)]
pub struct EventRecord {
    pub record_offset: u32,
    pub length_words: u16,
    pub flags: u16,
    pub bytecode_offset: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventScriptError {
    HeaderTruncated,
    SignalArrayOutOfRange(u32),
    SignalCountOutOfRange(u32),
    SignalTablePastEof,
    SignalOffsetOutOfRange(u32),
    SignalTruncated(u32),
    ConditionTableOutOfRange(u32),
    ActionTableOutOfRange(u32),
    RecordOffsetOutOfRange(u32),
    RecordTruncated(u32),
    BytecodeOffsetOutOfRange(u32),
    BytecodeRangeOutOfRange(u32),
}

impl fmt::Display for EventScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HeaderTruncated => write!(f, "event header is truncated (signal array field at +{SIGNAL_ARRAY_OFFSET:#X} needs 4 bytes)"),
            Self::SignalArrayOutOfRange(o) => write!(f, "signal array offset 0x{o:X} is out of range"),
            Self::SignalCountOutOfRange(c) => write!(f, "signal count {c} exceeds reader bound {MAX_SIGNALS}"),
            Self::SignalTablePastEof => f.write_str("signal offset table runs past the end of the unit data"),
            Self::SignalOffsetOutOfRange(o) => write!(f, "signal offset 0x{o:X} is out of range"),
            Self::SignalTruncated(o) => write!(f, "signal struct at 0x{o:X} is truncated (needs {SIGNAL_SIZE} bytes)"),
            Self::ConditionTableOutOfRange(o) => write!(f, "condition table offset 0x{o:X} is zero or out of range"),
            Self::ActionTableOutOfRange(o) => write!(f, "action table offset 0x{o:X} is zero or out of range"),
            Self::RecordOffsetOutOfRange(o) => write!(f, "record offset 0x{o:X} is out of range"),
            Self::RecordTruncated(o) => write!(f, "record at 0x{o:X} is truncated (needs {RECORD_SIZE} bytes)"),
            Self::BytecodeOffsetOutOfRange(o) => write!(f, "bytecode offset 0x{o:X} is zero or out of range"),
            Self::BytecodeRangeOutOfRange(o) => write!(f, "bytecode range from 0x{o:X} runs past the end of the unit data"),
        }
    }
}

impl std::error::Error for EventScriptError {}

#[allow(dead_code)]
impl EventScriptError {
    pub fn exit_code(&self) -> u8 { 1 }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at.checked_add(4)?).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn i16_at(bytes: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn fits(at: usize, len: usize, total: usize) -> bool {
    at.checked_add(len).is_some_and(|end| end <= total)
}

fn parse_records(data: &[u8], signal: &[u8], count: usize, field: usize, condition: bool) -> Result<Vec<Option<EventRecord>>, EventScriptError> {
    if count == 0 { return Ok(Vec::new()); }
    let table_offset = u32_at(signal, field).expect("signal struct bounds were checked");
    let table_at = table_offset as usize;
    if table_offset == 0 || !fits(table_at, count.checked_mul(4).unwrap_or(usize::MAX), data.len()) {
        return Err(if condition { EventScriptError::ConditionTableOutOfRange(table_offset) } else { EventScriptError::ActionTableOutOfRange(table_offset) });
    }
    let mut records = Vec::with_capacity(count);
    for entry in 0..count {
        let record_offset = u32_at(data, table_at + entry * 4).expect("record table bounds were checked");
        if record_offset == 0 { records.push(None); continue; }
        let record_at = record_offset as usize;
        if record_at >= data.len() { return Err(EventScriptError::RecordOffsetOutOfRange(record_offset)); }
        let Some(record) = data.get(record_at..record_at.saturating_add(RECORD_SIZE)) else { return Err(EventScriptError::RecordTruncated(record_offset)); };
        let word = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
        let length_words = (word & 0xFFFF) as u16; let flags = (word >> 16) as u16;
        let bytecode_offset = u32::from_le_bytes([record[4], record[5], record[6], record[7]]);
        let bc_at = bytecode_offset as usize;
        if bytecode_offset == 0 || bc_at >= data.len() { return Err(EventScriptError::BytecodeOffsetOutOfRange(bytecode_offset)); }
        if !fits(bc_at, usize::from(length_words) * 2, data.len()) { return Err(EventScriptError::BytecodeRangeOutOfRange(bytecode_offset)); }
        records.push(Some(EventRecord { record_offset, length_words, flags, bytecode_offset }));
    }
    Ok(records)
}

pub fn parse(data: &[u8]) -> Result<EventScript, EventScriptError> {
    let array_offset = u32_at(data, SIGNAL_ARRAY_OFFSET).ok_or(EventScriptError::HeaderTruncated)?;
    if array_offset == 0 { return Ok(EventScript { signals: Vec::new() }); }
    let array_at = array_offset as usize;
    if !fits(array_at, 4, data.len()) { return Err(EventScriptError::SignalArrayOutOfRange(array_offset)); }
    let count = u32_at(data, array_at).expect("signal array bounds were checked");
    if count as usize > MAX_SIGNALS { return Err(EventScriptError::SignalCountOutOfRange(count)); }
    let count = count as usize;
    if !fits(array_at + 4, count.checked_mul(4).unwrap_or(usize::MAX), data.len()) { return Err(EventScriptError::SignalTablePastEof); }
    let mut signals = Vec::with_capacity(count);
    for index in 0..count {
        let signal_offset = u32_at(data, array_at + 4 + index * 4).expect("signal offset bounds were checked");
        let signal_at = signal_offset as usize;
        if signal_at >= data.len() { return Err(EventScriptError::SignalOffsetOutOfRange(signal_offset)); }
        let signal = &data[signal_at..];
        if signal.len() < SIGNAL_SIZE { return Err(EventScriptError::SignalTruncated(signal_offset)); }
        let control = i16_at(signal, CONTROL_OFFSET); let id = i16_at(signal, ID_OFFSET);
        let slots = signal[STREAM_COUNT_OFFSET] as usize;
        let current_stream = signal[CURRENT_STREAM_OFFSET];
        let descriptor_table = u32_at(signal, DESCRIPTOR_TABLE_OFFSET).expect("signal struct bounds were checked");
        let conditions = parse_records(data, signal, slots, CONDITION_TABLE_OFFSET, true)?;
        let actions = parse_records(data, signal, slots, ACTION_TABLE_OFFSET, false)?;
        signals.push(EventSignal { signal_offset, control, id, current_stream, descriptor_table, conditions, actions });
    }
    Ok(EventScript { signals })
}

#[derive(Debug, Default)]
pub struct EventScriptCensus {
    pub units: usize,
    pub with_signals: usize,
    pub signals: usize,
    pub slots: usize,
    pub records: usize,
    pub failed: usize,
    failures: Vec<String>,
}

impl EventScriptCensus {
    pub fn lines(&self) -> Vec<String> {
        let mut lines = self.failures.clone();
        lines.push(format!("event census: units={} with_signals={} signals={} slots={} records={} failed={}", self.units, self.with_signals, self.signals, self.slots, self.records, self.failed));
        lines
    }
}

pub fn scan(area_dir: &Path) -> Result<EventScriptCensus, std::io::Error> {
    let files = crate::cinematic_header::pcm_files(area_dir)?;
    let mut census = EventScriptCensus::default();
    for path in files {
        census.units += 1;
        let unit = path.file_stem().map_or_else(|| "?".to_string(), |s| s.to_string_lossy().into_owned());
        let parsed = std::fs::read(&path)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                let header = crate::cinematic_header::parse(&bytes).map_err(|error| error.to_string())?;
                parse(&bytes[header.base..]).map_err(|error| error.to_string())
            });
        match parsed {
            Ok(script) => {
                census.with_signals += usize::from(!script.signals.is_empty());
                census.signals += script.signals.len();
                for signal in &script.signals {
                    census.slots += signal.slot_count();
                    census.records += signal.conditions.iter().chain(&signal.actions).filter(|record| record.is_some()).count();
                }
            }
            Err(error) => { census.failed += 1; census.failures.push(format!("unit={unit} error={error}")); }
        }
    }
    Ok(census)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cinematic_header::{MAGIC, MAGIC_OFFSET, NAME_POINTER_OFFSET};

    const ARRAY_AT: usize = 0x200;
    const SIGNAL_AT: usize = 0x220;
    const COND_TABLE_AT: usize = 0x240;
    const ACTION_TABLE_AT: usize = 0x250;
    const RECORDS_AT: usize = 0x260;
    const DESC_TABLE_AT: usize = 0x2A0;
    const BYTECODE_AT: usize = 0x2E0;

    fn put_u32(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at + 4].copy_from_slice(&value.to_le_bytes()); }

    fn with_u32(bytes: &[u8], at: usize, value: u32) -> Vec<u8> {
        let mut out = bytes.to_vec(); put_u32(&mut out, at, value); out
    }

    fn one_signal(control: i16, id: i16, current: u8, conditions: &[Option<u32>], actions: &[Option<u32>]) -> Vec<u8> {
        let mut bytes = vec![0u8; 0x300];
        put_u32(&mut bytes, SIGNAL_ARRAY_OFFSET, ARRAY_AT as u32);
        put_u32(&mut bytes, ARRAY_AT, 1);
        put_u32(&mut bytes, ARRAY_AT + 4, SIGNAL_AT as u32);
        bytes[SIGNAL_AT + CONTROL_OFFSET..SIGNAL_AT + CONTROL_OFFSET + 2].copy_from_slice(&control.to_le_bytes());
        bytes[SIGNAL_AT + ID_OFFSET..SIGNAL_AT + ID_OFFSET + 2].copy_from_slice(&id.to_le_bytes());
        bytes[SIGNAL_AT + STREAM_COUNT_OFFSET] = conditions.len() as u8;
        bytes[SIGNAL_AT + CURRENT_STREAM_OFFSET] = current;
        put_u32(&mut bytes, SIGNAL_AT + DESCRIPTOR_TABLE_OFFSET, DESC_TABLE_AT as u32);
        put_u32(&mut bytes, SIGNAL_AT + CONDITION_TABLE_OFFSET, COND_TABLE_AT as u32);
        put_u32(&mut bytes, SIGNAL_AT + ACTION_TABLE_OFFSET, ACTION_TABLE_AT as u32);
        let mut next = 0usize;
        for (table_at, words) in [(COND_TABLE_AT, conditions), (ACTION_TABLE_AT, actions)] {
            for (slot, word) in words.iter().enumerate() {
                let Some(word) = word else { continue; };
                let record = RECORDS_AT + next * RECORD_SIZE;
                put_u32(&mut bytes, table_at + slot * 4, record as u32);
                put_u32(&mut bytes, record, *word);
                put_u32(&mut bytes, record + 4, (BYTECODE_AT + next * 4) as u32);
                next += 1;
            }
        }
        bytes
    }

    fn pcm(records: u32, name: &[u8], data: &[u8]) -> Vec<u8> {
        let base = crate::level::data_base(records);
        let name_at = 0x100usize;
        let mut bytes = vec![0u8; base + data.len().max(name_at + name.len() + 1)];
        bytes[0..4].copy_from_slice(&records.to_le_bytes());
        bytes[base..base + data.len()].copy_from_slice(data);
        bytes[base + MAGIC_OFFSET..base + MAGIC_OFFSET + 4].copy_from_slice(&MAGIC.to_le_bytes());
        bytes[base + NAME_POINTER_OFFSET..base + NAME_POINTER_OFFSET + 4].copy_from_slice(&(name_at as u32).to_le_bytes());
        bytes[base + name_at..base + name_at + name.len()].copy_from_slice(name);
        bytes
    }

    fn assert_err(bytes: &[u8], expected: EventScriptError) { assert_eq!(parse(bytes).unwrap_err(), expected); }

    #[test]
    fn parses_both_tables_null_slots_and_record_words() {
        let bytes = one_signal(-3, 42, 1, &[Some(0x0002_0001), None], &[Some(0x4001_0003), None]);
        let script = parse(&bytes).expect("synthetic script must parse");
        assert_eq!(script.signals.len(), 1);
        let signal = &script.signals[0];
        assert_eq!((signal.control, signal.id, signal.current_stream), (-3, 42, 1));
        assert_eq!((signal.signal_offset, signal.descriptor_table), (SIGNAL_AT as u32, DESC_TABLE_AT as u32));
        assert!(signal.is_armed());
        assert_eq!((signal.slot_count(), signal.conditions.len()), (2, 2));
        assert_eq!(signal.conditions[0], Some(EventRecord { record_offset: RECORDS_AT as u32, length_words: 1, flags: 2, bytecode_offset: BYTECODE_AT as u32 }));
        assert_eq!(signal.conditions[1], None);
        assert_eq!(signal.actions[0], Some(EventRecord { record_offset: (RECORDS_AT + 8) as u32, length_words: 3, flags: 0x4001, bytecode_offset: (BYTECODE_AT + 4) as u32 }));
        assert_eq!(signal.actions[1], None);
        assert_eq!(parse(&[0u8; 0x300]).expect("no events").signals, Vec::new());
        let plain = parse(&one_signal(5, 1, 0, &[], &[])).expect("signal without slots");
        assert!(!plain.signals[0].is_armed());
        assert_eq!(plain.signals[0].slot_count(), 0);
        assert!(plain.signals[0].conditions.is_empty() && plain.signals[0].actions.is_empty());
    }

    #[test]
    fn malformed_containers_are_refused() {
        assert_err(&[], EventScriptError::HeaderTruncated);
        assert_err(&[0u8; SIGNAL_ARRAY_OFFSET], EventScriptError::HeaderTruncated);
        assert_err(&with_u32(&[0u8; 0x100], SIGNAL_ARRAY_OFFSET, 0x200), EventScriptError::SignalArrayOutOfRange(0x200));
        let no_slots = one_signal(1, 2, 0, &[], &[]);
        assert_err(&with_u32(&no_slots, ARRAY_AT + 4, 0x1000), EventScriptError::SignalOffsetOutOfRange(0x1000));
        let len = no_slots.len() as u32;
        assert_err(&with_u32(&no_slots, ARRAY_AT + 4, len - 4), EventScriptError::SignalTruncated(len - 4));
        let bytes = one_signal(1, 2, 0, &[Some(0x0001_0001)], &[Some(0x0001_0001)]);
        assert_err(&with_u32(&bytes, SIGNAL_AT + CONDITION_TABLE_OFFSET, 0x1000), EventScriptError::ConditionTableOutOfRange(0x1000));
        assert_err(&with_u32(&bytes, SIGNAL_AT + ACTION_TABLE_OFFSET, 0x1000), EventScriptError::ActionTableOutOfRange(0x1000));
        assert_err(&with_u32(&bytes, SIGNAL_AT + CONDITION_TABLE_OFFSET, 0), EventScriptError::ConditionTableOutOfRange(0));
        assert_err(&with_u32(&bytes, SIGNAL_AT + ACTION_TABLE_OFFSET, 0), EventScriptError::ActionTableOutOfRange(0));
        assert_err(&with_u32(&bytes, COND_TABLE_AT, 0x1000), EventScriptError::RecordOffsetOutOfRange(0x1000));
        let len = bytes.len() as u32;
        assert_err(&with_u32(&bytes, COND_TABLE_AT, len - 4), EventScriptError::RecordTruncated(len - 4));
        assert_err(&with_u32(&bytes, RECORDS_AT + 4, 0), EventScriptError::BytecodeOffsetOutOfRange(0));
        assert_err(&with_u32(&bytes, RECORDS_AT + 4, len), EventScriptError::BytecodeOffsetOutOfRange(len));
        let long_record = with_u32(&with_u32(&bytes, RECORDS_AT, 4), RECORDS_AT + 4, len - 2);
        assert_err(&long_record, EventScriptError::BytecodeRangeOutOfRange(len - 2));
        let array = with_u32(&[0u8; 0x300], SIGNAL_ARRAY_OFFSET, ARRAY_AT as u32);
        assert_err(&with_u32(&array, ARRAY_AT, (MAX_SIGNALS + 1) as u32), EventScriptError::SignalCountOutOfRange((MAX_SIGNALS + 1) as u32));
        let past_eof = with_u32(&with_u32(&[0u8; 0x300], SIGNAL_ARRAY_OFFSET, 0x2FC), 0x2FC, 2);
        assert_err(&past_eof, EventScriptError::SignalTablePastEof);
    }

    #[test]
    fn census_counts_units_slots_records_and_failures_in_order() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("ALUKA").join("BIN");
        std::fs::create_dir_all(&bin).expect("mkdir");
        let write = |name: &str, bytes: &[u8]| std::fs::write(bin.join(name), bytes).expect("write");
        write("SIGNAL1.PCM", &pcm(2, b"SIGNAL1", &one_signal(-2, 9, 0, &[Some(0x0001_0001), None], &[Some(0x0001_0001), None])));
        write("PLAIN1.PCM", &pcm(2, b"PLAIN1", &vec![0u8; 0x300]));
        let broken = with_u32(&[0u8; 0x100], SIGNAL_ARRAY_OFFSET, 0x1000);
        write("BROKEN1.PCM", &pcm(2, b"BROKEN1", &broken));
        write("notes.txt", b"ignored");
        let census = scan(tmp.path()).expect("scan must succeed");
        assert_eq!((census.units, census.with_signals, census.signals, census.slots, census.records, census.failed), (3, 1, 1, 2, 2, 1));
        let lines = census.lines();
        assert_eq!(lines, vec![
            "unit=BROKEN1 error=signal array offset 0x1000 is out of range".to_string(),
            "event census: units=3 with_signals=1 signals=1 slots=2 records=2 failed=1".to_string(),
        ]);
    }
}
