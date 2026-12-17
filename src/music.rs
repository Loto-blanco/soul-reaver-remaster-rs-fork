//! The original's music driver (`docs/notes/music.md`). A track's `.SND`
//! holds instruments and `QSMa` sequences, its `.SMP` the samples. Four slots
//! each play one sequence of up to 16 tracks of MIDI-like events. Sequence 0 is
//! a conductor: it reads 128 shared variables, some set by the game, and with
//! them starts, stops and quietens the sequences in the other slots.

use std::sync::Arc;

use crate::snd::{bank_body, Bank, Zone};
use crate::spu::{self, Spu, Voice};

pub const SLOTS: usize = 4;
pub const BANKS: usize = 2;
pub const VARIABLES: usize = 128;
/// The driver moves its sequences on once every this many samples.
pub const STEP_SAMPLES: u32 = 1024;
const TRACKS: usize = 16;
const CHANNELS: usize = 16;
/// An event further off than this many ticks never comes.
const NEVER: u32 = 1_000_000;
/// The zone mode whose notes also feed the reverb.
const REVERB_MODE: u8 = 4;
const LOOPS: usize = 4;
/// Events one track may play in one pass, and passes in one step at most.
const PER_PASS: usize = 3;
const PASSES: usize = 256;
const SEQUENCE_MAGIC: &[u8; 4] = b"QSMa";
const TICKS_PER_QUARTER: u32 = 480;
/// Bytes after a channel event's status, by its high three bits.
const DATA_BYTES: [usize; 8] = [2, 2, 2, 2, 1, 1, 2, 2];
/// Microseconds the driver counts between two steps.
const STEP_MICROSECONDS: u32 = 1_024_000_000 / spu::RATE;
/// Semitones from the root where the pitch tables start.
const LOWEST: i32 = -60;
/// The chip pitch of a key so many semitones from the root, 4096 at the root,
/// and the step to the next semitone.
const PITCH: [u16; 85] = [
    128, 135, 143, 152, 161, 170, 181, 191, 203, 215, 228, 241,
    256, 271, 287, 304, 322, 341, 362, 383, 406, 430, 456, 483,
    512, 542, 574, 608, 645, 683, 724, 767, 812, 861, 912, 966,
    1024, 1084, 1149, 1217, 1290, 1366, 1448, 1534, 1625, 1722, 1824, 1933,
    2048, 2169, 2298, 2435, 2580, 2733, 2896, 3068, 3250, 3444, 3649, 3866,
    4096, 4339, 4597, 4870, 5160, 5467, 5792, 6137, 6501, 6888, 7298, 7732,
    8192, 8679, 9195, 9741, 10321, 10935, 11585, 12274, 13003, 13777, 14596, 15464,
    16383,
];
const STEP: [i16; 85] = [
    7, 8, 9, 9, 9, 11, 10, 12, 12, 13, 13, 15, 15, 16,
    17, 18, 19, 21, 21, 23, 24, 26, 27, 29, 30, 32, 34, 37,
    38, 41, 43, 45, 49, 51, 54, 58, 60, 65, 68, 73, 76, 82,
    86, 91, 97, 102, 109, 115, 121, 129, 137, 145, 153, 163, 172, 182,
    194, 205, 217, 230, 243, 258, 273, 290, 307, 325, 345, 364, 387, 410,
    434, 460, 487, 516, 546, 580, 614, 650, 689, 729, 774, 819, 868, 920,
    0,
];

fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

/// A music track's instruments, sequences and samples.
#[derive(Debug)]
pub struct Song {
    snd: Vec<u8>,
    samples: Arc<[u8]>,
    bank: Bank,
    /// Where each sequence starts in `snd`.
    sequences: Vec<usize>,
    /// Places to jump to, counted from the start of the track that jumps.
    labels: Vec<u32>,
}

impl Song {
    pub fn parse(snd: Vec<u8>, smp: &[u8]) -> Result<Self, String> {
        let bank = Bank::parse(&snd).map_err(|error| error.to_string())?;
        let samples: Arc<[u8]> = bank_body(smp).map_err(|error| error.to_string())?.into();
        let count = |at| le_u32(&snd, at).unwrap_or(0) as usize;
        let tables = 40 + count(0x0C) * 8 + count(0x10) * 16 + count(0x14) * 4;
        let labels_at = tables + 4 * count(0x18);
        let first = labels_at + 4 * count(0x1C);
        let sequences: Vec<usize> = (0..count(0x18)).map(|index| first + count(tables + 4 * index)).collect();
        let labels = (0..count(0x1C)).map(|index| count(labels_at + 4 * index) as u32).collect();
        for (index, &at) in sequences.iter().enumerate() {
            if snd.get(at..at + 4) != Some(SEQUENCE_MAGIC) || snd.len() < at + 16 {
                return Err(format!("sequence {index} does not start with QSMa"));
            }
        }
        Ok(Self { snd, samples, bank, sequences, labels })
    }

    pub fn sequences(&self) -> usize {
        self.sequences.len()
    }

