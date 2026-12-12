//! Changes to a level, written as text and applied when it loads
//! (`docs/level-editor.md`).
//!
//! An experience stores only the changes; the level itself comes from the
//! player's installation and is patched in memory. The result is a complete
//! unit in the original file format.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::level::{self, FaceTexture, LevelError, Tile};
use crate::loose;

const ROOM_OBJECTS: usize = 0x08;
const HEADER_OBJECT_COUNT: usize = 0x78;
const HEADER_LINKS: usize = 0xD0;
const OBJECT_STRIDE: usize = 0x4C;
const OBJECT_ROTATION: usize = 0x18;
const OBJECT_POSITION: usize = 0x20;
const OBJECT_ID: usize = 0x28;
const LINK_STRIDE: usize = 40;
const NAME_LEN: usize = 12;
const ROOM_TEXTURES: usize = 0x34;
const TEXTURE_STRIDE: usize = 12;
const PAGE_MASK: u16 = crate::object::TEXTURE_PAGE_MASK;

/// One change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// `add <name> <x> <y> <z> <facing>`: place one more object.
    Add { name: String, position: [i16; 3], facing: i16 },
    /// `move <object> <x> <y> <z>`: objects count from 0, as they are stored.
    Move { object: usize, position: [i16; 3] },
    /// `turn <object> <facing>`.
    Turn { object: usize, facing: i16 },
    /// `remove <object>`: take an object away. Those after it count one less
    /// from the next line on.
    Remove { object: usize },
    /// `link <unit> <number> <own number> <unit id>`: one more link.
    Link { target: String, number: u32, own: i32, id: i32 },
    /// `page <from> <to>`: every face that uses a texture page uses another.
    Page { from: u16, to: u16 },
    /// `texture <from> <to>`: every face that shows a texture shows another.
    Texture { from: Tile, to: Tile },
    /// `paint <face> <texture>`: one face shows another texture. Faces count
    /// from 0, as they are stored.
    Paint { face: usize, to: Tile },
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Add { name, position: [x, y, z], facing } => write!(f, "add {name} {x} {y} {z} {facing}"),
            Self::Move { object, position: [x, y, z] } => write!(f, "move {object} {x} {y} {z}"),
            Self::Turn { object, facing } => write!(f, "turn {object} {facing}"),
            Self::Remove { object } => write!(f, "remove {object}"),
            Self::Link { target, number, own, id } => write!(f, "link {target} {number} {own} {id}"),
            Self::Page { from, to } => write!(f, "page {from} {to}"),
            Self::Texture { from, to } => write!(f, "texture {from} {to}"),
            Self::Paint { face, to } => write!(f, "paint {face} {to}"),
        }
    }
}

/// The changes to one unit.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LevelEdit {
    /// `base <unit>`: the level to start from, when it is not the one the
    /// experience would load under this name.
    pub base: Option<String>,
    pub changes: Vec<Change>,
    /// The comment above each change, one line each, then what follows the last.
    pub notes: Vec<String>,
}

/// The `.level` text; [`LevelEdit::parse`] reads it back.
impl std::fmt::Display for LevelEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let note = |f: &mut std::fmt::Formatter<'_>, index: usize| {
            let lines = self.notes.get(index).into_iter().flat_map(|note| note.lines());
            lines.into_iter().try_for_each(|line| writeln!(f, "# {line}"))
        };
        note(f, 0)?;
        if let Some(base) = &self.base {
            writeln!(f, "base {base}")?;
        }
        for (index, change) in self.changes.iter().enumerate() {
            if index > 0 {
                note(f, index)?;
            }
            writeln!(f, "{change}")?;
        }
        if self.changes.is_empty() { Ok(()) } else { note(f, self.changes.len()) }
    }
}

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("'{word}' is not a number in range"))
}

fn point(x: &str, y: &str, z: &str) -> Result<[i16; 3], String> {
    Ok([number(x)?, number(y)?, number(z)?])
}

/// A name that fits its 12-byte field with room for the end mark.
fn name(word: &str, longest: usize) -> Result<String, String> {
    let plain = word.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    if plain && word.len() <= longest { Ok(word.to_string()) } else { Err(format!("'{word}' is not a valid name")) }
}

