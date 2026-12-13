//! The level being edited: its changes, what they give, and how to undo them.
//! There is no window here.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::level::{self, Tile, UnitFacts};
use crate::level_edit::{self, Change, Experience, Faces, LevelEdit, Shipped};

/// A level of an experience, open for editing.
pub struct Document {
    pub unit: String,
    file: PathBuf,
    /// The level before this file's own changes.
    source: Vec<u8>,
    source_objects: usize,
    source_faces: usize,
    /// The levels that pieces come from, the name of this one among them, and
    /// how many faces it has there.
    shipped: Shipped,
    own: String,
    own_faces: usize,
    /// A level of the demo: only a source for others.
    pub sample: bool,
    edit: LevelEdit,
    saved: LevelEdit,
    undo: Vec<LevelEdit>,
    redo: Vec<LevelEdit>,
    /// The edited level and what is in it.
    pub bytes: Vec<u8>,
    pub facts: UnitFacts,
    /// Goes up with every change, so a view knows when it is old.
    pub revision: u64,
}

impl Document {
    /// Open `unit` as the experience in `folder` has it. Its changes go to
    /// `<folder>/<unit>.level`.
    pub fn open(dat: &Path, folder: &Path, unit: &str) -> Result<Self, String> {
        let experience = Experience::load(folder)?;
        let mut source = level_edit::resolve(dat, unit, Some(&experience)).ok_or(format!("there is no level {unit}"))?;
        let own = source.shipped.clone();
        let file = folder.join(format!("{}.level", unit.to_ascii_lowercase()));
        // The file's own changes are the last; those before it are fixed here.
        let edit = if file.is_file() { source.edits.pop().unwrap_or_default() } else { LevelEdit::default() };
        let text = |error: level::LevelError| error.to_string();
        let mut level = Self::new(unit.to_string(), file, source.bytes(dat).map_err(text)?, edit, Shipped::new(dat), own)?;
        level.sample = crate::loose::is_explicit(unit);
        Ok(level)
    }

    /// Start the level `unit` as a copy of `base`. It exists once it is saved.
    ///
    /// The copy is of the level as it shipped: it stands alone and does not
    /// follow the changes to the other.
    pub fn create(dat: &Path, folder: &Path, base: &str, unit: &str) -> Result<Self, String> {
        let file = folder.join(format!("{unit}.level"));
        if file.exists() {
            return Err(format!("{} is there already", file.display()));
        }
        let source = level_edit::resolve(dat, base, None).ok_or(format!("there is no level {base}"))?;
        let own = source.shipped.clone();
        let source = source.bytes(dat).map_err(|error| error.to_string())?;
        let edit = LevelEdit { base: Some(base.to_string()), ..LevelEdit::default() };
        let mut level = Self::new(unit.to_string(), file, source, edit, Shipped::new(dat), own)?;
        level.saved = LevelEdit::default();
        Ok(level)
    }

    fn new(unit: String, file: PathBuf, source: Vec<u8>, edit: LevelEdit, shipped: Shipped, own: String) -> Result<Self, String> {
        let source_objects = level::unit_facts(&source).map_err(|error| error.to_string())?.objects.objects.len();
        let count = |bytes: &[u8]| level::face_count(bytes).unwrap_or(0);
        let source_faces = count(&source);
        // Changes of an experience this one continues may have added some.
        let own_faces = shipped.bytes(&own).map_or(source_faces, |bytes| count(&bytes));
        let (bytes, facts) = applied(&source, &edit, &shipped)?;
        let (undo, redo) = (Vec::new(), Vec::new());
        Ok(Self { unit, file, source, source_objects, source_faces, shipped, own, own_faces, sample: false, saved: edit.clone(), edit, undo, redo, bytes, facts, revision: 0 })
    }

    pub fn changes(&self) -> &[Change] {
        &self.edit.changes
    }

