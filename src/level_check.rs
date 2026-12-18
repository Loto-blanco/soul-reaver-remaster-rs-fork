//! What keeps a level from being playable (`docs/level-editor.md`).
//!
//! The cut levels were never finished: some have no player start, some links
//! lead nowhere. This lists those faults unit by unit, so they can be repaired.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::engine::collision::CollisionMesh;
use crate::level::{self, LevelError, UnitFacts};
use crate::level_edit::{self, Experience};
use crate::loose;
use crate::object::ModelResolver;

/// Pages the four texture archives hold together (`docs/notes/loose-levels.md`).
const PAGES: u16 = 1756;
/// The start may sit this much under its floor.
const FLOOR_MARGIN: i32 = 128;

/// Placed names no file has a model for, in the released game either: cameras
/// and other records the game reads instead of drawing.
const RECORDS_WITHOUT_MODEL: [&str; 4] = ["campath", "marker", "splob", "eye"];

/// One of the three sets of levels the remaster ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    Cut,
    Demo,
    Archive,
}

impl Set {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "cut" => Some(Self::Cut),
            "demo" => Some(Self::Demo),
            "archive" => Some(Self::Archive),
            _ => None,
        }
    }
}

/// One fault of one unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The unit does not decode.
    Unreadable(String),
    /// No unit has the link's name.
    DeadLink { target: String },
    /// Only the released game has the unit; `answered` when that one has a link
    /// to a unit of this name.
    LinkOut { target: String, answered: bool },
    /// The target has no link back to the connection this one starts from.
    OneWay { target: String, index: u32 },
    /// No link leaves the unit and none of its set leads to it.
    Isolated,
    NoStart,
    StartWithoutFloor,
    MissingModel { name: String, count: usize },
    BadPage(u16),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(error) => write!(f, "unreadable: {error}"),
            Self::LinkOut { target, answered } => {
                write!(f, "link-out {target}: a released unit, {}", if *answered { "links back" } else { "no link back" })
            }
            Self::DeadLink { target } => write!(f, "dead-link {target}: no such unit"),
            Self::OneWay { target, index } => write!(f, "one-way {target},{index}: no link back"),
            Self::Isolated => write!(f, "isolated: no link in or out"),
            Self::NoStart => write!(f, "no-start: no raziel record"),
            Self::StartWithoutFloor => write!(f, "start-without-floor"),
            Self::MissingModel { name, count } => write!(f, "missing-model {name} x{count}"),
            Self::BadPage(page) => write!(f, "bad-page {page}"),
        }
    }
}

type Units = BTreeMap<String, Result<UnitFacts, LevelError>>;

/// The link targets of every released unit, in lower case.
type Released = BTreeMap<String, Vec<String>>;

/// The faults of every unit. `has_model` answers for a placed object's name.
pub fn check(
    units: &Units,
    released: &Released,
    has_model: &mut dyn FnMut(&str) -> bool,
) -> BTreeMap<String, Vec<Fault>> {
    units.iter().map(|(name, facts)| {
        let faults = match facts {
            Ok(facts) => unit_faults(name, facts, units, released, has_model),
            Err(error) => vec![Fault::Unreadable(error.to_string())],
        };
        (name.clone(), faults)
    }).collect()
}