impl LevelEdit {
    /// Parse a `.level` file: one change per line, `#` starts a comment.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut edit = Self::default();
        for (index, line) in text.lines().enumerate() {
            edit.line(line).map_err(|error| format!("line {}: {error}", index + 1))?;
        }
        Ok(edit)
    }

    fn line(&mut self, line: &str) -> Result<(), String> {
        let (line, note) = line.split_once('#').unwrap_or((line, ""));
        self.notes.resize(self.changes.len() + 1, String::new());
        let above = &mut self.notes[self.changes.len()];
        if !note.trim().is_empty() {
            *above = if above.is_empty() { note.trim().to_string() } else { format!("{above}\n{}", note.trim()) };
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        self.changes.push(match words[..] {
            [] => return Ok(()),
            ["base", unit] => {
                self.base = Some(unit.to_string());
                return Ok(());
            }
            ["add", object, x, y, z, facing] => {
                Change::Add { name: name(object, NAME_LEN - 1)?, position: point(x, y, z)?, facing: number(facing)? }
            }
            ["move", object, x, y, z] => Change::Move { object: number(object)?, position: point(x, y, z)? },
            ["remove", object] => Change::Remove { object: number(object)? },
            ["turn", object, facing] => Change::Turn { object: number(object)?, facing: number(facing)? },
            ["link", target, link, own, id] => {
                let number: u32 = number(link)?;
                // The field holds "name,number" and may be full.
                let room = NAME_LEN.saturating_sub(1 + number.to_string().len());
                Change::Link { target: name(target, room)?, number, own: self::number(own)?, id: self::number(id)? }
            }
            ["page", from, to] => {
                let (from, to) = (number(from)?, number(to)?);
                if from > PAGE_MASK || to > PAGE_MASK {
                    return Err(format!("a page is at most {PAGE_MASK}"));
                }
                Change::Page { from, to }
            }
            ["texture", from, to] => Change::Texture { from: from.parse()?, to: to.parse()? },
            ["paint", face, to] => Change::Paint { face: number(face)?, to: to.parse()? },
            _ => return Err(format!("unknown change '{}'", line.trim())),
        });
        Ok(())
    }

    /// The edited unit.
    pub fn apply(&self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let mut unit = Container::open(bytes)?;
        for change in &self.changes {
            unit.change(change).map_err(|error| format!("{change:?}: {error}"))?;
        }
        Ok(unit.close())
    }
}

/// A unit taken apart: where its pointers are, and its data.
struct Container {
    pointers: BTreeSet<usize>,
    data: Vec<u8>,
}

impl Container {
    fn open(bytes: &[u8]) -> Result<Self, String> {
        let unit = level::parse_pcm_bytes(bytes).map_err(|error| error.to_string())?;
        let word = |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        let pointers = (1..=unit.records as usize).map(|index| word(4 * index)).collect();
        Ok(Self { pointers, data: bytes[unit.structure.data_base..].to_vec() })
    }

    fn close(mut self) -> Vec<u8> {
        // No pointer of a shipped unit is the end of its data, not even the
        // end of a list.
        let last = self.data.len();
        if self.pointers.iter().any(|&at| self.word(at) == Ok(last)) {
            self.data.extend([0; 4]);
        }
        let count = self.pointers.len() as u32;
        let mut bytes = count.to_le_bytes().to_vec();
        bytes.extend(self.pointers.iter().flat_map(|&at| (at as u32).to_le_bytes()));
        bytes.resize(level::data_base(count), 0);
        bytes.extend(self.data);
        bytes
    }

    fn word(&self, at: usize) -> Result<usize, String> {
        let bytes = self.data.get(at..at + 4).ok_or("outside the level data")?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
    }

    fn put(&mut self, at: usize, bytes: &[u8]) -> Result<(), String> {
        let room = self.data.get_mut(at..at + bytes.len()).ok_or("outside the level data")?;
        room.copy_from_slice(bytes);
        Ok(())
    }

    fn put_shorts(&mut self, at: usize, values: &[i16]) -> Result<(), String> {
        self.put(at, &values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<_>>())
    }

    /// Write a pointer and list it, as the loader needs.
    fn point(&mut self, at: usize, to: usize) -> Result<(), String> {
        self.put(at, &(to as u32).to_le_bytes())?;
        self.pointers.insert(at);
        Ok(())
    }

    /// Move `start..end` to the end of the data with `extra` inserted at
    /// `middle`, and return the new place. Pointers inside move along. What is
    /// at the end already and only gets longer stays.
    fn grow(&mut self, start: usize, middle: usize, end: usize, extra: &[u8]) -> Result<usize, String> {
        if middle == end && end == self.data.len() {
            self.data.extend_from_slice(extra);
            return Ok(start);
        }
        let old = self.data.get(start..end).ok_or("outside the level data")?.to_vec();
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let place = self.data.len();
        let (head, tail) = old.split_at(middle - start);
        for part in [head, extra, tail] {
            self.data.extend_from_slice(part);
        }
        let inside: Vec<usize> = self.pointers.range(start..end).copied().collect();
        for at in inside {
            self.pointers.remove(&at);
            let shift = if at < middle { 0 } else { extra.len() };
            self.pointers.insert(at - start + place + shift);
        }
        Ok(place)
    }

