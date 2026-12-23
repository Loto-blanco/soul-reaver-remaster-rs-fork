//! The two alphabets of the menus: which cut of the letter pictures each
//! character is (`docs/notes/menus.md` §2). The tables stay in the game's module
//! and are found by their shape.

/// The module's letters.
#[derive(Debug, Default, Clone)]
pub struct Letters {
    pub gothic: Gothic,
    pub serif: Serif,
}

/// A piece of a picture that is 256 units wide, and where it goes from the pen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cut {
    pub sheet: usize,
    pub from: [f32; 2],
    /// How much of the sheet it takes, and its size on the screen.
    pub part: [f32; 2],
    pub size: [f32; 2],
    pub to: [f32; 2],
    pub mirrored: [bool; 2],
}

/// The letters of the menus' items.
#[derive(Debug, Default, Clone)]
pub struct Gothic {
    /// Place, size and drop of each cut.
    cuts: Vec<[i16; 5]>,
    /// Up to three cuts for each letter: itself, a mark on it and one over it.
    marks: Vec<[i8; 3]>,
}

const GOTHIC_CUTS: usize = 99;
const GOTHIC_LETTERS: usize = 130;
/// Between the start of the cuts and the letters.
const GOTHIC_GAP: usize = 992;
const SPACE: f32 = 8.0;
/// The marks that go one line lower: a circumflex and a tilde.
const FLAT_MARKS: [i8; 2] = [54, 55];

/// The letters in the order of the table.
const FIRST: &str = "abcdefghijklmnopqrstuvwxyz0123456789.!/-\"%:()+=*?~,'";

fn gothic_letter(letter: char) -> Option<usize> {
    let letter = letter.to_ascii_lowercase();
    if let Some(at) = FIRST.chars().position(|known| known == letter) {
        return Some(at);
    }
    match letter as u32 {
        0xBF => Some(83),
        0xA1 => Some(84),
        0x60 => Some(92),
        0x5C => Some(93),
        0x5B => Some(94),
        0x5D => Some(95),
        code @ 0xC0..=0xDE => Some(code as usize + 0x20 - 0xAB),
        code @ 0xDF..=0xFC => Some(code as usize - 0xAB),
        0x401 | 0x451 => Some(64),
        code @ 0x410..=0x44F => Some((code as usize - 0x10) % 0x20 + 98),
        _ => None,
    }
}

impl Gothic {
    fn find(module: &[u8]) -> Option<Self> {
        let start: Vec<u8> = (0..16u8).flat_map(|cut| [cut, 0xFF, 0xFF]).collect();
        let at = module.windows(start.len()).position(|bytes| bytes == start)?;
        let cuts = module.get(at.checked_sub(GOTHIC_GAP)?..at)?;
        let marks = module.get(at..at + GOTHIC_LETTERS * 3)?;
        Some(Self {
            cuts: cuts.chunks_exact(10).take(GOTHIC_CUTS).map(|cut| std::array::from_fn(|at| i16::from_le_bytes([cut[2 * at], cut[2 * at + 1]]))).collect(),
            marks: marks.chunks_exact(3).map(|cuts| [0, 1, 2].map(|at| cuts[at] as i8)).collect(),
        })
    }

    fn cut(&self, cut: i8) -> Option<[f32; 5]> {
        self.cuts.get(usize::try_from(cut).ok()?).map(|cut| cut.map(f32::from))
    }

    /// Whether every letter of `text` is in this alphabet.
    pub fn writes(&self, text: &str) -> bool {
        !self.cuts.is_empty() && text.chars().all(|letter| letter == ' ' || gothic_letter(letter).is_some())
    }

