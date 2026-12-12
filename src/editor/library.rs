//! The levels an experience can open, read in the background.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use crate::level;
use crate::level_edit::Experience;
use crate::loose;

/// Where a level comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// Made by the experience itself.
    New,
    Released,
    Cut,
    Demo,
}

impl Origin {
    pub const ALL: [Self; 4] = [Self::New, Self::Released, Self::Cut, Self::Demo];
}

/// A level as the experience has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What to open: the demo's levels carry their `e3:` prefix.
    pub name: String,
    pub origin: Origin,
}

/// Every level by name. A cut level takes the released one's place when the
/// experience says so.
fn entries(
    released: impl IntoIterator<Item = String>,
    cut: impl IntoIterator<Item = String>,
    demo: impl IntoIterator<Item = String>,
    experience: &Experience,
) -> Vec<Entry> {
    let mut levels: BTreeMap<String, Origin> =
        released.into_iter().map(|name| (name.to_ascii_lowercase(), Origin::Released)).collect();
    for name in cut {
        if !levels.contains_key(&name) || (experience.cut_levels && !experience.keep.contains(&name)) {
            levels.insert(name, Origin::Cut);
        }
    }
    for name in experience.edits.keys() {
        levels.entry(name.clone()).or_insert(Origin::New);
    }
    levels.extend(demo.into_iter().map(|name| (format!("{}{name}", loose::DEMO_PREFIX), Origin::Demo)));
    let mut entries: Vec<Entry> = levels.into_iter().map(|(name, origin)| Entry { name, origin }).collect();
    // `city2` goes before `city10`.
    entries.sort_by_cached_key(|entry| {
        let family = entry.name.trim_end_matches(|c: char| c.is_ascii_digit());
        let number: u32 = entry.name[family.len()..].parse().unwrap_or(0);
        (entry.origin, family.to_string(), number)
    });
    entries
}

/// Read the list without holding up the window.
pub fn load(dat: PathBuf, experience: Experience) -> Receiver<Result<Vec<Entry>, String>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let names = |area: &str| loose::level_files(&dat, area).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        let found = level::scan_archive_levels(&dat)
            .map(|scan| entries(scan.units.into_iter().map(|unit| unit.name), names("AREA"), names("AREA_E3"), &experience))
            .map_err(|error| error.to_string());
        // The window may be gone by now.
        let _ = send.send(found);
    });
    receive
}

#[cfg(test)]
mod tests {
    use super::{Origin, entries};
    use crate::level_edit::Experience;

    #[test]
    fn each_level_is_listed_as_the_experience_has_it() {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let experience = Experience {
            cut_levels: true,
            keep: ["city4".to_string()].into(),
            edits: ["city2", "city40"].map(|name| (name.to_string(), Vec::new())).into(),
            ..Experience::default()
        };
        let released = names(&["CITY10", "city4", "city2", "mrlock1"]);
        let list = entries(released, names(&["city4", "lair1", "mrlock1"]), names(&["city2"]), &experience);
        let list: Vec<_> = list.iter().map(|entry| (entry.name.as_str(), entry.origin)).collect();
        assert_eq!(list, [
            ("city40", Origin::New),
            ("city2", Origin::Released),
            ("city4", Origin::Released),
            ("city10", Origin::Released),
            ("lair1", Origin::Cut),
            ("mrlock1", Origin::Cut),
            ("e3:city2", Origin::Demo),
        ]);
    }
}
