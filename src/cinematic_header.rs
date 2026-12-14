//! Read-only cinematic header reader and census for area `.PCM` containers.
//!
//! Clean-room, shapes only; see `docs/notes/cinematic-header.md`. The data base
//! is `crate::level::data_base(N)`; relative to it a `0x3C20413B` magic sits at
//! `+0xF0` and a base-relative name pointer at `+0x98` resolves to the unit
//! name. Only that header is checked; record contents stay UNKNOWN. Tests use
//! synthetic bytes only, never game files.

use std::fmt;
use std::path::{Path, PathBuf};

pub const MAGIC: u32 = 0x3C20_413B;
pub const MAGIC_OFFSET: usize = 0xF0;
pub const NAME_POINTER_OFFSET: usize = 0x98;
pub const NAME_MAX: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub struct CinematicHeader {
    pub records: u32,
    pub base: usize,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CinematicHeaderError {
    TruncatedDirectory,
    CountOutOfRange(u32),
    DirectoryPastEof,
    PaddingTruncated,
    HeaderTruncated,
    WrongMagic(u32),
    NamePointerOutOfRange(u32),
    NameUnterminated,
    NameEmpty,
    NameNotAscii(u8),
}

impl fmt::Display for CinematicHeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedDirectory => f.write_str("file is shorter than the 4-byte directory count"),
            Self::CountOutOfRange(count) => write!(f, "record count {count} out of range (2..={})", crate::level::MAX_RECORDS),
            Self::DirectoryPastEof => f.write_str("directory runs past the end of the file"),
            Self::PaddingTruncated => f.write_str("directory padding is truncated before the data base"),
            Self::HeaderTruncated => write!(f, "cinematic header is truncated (magic at +{MAGIC_OFFSET:#X} needs 4 bytes)"),
            Self::WrongMagic(found) => write!(f, "wrong cinematic magic 0x{found:08X} at +{MAGIC_OFFSET:#X} (expected 0x{MAGIC:08X})"),
            Self::NamePointerOutOfRange(pointer) => write!(f, "name pointer {pointer:#X} at +{NAME_POINTER_OFFSET:#X} is zero or past the end of the file"),
            Self::NameUnterminated => write!(f, "name at the +{NAME_POINTER_OFFSET:#X} pointer has no NUL within {NAME_MAX} bytes"),
            Self::NameEmpty => f.write_str("name at the header pointer is empty"),
            Self::NameNotAscii(byte) => write!(f, "name at the header pointer has a non-printable ASCII byte 0x{byte:02X}"),
        }
    }
}

impl std::error::Error for CinematicHeaderError {}