    /// The object array: its place and count.
    fn objects(&self) -> Result<(usize, usize), String> {
        let room = self.word(0)?;
        Ok((self.word(room + ROOM_OBJECTS + 4)?, self.word(room + ROOM_OBJECTS)?))
    }

    fn object(&self, index: usize) -> Result<usize, String> {
        let (array, count) = self.objects()?;
        if index < count { Ok(array + index * OBJECT_STRIDE) } else { Err(format!("there are only {count} objects")) }
    }

    fn change(&mut self, change: &Change) -> Result<(), String> {
        match change {
            Change::Add { name, position, facing } => self.add(name, *position, *facing),
            Change::Move { object, position } => self.put_shorts(self.object(*object)? + OBJECT_POSITION, position),
            Change::Turn { object, facing } => self.put_shorts(self.object(*object)? + OBJECT_ROTATION + 4, &[*facing]),
            Change::Remove { object } => self.remove(*object),
            Change::Link { target, number, own, id } => self.link(&format!("{target},{number}"), *own, *id),
            Change::Page { from, to } => self.page(*from, *to),
            Change::Texture { from, to } => self.texture(*from, *to),
            Change::Paint { face, to } => self.paint(*face, *to),
        }
    }

    fn add(&mut self, name: &str, position: [i16; 3], facing: i16) -> Result<(), String> {
        let (array, count) = self.objects()?;
        let ids = (0..count).map(|index| self.word(array + index * OBJECT_STRIDE + OBJECT_ID));
        let id = ids.collect::<Result<Vec<_>, _>>()?.iter().map(|id| id & 0xffff).max().unwrap_or(0) + 1;
        let end = array + count * OBJECT_STRIDE;
        let place = self.grow(array, end, end, &[0; OBJECT_STRIDE])?;
        let record = place + count * OBJECT_STRIDE;
        self.put(record, name.as_bytes())?;
        self.put_shorts(record + OBJECT_ROTATION + 4, &[facing])?;
        self.put_shorts(record + OBJECT_POSITION, &position)?;
        self.put(record + OBJECT_ID, &(id as u16).to_le_bytes())?;
        let room = self.word(0)?;
        // The header has the array too.
        if self.word(HEADER_OBJECT_COUNT + 4)? == array {
            self.point(HEADER_OBJECT_COUNT + 4, place)?;
        }
        self.point(room + ROOM_OBJECTS + 4, place)?;
        for at in [room + ROOM_OBJECTS, HEADER_OBJECT_COUNT] {
            self.put(at, &(count as u32 + 1).to_le_bytes())?;
        }
        Ok(())
    }

    fn remove(&mut self, index: usize) -> Result<(), String> {
        let gone = self.object(index)?;
        let (array, count) = self.objects()?;
        let end = array + count * OBJECT_STRIDE;
        self.data.copy_within(gone + OBJECT_STRIDE..end, gone);
        self.data[end - OBJECT_STRIDE..end].fill(0);
        let inside: Vec<usize> = self.pointers.range(gone..end).copied().collect();
        for at in &inside {
            self.pointers.remove(at);
        }
        self.pointers.extend(inside.iter().filter(|at| **at >= gone + OBJECT_STRIDE).map(|at| at - OBJECT_STRIDE));
        let room = self.word(0)?;
        for at in [room + ROOM_OBJECTS, HEADER_OBJECT_COUNT] {
            self.put(at, &(count as u32 - 1).to_le_bytes())?;
        }
        Ok(())
    }

    fn link(&mut self, name: &str, own: i32, id: i32) -> Result<(), String> {
        let (start, end) = (self.word(HEADER_LINKS)?, self.word(HEADER_LINKS + 4)?);
        let last = level::link_records_end(&self.data).ok_or("the unit has no link to put it after")?;
        let mut record: Vec<u8> = [1, own, 18, own, id].iter().flat_map(|field| field.to_le_bytes()).collect();
        record.extend(name.as_bytes());
        record.resize(LINK_STRIDE, 0);
        let place = self.grow(start, last, end, &record)?;
        self.point(HEADER_LINKS, place)?;
        self.point(HEADER_LINKS + 4, place + end - start + LINK_STRIDE)
    }