    /// Microseconds a quarter note and ticks a quarter note of a sequence.
    fn tempo(&self, sequence: usize) -> Option<(u32, u32)> {
        let at = *self.sequences.get(sequence)?;
        Some((le_u32(&self.snd, at + 4)?, u32::from(le_u16(&self.snd, at + 8)?)))
    }

    /// Where each of a sequence's tracks starts.
    fn tracks(&self, sequence: usize) -> [Option<usize>; TRACKS] {
        let mut tracks = [None; TRACKS];
        let Some(&at) = self.sequences.get(sequence) else { return tracks };
        let count = le_u16(&self.snd, at + 0xC).map_or(0, usize::from).min(TRACKS);
        for (index, track) in tracks.iter_mut().enumerate().take(count) {
            *track = le_u32(&self.snd, at + 0x10 + 4 * index).map(|offset| at + offset as usize);
        }
        tracks
    }

    /// The event at `at`: its wait in ticks, the event, where the next one
    /// starts and the running status.
    fn event(&self, mut at: usize, running: u8) -> Option<(u32, Event, usize, u8)> {
        let bytes = &self.snd;
        let mut wait = 0u32;
        loop {
            let byte = *bytes.get(at)?;
            at += 1;
            wait = (wait << 7) | u32::from(byte & 0x7F);
            if byte & 0x80 == 0 {
                break;
            }
        }
        let status = *bytes.get(at)?;
        if status == 0xFF {
            let kind = *bytes.get(at + 1)?;
            let len = usize::from(*bytes.get(at + 2)?);
            let mut data = [0; 3];
            for (index, byte) in data.iter_mut().enumerate().take(len) {
                *byte = *bytes.get(at + 3 + index)?;
            }
            return Some((wait, Event::Meta(kind, data), at + 3 + len, running));
        }
        let status = if status & 0x80 != 0 {
            at += 1;
            status
        } else {
            running
        };
        let len = DATA_BYTES[usize::from((status >> 4) & 7)];
        let mut data = [0; 2];
        data[..len].copy_from_slice(bytes.get(at..at + len)?);
        Some((wait, Event::Channel(status, data), at + len, status))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Meta(u8, [u8; 3]),
    Channel(u8, [u8; 2]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Channel {
    /// 0xFF plays nothing.
    program: u8,
    volume: u8,
    pan: u8,
    bend: u16,
    bank: usize,
}

impl Channel {
    fn new(bank: usize) -> Self {
        Self { program: 0xFF, volume: 127, pan: 63, bend: 0x2000, bank }
    }
}

#[derive(Clone, Debug, Default)]
struct Track {
    at: Option<usize>,
    start: usize,
    /// The tick of the last event played.
    time: u32,
    running: u8,
    /// Data bytes of the next meta event to take from variables, by bit.
    indirect: u8,
    /// Where each open loop goes back to, and how many times are left.
    loops: Vec<(usize, u8)>,
}

#[derive(Clone, Debug)]
struct Slot {
    bank: usize,
    sequence: Option<usize>,
    playing: bool,
    time: u32,
    fraction: u32,
    tempo: u32,
    quarter: u32,
    /// Whole ticks a step, the leftover, and one tick, as the original keeps them.
    step: u32,
    step_fraction: u32,
    tick: u32,
    tracks: [Track; TRACKS],
    channels: [Channel; CHANNELS],
    transpose: [u8; CHANNELS],
    volume: u8,
    /// The slot and channel later meta events change.
    target: usize,
    channel: usize,
    muted: u16,
    /// Channels whose mutes wait, and the mutes and unmutes waiting.
    held: u16,
    held_mutes: u16,
    held_unmutes: u16,
    /// Channels whose volume changes reach the notes already sounding.
    live: u16,
}

impl Slot {
    fn new(index: usize) -> Self {
        Self {
            bank: 0,
            sequence: None,
            playing: false,
            time: 0,
            fraction: 0,
            tempo: 0,
            quarter: TICKS_PER_QUARTER,
            step: 0,
            step_fraction: 0,
            tick: 1,
            tracks: Default::default(),
            channels: [Channel::new(0); CHANNELS],
            transpose: [0; CHANNELS],
            volume: 127,
            target: index,
            channel: 0,
            muted: 0,
            held: 0,
            held_mutes: 0,
            held_unmutes: 0,
            live: 0,
        }
    }

    /// The original works its step out in whole microseconds a tick and drops
    /// most of the rest, so music runs a little slower than written.
    fn set_tempo(&mut self, tempo: u32, quarter: u32) {
        let quarter = quarter.max(1);
        let per_tick = (tempo / quarter).max(1);
        let tick = (per_tick << 16).wrapping_add(((tempo % quarter) << 16) / quarter).max(1);
        (self.tempo, self.quarter, self.tick) = (tempo, quarter, tick);
        self.step = STEP_MICROSECONDS / per_tick;
        self.step_fraction = STEP_MICROSECONDS % tick;
    }
}

/// What a voice is playing for the driver.
#[derive(Clone, Copy, Debug)]
struct Note {
    /// Slot in the high four bits, channel in the low; 0xFF once let go.
    tag: u8,
    sounding_key: u8,
    velocity: u8,
    zone: Zone,
    program_volume: u8,
    released: bool,
}

/// What the driver did, for tools and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub notes: u32,
    pub jumps: u32,
    pub variables: u32,
    pub dropped: u32,
}

pub struct Music {
    songs: [Option<Arc<Song>>; BANKS],
    /// The fade: its level from 0 to 127, the step every other driver step,
    /// where it stops, and whether it got there since last asked.
    fade_level: i32,
    fade_step: i32,
    fade_target: i32,
    faded: bool,
    steps: u32,
    slots: [Slot; SLOTS],
    pub variables: [u8; VARIABLES],
    spu: Spu,
    notes: [Option<Note>; spu::VOICES],
    pub master: u8,
    until_step: u32,
    /// Slots whose sequence reached its end event, by bit.
    ended: u8,
    pub tally: Tally,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            songs: Default::default(),
            fade_level: 127,
            fade_step: 0,
            fade_target: 127,
            faded: false,
            steps: 0,
            slots: std::array::from_fn(Slot::new),
            variables: [0; VARIABLES],
            spu: Spu::default(),
            notes: [None; spu::VOICES],
            master: 127,
            until_step: 0,
            ended: 0,
            tally: Tally::default(),
        }
    }
}

