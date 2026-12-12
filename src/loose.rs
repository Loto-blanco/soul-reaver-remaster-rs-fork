//! Levels and models shipped as loose `.PCM` files beside `BIGFILE.DAT`
//! (`docs/notes/loose-levels.md`): the cut levels and the 1998 demo.
//!
//! `AREA/<FAMILY>/BIN/<UNIT>.PCM` and `OBJECT/<NAME>/<NAME>.PCM` hold the cut
//! content, `AREA_E3` and `OBJECT_E3` the demo's. Everything is read in place;
//! nothing is written or copied.

use std::path::{Path, PathBuf};

/// Prefix that selects a cut level even when the archive has the same name.
pub const LOST_PREFIX: &str = "lost:";
/// Prefix that selects a level of the 1998 demo.
pub const DEMO_PREFIX: &str = "e3:";

/// The loose file of the unit `name`, for an archive at `dat`.
///
/// `lost:` and `e3:` name one set; a plain name looks in the cut levels first.
/// A plain name is only asked for after the archive missed it.
pub fn level_file(dat: &Path, name: &str) -> Option<PathBuf> {
    let root = dat.parent()?;
    let (areas, unit): (&[&str], &str) = if let Some(unit) = name.strip_prefix(LOST_PREFIX) {
        (&["AREA"], unit)
    } else if let Some(unit) = name.strip_prefix(DEMO_PREFIX) {
        (&["AREA_E3"], unit)
    } else {
        (&["AREA", "AREA_E3"], name)
    };
    let unit = file_stem(unit)?;
    let family = unit.trim_end_matches(|c: char| c.is_ascii_digit());
    areas
        .iter()
        .map(|area| root.join(area).join(family).join("BIN").join(format!("{unit}.PCM")))
        .find(|path| path.is_file())
}

/// Every level file of one loose set, by lower-case unit name.
pub fn level_files(dat: &Path, area: &str) -> Vec<(String, PathBuf)> {
    let entries = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let Some(root) = dat.parent() else { return Vec::new() };
    let mut files: Vec<(String, PathBuf)> = entries(&root.join(area))
        .flat_map(|family| entries(&family.join("BIN")).collect::<Vec<_>>())
        .filter(|path| path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pcm")))
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_ascii_lowercase(), path)))
        .collect();
    files.sort();
    files
}

/// Every model of one loose set, `OBJECT` or `OBJECT_E3`, by lower-case name.
pub fn object_names(dat: &Path, folder: &str) -> Vec<String> {
    let Some(root) = dat.parent() else { return Vec::new() };
    let entries = std::fs::read_dir(root.join(folder)).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| root.join(folder).join(name).join(format!("{name}.PCM")).is_file())
        .map(|name| name.to_ascii_lowercase())
        .collect();
    names.sort();
    names
}

/// Whether `name` asks for a loose set explicitly.
pub fn is_explicit(name: &str) -> bool {
    name.starts_with(LOST_PREFIX) || name.starts_with(DEMO_PREFIX)
}

/// The bytes of the loose model `name`. No loose model shares its name with an
/// archived one, so callers try the archive first. The file name decides: the
/// demo's `cptrcha` calls itself `torchd` inside.
pub fn object_bytes(dat: &Path, name: &str) -> Option<Vec<u8>> {
    let root = dat.parent()?;
    let name = file_stem(name.trim_end_matches('_'))?;
    ["OBJECT", "OBJECT_E3"]
        .iter()
        .find_map(|folder| std::fs::read(root.join(folder).join(&name).join(format!("{name}.PCM"))).ok())
}

/// The upper-case file stem, or `None` for anything that is not a plain name
/// (the name comes from level data and must not walk the file system).
fn file_stem(name: &str) -> Option<String> {
    let plain = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    plain.then(|| name.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(files: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        for file in files {
            let path = dir.path().join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, file).expect("write");
        }
        let dat = dir.path().join("BIGFILE.DAT");
        (dir, dat)
    }

    #[test]
    fn a_level_resolves_to_the_set_its_prefix_names() {
        let lost = "AREA/FORGE/BIN/FORGE6.PCM";
        let demo = "AREA_E3/FORGE/BIN/FORGE6.PCM";
        let (dir, dat) = install(&[lost, demo, "AREA_E3/HALL/BIN/HALL1.PCM"]);
        let found = |name: &str| level_file(&dat, name);
        assert_eq!(found("forge6"), Some(dir.path().join("AREA").join("FORGE").join("BIN").join("FORGE6.PCM")));
        assert_eq!(found("lost:forge6"), found("forge6"));
        assert_ne!(found("e3:forge6"), found("forge6"));
        assert!(found("hall1").is_some());
        assert_eq!(found("lost:hall1"), None);
        assert_eq!(found("../forge6"), None, "only plain names reach the file system");
        assert!(is_explicit("e3:forge6") && !is_explicit("forge6"));
    }

    #[test]
    fn a_loose_model_is_found_by_its_placed_name() {
        let (_dir, dat) = install(&["OBJECT/MFIRE/MFIRE.PCM", "OBJECT_E3/FLR/FLR.PCM"]);
        assert_eq!(object_bytes(&dat, "mfire___").as_deref(), Some(b"OBJECT/MFIRE/MFIRE.PCM".as_slice()));
        assert!(object_bytes(&dat, "flr").is_some(), "names under four characters resolve too");
        assert_eq!(object_bytes(&dat, "raziel"), None);
    }
}