    /// The cuts of `text` and how wide it is.
    pub fn lay(&self, text: &str) -> (Vec<Cut>, f32) {
        let (mut cuts, mut pen) = (Vec::new(), 0.0);
        for letter in text.chars() {
            let Some(&marks) = gothic_letter(letter).and_then(|letter| self.marks.get(letter)) else {
                pen += SPACE;
                continue;
            };
            let parts = marks.map(|cut| self.cut(cut));
            let base = parts[0].map_or(SPACE, |cut| cut[2].abs());
            let width = parts.iter().flatten().map(|cut| cut[2].abs()).fold(base, f32::max);
            let over = parts[0].map_or(12.0, |cut| cut[3].abs());
            for (index, part) in parts.into_iter().enumerate() {
                let Some([x, y, wide, high, drop]) = part else { continue };
                let low = if letter == '\'' { 3.0 } else if FLAT_MARKS.contains(&marks[2]) { 1.0 } else { 0.0 };
                let raised = [0.0, 2.0, low - over][index];
                // The first unit of each side belongs to the letter before.
                cuts.push(Cut {
                    sheet: 0,
                    from: [x + 1.0, y + 1.0],
                    part: [wide.abs() - 1.0, high.abs() - 1.0],
                    size: [wide.abs(), high.abs()],
                    to: [pen + (width - wide.abs()) / 2.0, 12.0 + drop - high.abs() + raised],
                    mirrored: [wide < 0.0, high < 0.0],
                });
            }
            pen += width + 1.0;
        }
        (cuts, pen)
    }
}

/// The letters with serifs, for the keys and the advice.
#[derive(Debug, Default, Clone)]
pub struct Serif {
    /// Character, width and up to two pieces: a cut and where it goes.
    glyphs: Vec<(u32, f32, Vec<[i32; 3]>)>,
    cuts: Vec<[i32; 7]>,
}

const GLYPH: usize = 36;
const CUT: usize = 28;
/// From here on the characters are the buttons of a pad.
const PAD: u32 = 0x12_0000;
/// The buttons of an Xbox pad in their order. The other pads come after them.
const BUTTONS: [&str; 18] = [
    "home", "a", "b", "x", "y", "dpad", "dpad-up", "dpad-right", "dpad-down", "dpad-left", "lb", "rb", "lt", "rt", "lstick", "rstick",
    "view", "menu",
];

/// The characters of a text. A button of the pad is one: `<joy-a>`.
fn characters(text: &str) -> impl Iterator<Item = u32> + '_ {
    let mut rest = text;
    std::iter::from_fn(move || {
        let tag = rest.strip_prefix("<joy-").and_then(|tag| tag.split_once('>'));
        if let Some((button, after)) = tag.and_then(|(name, after)| Some((BUTTONS.iter().position(|known| *known == name)?, after))) {
            rest = after;
            return Some(PAD + button as u32);
        }
        let letter = rest.chars().next()?;
        rest = &rest[letter.len_utf8()..];
        Some(letter as u32)
    })
}

impl Serif {
    /// Glyphs in the order of their characters, from the space on, and after
    /// them their cuts. The module has other alphabets: this one has the pads.
    fn find(module: &[u8]) -> Option<Self> {
        let word = |at: usize| module.get(at..at + 4).map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
        let starts = (0..module.len().saturating_sub(GLYPH * 16)).step_by(4);
        starts.filter(|&at| word(at) == Some(0x20)).find_map(|start| {
            (1..16).all(|next| word(start + GLYPH * next) == Some(0x20 + next as u32)).then_some(())?;
            let mut glyphs: Vec<(u32, f32, Vec<[i32; 3]>)> = Vec::new();
            let mut at = start;
            while let (Some(code), Some(wide), Some(pieces @ 0..=2)) = (word(at), word(at + 4), word(at + 8)) {
                if glyphs.last().is_some_and(|last| code < last.0) {
                    break;
                }
                let piece = |piece: usize| [0, 4, 8].map(|part| word(at + 12 + 12 * piece + part).unwrap_or(0) as i32);
                glyphs.push((code, wide as f32, (0..pieces as usize).map(piece).collect()));
                at += GLYPH;
            }
            glyphs.last().is_some_and(|last| last.0 >= PAD).then_some(())?;
            let most = glyphs.iter().flat_map(|glyph| &glyph.2).map(|piece| piece[0]).max()? as usize;
            let cut = |cut: usize| {
                let at = at + CUT * cut;
                let part = |part: usize| word(at + 4 * part).map(|value| value as i32);
                Some([part(0)? & 0xFFFF, part(1)?, part(2)?, part(3)?, part(4)?, part(5)?, part(6)?])
            };
            Some(Self { cuts: (0..=most).map(cut).collect::<Option<_>>()?, glyphs })
        })
    }

    pub fn writes(&self, text: &str) -> bool {
        characters(text).all(|letter| self.glyph(letter).is_some())
    }