    pub fn is_saved(&self) -> bool {
        self.edit == self.saved
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Write the changes. Without any, the file goes away.
    pub fn save(&mut self) -> Result<(), String> {
        let empty = self.edit.changes.is_empty() && self.edit.base.is_none();
        let done = match empty {
            true if self.file.is_file() => std::fs::remove_file(&self.file),
            true => Ok(()),
            false => std::fs::write(&self.file, self.edit.to_string()),
        };
        done.map_err(|error| format!("{}: {error}", self.file.display()))?;
        self.saved = self.edit.clone();
        Ok(())
    }

    pub fn undo(&mut self) -> Result<(), String> {
        let Some(edit) = self.undo.pop() else { return Ok(()) };
        self.redo.push(std::mem::replace(&mut self.edit, edit));
        self.apply()
    }

    pub fn redo(&mut self) -> Result<(), String> {
        let Some(edit) = self.redo.pop() else { return Ok(()) };
        self.undo.push(std::mem::replace(&mut self.edit, edit));
        self.apply()
    }

    /// Make a change. `joined` ones go on with the last step, as while dragging:
    /// one undo takes them all back. A change that does not fit changes nothing.
    fn change(&mut self, joined: bool, make: impl FnOnce(&mut LevelEdit, usize)) -> Result<(), String> {
        if self.sample {
            return Err("Este nivel es solo de muestra: copia de él, o haz uno nuevo con clic derecho en la lista.".to_string());
        }
        let before = self.edit.clone();
        make(&mut self.edit, self.source_objects);
        if self.edit == before {
            return Ok(());
        }
        if let Err(error) = self.apply() {
            self.edit = before;
            return Err(error);
        }
        if !joined || self.undo.is_empty() {
            self.undo.push(before);
        }
        self.redo.clear();
        Ok(())
    }

    fn apply(&mut self) -> Result<(), String> {
        (self.bytes, self.facts) = applied(&self.source, &self.edit, &self.shipped)?;
        self.revision += 1;
        Ok(())
    }

    /// Place one more object. The result is its number.
    pub fn add(&mut self, name: &str, position: [i16; 3], facing: i16) -> Result<usize, String> {
        let add = Change::Add { name: name.to_ascii_lowercase(), position, facing };
        // The file must read back.
        LevelEdit::parse(&add.to_string())?;
        self.change(false, |edit, _| edit.changes.push(add))?;
        Ok(self.facts.objects.objects.len() - 1)
    }

    pub fn place(&mut self, object: usize, position: [i16; 3], joined: bool) -> Result<(), String> {
        self.change(joined, |edit, count| match own_change(edit, count, object, |change| matches!(change, Change::Move { .. })) {
            Some(Change::Add { position: at, .. } | Change::Move { position: at, .. }) => *at = position,
            _ => edit.changes.push(Change::Move { object, position }),
        })
    }

    /// `facing` is in 4096 units per turn.
    pub fn turn(&mut self, object: usize, facing: i16, joined: bool) -> Result<(), String> {
        self.change(joined, |edit, count| match own_change(edit, count, object, |change| matches!(change, Change::Turn { .. })) {
            Some(Change::Add { facing: at, .. } | Change::Turn { facing: at, .. }) => *at = facing,
            _ => edit.changes.push(Change::Turn { object, facing }),
        })
    }

    /// Take an object away. One added here leaves no trace in the file.
    pub fn remove(&mut self, object: usize) -> Result<(), String> {
        self.change(false, |edit, count| {
            let (start, added) = tail(edit, count, object);
            let tail = edit.changes.split_off(start);
            for (index, mut change) in tail.into_iter().enumerate() {
                let about = match &mut change {
                    Change::Move { object, .. } | Change::Turn { object, .. } => Some(object),
                    _ => None,
                };
                let own = Some(start + index) == added || about.as_deref() == Some(&object);
                if let Some(about) = about
                    && added.is_some()
                    && *about > object
                {
                    *about -= 1;
                }
                if !own {
                    edit.changes.push(change);
                }
            }
            if added.is_none() {
                edit.changes.push(Change::Remove { object });
            }
        })
    }

    /// Let every face that shows one texture show another. Trying one after the
    /// other is one change: the first one's faces go on to the last.
    pub fn retexture(&mut self, from: Tile, to: Tile) -> Result<(), String> {
        if from == to {
            return Ok(());
        }
        self.change(false, |edit, _| match edit.changes.last_mut() {
            Some(Change::Texture { from: first, to: last }) if *last == from && *first != to => *last = to,
            // Back to where it began.
            Some(Change::Texture { from: first, to: last }) if *last == from && *first == to => {
                edit.changes.pop();
            }
            _ => edit.changes.push(Change::Texture { from, to }),
        })
    }

    /// Let single faces show a texture.
    pub fn paint(&mut self, faces: &[usize], to: Tile) -> Result<(), String> {
        self.change(false, |edit, _| {
            for &face in faces {
                // A later change of every face may count on the older line.
                let since = edit.changes.iter().rposition(|change| matches!(change, Change::Texture { .. } | Change::Page { .. }));
                let recent = &mut edit.changes[since.map_or(0, |index| index + 1)..];
                let own = recent.iter_mut().find_map(|change| match change {
                    Change::Paint { face: of, to } if *of == face => Some(to),
                    _ => None,
                });
                match own {
                    Some(old) => *old = to,
                    None => edit.changes.push(Change::Paint { face, to }),
                }
            }
        })
    }

    /// The level as it shipped that these faces can be copied from, and those
    /// it has.
    pub fn copyable(&self, faces: &BTreeSet<usize>) -> Option<(String, Faces)> {
        Some((self.own.clone(), Faces::new(faces.iter().copied().filter(|&face| face < self.own_faces))?))
    }

    /// The bytes of a level as it shipped.
    pub fn shipped(&self, unit: &str) -> Result<Vec<u8>, String> {
        self.shipped.bytes(unit)
    }

    /// The faces that a change added.
    pub fn added_faces(&self, change: usize) -> Range<usize> {
        added_faces(&self.edit, self.source_faces, change)
    }

    /// The change that added a face as part of a piece.
    pub fn piece_of(&self, face: usize) -> Option<usize> {
        (0..self.edit.changes.len()).find(|&change| self.added_faces(change).contains(&face))
    }

    /// Put a piece of another level here. The result is its change.
    pub fn add_piece(&mut self, unit: &str, faces: &Faces, position: [i16; 3], facing: i16) -> Result<usize, String> {
        let piece = Change::Piece { unit: unit.to_string(), faces: faces.clone(), position, facing };
        self.change(false, |edit, _| edit.changes.push(piece))?;
        Ok(self.edit.changes.len() - 1)
    }

    pub fn place_piece(&mut self, change: usize, position: [i16; 3], facing: i16, joined: bool) -> Result<(), String> {
        self.change(joined, |edit, _| {
            if let Some(Change::Piece { position: at, facing: to, .. }) = edit.changes.get_mut(change) {
                (*at, *to) = (position, facing);
            }
        })
    }

    /// Open a gap.
    pub fn erase(&mut self, faces: &BTreeSet<usize>) -> Result<(), String> {
        self.change(false, |edit, _| erase(edit, faces))
    }

    /// Make a door, and the gap in the wall it goes through.
    pub fn add_door(&mut self, door: Change, gap: &BTreeSet<usize>) -> Result<(), String> {
        // The file must read back.
        LevelEdit::parse(&door.to_string())?;
        self.change(false, |edit, _| {
            if !gap.is_empty() {
                erase(edit, gap);
            }
            edit.changes.push(door);
        })
    }

    pub fn place_door(&mut self, change: usize, position: [i16; 3], joined: bool) -> Result<(), String> {
        self.change(joined, |edit, _| {
            if let Some(Change::Door { opening, .. }) = edit.changes.get_mut(change) {
                opening.position = position;
            }
        })
    }

    /// Take back one change of the list, keeping the later ones. An object that
    /// was added or removed renumbers the others, so those changes go last.
    pub fn drop_change(&mut self, index: usize) -> Result<(), String> {
        let renumbers = |change: &Change| matches!(change, Change::Add { .. } | Change::Remove { .. });
        let later = |change: &Change| matches!(change, Change::Move { .. } | Change::Turn { .. } | Change::Remove { .. });
        match self.edit.changes.get(index) {
            None => Ok(()),
            Some(change) if renumbers(change) && self.edit.changes[index + 1..].iter().any(later) => {
                Err("later changes count on this one".to_string())
            }
            Some(_) => {
                let gone = self.added_faces(index);
                self.change(false, |edit, _| {
                    forget_faces(edit, index + 1, &gone);
                    cut(edit, index);
                })
            }
        }
    }
}

/// Gaps that follow each other are one line.
fn erase(edit: &mut LevelEdit, faces: &BTreeSet<usize>) {
    let mut all = faces.clone();
    if let Some(Change::Erase { faces }) = edit.changes.last() {
        all.extend(faces.iter());
        edit.changes.pop();
    }
    edit.changes.extend(Faces::new(all).map(|faces| Change::Erase { faces }));
}

/// Remove a change and the comment above it.
fn cut(edit: &mut LevelEdit, index: usize) {
    edit.changes.remove(index);
    if index + 1 < edit.notes.len() {
        edit.notes.remove(index);
    }
}

fn added_faces(edit: &LevelEdit, source_faces: usize, change: usize) -> Range<usize> {
    let start = source_faces + edit.changes[..change].iter().map(Change::added_faces).sum::<usize>();
    start..start + edit.changes[change].added_faces()
}

/// Faces go away: the changes from `start` on no longer speak of them, and
/// count the ones after them anew.
fn forget_faces(edit: &mut LevelEdit, start: usize, gone: &Range<usize>) {
    let left = |face: usize| match face {
        face if gone.contains(&face) => None,
        face if face >= gone.end => Some(face - gone.len()),
        face => Some(face),
    };
    for index in (start..edit.changes.len()).rev() {
        let kept = match &mut edit.changes[index] {
            Change::Paint { face, .. } => left(*face).map(|new| *face = new),
            Change::Erase { faces } => Faces::new(faces.iter().filter_map(left)).map(|new| *faces = new),
            _ => Some(()),
        };
        if kept.is_none() {
            cut(edit, index);
        }
    }
}

fn applied(source: &[u8], edit: &LevelEdit, shipped: &Shipped) -> Result<(Vec<u8>, UnitFacts), String> {
    let bytes = edit.apply(source, shipped)?;
    let facts = level::unit_facts(&bytes).map_err(|error| error.to_string())?;
    Ok((bytes, facts))
}

/// Where the changes start that give `object` its present number, and which of
/// them added it.
fn tail(edit: &LevelEdit, mut count: usize, object: usize) -> (usize, Option<usize>) {
    let (mut start, mut added) = (0, None);
    for (index, change) in edit.changes.iter().enumerate() {
        match change {
            Change::Add { .. } => {
                if count == object {
                    added = Some(index);
                }
                count += 1;
            }
            Change::Remove { .. } => {
                // Everything may have another number from here on.
                (start, added) = (index + 1, None);
                count -= 1;
            }
            _ => {}
        }
    }
    (start, added)
}

/// The change to rewrite instead of adding one more: the one that added the
/// object, or the last of this kind about it.
fn own_change(
    edit: &mut LevelEdit,
    count: usize,
    object: usize,
    kind: impl Fn(&Change) -> bool,
) -> Option<&mut Change> {
    let (start, added) = tail(edit, count, object);
    let index = added.or_else(|| {
        (start..edit.changes.len()).rev().find(|&index| {
            let change = &edit.changes[index];
            let about = matches!(change, Change::Move { object: of, .. } | Change::Turn { object: of, .. } if *of == object);
            about && kind(change)
        })
    })?;
    edit.changes.get_mut(index)
}

#[cfg(test)]
mod tests {
    use super::Document;
    use crate::level_edit::{LevelEdit, Shipped, tests::{moving, painted, source, unit}};

