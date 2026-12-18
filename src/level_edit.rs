//! Changes to a level, written as text and applied when it loads
//! (`docs/level-editor.md`).
//!
//! An experience stores only the changes; the level itself comes from the
//! player's installation and is patched in memory. The result is a complete
//! unit in the original file format.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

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
const ROOM_VERTEX_COUNT: usize = 0x10;
const ROOM_FACE_COUNT: usize = 0x14;
const ROOM_VERTICES: usize = 0x1C;
const ROOM_FACES: usize = 0x20;
const ROOM_MORPH: usize = 0x3C;
const ROOM_SPECTRAL_COLORS: usize = 0x40;
const VERTEX_STRIDE: usize = 12;
const VERTEX_COLOR: usize = 6;
const FACE_STRIDE: usize = 12;
const FACE_ATTRIBUTES: usize = 6;
const FACE_TEXTURE: usize = 10;
/// A face with this attribute is neither drawn nor solid.
const FACE_TRIGGER: u8 = 0x40;
/// A change of unit reads its link record from here, by a face's number.
const ROOM_SIGNALS: usize = 0x50;
const ROOM_DOORWAYS: usize = 0x30;
const DOORWAY_STRIDE: usize = 0x5C;
const DOORWAY_NAME: usize = 16;
/// What the trigger faces of most shipped doorways have.
const DOORWAY_FACE: u8 = 0x44;
const MORPH_STRIDE: usize = 14;
/// The end mark of the list: a record up to its vertex number.
const MORPH_MARK: usize = 8;
/// In the place of a texture record's offset: none.
const NOTHING: u16 = u16::MAX;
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
    /// `door <unit> <number> <own number> <unit id> <x> <y> <z> <facing>
    /// <width> <height>`: a way through to another level, with its link. The
    /// point is the middle of its threshold; it faces out of this level.
    Door { target: String, number: u32, own: i32, id: i32, opening: Opening },
    /// `exit <faces> <unit> <number> <own number> <unit id>`: trigger faces that
    /// are there lead to another level. What had the same own number is changed.
    Exit { faces: Faces, target: String, number: u32, own: i32, id: i32 },
    /// `page <from> <to>`: every face that uses a texture page uses another.
    Page { from: u16, to: u16 },
    /// `texture <from> <to>`: every face that shows a texture shows another.
    Texture { from: Tile, to: Tile },
    /// `paint <face> <texture>`: one face shows another texture. Faces count
    /// from 0, as they are stored.
    Paint { face: usize, to: Tile },
    /// `piece <unit> <faces> <x> <y> <z> <facing>`: copy faces of a level as it
    /// shipped. The middle of their underside goes to the point.
    Piece { unit: String, faces: Faces, position: [i16; 3], facing: i16 },
    /// `erase <faces>`: these faces are neither drawn nor solid any more. They
    /// keep their numbers.
    Erase { faces: Faces },
}

impl Change {
    /// How many faces it adds after those that are there.
    pub fn added_faces(&self) -> usize {
        match self {
            Self::Piece { faces, .. } => faces.0.len(),
            Self::Door { .. } => 2,
            _ => 0,
        }
    }
}

/// An upright rectangle that one walks through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opening {
    /// The middle of the threshold.
    pub position: [i16; 3],
    /// The way out, in 4096 units per turn.
    pub facing: i16,
    pub width: i16,
    pub height: i16,
}

impl Opening {
    /// Two triangles across it whose front is inside the level; `None` when a
    /// corner is outside the level's space.
    pub fn triangles(&self) -> Option<[[[i16; 3]; 3]; 2]> {
        let (sin, cos) = turn(self.facing);
        let corner = |side: f64, up: i16| {
            let half = f64::from(self.width) / 2.0 * side;
            let [x, y, z] = self.position.map(f64::from);
            short([x + cos * half, y + sin * half, z + f64::from(up)])
        };
        let [left, right] = [corner(-1.0, 0)?, corner(1.0, 0)?];
        let [left_top, right_top] = [corner(-1.0, self.height)?, corner(1.0, self.height)?];
        Some([[left, left_top, right], [right_top, right, left_top]])
    }
}

fn turn(facing: i16) -> (f64, f64) {
    (f64::from(facing) * std::f64::consts::TAU / 4096.0).sin_cos()
}

/// Faces of a room by their numbers, written `3,8-12`. There is at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Faces(BTreeSet<usize>);

/// No room has more: their corners are numbered with 16 bits.
const MOST_FACES: usize = 0x2_0000;

impl Faces {
    pub fn new(faces: impl IntoIterator<Item = usize>) -> Option<Self> {
        let faces: BTreeSet<usize> = faces.into_iter().collect();
        (!faces.is_empty()).then_some(Self(faces))
    }

    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.0.iter().copied()
    }
}

impl std::fmt::Display for Faces {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for &face in &self.0 {
            match spans.last_mut() {
                Some((_, last)) if *last + 1 == face => *last = face,
                _ => spans.push((face, face)),
            }
        }
        for (index, (first, last)) in spans.into_iter().enumerate() {
            let comma = if index == 0 { "" } else { "," };
            if first == last { write!(f, "{comma}{first}")? } else { write!(f, "{comma}{first}-{last}")? }
        }
        Ok(())
    }
}

