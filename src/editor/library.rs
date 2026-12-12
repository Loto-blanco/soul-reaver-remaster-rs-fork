//! The levels an experience can open and what they are made of, read in the
//! background.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use crate::level::{self, LevelError, Tile, UnitFacts};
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

/// What can be placed in a level, by name, and the first set that has it.
pub type Models = BTreeMap<String, Origin>;

/// The names that levels place and those of the loose models.
fn models(placed: [Vec<String>; 3], loose: [Vec<String>; 2]) -> Models {
    let [released, cut, demo] = placed;
    let [cut_models, demo_models] = loose;
    let mut models = Models::new();
    // A set only adds the names that those before it do not have.
    for (origin, names) in
        [(Origin::Released, released), (Origin::Cut, cut), (Origin::Cut, cut_models), (Origin::Demo, demo), (Origin::Demo, demo_models)]
    {
        for name in names {
            models.entry(name.to_ascii_lowercase()).or_insert(origin);
        }
    }
    models
}

/// The textures that one level shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelTextures {
    pub name: String,
    pub origin: Origin,
    pub tiles: Vec<Tile>,
}

/// One part of the library, as soon as it is read.
pub enum Part {
    Levels(Vec<Entry>),
    Contents(Models, Vec<LevelTextures>),
}

/// Read the library without holding up the window. The levels come first.
pub fn load(dat: PathBuf, experience: Experience) -> Receiver<Result<Part, String>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let names = |area: &str| loose::level_files(&dat, area).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        let text = |error: LevelError| error.to_string();
        let levels = level::scan_archive_levels(&dat)
            .map(|scan| entries(scan.units.into_iter().map(|unit| unit.name), names("AREA"), names("AREA_E3"), &experience));
        // An error here only means that the window is gone.
        let _ = send.send(levels.map(Part::Levels).map_err(text));

        let mut textures = Vec::new();
        // What the levels of one set place. A level that does not decode has
        // nothing to offer.
        let mut take = |origin: Origin, levels: Vec<(String, Result<UnitFacts, LevelError>)>| -> Vec<String> {
            let mut placed = Vec::new();
            for (name, facts) in levels.into_iter().filter_map(|(name, facts)| Some((name, facts.ok()?))) {
                textures.push(LevelTextures { name: name.to_ascii_lowercase(), origin, tiles: facts.tiles.into_iter().collect() });
                placed.extend(facts.objects.objects.into_iter().map(|object| object.name));
            }
            placed
        };
        let loose = |area: &str| {
            let files = loose::level_files(&dat, area).into_iter();
            files.map(|(name, path)| (name, std::fs::read(path).map_err(|_| LevelError::Io).and_then(|bytes| level::unit_facts(&bytes)))).collect()
        };
        let contents = level::archived_facts(&dat).map(|released| {
            let placed = [take(Origin::Released, released), take(Origin::Cut, loose("AREA")), take(Origin::Demo, loose("AREA_E3"))];
            models(placed, ["OBJECT", "OBJECT_E3"].map(|folder| loose::object_names(&dat, folder)))
        });
        let _ = send.send(contents.map(|models| Part::Contents(models, textures)).map_err(text));
    });
    receive
}

#[cfg(test)]
mod tests {
    use super::{Origin, entries, models};
    use crate::level_edit::Experience;

    #[test]
    fn a_model_belongs_to_the_first_set_that_has_it() {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect::<Vec<_>>();
        let placed = [names(&["Torch", "torch"]), names(&["torch", "morboss"]), names(&["cptrcha", "morboss"])];
        let list = models(placed, [names(&["priests", "torch"]), names(&["cptrcha"])]);
        let list: Vec<_> = list.iter().map(|(name, origin)| (name.as_str(), *origin)).collect();
        let cut = |name| (name, Origin::Cut);
        assert_eq!(list, [("cptrcha", Origin::Demo), cut("morboss"), cut("priests"), ("torch", Origin::Released)]);
    }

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