fn unit_faults(
    name: &str,
    facts: &UnitFacts,
    units: &Units,
    released: &Released,
    has_model: &mut dyn FnMut(&str) -> bool,
) -> Vec<Fault> {
    let mut faults = Vec::new();
    // Warp gates are not links to a unit: the game chooses where they lead.
    let links = || facts.unit.link_table.iter().filter(|link| !link.target.eq_ignore_ascii_case("warpgate"));
    for link in links() {
        let target = link.target.to_ascii_lowercase();
        match units.get(&target) {
            None => faults.push(match released.get(&target) {
                Some(back) => Fault::LinkOut { answered: back.iter().any(|back| back == name), target },
                None => Fault::DeadLink { target },
            }),
            Some(Err(_)) => {}
            Some(Ok(other)) => {
                let answered = other.unit.link_table.iter().any(|back| back.target.eq_ignore_ascii_case(name));
                if !answered {
                    faults.push(Fault::OneWay { target, index: link.index });
                }
            }
        }
    }
    let reached = units.iter().any(|(other, facts)| {
        other != name && facts.as_ref().is_ok_and(|facts| {
            facts.unit.link_table.iter().any(|link| link.target.eq_ignore_ascii_case(name))
        })
    });
    if links().next().is_none() && !reached {
        faults.push(Fault::Isolated);
    }
    match facts.objects.objects.iter().find(|object| object.name.eq_ignore_ascii_case("raziel")) {
        None => faults.push(Fault::NoStart),
        Some(start) => {
            let walls = CollisionMesh::from_room_triangles(&facts.triangles.vertices, &facts.triangles.solid_faces());
            let [x, y, z] = start.position.map(i32::from);
            if walls.ground_height(x, y, z + FLOOR_MARGIN).is_none() {
                faults.push(Fault::StartWithoutFloor);
            }
        }
    }
    let mut placed: BTreeMap<String, usize> = BTreeMap::new();
    for object in &facts.objects.objects {
        *placed.entry(object.name.to_ascii_lowercase()).or_default() += 1;
    }
    for (name, count) in placed {
        if !RECORDS_WITHOUT_MODEL.contains(&name.as_str()) && !has_model(&name) {
            faults.push(Fault::MissingModel { name, count });
        }
    }
    faults.extend(facts.pages.iter().map(|entry| entry & crate::object::TEXTURE_PAGE_MASK).filter(|&page| page >= PAGES).map(Fault::BadPage));
    faults
}

/// The units that links join, biggest group first.
fn regions(units: &Units) -> Vec<Vec<&str>> {
    let mut left: BTreeSet<&str> = units.keys().map(String::as_str).collect();
    let leads = |from: &str, to: &str| {
        units[from].as_ref().is_ok_and(|facts| facts.unit.link_table.iter().any(|link| link.target.eq_ignore_ascii_case(to)))
    };
    let mut regions = Vec::new();
    while let Some(first) = left.pop_first() {
        let mut region = vec![first];
        let mut at = 0;
        while let Some(&unit) = region.get(at) {
            let joined: Vec<&str> = left.iter().copied().filter(|&other| leads(unit, other) || leads(other, unit)).collect();
            joined.iter().for_each(|other| { left.remove(other); });
            region.extend(joined);
            at += 1;
        }
        region.sort_unstable();
        regions.push(region);
    }
    regions.sort_by_key(|region| std::cmp::Reverse(region.len()));
    regions
}