impl std::str::FromStr for Faces {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let mut faces = BTreeSet::new();
        for span in text.split(',') {
            let (first, last) = span.split_once('-').unwrap_or((span, span));
            let (first, last): (usize, usize) = (number(first)?, number(last)?);
            if first > last || last >= MOST_FACES {
                return Err(format!("'{span}' is not a range of faces"));
            }
            faces.extend(first..=last);
        }
        Ok(Self(faces))
    }
}

/// Turns and moves a piece: `pivot` goes to `place`.
#[derive(Debug, Clone, Copy)]
pub struct Placing {
    sin: f64,
    cos: f64,
    pivot: [f64; 3],
    place: [f64; 3],
}

impl Placing {
    /// `points` are the corners of the piece, `facing` is in 4096 units per turn.
    pub fn new(points: &[[i16; 3]], place: [i16; 3], facing: i16) -> Self {
        let edge = |axis: usize, pick: fn(f64, f64) -> f64| points.iter().map(|point| f64::from(point[axis])).reduce(pick).unwrap_or(0.0);
        let middle = |axis| ((edge(axis, f64::min) + edge(axis, f64::max)) / 2.0).round();
        let (sin, cos) = turn(facing);
        Self { sin, cos, pivot: [middle(0), middle(1), edge(2, f64::min)], place: place.map(f64::from) }
    }

    fn turned(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        [x * self.cos - y * self.sin, x * self.sin + y * self.cos, z]
    }

    /// Where a corner goes; `None` when that is outside the level's space.
    pub fn point(&self, point: [i16; 3]) -> Option<[i16; 3]> {
        let turned = self.turned(std::array::from_fn(|axis| f64::from(point[axis]) - self.pivot[axis]));
        short(std::array::from_fn(|axis| turned[axis] + self.place[axis]))
    }

    fn step(&self, step: [i16; 3]) -> Option<[i16; 3]> {
        short(self.turned(step.map(f64::from)))
    }
}

fn short(values: [f64; 3]) -> Option<[i16; 3]> {
    let fits = |value: &f64| (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&value.round());
    values.iter().all(fits).then(|| values.map(|value| value.round() as i16))
}

/// The levels as they shipped, to copy from. Each is read once.
#[derive(Default)]
pub struct Shipped {
    dat: PathBuf,
    known: RefCell<BTreeMap<String, Rc<Container>>>,
}

impl Shipped {
    pub fn new(dat: &Path) -> Self {
        Self { dat: dat.to_path_buf(), known: RefCell::default() }
    }

    fn level(&self, name: &str) -> Result<Rc<Container>, String> {
        if let Some(known) = self.known.borrow().get(name) {
            return Ok(known.clone());
        }
        let source = resolve(&self.dat, name, None).ok_or(format!("there is no level {name}"))?;
        let level = Rc::new(Container::open(&source.bytes(&self.dat).map_err(|error| error.to_string())?)?);
        self.known.borrow_mut().insert(name.to_string(), level.clone());
        Ok(level)
    }

    pub fn bytes(&self, name: &str) -> Result<Vec<u8>, String> {
        Ok(Container::clone(&*self.level(name)?).close())
    }
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Add { name, position: [x, y, z], facing } => write!(f, "add {name} {x} {y} {z} {facing}"),
            Self::Move { object, position: [x, y, z] } => write!(f, "move {object} {x} {y} {z}"),
            Self::Turn { object, facing } => write!(f, "turn {object} {facing}"),
            Self::Remove { object } => write!(f, "remove {object}"),
            Self::Link { target, number, own, id } => write!(f, "link {target} {number} {own} {id}"),
            Self::Door { target, number, own, id, opening: Opening { position: [x, y, z], facing, width, height } } => {
                write!(f, "door {target} {number} {own} {id} {x} {y} {z} {facing} {width} {height}")
            }
            Self::Exit { faces, target, number, own, id } => write!(f, "exit {faces} {target} {number} {own} {id}"),
            Self::Page { from, to } => write!(f, "page {from} {to}"),
            Self::Texture { from, to } => write!(f, "texture {from} {to}"),
            Self::Paint { face, to } => write!(f, "paint {face} {to}"),
            Self::Piece { unit, faces, position: [x, y, z], facing } => write!(f, "piece {unit} {faces} {x} {y} {z} {facing}"),
            Self::Erase { faces } => write!(f, "erase {faces}"),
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

/// The field holds "name,number" and may be full.
fn link_name(target: &str, link: &str) -> Result<(String, u32), String> {
    let number: u32 = number(link)?;
    Ok((name(target, NAME_LEN.saturating_sub(1 + number.to_string().len()))?, number))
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
                let (target, number) = link_name(target, link)?;
                Change::Link { target, number, own: self::number(own)?, id: self::number(id)? }
            }
            ["door", target, link, own, id, x, y, z, facing, width, height] => {
                let (target, link) = link_name(target, link)?;
                let opening = Opening {
                    position: point(x, y, z)?,
                    facing: number(facing)?,
                    width: number(width)?,
                    height: number(height)?,
                };
                if opening.width <= 0 || opening.height <= 0 {
                    return Err("a door is wider and higher than 0".to_string());
                }
                Change::Door { target, number: link, own: number(own)?, id: number(id)?, opening }
            }
            ["exit", faces, target, link, own, id] => {
                let (target, link) = link_name(target, link)?;
                Change::Exit { faces: faces.parse()?, target, number: link, own: number(own)?, id: number(id)? }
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
            ["piece", unit, faces, x, y, z, facing] => Change::Piece {
                unit: unit.to_string(),
                faces: faces.parse()?,
                position: point(x, y, z)?,
                facing: number(facing)?,
            },
            ["erase", faces] => Change::Erase { faces: faces.parse()? },
            _ => return Err(format!("unknown change '{}'", line.trim())),
        });
        Ok(())
    }

    /// The edited unit. Pieces come from `shipped`.
    pub fn apply(&self, bytes: &[u8], shipped: &Shipped) -> Result<Vec<u8>, String> {
        let mut unit = Container::open(bytes)?;
        for change in &self.changes {
            unit.change(change, shipped).map_err(|error| format!("{change:?}: {error}"))?;
        }
        Ok(unit.close())
    }
}