fn square(volume: u8) -> i32 {
    let volume = i32::from(volume) + 1;
    volume * volume - 1
}

/// Left and right volumes of a note, worked out as the original does.
fn levels(first: i32, pan: u8, zone: &Zone, program: u8, channel: u8, slot: u8, master: u8) -> [i32; 2] {
    let (mut left, mut right) = (first, first);
    match i32::from(pan) {
        pan @ 65.. => left = (((128 - pan) * (128 - pan) - 1) * left) >> 12,
        pan @ ..63 => right = (((pan + 1) * (pan + 1) + 1) * left) >> 12,
        _ => {}
    }
    let zone_volume = square(zone.volume);
    (left, right) = ((left * zone_volume) >> 14, (right * zone_volume) >> 14);
    match i32::from(zone.pan) {
        pan @ 65.. => left = (((128 - pan) * (128 - pan) - 1) * right) >> 12,
        pan @ ..63 => right = (((pan + 1) * (pan + 1) + 1) * left) >> 12,
        _ => {}
    }
    [left, right].map(|side| [channel, program, slot, master].iter().fold(side, |side, &volume| (side * square(volume)) >> 14))
}

fn table(index: i32) -> usize {
    (index - LOWEST).clamp(0, PITCH.len() as i32 - 1) as usize
}

/// The fine tuning of a zone at a table place.
fn fine(zone: &Zone, at: usize) -> i32 {
    let factor = (i64::from(STEP[at]) << 23) / 12800;
    let tune = i64::from(zone.finetune as i8);
    let fine = if tune < 0 { -((((-tune) * 100 + 0x6400) * factor) >> 23) } else { (tune * 100 * factor) >> 23 };
    fine as i32
}

/// The chip pitch of a key on a zone with the channel's bend.
fn pitch(key: u8, zone: &Zone, bend: u16) -> u16 {
    let from_root = i32::from(key) - i32::from(zone.root_key);
    if zone.max_bend == 0 || bend == 0x2000 {
        let at = table(from_root);
        return (i32::from(PITCH[at]) + fine(zone, at)) as u16;
    }
    let per = 0x2000 / i32::from(zone.max_bend);
    let bent = i32::from(bend) - 0x2000;
    let at = table(bent / per + from_root);
    (i32::from(PITCH[at]) + fine(zone, at) + i32::from(STEP[at]) * (bent % per) / per) as u16
}

impl Music {
    pub fn load(&mut self, bank: usize, song: Arc<Song>) {
        if bank < BANKS {
            self.songs[bank] = Some(song);
        }
    }

    pub fn unload(&mut self, bank: usize) {
        if bank < BANKS {
            self.songs[bank] = None;
        }
    }

    /// Stop every slot and empty them.
    pub fn stop_all(&mut self) {
        for slot in 0..SLOTS {
            if self.slots[slot].playing {
                self.reset(slot);
                self.let_go(slot);
            }
            self.slots[slot].sequence = None;
        }
    }

    /// Move the music's loudness toward `target` by `step` every other driver step.
    pub fn fade(&mut self, target: u8, step: i32) {
        (self.fade_target, self.fade_step) = (i32::from(target), step);
    }

    /// Whether a fade got where it was going since last asked.
    pub fn take_faded(&mut self) -> bool {
        std::mem::take(&mut self.faded)
    }

    fn fade_on(&mut self) {
        if self.fade_step == 0 || self.steps & 1 != 0 {
            return;
        }
        let mut level = self.fade_level + self.fade_step;
        let reached = if self.fade_step < 0 { level <= self.fade_target } else { level >= self.fade_target };
        if reached {
            (level, self.fade_step, self.faded) = (self.fade_target, 0, true);
        }
        self.fade_level = level;
        self.master = level.clamp(0, 127) as u8;
        for slot in 0..SLOTS {
            self.refresh(slot, None);
        }
    }