    /// Where the room's texture records are.
    fn textures(&self) -> Result<(usize, usize), String> {
        let room = self.word(0)?;
        Ok((self.word(room + ROOM_TEXTURES)?, self.word(room + ROOM_TEXTURES + 4)?))
    }

    /// A texture record, with what its faces show.
    fn record(&self, at: usize) -> Result<([u8; TEXTURE_STRIDE], FaceTexture), String> {
        let bytes = self.data.get(at..at + TEXTURE_STRIDE).ok_or("outside the level data")?;
        let record: [u8; TEXTURE_STRIDE] = std::array::from_fn(|index| bytes[index]);
        let uvs = [0, 4, 8].map(|corner| [record[corner], record[corner + 1]]);
        Ok((record, FaceTexture { page: u16::from_le_bytes([record[2], record[3]]) & PAGE_MASK, uvs }))
    }

    fn texture(&mut self, from: Tile, to: Tile) -> Result<(), String> {
        let (start, end) = self.textures()?;
        let mut changed = 0;
        for at in (start..end).step_by(TEXTURE_STRIDE) {
            let (record, texture) = self.record(at)?;
            if texture.tile() == from {
                self.put(at, &showing(record, &texture, to))?;
                changed += 1;
            }
        }
        if changed == 0 { Err("no face shows that texture".to_string()) } else { Ok(()) }
    }

    fn paint(&mut self, face: usize, to: Tile) -> Result<(), String> {
        let field = level::face_texture_field(&self.data, face).ok_or("no drawn face has that number")?;
        let offset = self.word(field - 2)? >> 16;
        let (start, end) = self.textures()?;
        if start + offset + TEXTURE_STRIDE > end {
            return Err("that face has no texture".to_string());
        }
        let (record, texture) = self.record(start + offset)?;
        let record = showing(record, &texture, to);
        // Faces share their records: take an equal one, or add it.
        let known = (start..end).step_by(TEXTURE_STRIDE).find(|&at| self.data[at..at + TEXTURE_STRIDE] == record);
        let offset = known.unwrap_or(end) - start;
        let field_value = u16::try_from(offset).ok().filter(|offset| *offset != u16::MAX).ok_or("the level has no room for more textures")?;
        if known.is_none() {
            let place = self.grow(start, end, end, &record)?;
            let room = self.word(0)?;
            self.point(room + ROOM_TEXTURES, place)?;
            self.point(room + ROOM_TEXTURES + 4, place + offset + TEXTURE_STRIDE)?;
        }
        self.put(field, &field_value.to_le_bytes())
    }

    fn page(&mut self, from: u16, to: u16) -> Result<(), String> {
        let (start, end) = self.textures()?;
        let mut changed = 0;
        for at in (start..end).step_by(TEXTURE_STRIDE) {
            let word = self.word(at)?;
            let texture = (word >> 16) as u16;
            if texture & PAGE_MASK == from {
                self.put(at + 2, &(texture & !PAGE_MASK | to).to_le_bytes())?;
                changed += 1;
            }
        }
        if changed == 0 { Err("no face uses that page".to_string()) } else { Ok(()) }
    }
}

/// A texture record that shows `to` the way it showed its own texture. Its
/// other fields stay.
fn showing(mut record: [u8; TEXTURE_STRIDE], texture: &FaceTexture, to: Tile) -> [u8; TEXTURE_STRIDE] {
    let from = texture.tile();
    for (corner, uv) in texture.uvs.iter().enumerate() {
        for axis in 0..2 {
            let old = u32::from(from.high[axis] - from.low[axis]);
            let new = u32::from(to.high[axis] - to.low[axis]);
            let along = u32::from(uv[axis] - from.low[axis]);
            // The result is between the two corners.
            record[corner * 4 + axis] = to.low[axis] + (along * new + old / 2).checked_div(old).unwrap_or(0) as u8;
        }
    }
    let flags = u16::from_le_bytes([record[2], record[3]]) & !PAGE_MASK;
    [record[2], record[3]] = (flags | to.page).to_le_bytes();
    record
}

/// A folder of changes: `experience.txt` and one `<unit>.level` per edited unit.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Experience {
    pub title: String,
    /// `levels cut`: the cut levels take the place of released ones of the same
    /// name.
    pub cut_levels: bool,
    /// `keep <unit>`: except these, which stay as released.
    pub keep: BTreeSet<String>,
    /// The changes to each unit in the order to make them: those of the
    /// experience it continues (`from <folder>`) come first.
    pub edits: BTreeMap<String, Vec<LevelEdit>>,
}