/// The `--level-check` report of one set.
///
/// With an experience, its edited units are checked too, with their changes.
pub fn run(dat: &Path, set: Set, experience: Option<&Experience>) -> Result<Vec<String>, LevelError> {
    let released: Released = level::scan_archive_levels(dat)?
        .units
        .into_iter()
        .map(|unit| (unit.name.to_ascii_lowercase(), unit.links))
        .collect();
    let loose = |area: &str| {
        loose::level_files(dat, area).into_iter().map(|(name, path)| {
            let facts = std::fs::read(&path).map_err(|_| LevelError::Io).and_then(|bytes| level::unit_facts(&bytes));
            (name, facts)
        }).collect::<Units>()
    };
    let mut units: Units = match set {
        Set::Cut => loose("AREA"),
        Set::Demo => loose("AREA_E3"),
        Set::Archive => level::archived_facts(dat)?.into_iter().map(|(name, facts)| (name.to_ascii_lowercase(), facts)).collect(),
    };
    for name in experience.iter().flat_map(|experience| experience.edits.keys()) {
        let source = level_edit::resolve(dat, name, experience)
            .ok_or_else(|| LevelError::BadEdit { detail: format!("there is no unit {name}") })?;
        units.insert(name.clone(), source.bytes(dat).and_then(|bytes| level::unit_facts(&bytes)));
    }
    let mut models = ModelResolver::load(dat)
        .map_err(|error| LevelError::ArchiveUnreadable { detail: error.to_string() })?;
    let faults = check(&units, &released, &mut |name| models.textured(name).is_some());
    let mut lines = Vec::new();
    for (name, faults) in &faults {
        let links = units[name].as_ref().map_or(0, |facts| facts.unit.link_table.len());
        lines.push(format!("check {name} links={links} faults={}", faults.len()));
        lines.extend(faults.iter().map(|fault| format!("  {fault}")));
    }
    lines.extend(regions(&units).iter().map(|region| format!("region units={} {}", region.len(), region.join(" "))));
    let clean = faults.values().filter(|faults| faults.is_empty()).count();
    lines.push(format!("total units={} clean={clean}", faults.len()));
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::{LevelStructure, LevelUnit, ObjectRecord, ObjectReport, RelocationReport, RoomTriangles, Sidecar, Table36Report, TableLink};

    /// A unit with these links, one floor triangle from `0,0` to `100,100` and
    /// Raziel at `start`, beside one `torch`.
    fn unit(links: &[&str], start: Option<[i16; 3]>) -> Result<UnitFacts, LevelError> {
        let table36 = Table36Report { count: 0, stride: 0, lengths: Vec::new() };
        let structure = LevelStructure { data_base: 0, data_len: 0, reloc: RelocationReport::default(), slots: Vec::new(), table36 };
        let link = |target: &&str| TableLink { target: target.to_string(), index: 7, target_id: 0, prelude: [0; 5] };
        let record = |name: &str, position| ObjectRecord { name: name.to_string(), position, ..ObjectRecord::default() };
        let mut objects: Vec<ObjectRecord> = start.map(|position| record("raziel", position)).into_iter().collect();
        objects.extend([record("torch", [0; 3]), record("campath", [0; 3])]);
        Ok(UnitFacts {
            unit: LevelUnit {
                name: String::new(),
                records: 0,
                names: Vec::new(),
                links: Vec::new(),
                sidecar: Sidecar::Absent,
                block_sizes: Vec::new(),
                block_all_zero: Vec::new(),
                structure,
                link_table: links.iter().map(link).collect(),
            },
            objects: ObjectReport { objects, ..ObjectReport::default() },
            triangles: RoomTriangles { vertices: vec![[0, 0, 0], [200, 0, 0], [0, 200, 0]], faces: vec![[0, 1, 2]], ..RoomTriangles::default() },
            pages: [5, PAGES].into(),
            tiles: Default::default(),
        })
    }

    fn units(list: Vec<(&str, Result<UnitFacts, LevelError>)>) -> Units {
        list.into_iter().map(|(name, facts)| (name.to_string(), facts)).collect()
    }

    const START: Option<[i16; 3]> = Some([50, 50, 10]);

    #[test]
    fn links_are_followed_in_the_set_and_into_the_released_game() {
        let units = units(vec![
            ("a1", unit(&["A2", "a3", "city9", "hubb3", "gone1", "warpgate"], START)),
            ("a2", unit(&["a1"], START)),
            ("a3", unit(&[], START)),
            ("b1", unit(&[], START)),
        ]);
        let released = Released::from([("city9".to_string(), vec![]), ("hubb3".to_string(), vec!["a1".to_string()])]);
        let found = check(&units, &released, &mut |_| true);
        let page = Fault::BadPage(PAGES);
        assert_eq!(found["a1"], [
            Fault::OneWay { target: "a3".into(), index: 7 },
            Fault::LinkOut { target: "city9".into(), answered: false },
            Fault::LinkOut { target: "hubb3".into(), answered: true },
            Fault::DeadLink { target: "gone1".into() },
            page.clone(),
        ]);
        assert_eq!(found["a3"], [page.clone()], "a link in is enough to be reached");
        assert_eq!(found["b1"], [Fault::Isolated, page]);
        assert_eq!(regions(&units), [vec!["a1", "a2", "a3"], vec!["b1"]]);
    }

    #[test]
    fn the_start_the_floor_and_the_models_are_checked() {
        let units = units(vec![
            ("a1", unit(&["a2"], None)),
            ("a2", unit(&["a1"], Some([900, 900, 10]))),
            ("a3", Err(LevelError::Io)),
        ]);
        let found = check(&units, &Released::new(), &mut |name| name == "raziel");
        let torch = Fault::MissingModel { name: "torch".into(), count: 1 };
        assert_eq!(found["a1"][..2], [Fault::NoStart, torch.clone()], "a camera path needs no model");
        assert_eq!(found["a2"][..2], [Fault::StartWithoutFloor, torch]);
        assert!(matches!(found["a3"][..], [Fault::Unreadable(_)]));
    }
}