    fn document(text: &str) -> Document {
        let file = std::path::PathBuf::from("lair35.level");
        Document::new("lair35".to_string(), file, unit(), LevelEdit::parse(text).expect("parses"), Shipped::default(), "lair35".to_string()).expect("opens")
    }

    fn text(document: &Document) -> String {
        document.edit.to_string()
    }

    #[test]
    fn moving_again_rewrites_the_same_line() {
        let mut open = document("");
        assert_eq!(open.add("Raziel", [1, 2, 3], 0), Ok(1));
        open.place(1, [4, 5, 6], false).expect("places");
        open.turn(1, 1024, false).expect("turns");
        open.place(0, [7, 8, 9], false).expect("places");
        open.place(0, [7, 8, 10], false).expect("places");
        open.turn(0, 5, false).expect("turns");
        assert_eq!(text(&open), "add raziel 4 5 6 1024\nmove 0 7 8 10\nturn 0 5\n");
        assert_eq!(open.facts.objects.objects[0].position, [7, 8, 10]);
    }

    #[test]
    fn one_undo_takes_back_a_whole_drag() {
        let mut open = document("");
        open.place(0, [1, 0, 0], false).expect("places");
        for x in 2..9 {
            open.place(0, [x, 0, 0], true).expect("places");
        }
        assert!(!open.is_saved());
        open.undo().expect("undoes");
        assert_eq!((text(&open).as_str(), open.is_saved(), open.can_undo()), ("", true, false));
        open.redo().expect("redoes");
        assert_eq!(open.facts.objects.objects[0].position, [8, 0, 0]);
        open.turn(0, 1, false).expect("turns");
        assert!(!open.can_redo(), "a new change ends the old future");
    }