    /// Put a sequence of a loaded bank in a slot, ready to play.
    pub fn start(&mut self, bank: usize, sequence: usize, slot: usize) -> bool {
        let Some(song) = self.songs.get(bank).cloned().flatten() else { return false };
        if slot >= SLOTS || sequence >= song.sequences() {
            return false;
        }
        (self.slots[slot].bank, self.slots[slot].sequence) = (bank, Some(sequence));
        self.reset(slot);
        self.let_go(slot);
        let state = &mut self.slots[slot];
        if state.step == 0
            && let Some((tempo, quarter)) = song.tempo(sequence)
        {
            state.set_tempo(tempo, quarter);
        }
        (state.muted, state.live, state.transpose) = (0, 0, [0; CHANNELS]);
        true
    }

    pub fn play(&mut self, slot: usize) {
        if slot < SLOTS && !self.slots[slot].playing && self.slots[slot].sequence.is_some() {
            self.reset(slot);
            self.slots[slot].playing = true;
        }
    }

    pub fn stop(&mut self, slot: usize) {
        if slot < SLOTS && self.slots[slot].sequence.is_some() {
            self.reset(slot);
            self.let_go(slot);
        }
    }

    pub fn playing(&self, slot: usize) -> bool {
        self.slots.get(slot).is_some_and(|slot| slot.playing)
    }

    /// The slots that reached their end event since last asked, by bit.
    pub fn take_ended(&mut self) -> u8 {
        std::mem::take(&mut self.ended)
    }

    /// Back to the start of the slot's sequence, stopped.
    fn reset(&mut self, slot: usize) {
        let tracks = match (self.slots[slot].sequence, self.songs[self.slots[slot].bank].as_ref()) {
            (Some(sequence), Some(song)) => song.tracks(sequence),
            _ => [None; TRACKS],
        };
        let state = &mut self.slots[slot];
        state.playing = false;
        for (track, at) in state.tracks.iter_mut().zip(tracks) {
            *track = Track { at, start: at.unwrap_or(0), time: state.time, ..Track::default() };
        }
        state.channels = [Channel::new(state.bank); CHANNELS];
    }

    /// Let go of every note the slot plays.
    fn let_go(&mut self, slot: usize) {
        self.release(|tag| tag & 0xF0 == (slot as u8) << 4);
    }

    fn release(&mut self, matches: impl Fn(u8) -> bool) {
        for (note, voice) in self.notes.iter_mut().zip(&mut self.spu.voices) {
            if let (Some(note), Some(voice)) = (note, voice)
                && matches(note.tag)
            {
                voice.envelope.release();
                (note.tag, note.released) = (0xFF, true);
            }
        }
    }

    fn mute(&mut self, slot: usize, mask: u16) {
        let state = &mut self.slots[slot];
        let held = state.held & mask;
        state.held_mutes |= held;
        let mask = mask & !held;
        state.muted |= mask;
        let base = (slot as u8) << 4;
        self.release(|tag| tag & 0xF0 == base && mask & (1 << (tag & 0xF)) != 0);
    }

    fn unmute(&mut self, slot: usize, mask: u16) {
        let state = &mut self.slots[slot];
        let held = state.held & mask;
        state.held_unmutes |= held;
        state.muted &= !(mask & !held);
    }

    /// Bring sounding notes of a slot, or of one of its channels, to the volumes now set.
    fn refresh(&mut self, slot: usize, channel: Option<usize>) {
        let state = &self.slots[slot];
        let master = self.master;
        for (note, voice) in self.notes.iter().zip(&mut self.spu.voices) {
            let (Some(note), Some(voice)) = (note, voice) else { continue };
            if note.tag & 0xF0 != (slot as u8) << 4 || channel.is_some_and(|ch| usize::from(note.tag & 0xF) != ch) {
                continue;
            }
            let level = i32::from(note.velocity) * i32::from(note.velocity);
            let channel = state.channels[usize::from(note.tag & 0xF)];
            voice.volume = levels(level, channel.pan, &note.zone, note.program_volume, channel.volume, state.volume, master);
        }
    }

    /// A free voice, or one of lower or equal priority to take over.
    fn voice_for(&self, priority: u8) -> Option<usize> {
        let mut released: Option<(usize, u8)> = None;
        let mut playing: Option<(usize, u8)> = None;
        for (index, (note, voice)) in self.notes.iter().zip(&self.spu.voices).enumerate() {
            let (Some(note), Some(voice)) = (note, voice) else { return Some(index) };
            if !voice.sounding() {
                return Some(index);
            }
            let least = if note.released { &mut released } else { &mut playing };
            if least.is_none_or(|(_, least)| note.zone.priority < least) {
                *least = Some((index, note.zone.priority));
            }
        }
        match (released, playing) {
            (Some((index, least)), _) if priority >= least => Some(index),
            (_, Some((index, least))) if priority >= least => Some(index),
            _ => None,
        }
    }