    fn glyph(&self, letter: u32) -> Option<&(u32, f32, Vec<[i32; 3]>)> {
        self.glyphs.binary_search_by_key(&letter, |glyph| glyph.0).ok().map(|at| &self.glyphs[at])
    }

    /// The cuts of `text`, from its base line, and how wide it is.
    pub fn lay(&self, text: &str) -> (Vec<Cut>, f32) {
        let (mut cuts, mut pen) = (Vec::new(), 0.0);
        for (_, wide, pieces) in characters(text).filter_map(|letter| self.glyph(letter)) {
            for &[cut, x, y] in pieces {
                let Some(&[sheet, u, v, width, height, right, down]) = self.cuts.get(cut as usize) else { continue };
                cuts.push(Cut {
                    sheet: sheet as usize,
                    from: [u as f32, v as f32],
                    part: [width as f32, height as f32],
                    size: [width as f32, height as f32],
                    to: [pen + (x + right) as f32, (y + down) as f32],
                    mirrored: [false; 2],
                });
            }
            pen += wide;
        }
        (cuts, pen)
    }
}

impl Letters {
    pub fn of(module: &[u8]) -> Self {
        Self { gothic: Gothic::find(module).unwrap_or_default(), serif: Serif::find(module).unwrap_or_default() }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A module with two gothic cuts and the serif letters all alike.
    pub fn module() -> Vec<u8> {
        let mut module = vec![0xEEu8; 64];
        let put = |module: &mut Vec<u8>, values: &[i16]| module.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        for cut in 0..GOTHIC_CUTS as i16 {
            put(&mut module, &[cut, 0, if cut == 1 { -6 } else { 9 }, 12, 0]);
        }
        put(&mut module, &[0]);
        for letter in 0..GOTHIC_LETTERS {
            module.extend(if letter == 53 { [0, 0xFF, 1] } else { [letter.min(90) as u8, 0xFF, 0xFF] });
        }
        module.resize(module.len().next_multiple_of(4), 0);
        for code in (0x20..0x80u32).chain([PAD]) {
            module.extend([code, 10, 1, 1, 0, 0, 0, 0, 0].iter().flat_map(|value| value.to_le_bytes()));
        }
        for cut in 0..2i32 {
            module.extend([cut, 20, 30, 8, 16, 1, -15].iter().flat_map(|value| value.to_le_bytes()));
        }
        module.extend([0; 32]);
        module
    }

    #[test]
    fn the_tables_are_found_by_their_shape() {
        let letters = Letters::of(&module());
        assert_eq!((letters.gothic.cuts.len(), letters.serif.cuts.len()), (GOTHIC_CUTS, 2));
        let (cuts, wide) = letters.gothic.lay("A b");
        assert_eq!((cuts.len(), wide), (2, 10.0 + SPACE + 7.0));
        assert_eq!((cuts[0].from, cuts[0].to), ([1.0, 1.0], [0.0, 0.0]));
        assert_eq!(cuts[1].mirrored, [true, false]);
        let (cuts, wide) = letters.serif.lay("Hi");
        assert_eq!((cuts[1].to, cuts[1].sheet, wide), ([11.0, -15.0], 1, 20.0));
        assert!(Letters::of(&[0; 4096]).gothic.cuts.is_empty(), "another file");
    }

    #[test]
    fn a_button_of_the_pad_is_one_letter() {
        let read = |text: &str| characters(text).collect::<Vec<_>>();
        assert_eq!(read("<joy-a>+<joy-menu>"), [PAD + 1, '+' as u32, PAD + 17]);
        assert_eq!(read("<joy-z>").len(), 7, "not a button");
        assert_eq!(read("é<"), ['é' as u32, '<' as u32]);
    }

    #[test]
    fn a_letter_with_a_mark_has_it_on_top() {
        let letters = Letters::of(&module());
        let (cuts, _) = letters.gothic.lay("\u{E0}");
        assert_eq!(cuts.len(), 2);
        assert!(cuts[1].to[1] < cuts[0].to[1]);
        assert_eq!(gothic_letter('\u{C1}'), gothic_letter('\u{E1}'), "large letters are the small ones");
        assert_eq!([gothic_letter('\u{430}'), gothic_letter('\u{42F}')], [Some(98), Some(129)]);
        assert!(!letters.gothic.writes("\u{4E2D}"));
    }
}