/// Where a unit's bytes come from.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct UnitSource {
    /// The loose `.PCM`; `None` for an archive entry.
    pub file: Option<PathBuf>,
    pub entry: usize,
    pub edits: Vec<LevelEdit>,
}

impl Experience {
    /// Open one by its folder, or by its name under `experiences`.
    pub fn open(name: &str) -> Result<Self, String> {
        Self::load(&Self::folder(name))
    }

    /// The folder `name` means: that path, or the one under `experiences/`.
    pub fn folder(name: &str) -> PathBuf {
        let folder = PathBuf::from(name);
        if folder.is_dir() { folder } else { Path::new("experiences").join(name) }
    }

    pub fn load(folder: &Path) -> Result<Self, String> {
        let read = |path: &Path| std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()));
        let mut experience = Self::default();
        for line in read(&folder.join("experience.txt"))?.lines() {
            match line.split('#').next().unwrap_or("").trim().split_once(' ') {
                None if line.split('#').next().unwrap_or("").trim().is_empty() => {}
                Some(("title", title)) => experience.title = title.trim().to_string(),
                Some(("from", name)) => {
                    let parent = folder.parent().unwrap_or(folder).join(name.trim());
                    if parent.file_name() == folder.file_name() {
                        return Err(format!("experience.txt: '{line}' names itself"));
                    }
                    let parent = Self::load(&parent)?;
                    experience.cut_levels |= parent.cut_levels;
                    experience.keep.extend(parent.keep);
                    experience.edits = parent.edits;
                }
                Some(("levels", "cut")) => experience.cut_levels = true,
                Some(("keep", unit)) => {
                    experience.keep.insert(unit.trim().to_ascii_lowercase());
                }
                _ => return Err(format!("experience.txt: unknown line '{line}'")),
            }
        }
        let files = std::fs::read_dir(folder).map_err(|error| error.to_string())?.flatten().map(|file| file.path());
        for path in files.filter(|path| path.extension().is_some_and(|extension| extension == "level")) {
            let Some(unit) = path.file_stem().and_then(|stem| stem.to_str()) else { continue };
            let edit = LevelEdit::parse(&read(&path)?).map_err(|error| format!("{unit}.level {error}"))?;
            experience.edits.entry(unit.to_ascii_lowercase()).or_default().push(edit);
        }
        Ok(experience)
    }
}

/// Find the unit `name`. An experience may put a cut level in the place of a
/// released one and add its changes; `lost:` and `e3:` always name the level as
/// it shipped.
pub fn resolve(dat: &Path, name: &str, experience: Option<&Experience>) -> Option<UnitSource> {
    let experience = experience.filter(|_| !loose::is_explicit(name));
    let edits = experience.and_then(|experience| experience.edits.get(&name.to_ascii_lowercase())).cloned();
    let edits = edits.unwrap_or_default();
    let base = edits.iter().rev().find_map(|edit| edit.base.clone()).unwrap_or_else(|| name.to_string());
    let base = base.as_str();
    let replaced = |experience: &Experience| experience.cut_levels && !experience.keep.contains(&base.to_ascii_lowercase());
    if experience.is_some_and(replaced) && !loose::is_explicit(base) {
        let cut = loose::level_file(dat, &format!("{}{base}", loose::LOST_PREFIX));
        if cut.is_some() {
            return Some(UnitSource { file: cut, entry: 0, edits });
        }
    }
    let archived = if loose::is_explicit(base) { None } else { level::resolve_unit_entry(dat, base) };
    match archived {
        Some(entry) => Some(UnitSource { file: None, entry, edits }),
        None => Some(UnitSource { file: Some(loose::level_file(dat, base)?), entry: 0, edits }),
    }
}

