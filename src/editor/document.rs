//! The level being edited: its changes, what they give, and how to undo them.
//! There is no window here.

use std::path::{Path, PathBuf};

use crate::level::{self, Tile, UnitFacts};
use crate::level_edit::{self, Change, Experience, LevelEdit, Shipped};

/// A level of an experience, open for editing.
pub struct Document {
    pub unit: String,
    file: PathBuf,
    /// The level before this file's own changes.
    source: Vec<u8>,
    source_objects: usize,
    /// The levels that pieces come from.
    shipped: Shipped,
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
        let file = folder.join(format!("{}.level", unit.to_ascii_lowercase()));
        // The file's own changes are the last; those before it are fixed here.
        let edit = if file.is_file() { source.edits.pop().unwrap_or_default() } else { LevelEdit::default() };
        let text = |error: level::LevelError| error.to_string();
        Self::new(unit.to_string(), file, source.bytes(dat).map_err(text)?, edit, Shipped::new(dat))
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
        let source = source.bytes(dat).map_err(|error| error.to_string())?;
        let edit = LevelEdit { base: Some(base.to_string()), ..LevelEdit::default() };
        let mut level = Self::new(unit.to_string(), file, source, edit, Shipped::new(dat))?;
        level.saved = LevelEdit::default();
        Ok(level)
    }

    fn new(unit: String, file: PathBuf, source: Vec<u8>, edit: LevelEdit, shipped: Shipped) -> Result<Self, String> {
        let source_objects = level::unit_facts(&source).map_err(|error| error.to_string())?.objects.objects.len();
        let (bytes, facts) = applied(&source, &edit, &shipped)?;
        let (undo, redo) = (Vec::new(), Vec::new());
        Ok(Self { unit, file, source, source_objects, shipped, saved: edit.clone(), edit, undo, redo, bytes, facts, revision: 0 })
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
            Some(_) => self.change(false, |edit, _| {
                edit.changes.remove(index);
                if index + 1 < edit.notes.len() {
                    edit.notes.remove(index);
                }
            }),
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
    use crate::level_edit::{LevelEdit, Shipped, tests::{painted, unit}};

    fn document(text: &str) -> Document {
        let file = std::path::PathBuf::from("lair35.level");
        Document::new("lair35".to_string(), file, unit(), LevelEdit::parse(text).expect("parses"), Shipped::default()).expect("opens")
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
        let mut open = Document::new("lair35".to_string(), file, painted(), LevelEdit::default(), Shipped::default()).expect("opens");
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