    fn note(&mut self, slot: usize, ch: usize, key: u8, velocity: u8) {
        let state = &self.slots[slot];
        let channel = state.channels[ch];
        if state.muted & (1 << ch) != 0 || channel.program == 0xFF {
            return;
        }
        let tag = (slot as u8) << 4 | ch as u8;
        if velocity == 0 {
            self.release(|other| other == tag);
            return;
        }
        let sounding_key = key.wrapping_add(state.transpose[ch]);
        let (slot_volume, master) = (state.volume, self.master);
        let Some(song) = self.songs.get(channel.bank).cloned().flatten() else { return };
        let Some(program) = song.bank.program(usize::from(channel.program)) else { return };
        let first = usize::from(program.first_zone);
        for zone in (first..first + usize::from(program.zones)).filter_map(|index| song.bank.zone(index)) {
            if !(zone.lowest_key..=zone.highest_key).contains(&key) {
                continue;
            }
            let (Some(index), Some(at)) = (self.voice_for(zone.priority), song.bank.wave_offset(usize::from(zone.wave))) else {
                self.tally.dropped += 1;
                continue;
            };
            let volume = levels(square(velocity), channel.pan, &zone, program.volume, channel.volume, slot_volume, master);
            let pitch = pitch(sounding_key, &zone, channel.bend);
            let adsr = [zone.adsr1, zone.adsr2];
            let mut voice = Voice::start(song.samples.clone(), at as usize, pitch, volume, adsr);
            voice.reverb = zone.mode == REVERB_MODE;
            self.spu.voices[index] = Some(voice);
            self.notes[index] = Some(Note { tag, sounding_key, velocity, zone, program_volume: program.volume, released: false });
            self.tally.notes += 1;
        }
    }

    fn channel_event(&mut self, slot: usize, status: u8, data: [u8; 2]) {
        let ch = usize::from(status & 0xF);
        match (status >> 4) & 7 {
            1 => self.note(slot, ch, data[0], data[1]),
            3 if matches!(data[0] & 0xF, 7 | 10) => {
                let channel = &mut self.slots[slot].channels[ch];
                if data[0] & 0xF == 7 {
                    channel.volume = data[1];
                } else {
                    channel.pan = data[1];
                }
                if self.slots[slot].live & (1 << ch) != 0 {
                    self.refresh(slot, Some(ch));
                }
            }
            4 => self.slots[slot].channels[ch].program = data[0],
            6 => {
                let bend = u16::from(data[1]) << 7 | u16::from(data[0]);
                self.slots[slot].channels[ch].bend = bend;
                let tag = (slot as u8) << 4 | ch as u8;
                for (note, voice) in self.notes.iter().zip(&mut self.spu.voices) {
                    if let (Some(note), Some(voice)) = (note, voice)
                        && note.tag == tag
                        && note.zone.max_bend != 0
                    {
                        voice.pitch = pitch(note.sounding_key, &note.zone, bend);
                    }
                }
            }
            _ => {}
        }
    }

    fn jump(&mut self, slot: usize, track: usize, label: u8) {
        let Some(song) = self.songs[self.slots[slot].bank].as_ref() else { return };
        let Some(&offset) = song.labels.get(usize::from(label)) else { return };
        let track = &mut self.slots[slot].tracks[track];
        track.at = Some(track.start + offset as usize);
        self.tally.jumps += 1;
    }

    fn variable(&self, index: u8) -> u8 {
        self.variables.get(usize::from(index)).copied().unwrap_or(0)
    }

    fn set_variable(&mut self, index: u8, value: u8) {
        if let Some(variable) = self.variables.get_mut(usize::from(index)) {
            *variable = value;
            self.tally.variables += 1;
        }
    }