impl UnitSource {
    /// The unit's bytes with its changes applied.
    pub fn bytes(&self, dat: &Path) -> Result<Vec<u8>, LevelError> {
        let bytes = level::unit_bytes(self.file.as_deref().unwrap_or(dat), self.entry)?;
        self.edits
            .iter()
            .try_fold(bytes, |bytes, edit| edit.apply(&bytes))
            .map_err(|detail| LevelError::BadEdit { detail })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const ROOM: usize = 0x100;
    const TEXTURES: usize = 0x160;
    const OBJECTS: usize = 0x180;
    const PARAMS: usize = 0x1D0;
    const LINKS: usize = 0x200;
    const END: usize = 0x240;

    /// A unit with one object that has parameters, two texture records and one
    /// link between two words that are not links.
    pub(crate) fn unit() -> Vec<u8> {
        let mut data = vec![0u8; END];
        let mut pointers = vec![0usize, 4];
        let mut put = |at: usize, value: u32| data[at..at + 4].copy_from_slice(&value.to_le_bytes());
        for (at, to) in [
            (0, ROOM), (4, ROOM), (0x98, 0xF0), (HEADER_LINKS, LINKS), (HEADER_LINKS + 4, END - 8),
            (ROOM + 0x0C, OBJECTS), (ROOM + 0x34, TEXTURES), (ROOM + 0x38, TEXTURES + 24), (OBJECTS + 0x30, PARAMS),
        ] {
            put(at, to as u32);
            pointers.push(at);
        }
        put(ROOM + 8, 1);
        put(HEADER_OBJECT_COUNT, 1);
        put(OBJECTS + OBJECT_ID, 0x0003_0009);
        put(TEXTURES, (0x8000 | 40) << 16);
        put(TEXTURES + 12, 41 << 16);
        put(PARAMS, 0x0001_0005);
        put(PARAMS + 4, 77);
        for (index, field) in [1, 5, 18, 5, 900].into_iter().enumerate() {
            put(LINKS + 4 + 4 * index, field);
        }
        data[0xF0..0xF6].copy_from_slice(b"lair35");
        data[OBJECTS..OBJECTS + 5].copy_from_slice(b"torch");
        data[LINKS + 24..LINKS + 31].copy_from_slice(b"lair2,6");
        pointers.sort_unstable();
        pointers.dedup();
        Container { pointers: pointers.into_iter().collect(), data }.close()
    }

    fn edited(text: &str) -> Result<level::UnitFacts, String> {
        let bytes = LevelEdit::parse(text)?.apply(&unit())?;
        level::unit_facts(&bytes).map_err(|error| error.to_string())
    }

    #[test]
    fn no_change_gives_the_same_bytes() {
        assert_eq!(LevelEdit::default().apply(&unit()), Ok(unit()));
    }

    #[test]
    fn objects_are_added_moved_and_turned() {
        let facts = edited("add raziel 10 -20 30 1024 # the start\nmove 0 1 2 3\nturn 0 -5\n").expect("applies");
        let [torch, raziel] = &facts.objects.objects[..] else { panic!("two objects") };
        assert_eq!((torch.position, torch.rotation, torch.instance_id), ([1, 2, 3], [0, 0, -5], 9));
        assert_eq!(torch.params[0].args, [77], "its own list came along");
        assert_eq!((raziel.name.as_str(), raziel.position, raziel.rotation), ("raziel", [10, -20, 30], [0, 0, 1024]));
        assert_eq!(raziel.instance_id, 10, "the next free id");
        // Every pointer is listed and leads somewhere, the moved ones too.
        let report = facts.unit.structure.reloc;
        assert_eq!((report.zero, report.out_of_range), (0, 0));
        assert_eq!(report.entries, 9, "no pointer is lost or listed twice");
    }

    #[test]
    fn a_removed_object_leaves_the_others_whole() {
        let facts = edited("add raziel 1 2 3 4\nadd marker 5 6 7 8\nremove 1\nmove 1 9 9 9").expect("applies");
        let names: Vec<_> = facts.objects.objects.iter().map(|object| (object.name.as_str(), object.position)).collect();
        assert_eq!(names, [("torch", [0, 0, 0]), ("marker", [9, 9, 9])]);
        assert_eq!(facts.objects.objects[0].params[0].args, [77]);

        // Removing the one with a list drops its pointer.
        let facts = edited("add raziel 1 2 3 4\nremove 0").expect("applies");
        assert_eq!((facts.objects.count, facts.objects.objects[0].name.as_str()), (1, "raziel"));
        let report = facts.unit.structure.reloc;
        assert_eq!((report.entries, report.zero, report.out_of_range), (8, 0, 0));
    }

    #[test]
    fn changes_are_written_as_they_are_read() {
        let text = "# The start.\n# On the bridge.\nbase e3:city9\nadd raziel 1 -2 3 4\nmove 0 1 2 3\n# Why.\nturn 0 -5\n\
                    remove 2\nlink lair35 1 2 -3\npage 4 5\n\
                    texture 4:0,0,62,62 1400:64,0,126,62\npaint 7 5:0,0,30,30\n# To do: more.\n";
        assert_eq!(LevelEdit::parse(text).expect("parses").to_string(), text);
        let loose = LevelEdit::parse("\n  turn   0 7 # beside it\n").expect("parses");
        assert_eq!(loose.to_string(), "# beside it\nturn 0 7\n");
        assert_eq!(LevelEdit::default().to_string(), "");
    }

    #[test]
    fn an_experience_continues_another() {
        let folder = tempfile::tempdir().expect("tempdir");
        let write = |name: &str, text: &str| {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, text).expect("write");
        };
        write("original/experience.txt", "title Original\nlevels cut\nkeep city4");
        write("original/lair35.level", "add raziel 0 0 0 0");
        write("plus/experience.txt", "title Plus\nfrom original");
        write("plus/lair35.level", "move 1 5 5 5");
        write("loop/experience.txt", "from loop");
        let plus = Experience::load(&folder.path().join("plus")).expect("loads");
        assert_eq!((plus.title.as_str(), plus.cut_levels, plus.keep.len()), ("Plus", true, 1));
        let source = UnitSource { edits: plus.edits["lair35"].clone(), ..UnitSource::default() };
        let bytes = source.edits.iter().try_fold(unit(), |bytes, edit| edit.apply(&bytes)).expect("applies");
        assert_eq!(level::unit_facts(&bytes).expect("decodes").objects.objects[1].position, [5, 5, 5]);
        assert!(Experience::load(&folder.path().join("loop")).is_err());
    }