    #[test]
    fn removing_an_added_object_leaves_no_trace() {
        let mut open = document("");
        for name in ["raziel", "marker"] {
            open.add(name, [0; 3], 0).expect("adds");
        }
        open.place(2, [5, 5, 5], false).expect("places");
        open.remove(1).expect("removes");
        assert_eq!(text(&open), "add marker 5 5 5 0\n");
        let names: Vec<_> = open.facts.objects.objects.iter().map(|object| object.name.as_str()).collect();
        assert_eq!(names, ["torch", "marker"]);
    }

    #[test]
    fn removing_a_level_object_renumbers_what_follows() {
        let mut open = document("");
        open.add("raziel", [0; 3], 0).expect("adds");
        open.place(0, [1, 1, 1], false).expect("places");
        open.remove(0).expect("removes");
        assert_eq!(text(&open), "add raziel 0 0 0 0\nremove 0\n");
        // Raziel is object 0 now, and the line that added him counts otherwise.
        open.place(0, [2, 2, 2], false).expect("places");
        assert_eq!(text(&open), "add raziel 0 0 0 0\nremove 0\nmove 0 2 2 2\n");
        assert_eq!(open.facts.objects.objects[0].position, [2, 2, 2]);
        assert!(open.drop_change(1).is_err(), "the move counts on it");
        open.drop_change(2).expect("drops");
        open.drop_change(1).expect("drops");
        assert_eq!(text(&open), "add raziel 0 0 0 0\n");
    }