/// A unit taken apart: where its pointers are, and its data.
#[derive(Clone)]
pub(crate) struct Container {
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

    pub(crate) fn close(mut self) -> Vec<u8> {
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

    fn change(&mut self, change: &Change, shipped: &Shipped) -> Result<(), String> {
        match change {
            Change::Add { name, position, facing } => self.add(name, *position, *facing),
            Change::Move { object, position } => self.put_shorts(self.object(*object)? + OBJECT_POSITION, position),
            Change::Turn { object, facing } => self.put_shorts(self.object(*object)? + OBJECT_ROTATION + 4, &[*facing]),
            Change::Remove { object } => self.remove(*object),
            Change::Link { target, number, own, id } => self.link(&format!("{target},{number}"), *own, *id),
            Change::Door { target, number, own, id, opening } => self.door(&format!("{target},{number}"), *own, *id, opening),
            Change::Exit { faces, target, number, own, id } => self.exit(faces, &format!("{target},{number}"), *own, *id),
            Change::Page { from, to } => self.page(*from, *to),
            Change::Texture { from, to } => self.texture(*from, *to),
            Change::Paint { face, to } => self.paint(*face, *to),
            Change::Piece { unit, faces, position, facing } => self.piece(&*shipped.level(unit)?, faces, *position, *facing),
            Change::Erase { faces } => self.erase(faces),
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
        // What triggers do is in the same table, from a point in it that the
        // room has. The first link of a unit comes after that.
        let last = level::link_records_end(&self.data).unwrap_or(end);
        let room = self.word(0)?;
        let signals = Some(self.word(room + ROOM_SIGNALS)?).filter(|at| (start..=end).contains(at));
        let mut record: Vec<u8> = [1, own, 18, own, id].iter().flat_map(|field| field.to_le_bytes()).collect();
        record.extend(name.as_bytes());
        record.resize(LINK_STRIDE, 0);
        let place = self.grow(start, last, end, &record)?;
        if let Some(signals) = signals {
            // Those after the new record moved up.
            for face in self.trigger_faces()? {
                let offset = self.word(face + FACE_TEXTURE - 2)? >> 16;
                if offset != usize::from(NOTHING) && signals + offset >= last {
                    self.put(face + FACE_TEXTURE, &((offset + LINK_STRIDE) as u16).to_le_bytes())?;
                }
            }
        }
        self.point(room + ROOM_SIGNALS, place + signals.map_or(0, |at| at - start))?;
        self.point(HEADER_LINKS, place)?;
        self.point(HEADER_LINKS + 4, place + end - start + LINK_STRIDE)
    }

    /// Where the room's trigger faces are.
    fn trigger_faces(&self) -> Result<Vec<usize>, String> {
        let (start, count) = self.array(ROOM_FACES, ROOM_FACE_COUNT)?;
        let is_trigger = |face: &usize| self.data.get(face + FACE_ATTRIBUTES).is_some_and(|bits| bits & FACE_TRIGGER != 0);
        Ok((0..count).map(|face| start + face * FACE_STRIDE).filter(is_trigger).collect())
    }

    /// The link record of one end of a connection.
    fn link_place(&self, name: &str, own: i32) -> Result<Option<usize>, String> {
        self.find_link(own, |field| field.eq_ignore_ascii_case(name.as_bytes()))
    }

    /// The link record with this own number, wherever it leads.
    fn link_of(&self, own: i32) -> Result<Option<usize>, String> {
        self.find_link(own, |field| !field.is_empty())
    }

    fn find_link(&self, own: i32, named: impl Fn(&[u8]) -> bool) -> Result<Option<usize>, String> {
        let (start, end) = (self.word(HEADER_LINKS)?, self.word(HEADER_LINKS + 4)?);
        let table = self.data.get(start..end).ok_or("outside the level data")?;
        let head: Vec<u8> = [1, own, 18, own].iter().flat_map(|field| field.to_le_bytes()).collect();
        let is_it = |record: &[u8]| {
            let field = &record[20..20 + NAME_LEN];
            record.starts_with(&head) && named(&field[..field.iter().position(|&byte| byte == 0).unwrap_or(NAME_LEN)])
        };
        Ok(table.windows(LINK_STRIDE).step_by(4).position(is_it).map(|index| start + index * 4))
    }

    /// A link with a way through: the doorway in the room's list and two trigger
    /// faces across it that name the link.
    fn door(&mut self, name: &str, own: i32, id: i32, opening: &Opening) -> Result<(), String> {
        let triangles = opening.triangles().ok_or("the door reaches outside the level's space")?;
        if self.link_place(name, own)?.is_none() {
            self.link(name, own, id)?;
        }
        let link = self.link_signal(name, own)?;
        let corners = triangles.as_flattened();
        self.doorway(name, own, id, corners)?;

        let (_, first) = self.array(ROOM_VERTICES, ROOM_VERTEX_COUNT)?;
        let mut vertices = Vec::new();
        for corner in corners {
            vertices.extend(corner.iter().flat_map(|value| value.to_le_bytes()));
            vertices.resize(vertices.len() + VERTEX_STRIDE - VERTEX_COLOR, 0);
        }
        self.add_vertices(&vertices, &[0; 12])?;
        let mut faces = Vec::new();
        for start in [first, first + 3] {
            for corner in start..start + 3 {
                faces.extend(u16::try_from(corner).map_err(|_| "the level has no room for more corners")?.to_le_bytes());
            }
            faces.extend([DOORWAY_FACE, 0, 0, 0]);
            faces.extend(link.to_le_bytes());
        }
        self.extend(ROOM_FACES, ROOM_FACE_COUNT, FACE_STRIDE, &faces)
    }

    /// Give an exit that the level was built with its way, or another one.
    fn exit(&mut self, faces: &Faces, name: &str, own: i32, id: i32) -> Result<(), String> {
        let (start, _) = self.array(ROOM_FACES, ROOM_FACE_COUNT)?;
        let (points, _) = self.array(ROOM_VERTICES, ROOM_VERTEX_COUNT)?;
        let triggers = self.trigger_faces()?;
        let places: Vec<usize> = faces.iter().map(|face| start + face * FACE_STRIDE).collect();
        if let Some(wrong) = faces.iter().zip(&places).find(|(_, place)| !triggers.contains(place)) {
            return Err(format!("face {} is not an exit", wrong.0));
        }
        let [first, second] = places[..] else { return Err("an exit has two faces".to_string()) };
        let mut corners = Vec::new();
        for corner in [first, first + 2, first + 4, second, second + 2, second + 4] {
            let corner = self.word(corner)? & 0xFFFF;
            corners.push(self.shorts(points + corner * VERTEX_STRIDE)?);
        }
        match self.link_of(own)? {
            Some(link) => {
                let mut field = name.as_bytes().to_vec();
                field.resize(NAME_LEN, 0);
                self.put(link + 16, &id.to_le_bytes())?;
                self.put(link + 20, &field)?;
            }
            None => self.link(name, own, id)?,
        }
        let link = self.link_signal(name, own)?;
        self.doorway(name, own, id, &corners)?;
        // The list may have grown where the faces were.
        let (start, _) = self.array(ROOM_FACES, ROOM_FACE_COUNT)?;
        for face in faces.iter() {
            self.put(start + face * FACE_STRIDE + FACE_TEXTURE, &link.to_le_bytes())?;
        }
        Ok(())
    }

    /// The link of a doorway as its trigger faces name it.
    fn link_signal(&self, name: &str, own: i32) -> Result<u16, String> {
        let signals = self.word(self.word(0)? + ROOM_SIGNALS)?;
        let offset = self.link_place(name, own)?.and_then(|link| link.checked_sub(signals));
        offset.and_then(|offset| u16::try_from(offset).ok()).ok_or_else(|| "the link is out of reach of the room".to_string())
    }

    /// Put a doorway in the room's list, in the place of the one with its number
    /// if there is one. The corners are those of its two faces.
    fn doorway(&mut self, name: &str, own: i32, id: i32, corners: &[[i16; 3]]) -> Result<(), String> {
        let room = self.word(0)?;
        let edge = |pick: fn(i16, i16) -> i16| [0, 1, 2].map(|axis| corners.iter().map(|corner| corner[axis]).reduce(pick).unwrap_or(0));
        let mut record = name.as_bytes().to_vec();
        record.resize(DOORWAY_NAME, 0);
        record.extend([own, id].iter().flat_map(|field| field.to_le_bytes()));
        let points = [edge(i16::min), edge(i16::max), [0; 3]].into_iter().chain(corners.iter().copied());
        // The two words before the triangles are 0.
        record.extend(points.flat_map(|[x, y, z]| [x, y, z, 0]).flat_map(|value| value.to_le_bytes()).take(8 * 9));
        record.truncate(DOORWAY_STRIDE);

        let list = self.word(room + ROOM_DOORWAYS)?;
        let list = if list == 0 {
            let end = self.data.len();
            self.grow(end, end, end, &0u32.to_le_bytes())?
        } else {
            list
        };
        let count = self.word(list)?;
        let places = (0..count).map(|index| list + 4 + index * DOORWAY_STRIDE);
        if let Some(there) = places.into_iter().find(|there| self.word(there + DOORWAY_NAME) == Ok(own as u32 as usize)) {
            return self.put(there, &record);
        }
        let end = list + 4 + count * DOORWAY_STRIDE;
        let list = self.grow(list, end, end, &record)?;
        self.put(list, &(count as u32 + 1).to_le_bytes())?;
        self.point(room + ROOM_DOORWAYS, list)
    }

    /// Put corners after those that are there. `colors` are their colours in
    /// the spectral realm, for a room that has any.
    fn add_vertices(&mut self, vertices: &[u8], colors: &[u8]) -> Result<(), String> {
        let (_, count) = self.array(ROOM_VERTICES, ROOM_VERTEX_COUNT)?;
        let room = self.word(0)?;
        let list = self.word(room + ROOM_SPECTRAL_COLORS)?;
        if list != 0 {
            let end = list + 2 * count;
            let place = self.grow(list, end, end, colors)?;
            self.point(room + ROOM_SPECTRAL_COLORS, place)?;
        }
        self.extend(ROOM_VERTICES, ROOM_VERTEX_COUNT, VERTEX_STRIDE, vertices)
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
        let word = u16::from_le_bytes([record[2], record[3]]);
        Ok((record, FaceTexture { page: word & PAGE_MASK, word, uvs }))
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
        let offset = self.texture_offset(showing(record, &texture, to))?;
        self.put(field, &offset.to_le_bytes())
    }

    /// The offset of a texture record. Faces share them: take an equal one, or
    /// add it.
    fn texture_offset(&mut self, record: [u8; TEXTURE_STRIDE]) -> Result<u16, String> {
        let (start, end) = self.textures()?;
        let known = (start..end).step_by(TEXTURE_STRIDE).find(|&at| self.data[at..at + TEXTURE_STRIDE] == record);
        let offset = known.unwrap_or(end) - start;
        let field = u16::try_from(offset).ok().filter(|offset| *offset != NOTHING).ok_or("the level has no room for more textures")?;
        if known.is_none() {
            let place = self.grow(start, end, end, &record)?;
            let room = self.word(0)?;
            self.point(room + ROOM_TEXTURES, place)?;
            self.point(room + ROOM_TEXTURES + 4, place + offset + TEXTURE_STRIDE)?;
        }
        Ok(field)
    }

    fn erase(&mut self, faces: &Faces) -> Result<(), String> {
        for face in faces.iter() {
            let field = level::face_texture_field(&self.data, face).ok_or(format!("no drawn face is number {face}"))?;
            self.data[field - FACE_TEXTURE + FACE_ATTRIBUTES] |= FACE_TRIGGER;
            self.put(field, &NOTHING.to_le_bytes())?;
        }
        Ok(())
    }

    /// Three `i16`.
    fn shorts(&self, at: usize) -> Result<[i16; 3], String> {
        let bytes = self.data.get(at..at + 6).ok_or("outside the level data")?;
        Ok([0, 2, 4].map(|axis| i16::from_le_bytes([bytes[axis], bytes[axis + 1]])))
    }

    /// An array of the room record: where it is, and how many it has.
    fn array(&self, pointer: usize, count: usize) -> Result<(usize, usize), String> {
        let room = self.word(0)?;
        Ok((self.word(room + pointer)?, self.word(room + count)?))
    }

    /// Put more records at the end of an array of the room record.
    fn extend(&mut self, pointer: usize, count: usize, stride: usize, extra: &[u8]) -> Result<(), String> {
        let (start, length) = self.array(pointer, count)?;
        let end = start + length * stride;
        let place = self.grow(start, end, end, extra)?;
        let room = self.word(0)?;
        self.point(room + pointer, place)?;
        self.put(room + count, &((length + extra.len() / stride) as u32).to_le_bytes())
    }

    /// The morph list, record by record, and where its end mark is.
    fn morph(&self) -> Result<(Vec<[i16; 7]>, usize), String> {
        let mut at = self.word(self.word(0)? + ROOM_MORPH)?;
        let mut list = Vec::new();
        while at != 0 {
            // The end mark may be the last thing in the data.
            let ([dx, dy, dz], [_, _, vertex]) = (self.shorts(at)?, self.shorts(at + 2)?);
            if vertex < 0 {
                break;
            }
            let [x, y, z] = self.shorts(at + 8)?;
            list.push([dx, dy, dz, vertex, x, y, z]);
            at += MORPH_STRIDE;
        }
        Ok((list, at))
    }

    /// The colour that each vertex has in the spectral realm, if they change.
    fn spectral_color(&self, vertex: usize) -> Result<Option<u16>, String> {
        let list = self.word(self.word(0)? + ROOM_SPECTRAL_COLORS)?;
        let bytes = self.data.get(list + 2 * vertex..list + 2 * vertex + 2).ok_or("outside the level data")?;
        Ok((list != 0).then(|| u16::from_le_bytes([bytes[0], bytes[1]])))
    }

    /// Copy faces of another level. Their corners are not joined to those that
    /// are there.
    fn piece(&mut self, from: &Self, faces: &Faces, position: [i16; 3], facing: i16) -> Result<(), String> {
        const FAR: &str = "the piece reaches outside the level's space";
        let (old_vertices, _) = from.array(ROOM_VERTICES, ROOM_VERTEX_COUNT)?;
        let (old_textures, _) = from.textures()?;
        let (_, first) = self.array(ROOM_VERTICES, ROOM_VERTEX_COUNT)?;
        // The faces as they are, and the corners they need in a new order.
        let mut numbers: BTreeMap<usize, usize> = BTreeMap::new();
        let mut corners = Vec::new();
        let mut added = Vec::new();
        for face in faces.iter() {
            let field = level::face_texture_field(&from.data, face).ok_or(format!("face {face} is not drawn there"))?;
            let at = field - FACE_TEXTURE;
            let mut record: [u8; FACE_STRIDE] = std::array::from_fn(|byte| from.data[at + byte]);
            for corner in 0..3 {
                let old = usize::from(u16::from_le_bytes([record[2 * corner], record[2 * corner + 1]]));
                let new = *numbers.entry(old).or_insert_with(|| {
                    corners.push(old);
                    first + corners.len() - 1
                });
                let new = u16::try_from(new).map_err(|_| "the level has no room for more corners")?;
                record[2 * corner..2 * corner + 2].copy_from_slice(&new.to_le_bytes());
            }
            let texture = u16::from_le_bytes([record[FACE_TEXTURE], record[FACE_TEXTURE + 1]]);
            if texture != NOTHING {
                let (texture, _) = from.record(old_textures + usize::from(texture))?;
                record[FACE_TEXTURE..].copy_from_slice(&self.texture_offset(texture)?.to_le_bytes());
            }
            added.extend(record);
        }
        let places = corners.iter().map(|old| from.shorts(old_vertices + old * VERTEX_STRIDE)).collect::<Result<Vec<_>, _>>()?;
        let placing = Placing::new(&places, position, facing);

        let (mut vertices, mut colors) = (Vec::new(), Vec::new());
        for (&old, &place) in corners.iter().zip(&places) {
            let at = old_vertices + old * VERTEX_STRIDE;
            let rest = from.data.get(at + VERTEX_COLOR..at + VERTEX_STRIDE).ok_or("outside the level data")?;
            vertices.extend(placing.point(place).ok_or(FAR)?.iter().flat_map(|value| value.to_le_bytes()));
            vertices.extend(rest);
            let material = u16::from_le_bytes([rest[0], rest[1]]);
            colors.extend(from.spectral_color(old)?.unwrap_or(material).to_le_bytes());
        }

        // The other realm, when this level has one.
        let room = self.word(0)?;
        let (known, end) = self.morph()?;
        if end != 0 {
            let mut moves: Vec<[i16; 7]> = Vec::new();
            for [dx, dy, dz, old, ..] in from.morph()?.0 {
                let Some(new) = numbers.get(&(old as usize)) else { continue };
                let new = i16::try_from(*new).map_err(|_| "the level has no room for more moving corners")?;
                let [dx, dy, dz] = placing.step([dx, dy, dz]).ok_or(FAR)?;
                let [x, y, z] = placing.point(places[usize::from(new as u16) - first]).ok_or(FAR)?;
                moves.push([dx, dy, dz, new, x, y, z]);
            }
            moves.sort_by_key(|record| record[3]);
            let moves: Vec<u8> = moves.iter().flatten().flat_map(|value| value.to_le_bytes()).collect();
            let place = self.grow(end - known.len() * MORPH_STRIDE, end, end + MORPH_MARK, &moves)?;
            self.point(room + ROOM_MORPH, place)?;
        }
        self.add_vertices(&vertices, &colors)?;
        self.extend(ROOM_FACES, ROOM_FACE_COUNT, FACE_STRIDE, &added)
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
    /// The name of the level as it shipped, before the changes.
    pub shipped: String,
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
        let shipped = format!("{}{base}", loose::LOST_PREFIX);
        let cut = loose::level_file(dat, &shipped);
        if cut.is_some() {
            return Some(UnitSource { file: cut, entry: 0, shipped, edits });
        }
    }
    let archived = if loose::is_explicit(base) { None } else { level::resolve_unit_entry(dat, base) };
    match archived {
        Some(entry) => Some(UnitSource { file: None, entry, shipped: base.to_string(), edits }),
        None => Some(UnitSource { file: Some(loose::level_file(dat, base)?), entry: 0, shipped: base.to_string(), edits }),
    }
}

impl UnitSource {
    /// The unit's bytes with its changes applied.
    pub fn bytes(&self, dat: &Path) -> Result<Vec<u8>, LevelError> {
        let bytes = level::unit_bytes(self.file.as_deref().unwrap_or(dat), self.entry)?;
        let shipped = Shipped::new(dat);
        self.edits
            .iter()
            .try_fold(bytes, |bytes, edit| edit.apply(&bytes, &shipped))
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
        let bytes = LevelEdit::parse(text)?.apply(&unit(), &Shipped::default())?;
        level::unit_facts(&bytes).map_err(|error| error.to_string())
    }

    #[test]
    fn no_change_gives_the_same_bytes() {
        assert_eq!(LevelEdit::default().apply(&unit(), &Shipped::default()), Ok(unit()));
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
                    texture 4:0,0,62,62 1400:64,0,126,62\npaint 7 5:0,0,30,30\n\
                    piece lost:lair1 0,3-5,9 1 -2 3 1024\nerase 7-8\ndoor lair35 1 2 -3 1 -2 3 1024 640 900\n# To do: more.\n";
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
        let bytes = source.edits.iter().try_fold(unit(), |bytes, edit| edit.apply(&bytes, &Shipped::default())).expect("applies");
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
        let bytes = LevelEdit::parse("page 40 1400").expect("parses").apply(&unit(), &Shipped::default()).expect("applies");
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
        let bytes = LevelEdit::parse(text)?.apply(&painted(), &Shipped::default())?;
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

    /// Two faces on four corners, the second one without a texture. Corner 3
    /// moves in the spectral realm, where each corner has a colour.
    pub(crate) fn moving() -> Container {
        const AT: usize = 0x280;
        let mut unit = Container::open(&unit()).expect("opens");
        unit.data.resize(AT + 0xA0, 0);
        let shorts = |unit: &mut Container, at: usize, values: &[i16]| unit.put_shorts(AT + at, values).expect("fits");
        for (index, [x, y, z]) in [[100, 0, 10], [300, 0, 10], [300, 100, 10], [100, 100, 60]].into_iter().enumerate() {
            shorts(&mut unit, 12 * index, &[x, y, z, 0x100 + index as i16, 7, 8]);
        }
        shorts(&mut unit, 0x30, &[0, 1, 2, 2, 5, 12, 0, 2, 3, 0, 6, -1]);
        shorts(&mut unit, 0x50, &[0, 0, -40, 3, 100, 100, 60, 0, 0, 0, -1]);
        shorts(&mut unit, 0x70, &[0x200, 0x201, 0x202, 0x203]);
        for (field, value) in [(ROOM_VERTEX_COUNT, 4), (ROOM_FACE_COUNT, 2)] {
            unit.put(ROOM + field, &[value]).expect("fits");
        }
        for (field, at) in [(ROOM_VERTICES, 0), (ROOM_FACES, 0x30), (ROOM_MORPH, 0x50), (ROOM_SPECTRAL_COLORS, 0x70)] {
            unit.point(ROOM + field, AT + at).expect("fits");
        }
        unit
    }

    /// With `lost:lair1`, the level of [`moving`].
    pub(crate) fn source() -> Shipped {
        let shipped = Shipped::default();
        shipped.known.borrow_mut().insert("lost:lair1".to_string(), Rc::new(moving()));
        shipped
    }

    fn with_source(text: &str, to: &[u8]) -> Result<Container, String> {
        Container::open(&LevelEdit::parse(text)?.apply(to, &source())?)
    }

    #[test]
    fn a_piece_of_another_level_comes_with_all_it_has() {
        // A quarter turn about the middle of its underside, 200,50,10.
        let text = "piece lost:lair1 0-1 1000 2000 -30 1024\npaint 2 1400:0,0,62,62";
        let unit = with_source(text, &moving().close()).expect("applies");
        let (at, count) = unit.array(ROOM_VERTICES, ROOM_VERTEX_COUNT).expect("corners");
        let corners: Vec<_> = (4..count).map(|corner| unit.shorts(at + 12 * corner).expect("inside")).collect();
        assert_eq!(corners, [[1050, 1900, -30], [1050, 2100, -30], [950, 2100, -30], [950, 1900, 20]]);
        assert_eq!(unit.data[at + 12 * 7 + 6], 3, "its colour");
        let faces = level::drawn_faces(&unit.close()).expect("decodes");
        let pages: Vec<_> = faces.iter().map(|(number, texture)| (*number, texture.map(|texture| texture.page))).collect();
        assert_eq!(pages, [(0, Some(41)), (1, None), (2, Some(1400)), (3, None)], "only the copy is painted");

        let unit = with_source("piece lost:lair1 1 1000 2000 -30 1024", &moving().close()).expect("applies");
        let (moves, _) = unit.morph().expect("a list");
        assert_eq!(moves, [[0, 0, -40, 3, 100, 100, 60], [0, 0, -40, 6, 950, 1900, 20]], "the corner with its new number");
        let colors: Vec<_> = (0..7).map(|corner| unit.spectral_color(corner).expect("inside").expect("a colour")).collect();
        assert_eq!(colors, [0x200, 0x201, 0x202, 0x203, 0x200, 0x202, 0x203]);
        let report = level::parse_pcm_bytes(&unit.close()).expect("decodes").structure.reloc;
        assert_eq!((report.zero, report.out_of_range), (0, 0));
    }

    #[test]
    fn a_piece_fits_a_level_with_one_realm() {
        let unit = with_source("piece lost:lair1 0-1 0 0 0 0", &unit()).expect("applies");
        assert_eq!((unit.morph().expect("none").0.len(), unit.spectral_color(0)), (0, Ok(None)));
        assert_eq!(level::unit_facts(&unit.close()).expect("decodes").triangles.faces, [[0, 1, 2], [0, 2, 3]]);
        assert!(with_source("piece lost:lair1 2 0 0 0 0", &super::tests::unit()).is_err(), "it has two faces");
        assert!(with_source("piece lost:lair1 0 32700 0 0 0", &super::tests::unit()).is_err(), "too far out");
        assert!(with_source("piece nowhere 0 0 0 0 0", &super::tests::unit()).is_err());
    }

    #[test]
    fn a_door_leads_out_of_the_level() {
        // It looks to +x: one leaves towards higher x.
        let text = "door lair3 7 8 -99 1000 50 10 1024 200 300\ndoor lair2 6 5 900 0 -500 10 0 100 300";
        let unit = with_source(text, &moving().close()).expect("applies");
        assert_eq!(unit.spectral_color(11), Ok(Some(0)), "a colour for every corner");
        let bytes = unit.close();
        let facts = level::unit_facts(&bytes).expect("decodes");
        assert_eq!(facts.unit.link_table.len(), 2, "lair2 had a link already, lair3 gets one");
        assert_eq!(facts.triangles.faces.len(), 2, "nothing more to see or to hit");
        assert_eq!((facts.unit.structure.reloc.zero, facts.unit.structure.reloc.out_of_range), (0, 0));

        let doors = level::unit_world(&bytes).expect("decodes").4;
        let [first, second] = &doors[..] else { panic!("two doors: {doors:?}") };
        assert_eq!((first.target.as_str(), first.target_number, first.number, first.target_id), ("lair3", 7, 8, -99));
        assert_eq!((first.corner, first.faces.len()), ([1000, -50, 10], 2));
        assert_eq!((second.target.as_str(), second.number, second.corner, second.faces.len()), ("lair2", 5, [-50, -500, 10], 2));
        for (from, to, out) in [
            ([990, 0, 50], [1010, 0, 50], true),
            ([990, 100, 280], [1010, 100, 280], true),
            ([1010, 0, 50], [990, 0, 50], false),
            ([990, 200, 50], [1010, 200, 50], false),
        ] {
            assert_eq!(first.crossed(from, to), out, "{from:?}");
        }
        assert!(second.crossed([0, -490, 20], [0, -510, 20]));
    }

    #[test]
    fn an_exit_of_the_level_gets_a_way_and_another() {
        // A door whose faces are 2 and 3, then the same faces with a new end.
        let made = with_source("door lair3 7 8 -99 1000 50 10 1024 200 300", &moving().close()).expect("applies").close();
        let faces = level::face_count(&made).expect("counts");
        let exit = format!("{}-{}", faces - 2, faces - 1);
        let before = level::unit_world(&made).expect("decodes").4;
        let doors = |text: &str| {
            let bytes = with_source(text, &made)?.close();
            level::unit_world(&bytes).map(|world| world.4).map_err(|error| error.to_string())
        };
        let again = doors(&format!("exit {exit} retreat6 75 8 -7")).expect("applies");
        assert_eq!(again.len(), before.len(), "in the place of the old one");
        let door = again.last().expect("a door");
        assert_eq!((door.target.as_str(), door.target_number, door.number, door.target_id), ("retreat6", 75, 8, -7));
        let old = before.last().expect("a door");
        assert_eq!((door.corner, &door.faces), (old.corner, &old.faces), "it stays where it is");

        let other = doors(&format!("exit {exit} retreat6 75 9 -7")).expect("applies");
        assert_eq!(other.len(), before.len() + 1, "another number is another doorway");
        assert_eq!(other.last().map(|door| door.faces.len()), Some(2));
        assert!(doors("exit 0-1 retreat6 75 9 -7").is_err(), "a wall is not an exit");
        assert!(doors(&format!("exit {} retreat6 75 9 -7", faces - 1)).is_err(), "one face is not enough");
    }

    #[test]
    fn a_level_without_links_gets_its_first() {
        let mut unit = moving();
        unit.data[LINKS + 4] = 0;
        assert!(level::link_records_end(&unit.data).is_none());
        let bytes = with_source("door lair3 7 8 -99 1000 50 10 1024 200 300", &unit.close()).expect("applies").close();
        assert_eq!(level::unit_world(&bytes).expect("decodes").4[0].faces.len(), 2);
    }

    #[test]
    fn erased_faces_are_gone_but_counted() {
        let unit = with_source("erase 0", &moving().close()).expect("applies");
        let bytes = unit.close();
        assert_eq!(level::drawn_faces(&bytes).expect("decodes"), [(1, None)]);
        assert_eq!(level::unit_facts(&bytes).expect("decodes").triangles.faces, [[0, 2, 3]], "not solid either");
        assert!(with_source("erase 0\nerase 0", &moving().close()).is_err(), "only once");
    }

    #[test]
    fn equal_texture_records_are_stored_once() {
        let size = |text: &str| LevelEdit::parse(text).expect("parses").apply(&painted(), &Shipped::default()).expect("applies").len();
        let one = size("paint 0 1400:0,0,62,62");
        assert_eq!(size("paint 0 1400:0,0,62,62\npaint 2 1400:0,0,62,62"), one);
        assert_eq!(size("paint 0 1400:0,0,62,62\npaint 2 1401:0,0,62,62"), one + TEXTURE_STRIDE, "it grows in place");
        let bytes = LevelEdit::parse("paint 0 1400:0,0,62,62").expect("parses").apply(&painted(), &Shipped::default()).expect("applies");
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
            ("erase 5-3", "not a range"),
            ("erase 0-999999999", "not a range"),
            ("erase", "unknown change"),
            ("door lair35 1 2 3 0 0 0 0 0 9", "wider"),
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