    #[test]
    fn a_link_is_added_after_the_others() {
        let facts = edited("link undrct25 23 24 -900\nlink city9 1 2 3").expect("applies");
        let links: Vec<_> = facts.unit.link_table.iter().map(|link| (link.target.as_str(), link.index, link.prelude)).collect();
        assert_eq!(links, [
            ("lair2", 6, [1, 5, 18, 5, 900]),
            ("undrct25", 23, [1, 24, 18, 24, -900]),
            ("city9", 1, [1, 2, 18, 2, 3]),
        ]);
    }

    #[test]
    fn a_page_is_exchanged_and_its_flags_stay() {
        let bytes = LevelEdit::parse("page 40 1400").expect("parses").apply(&unit()).expect("applies");
        let unit = Container::open(&bytes).expect("opens");
        assert_eq!(unit.word(TEXTURES), Ok((0x8000 | 1400) << 16));
        assert_eq!(unit.word(TEXTURES + 12), Ok(41 << 16), "other pages stay");
    }

    /// The unit with two faces that share the texture record of page 40, which
    /// shows 0,0 to 62,62, and a trigger face between them.
    pub(crate) fn painted() -> Vec<u8> {
        const FACES: usize = 0x250;
        let mut unit = Container::open(&unit()).expect("opens");
        unit.data.resize(0x280, 0);
        unit.put(ROOM + 0x14, &[3]).expect("fits");
        unit.point(ROOM + 0x20, FACES).expect("fits");
        unit.put(FACES + 12 + 6, &[0x40]).expect("fits");
        // One vertex, for every corner.
        unit.put(ROOM + 0x10, &[1]).expect("fits");
        unit.point(ROOM + 0x1C, FACES + 36).expect("fits");
        unit.put(TEXTURES, &[0, 62, 40, 0x80, 62, 62, 1, 2, 0, 0, 3, 4]).expect("fits");
        unit.close()
    }

    fn textures(text: &str) -> Result<Vec<(u16, [[u8; 2]; 3])>, String> {
        let bytes = LevelEdit::parse(text)?.apply(&painted())?;
        let unit = Container::open(&bytes)?;
        let (start, _) = unit.textures()?;
        [0, 2].map(|face| {
            let field = level::face_texture_field(&unit.data, face).ok_or("no face")?;
            let (record, texture) = unit.record(start + (unit.word(field - 2)? >> 16))?;
            assert_eq!((record[3] & 0x80, &record[6..8], &record[10..]), (0x80, &[1, 2][..], &[3, 4][..]), "the rest stays");
            Ok((texture.page, texture.uvs))
        }).into_iter().collect()
    }

    #[test]
    fn a_texture_is_exchanged_everywhere_or_on_one_face() {
        let old = (40, [[0, 62], [62, 62], [0, 0]]);
        assert_eq!(textures(""), Ok(vec![old, old]));
        // A tile of another size takes the same corners.
        let new = (1400, [[64, 30], [126, 30], [64, 0]]);
        assert_eq!(textures("texture 40:0,0,62,62 1400:64,0,126,30"), Ok(vec![new, new]));
        assert_eq!(textures("paint 2 1400:64,0,126,30"), Ok(vec![old, new]));
        assert_eq!(textures("paint 2 1400:64,0,126,30\npaint 2 40:0,0,62,62"), Ok(vec![old, old]));
        assert!(textures("paint 1 40:0,0,62,62").is_err(), "a trigger face shows nothing");
        assert!(textures("paint 3 40:0,0,62,62").is_err());
        assert!(textures("texture 40:0,0,62,30 41:0,0,62,62").is_err());
    }