    fn meta(&mut self, slot: usize, track: usize, kind: u8, data: [u8; 3]) {
        let (target, ch) = (self.slots[slot].target, self.slots[slot].channel);
        let mask = u16::from(data[1]) << 8 | u16::from(data[0]);
        match kind {
            0x00 if data[0] < 16 => self.slots[slot].channel = usize::from(data[0]),
            0x01 if usize::from(data[0]) < SLOTS => self.slots[slot].target = usize::from(data[0]),
            0x02 => {
                let bank = self.slots[slot].bank;
                self.start(bank, usize::from(data[0]), target);
            }
            0x05 => {
                let state = &mut self.slots[target];
                let quarter = if state.step == 0 { TICKS_PER_QUARTER } else { state.quarter };
                state.set_tempo(u32::from(data[0]) << 16 | u32::from(data[1]) << 8 | u32::from(data[2]), quarter);
            }
            0x06 => {
                let tempo = self.songs[self.slots[slot].bank].as_ref().and_then(|song| song.tempo(usize::from(data[0])));
                if let Some((tempo, quarter)) = tempo {
                    self.slots[target].set_tempo(tempo, quarter);
                }
            }
            0x07 if data[0] != 0 => {
                let state = &mut self.slots[target];
                let tempo = state.tempo.wrapping_mul(100) / i32::from(data[0] as i8) as u32;
                state.set_tempo(tempo, state.quarter);
            }
            0x08 => self.play(target),
            0x09 => self.stop(target),
            0x0E => {
                self.slots[target].volume = data[0];
                self.refresh(target, None);
            }
            0x10 => {
                self.slots[target].channels[ch].volume = data[0];
                self.refresh(target, Some(ch));
            }
            0x14 => self.mute(target, mask),
            0x15 => self.unmute(target, mask),
            0x1A => self.slots[target].channels[ch].program = data[0],
            0x1C => self.slots[target].transpose[ch] = data[0],
            0x24 if data[0] < 0x80 => {
                let playing = u8::from(self.slots[target].playing);
                self.set_variable(data[0], playing);
            }
            0x2E => {
                let state = &mut self.slots[slot].tracks[track];
                if state.loops.len() < LOOPS
                    && let Some(at) = state.at
                {
                    state.loops.push((at, data[0]));
                }
            }
            0x2F => {
                let state = &mut self.slots[slot].tracks[track];
                if let Some((at, left)) = state.loops.last_mut() {
                    let again = *left == 0 || {
                        *left -= 1;
                        *left != 0
                    };
                    if again {
                        state.at = Some(*at);
                    } else {
                        state.loops.pop();
                    }
                }
            }
            0x32 => self.jump(slot, track, data[0]),
            0x33 if data[1] < 0x80 => self.set_variable(data[1], data[0]),
            0x34 if data[0] < 0x80 && data[1] < 0x80 => self.set_variable(data[1], self.variable(data[0])),
            0x35 if data[1] < 0x80 => self.set_variable(data[1], self.variable(data[1]).wrapping_add(data[0])),
            0x36 if data[1] < 0x80 => self.set_variable(data[1], self.variable(data[1]).wrapping_sub(data[0])),
            0x39..=0x3F => {
                let value = self.variable(data[0]);
                let wanted = data[1];
                let jump = match kind {
                    0x39 => value == wanted,
                    0x3A => value != wanted,
                    0x3B => value < wanted,
                    0x3C => value > wanted,
                    0x3D => value <= wanted,
                    0x3E => value >= wanted,
                    _ => value & wanted != 0,
                };
                if jump {
                    self.jump(slot, track, data[2]);
                }
            }
            0x41..=0x43 => self.slots[slot].tracks[track].indirect |= 1 << (kind - 0x41),
            0x44 => {
                self.reset(slot);
                self.let_go(slot);
                self.ended |= 1 << slot;
            }
            0x49 => self.slots[target].live |= 1 << ch,
            0x4C => self.slots[target].held |= mask,
            0x4D => {
                let state = &mut self.slots[target];
                state.held &= !mask;
                let (mutes, unmutes) = (state.held_mutes & mask, state.held_unmutes & mask);
                if mutes != 0 {
                    self.mute(target, mutes);
                }
                if unmutes != 0 {
                    self.unmute(target, unmutes);
                }
            }
            _ => {}
        }
    }

    /// Play every event due in a slot.
    fn run(&mut self, slot: usize) {
        for _ in 0..PASSES {
            let mut played = false;
            for track in 0..TRACKS {
                for _ in 0..PER_PASS {
                    let state = &self.slots[slot];
                    let Some(song) = self.songs[state.bank].clone() else { return };
                    if !state.playing {
                        return;
                    }
                    let Some(at) = state.tracks[track].at else { break };
                    let Some((wait, event, next, running)) = song.event(at, state.tracks[track].running) else {
                        self.slots[slot].tracks[track].at = None;
                        break;
                    };
                    let due = state.tracks[track].time.saturating_add(wait);
                    if wait > NEVER || due > state.time {
                        break;
                    }
                    let state = &mut self.slots[slot].tracks[track];
                    (state.at, state.running, state.time) = (Some(next), running, due);
                    match event {
                        Event::Channel(status, data) => self.channel_event(slot, status, data),
                        Event::Meta(kind, mut data) => {
                            let indirect = std::mem::take(&mut state.indirect);
                            if (0x41..=0x43).contains(&kind) {
                                state.indirect = indirect;
                            } else {
                                for (bit, byte) in data.iter_mut().enumerate() {
                                    if indirect & (1 << bit) != 0 {
                                        *byte = self.variable(*byte);
                                    }
                                }
                            }
                            self.meta(slot, track, kind, data);
                        }
                    }
                    played = true;
                }
            }
            if !played {
                return;
            }
        }
    }

    /// Move every playing slot on by one step.
    fn step(&mut self) {
        for (note, voice) in self.notes.iter_mut().zip(&self.spu.voices) {
            if voice.as_ref().is_none_or(|voice| !voice.sounding()) {
                *note = None;
            }
        }
        for slot in 0..SLOTS {
            let state = &mut self.slots[slot];
            if !state.playing {
                continue;
            }
            state.time = state.time.wrapping_add(state.step);
            state.fraction += state.step_fraction;
            if state.fraction >= state.tick {
                state.time = state.time.wrapping_add(1);
                state.fraction -= state.tick;
            }
            self.run(slot);
        }
        self.fade_on();
        self.steps = self.steps.wrapping_add(1);
    }