    #[test]
    fn trying_textures_leaves_one_line() {
        let [own, second, third] = ["40:0,0,62,62", "7:0,0,62,62", "8:64,0,126,62"].map(|text| text.parse().expect("a texture"));
        let file = std::path::PathBuf::from("lair35.level");
        let mut open = Document::new("lair35".to_string(), file, painted(), LevelEdit::default(), Shipped::default(), "lair35".to_string()).expect("opens");
        open.retexture(own, second).expect("changes");
        open.retexture(second, third).expect("changes");
        assert_eq!(text(&open), "texture 40:0,0,62,62 8:64,0,126,62\n");
        open.paint(&[0, 2], second).expect("paints");
        open.paint(&[2], own).expect("paints");
        assert_eq!(text(&open), "texture 40:0,0,62,62 8:64,0,126,62\npaint 0 7:0,0,62,62\npaint 2 40:0,0,62,62\n");
        for _ in 0..3 {
            open.undo().expect("undoes");
        }
        assert_eq!(text(&open), "texture 40:0,0,62,62 7:0,0,62,62\n");
        open.retexture(second, own).expect("changes");
        assert_eq!(text(&open), "", "back to where it began");
    }

    /// A level with two faces that can take pieces of `lost:lair1`, its equal.
    fn building(text: &str) -> Document {
        let edit = LevelEdit::parse(text).expect("parses");
        Document::new("lair1".to_string(), "lair1.level".into(), moving().close(), edit, source(), "lost:lair1".to_string()).expect("opens")
    }