    #[test]
    fn equal_texture_records_are_stored_once() {
        let size = |text: &str| LevelEdit::parse(text).expect("parses").apply(&painted()).expect("applies").len();
        let one = size("paint 0 1400:0,0,62,62");
        assert_eq!(size("paint 0 1400:0,0,62,62\npaint 2 1400:0,0,62,62"), one);
        assert_eq!(size("paint 0 1400:0,0,62,62\npaint 2 1401:0,0,62,62"), one + TEXTURE_STRIDE, "it grows in place");
        let bytes = LevelEdit::parse("paint 0 1400:0,0,62,62").expect("parses").apply(&painted()).expect("applies");
        let report = level::parse_pcm_bytes(&bytes).expect("decodes").structure.reloc;
        assert_eq!((report.zero, report.out_of_range), (0, 0), "every pointer is inside");
    }

    #[test]
    fn the_header_follows_the_object_array() {
        let mut unit = Container::open(&unit()).expect("opens");
        unit.point(HEADER_OBJECT_COUNT + 4, OBJECTS).expect("fits");
        unit.add("raziel", [0; 3], 0).expect("adds");
        assert_ne!(unit.word(HEADER_OBJECT_COUNT + 4), Ok(OBJECTS));
        assert_eq!(unit.word(HEADER_OBJECT_COUNT + 4), unit.word(ROOM + ROOM_OBJECTS + 4));
    }

    #[test]
    fn wrong_changes_say_what_is_wrong() {
        for (text, error) in [
            ("jump 1", "unknown change"),
            ("\nmove 0 1 2 40000", "line 2: '40000' is not a number in range"),
            ("add twelve_chars 0 0 0 0", "not a valid name"),
            ("link undrct25 1000 1 1", "not a valid name"),
            ("page 40 2048", "at most 2047"),
            ("paint 0 40:9,0,0,0", "not a texture"),
            ("paint 0 2048:0,0,1,1", "not a texture"),
            ("move 1 0 0 0", "only 1 objects"),
            ("page 7 8", "no face uses that page"),
        ] {
            let found = edited(text).expect_err(text);
            assert!(found.contains(error), "{text}: {found}");
        }
    }

    #[test]
    fn an_experience_decides_which_level_a_name_means() {
        let folder = tempfile::tempdir().expect("tempdir");
        let dat = folder.path().join("BIGFILE.DAT");
        let cut = folder.path().join("AREA").join("LAIR").join("BIN").join("LAIR35.PCM");
        std::fs::create_dir_all(cut.parent().expect("parent")).expect("mkdir");
        std::fs::write(&cut, unit()).expect("write");
        // The released game has a unit of the same name.
        let released = [1, 0, unit().len() as u32, 20].into_iter().flat_map(u32::to_le_bytes);
        std::fs::write(&dat, released.chain(*b"IR35").chain(unit()).collect::<Vec<_>>()).expect("write");
        std::fs::write(folder.path().join("experience.txt"), "title Original # ours\n\nlevels cut\n").expect("write");
        std::fs::write(folder.path().join("lair35.level"), "add raziel 0 0 0 0").expect("write");
        let experience = Experience::open(folder.path().to_str().expect("path")).expect("loads");
        assert_eq!((experience.title.as_str(), experience.cut_levels), ("Original", true));

        let objects = |name: &str, experience| {
            let source = resolve(&dat, name, experience).expect("found");
            level::unit_facts(&source.bytes(&dat).expect("bytes")).expect("decodes").objects.objects.len()
        };
        assert_eq!(objects("LAIR35", Some(&experience)), 2);
        assert_eq!(objects("lost:lair35", Some(&experience)), 1, "the level as it shipped");
        assert_eq!(objects("lair35", None), 1, "nothing changes without an experience");
        let file = |experience| resolve(&dat, "lair35", experience).expect("found").file;
        assert_eq!((file(Some(&experience)), file(None)), (Some(cut), None));
        let kept = Experience { keep: ["lair35".to_string()].into(), ..experience.clone() };
        assert_eq!(file(Some(&kept)), None);
    }
}