#[allow(dead_code)]
impl CinematicHeaderError {
    pub fn exit_code(&self) -> u8 {
        1
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..at.checked_add(4)?)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn parse(bytes: &[u8]) -> Result<CinematicHeader, CinematicHeaderError> {
    let records = u32_at(bytes, 0).ok_or(CinematicHeaderError::TruncatedDirectory)?;
    if !(2..=crate::level::MAX_RECORDS).contains(&records) {
        return Err(CinematicHeaderError::CountOutOfRange(records));
    }
    let table_end = 4 + 4 * records as usize;
    if table_end > bytes.len() {
        return Err(CinematicHeaderError::DirectoryPastEof);
    }
    let base = crate::level::data_base(records);
    if base > bytes.len() {
        return Err(CinematicHeaderError::PaddingTruncated);
    }
    if base + MAGIC_OFFSET + 4 > bytes.len() {
        return Err(CinematicHeaderError::HeaderTruncated);
    }
    let magic = u32_at(bytes, base + MAGIC_OFFSET).expect("header bounds were checked");
    if magic != MAGIC {
        return Err(CinematicHeaderError::WrongMagic(magic));
    }
    let pointer = u32_at(bytes, base + NAME_POINTER_OFFSET).expect("pointer is inside the header");
    let start = base
        .checked_add(pointer as usize)
        .filter(|&start| pointer != 0 && start < bytes.len())
        .ok_or(CinematicHeaderError::NamePointerOutOfRange(pointer))?;
    let tail = &bytes[start..];
    let window = &tail[..tail.len().min(NAME_MAX)];
    let end = window
        .iter()
        .position(|&byte| byte == 0)
        .ok_or(CinematicHeaderError::NameUnterminated)?;
    let name_bytes = &window[..end];
    if name_bytes.is_empty() {
        return Err(CinematicHeaderError::NameEmpty);
    }
    if let Some(&byte) = name_bytes.iter().find(|&&byte| !(0x20..=0x7E).contains(&byte)) {
        return Err(CinematicHeaderError::NameNotAscii(byte));
    }
    let name = String::from_utf8(name_bytes.to_vec()).expect("printable ASCII is valid UTF-8");
    Ok(CinematicHeader { records, base, name })
}

#[derive(Debug, Default)]
pub struct CinematicCensus {
    pub units: usize,
    pub magic_ok: usize,
    pub names_ok: usize,
    pub failed: usize,
    failures: Vec<String>,
}

impl CinematicCensus {
    pub fn lines(&self) -> Vec<String> {
        let mut lines = self.failures.clone();
        lines.push(format!(
            "cine census: units={} magic_ok={} names_ok={} failed={}",
            self.units, self.magic_ok, self.names_ok, self.failed
        ));
        lines
    }
}

pub(crate) fn pcm_files(area_dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    for family in std::fs::read_dir(area_dir)? {
        let path = family?.path();
        let bin = path.join("BIN");
        if !path.is_dir() || !bin.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(bin)? {
            let path = entry?.path();
            let is_pcm = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pcm"));
            if is_pcm && path.is_file() {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

pub fn scan(area_dir: &Path) -> Result<CinematicCensus, std::io::Error> {
    let files = pcm_files(area_dir)?;
    let mut census = CinematicCensus::default();
    for path in files {
        census.units += 1;
        let unit = path.file_stem().map_or_else(|| "?".to_string(), |s| s.to_string_lossy().into_owned());
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                census.failed += 1;
                census.failures.push(format!("unit={unit} error={error}"));
                continue;
            }
        };
        match parse(&bytes) {
            Ok(header) => {
                census.magic_ok += 1;
                if header.name.eq_ignore_ascii_case(&unit) {
                    census.names_ok += 1;
                } else {
                    census
                        .failures
                        .push(format!("unit={unit} name_mismatch header={}", header.name));
                }
            }
            Err(error) => {
                census.failed += 1;
                census.failures.push(format!("unit={unit} error={error}"));
            }
        }
    }
    Ok(census)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(records: u32, name: &[u8]) -> Vec<u8> {
        let base = crate::level::data_base(records);
        let name_at = 0x100usize;
        let mut bytes = vec![0u8; base + name_at + name.len() + 1];
        bytes[0..4].copy_from_slice(&records.to_le_bytes());
        bytes[base + MAGIC_OFFSET..base + MAGIC_OFFSET + 4].copy_from_slice(&MAGIC.to_le_bytes());
        bytes[base + NAME_POINTER_OFFSET..base + NAME_POINTER_OFFSET + 4]
            .copy_from_slice(&(name_at as u32).to_le_bytes());
        bytes[base + name_at..base + name_at + name.len()].copy_from_slice(name);
        bytes
    }

    #[test]
    fn parses_a_valid_header() {
        let header = parse(&fixture(2, b"ALUKA13")).expect("synthetic header must parse");
        assert_eq!(header.records, 2);
        assert_eq!(header.base, crate::level::data_base(2));
        assert_eq!(header.base, 2048);
        assert_eq!(header.name, "ALUKA13");
    }

    #[test]
    fn wrong_magic_is_refused_with_the_found_word() {
        let base = crate::level::data_base(2);
        let mut bytes = fixture(2, b"ALUKA13");
        bytes[base + MAGIC_OFFSET..base + MAGIC_OFFSET + 4]
            .copy_from_slice(&0xDEAD_BEEFu32.to_le_bytes());
        let error = parse(&bytes).unwrap_err();
        assert_eq!(error, CinematicHeaderError::WrongMagic(0xDEAD_BEEF));
        assert!(error.to_string().contains("wrong cinematic magic"), "got: {error}");
    }

    #[test]
    fn bad_name_pointers_are_refused() {
        let base = crate::level::data_base(2);
        let mut past = fixture(2, b"ALUKA13");
        let len = past.len() as u32;
        past[base + NAME_POINTER_OFFSET..base + NAME_POINTER_OFFSET + 4]
            .copy_from_slice(&len.to_le_bytes());
        assert_eq!(parse(&past).unwrap_err(), CinematicHeaderError::NamePointerOutOfRange(len));
        let mut zero = fixture(2, b"ALUKA13");
        zero[base + NAME_POINTER_OFFSET..base + NAME_POINTER_OFFSET + 4]
            .copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse(&zero).unwrap_err(), CinematicHeaderError::NamePointerOutOfRange(0));
    }

    #[test]
    fn zero_and_huge_counts_are_refused() {
        let small = |count: u32| {
            let mut bytes = vec![0u8; 16];
            bytes[0..4].copy_from_slice(&count.to_le_bytes());
            parse(&bytes).unwrap_err()
        };
        assert_eq!(small(0), CinematicHeaderError::CountOutOfRange(0));
        let huge = crate::level::MAX_RECORDS + 1;
        assert_eq!(small(huge), CinematicHeaderError::CountOutOfRange(huge));
    }

    #[test]
    fn truncated_directory_padding_and_header_are_refused() {
        assert_eq!(parse(&[0u8; 2]).unwrap_err(), CinematicHeaderError::TruncatedDirectory);
        let full = fixture(2, b"ALUKA13");
        let base = crate::level::data_base(2);
        assert_eq!(parse(&full[..8]).unwrap_err(), CinematicHeaderError::DirectoryPastEof);
        assert_eq!(parse(&full[..base - 1]).unwrap_err(), CinematicHeaderError::PaddingTruncated);
        assert_eq!(
            parse(&full[..base + MAGIC_OFFSET]).unwrap_err(),
            CinematicHeaderError::HeaderTruncated
        );
    }

    #[test]
    fn malformed_names_are_refused() {
        let unterminated = fixture(2, &[b'A'; NAME_MAX + 4]);
        assert_eq!(parse(&unterminated).unwrap_err(), CinematicHeaderError::NameUnterminated);
        assert_eq!(parse(&fixture(2, b"")).unwrap_err(), CinematicHeaderError::NameEmpty);
        let bad = fixture(2, b"AL\xFFKA");
        assert_eq!(parse(&bad).unwrap_err(), CinematicHeaderError::NameNotAscii(0xFF));
    }

    #[test]
    fn census_counts_matches_and_reports_failures_without_bytes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("ALUKA").join("BIN");
        std::fs::create_dir_all(&bin).expect("mkdir");
        let write = |name: &str, bytes: &[u8]| {
            std::fs::write(bin.join(name), bytes).expect("write");
        };
        write("ALUKA13.PCM", &fixture(2, b"ALUKA13"));
        write("CATHY44.PCM", &fixture(2, b"cathy44"));
        write("MISMATCH1.PCM", &fixture(2, b"OTHER"));
        let base = crate::level::data_base(2);
        let mut bad = fixture(2, b"BADMAGIC");
        bad[base + MAGIC_OFFSET..base + MAGIC_OFFSET + 4].copy_from_slice(&0u32.to_le_bytes());
        write("BADMAGIC.PCM", &bad);
        write("notes.txt", b"ignored");
        let census = scan(tmp.path()).expect("scan must succeed");
        assert_eq!((census.units, census.magic_ok, census.names_ok, census.failed), (4, 3, 2, 1));
        let lines = census.lines();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("unit=BADMAGIC error=wrong cinematic magic"), "{:?}", lines[0]);
        assert_eq!(lines[1], "unit=MISMATCH1 name_mismatch header=OTHER");
        assert_eq!(lines[2], "cine census: units=4 magic_ok=3 names_ok=2 failed=1");
    }
}