    /// The next sample, left and right, at the chip's rate.
    pub fn next(&mut self) -> [i16; 2] {
        if self.until_step == 0 {
            self.step();
            self.until_step = STEP_SAMPLES;
        }
        self.until_step -= 1;
        self.spu.next()
    }
}

/// Synthetic banks for tests: one instrument and the given sequences.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A one-instrument bank: program 0 plays a looped wave on every key.
    pub(crate) fn bank_bytes(sequences: &[Vec<u8>], labels: &[u32]) -> Vec<u8> {
        let mut snd = b"DNSa".to_vec();
        for word in [40u32, 0x106, 1, 1, 1, sequences.len() as u32, labels.len() as u32, 4, 6000] {
            snd.extend_from_slice(&word.to_le_bytes());
        }
        snd.extend_from_slice(&[1, 0, 0, 0, 127, 64, 0, 0]);
        // priority, program, volume, pan, root, fine, low, high, mode, bend, adsr1, adsr2, wave
        snd.extend_from_slice(&[64, 0, 127, 64, 60, 0, 0, 127, 0, 2, 0x0F, 0, 0, 0, 0, 0]);
        snd.extend_from_slice(&0u32.to_le_bytes());
        let mut at = 0u32;
        for sequence in sequences {
            snd.extend_from_slice(&at.to_le_bytes());
            at += sequence.len() as u32;
        }
        for label in labels {
            snd.extend_from_slice(&label.to_le_bytes());
        }
        for sequence in sequences {
            snd.extend_from_slice(sequence);
        }
        snd
    }

    /// A sequence of one track at 500000 microseconds and 480 ticks a quarter.
    pub(crate) fn sequence(track: &[u8]) -> Vec<u8> {
        let mut bytes = b"QSMa".to_vec();
        bytes.extend_from_slice(&500_000u32.to_le_bytes());
        bytes.extend_from_slice(&[0xE0, 0x01, 6, 1, 1, 0, 0xFD, 0x7F]);
        bytes.extend_from_slice(&20u32.to_le_bytes());
        bytes.extend_from_slice(track);
        bytes
    }

    pub(crate) fn smp() -> Vec<u8> {
        let mut smp = b"PMSa".to_vec();
        smp.extend_from_slice(&32u32.to_le_bytes());
        for flags in [6, 3] {
            smp.extend_from_slice(&[0, flags]);
            smp.extend_from_slice(&[0x11; 14]);
        }
        smp
    }

    pub(crate) fn song(sequences: &[Vec<u8>], labels: &[u32]) -> Arc<Song> {
        Arc::new(Song::parse(bank_bytes(sequences, labels), &smp()).expect("bank"))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{sequence, song};
    use super::*;

    fn music(sequences: &[Vec<u8>], labels: &[u32]) -> Music {
        let mut music = Music::default();
        music.load(0, song(sequences, labels));
        assert!(music.start(0, 0, 0));
        music.play(0);
        music
    }

    fn steps(music: &mut Music, count: u32) {
        for _ in 0..count * STEP_SAMPLES {
            music.next();
        }
    }

    fn zone() -> Zone {
        Zone { priority: 0, program: 0, volume: 127, pan: 64, root_key: 60, finetune: 0, lowest_key: 0, highest_key: 127, mode: 0, max_bend: 2, adsr1: 0, adsr2: 0, wave: 0 }
    }

    #[test]
    fn a_step_is_the_whole_microseconds_a_tick_goes_into_1024_samples() {
        let mut slot = Slot::new(0);
        slot.set_tempo(600_000, 480);
        // 23219 microseconds a step over 1250 a tick: 18, not 18.58.
        assert_eq!((slot.step, slot.step_fraction, slot.tick), (18, 23219, 1250 << 16));
    }

    #[test]
    fn the_pitch_of_the_root_is_4096_and_an_octave_up_doubles_it() {
        let zone = zone();
        assert_eq!(pitch(60, &zone, 0x2000), 4096);
        assert_eq!(pitch(72, &zone, 0x2000), 8192);
        assert_eq!(pitch(48, &zone, 0x2000), 2048);
        // Bent all the way up: two semitones.
        assert_eq!(pitch(60, &zone, 0x4000), 4597);
        let tuned = Zone { finetune: 64, ..zone };
        assert_eq!(pitch(60, &tuned, 0x2000), 4096 + 121);
    }

    #[test]
    fn full_volumes_in_the_middle_reach_both_sides() {
        let zone = Zone { max_bend: 0, ..zone() };
        let [left, right] = levels(square(127), 64, &zone, 127, 127, 127, 127);
        assert_eq!(left, right);
        assert!(left > 0x3FF0, "{left:#x}");
        let [left, right] = levels(square(127), 0, &zone, 127, 127, 127, 127);
        assert!(left > 0x3FF0 && right < 0x10, "{left:#x} {right:#x}");
    }

    #[test]
    fn a_note_starts_a_voice_and_a_zero_velocity_lets_it_go() {
        // Program 0 on channel 0, key 60 on, then off a quarter later, then the end.
        let track = [0, 0xC0, 0, 0, 0x90, 60, 100, 0x83, 0x60, 0x90, 60, 0, 0x00, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        steps(&mut music, 1);
        assert_eq!(music.tally.notes, 1);
        assert!(music.notes[0].is_some_and(|note| !note.released));
        steps(&mut music, 30);
        assert!(music.notes.iter().flatten().all(|note| note.released));
        assert!(!music.playing(0), "the end event stops the slot");
        assert_eq!(music.take_ended(), 1);
    }

    #[test]
    fn variables_steer_the_conductor() {
        // var[5] = 1; if var[5] == 1 jump to label 0, else var[6] = 9 and end.
        // At label 0: var[7] = 3 and end.
        let mut track = vec![0, 0xFF, 0x33, 2, 1, 5, 0, 0xFF, 0x39, 3, 5, 1, 0, 0, 0xFF, 0x33, 2, 9, 6, 0, 0xFF, 0x44, 0];
        let label = track.len() as u32;
        track.extend_from_slice(&[0, 0xFF, 0x33, 2, 3, 7, 0, 0xFF, 0x44, 0]);
        let mut music = music(&[sequence(&track)], &[label]);
        steps(&mut music, 1);
        assert_eq!((music.variables[5], music.variables[6], music.variables[7]), (1, 0, 3));
        assert_eq!(music.tally.jumps, 1);
    }

    #[test]
    fn a_marked_byte_comes_from_a_variable() {
        // var[1] = 4, then a set whose target byte comes from var[1]: var[4] = 7.
        let track = [0, 0xFF, 0x33, 2, 4, 1, 0, 0xFF, 0x42, 0, 0, 0xFF, 0x33, 2, 7, 1, 0, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        steps(&mut music, 1);
        assert_eq!((music.variables[1], music.variables[4]), (4, 7));
    }

    #[test]
    fn a_loop_plays_its_body_the_times_asked() {
        // Loop 3 times: var[0] += 1. Then end.
        let track = [0, 0xFF, 0x2E, 1, 3, 0, 0xFF, 0x35, 2, 1, 0, 0, 0xFF, 0x2F, 0, 0, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        steps(&mut music, 1);
        assert_eq!(music.variables[0], 3);
    }

    #[test]
    fn the_conductor_starts_another_sequence_in_another_slot() {
        let conductor = [0, 0xFF, 0x01, 1, 1, 0, 0xFF, 0x02, 1, 1, 0, 0xFF, 0x08, 0, 0x83, 0x60, 0xFF, 0x44, 0];
        let other = [0, 0xC0, 0, 0, 0x90, 64, 90, 0x83, 0x60, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&conductor), sequence(&other)], &[]);
        steps(&mut music, 1);
        assert!(music.playing(1));
        assert_eq!(music.notes.iter().flatten().filter(|note| note.tag == 0x10).count(), 1);
    }

    #[test]
    fn a_far_off_event_never_comes() {
        // The end event waits two million ticks.
        let track = [0xFA, 0x89, 0x80, 0, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        steps(&mut music, 100);
        assert!(music.playing(0));
    }

    #[test]
    fn a_muted_channel_lets_go_and_a_held_mute_waits() {
        let track = [0, 0xC0, 0, 0, 0x90, 60, 100, 0x83, 0x60, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        steps(&mut music, 1);
        music.slots[0].held = 1;
        music.mute(0, 1);
        assert_eq!(music.slots[0].muted, 0);
        assert!(music.notes.iter().flatten().all(|note| !note.released));
        music.slots[0].held = 0;
        music.mute(0, 1);
        assert_eq!(music.slots[0].muted, 1);
        assert!(music.notes.iter().flatten().all(|note| note.released));
    }

    #[test]
    fn a_fade_moves_every_other_step_and_says_when_it_is_there() {
        let track = [0xFA, 0x89, 0x80, 0, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        music.fade(120, -3);
        steps(&mut music, 2);
        assert_eq!(music.master, 124);
        steps(&mut music, 2);
        assert_eq!((music.master, music.take_faded()), (121, false));
        steps(&mut music, 2);
        assert_eq!((music.master, music.take_faded()), (120, true));
        steps(&mut music, 4);
        assert_eq!(music.master, 120);
    }

    #[test]
    fn stopping_everything_empties_the_slots() {
        let track = [0, 0xC0, 0, 0, 0x90, 60, 100, 0xFA, 0x89, 0x80, 0, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        steps(&mut music, 1);
        music.stop_all();
        assert!(!music.playing(0) && music.slots[0].sequence.is_none());
        assert!(music.notes.iter().flatten().all(|note| note.released));
    }

    #[test]
    fn the_music_is_heard() {
        let track = [0, 0xC0, 0, 0, 0x90, 60, 127, 0x83, 0x60, 0xFF, 0x44, 0];
        let mut music = music(&[sequence(&track)], &[]);
        let loudest = (0..4096).map(|_| music.next()[0].unsigned_abs()).max().unwrap();
        assert!(loudest > 1000, "{loudest}");
    }
}