    #[test]
    fn a_piece_is_put_moved_and_taken_away() {
        let mut open = building("");
        let (unit, faces) = open.copyable(&[0, 1].into()).expect("its own faces");
        assert_eq!((unit.as_str(), faces.to_string().as_str()), ("lost:lair1", "0-1"));
        assert_eq!(open.add_piece(&unit, &faces, [1, 2, 3], 0), Ok(0));
        assert_eq!((open.added_faces(0), open.piece_of(3), open.piece_of(1)), (2..4, Some(0), None));
        open.place_piece(0, [4, 5, 6], 1024, false).expect("moves");
        open.place_piece(0, [7, 8, 9], 1024, true).expect("goes on");
        assert_eq!(text(&open), "piece lost:lair1 0-1 7 8 9 1024\n");
        open.undo().expect("undoes");
        assert_eq!(text(&open), "piece lost:lair1 0-1 1 2 3 0\n", "the whole drag");
        assert!(open.copyable(&[2, 3].into()).is_none(), "those are not of this level as it shipped");
        open.drop_change(0).expect("goes away");
        assert_eq!((text(&open).as_str(), open.facts.triangles.faces.len()), ("", 2));
    }

    #[test]
    fn without_a_piece_the_later_faces_count_less() {
        let piece = "piece lost:lair1 0-1 0 0 0 0\n";
        let mut open = building(&format!("{piece}{piece}paint 2 5:0,0,30,30\nerase 1,3\npaint 4 6:0,0,30,30\nerase 5\n"));
        open.drop_change(0).expect("goes away");
        assert_eq!(text(&open), format!("{piece}erase 1\npaint 2 6:0,0,30,30\nerase 3\n"));
        open.undo().expect("undoes");
        assert_eq!(open.changes().len(), 6, "one step");
    }

    #[test]
    fn a_door_and_its_gap_are_one_step() {
        let mut open = building("erase 1");
        let door = LevelEdit::parse("door lair3 1 2 3 0 0 0 0 200 300").expect("parses").changes.remove(0);
        open.add_door(door, &[0].into()).expect("opens");
        assert_eq!(text(&open), "erase 0-1\ndoor lair3 1 2 3 0 0 0 0 200 300\n");
        open.place_door(1, [5, 6, 7], false).expect("moves");
        assert_eq!(open.changes()[1].to_string(), "door lair3 1 2 3 5 6 7 0 200 300");
        assert_eq!(open.piece_of(2), Some(1), "it has faces too");
        open.undo().expect("undoes");
        open.undo().expect("undoes");
        assert_eq!(text(&open), "erase 1\n");
    }

    #[test]
    fn gaps_are_one_line_and_samples_stay_whole() {
        let mut open = building("");
        open.erase(&[1].into()).expect("erases");
        open.erase(&[0].into()).expect("erases");
        assert_eq!(text(&open), "erase 0-1\n");
        open.sample = true;
        assert!(open.paint(&[0], "5:0,0,30,30".parse().expect("a texture")).is_err());
        assert_eq!(text(&open), "erase 0-1\n");
    }

    #[test]
    fn a_change_that_does_not_fit_changes_nothing() {
        let mut open = document("# Why.\npage 40 1400\n");
        let tile = |text: &str| text.parse().expect("a texture");
        assert!(open.retexture(tile("40:0,0,0,0"), tile("7:0,0,62,62")).is_err(), "no face shows it any more");
        assert!(open.add("a name too long", [0; 3], 0).is_err());
        assert_eq!((text(&open).as_str(), open.can_undo()), ("# Why.\npage 40 1400\n", false));
    }

    #[test]
    fn saving_writes_the_file_and_an_empty_one_goes_away() {
        let folder = tempfile::tempdir().expect("tempdir");
        let mut open = document("");
        open.file = folder.path().join("lair35.level");
        open.turn(0, 9, false).expect("turns");
        open.save().expect("saves");
        assert_eq!(std::fs::read_to_string(&open.file).expect("reads"), "turn 0 9\n");
        assert!(open.is_saved());
        open.undo().expect("undoes");
        assert!(!open.is_saved());
        open.save().expect("saves");
        assert!(!open.file.exists());
    }
}
