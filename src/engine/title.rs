//! The title and the main menu (`docs/notes/menus.md`): what is on them and
//! what the keys do. [`crate::engine::title_view`] draws it.

use std::path::Path;

use crate::engine::cutscene;

/// The original's frames in a second.
pub const FRAMES: f32 = 30.0;
/// How long the picture takes to go, and as long to come back.
const FADE: i32 = 20;
/// The lines of a menu that fit in the frame.
const SHOWN: usize = 10;
const SLOTS: usize = 32;

/// Lines of `STRINGS.TXT`, from 0.
const DONE: usize = 0x0E;
const LOAD: usize = 0x16;
const OPTIONS: usize = 0x1F;
const PRESS: usize = 0x22;
const QUIT: usize = 0x26;
const START: usize = 0x2E;
const TO_LAUNCHER: usize = 0x199;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    Accept,
    Back,
}

/// What the menu asks of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Start,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Title,
    Main,
    Load,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    /// It cannot be chosen.
    Nothing,
    /// It can be chosen, and nothing happens: a slot without a game.
    Empty,
    Open(Page),
    Order(Order),
    Leave,
}

/// How a line of a menu looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Heading,
    Chosen,
    Plain,
    /// It is not ready.
    Grey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum After {
    Page(Page),
    Order(Order),
}

/// One of the faces of the sculpture: it opens its eyes now and then.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Face {
    /// The picture it shows; below 0, the sculpture's own.
    frame: i32,
    turn: i32,
    clock: f32,
    rest: f32,
}

pub const FACES: usize = 8;
const FACE_LAST: i32 = 13;
const REST: f32 = 6.0;
/// One frame in this many starts a face.
const RARE: u32 = 1500;

pub struct Title {
    lines: Vec<String>,
    /// What `Enter` and `Esc` do, from `COMMON.TXT`.
    keys: [String; 2],
    /// The pages that are open, with the line chosen in each.
    pages: Vec<(Page, usize)>,
    pulse: u32,
    /// Frames left of a fade: below 0 to black, over 0 from black.
    fade: i32,
    after: Option<After>,
    faces: [Face; FACES],
    seed: u32,
    time: f32,
}

impl Title {
    /// The menu in the chosen language, from the folder of the level data.
    pub fn open(bigfile: &Path) -> Self {
        let folder = bigfile.with_file_name("TEXT").join(cutscene::language());
        let text = |file: &str| std::fs::read(folder.join(file)).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        Self::new(&text("STRINGS.TXT"), &text("COMMON.TXT"))
    }

    fn new(strings: &str, common: &str) -> Self {
        let named = |name: &str| common.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=')).unwrap_or_default().trim().to_string();
        let face = Face { frame: -1, turn: 0, clock: 0.0, rest: 0.0 };
        Self {
            lines: strings.split('\n').map(|line| line.trim_end_matches('\r').replace('|', "\n")).collect(),
            keys: ["CONFIRM", "BACK"].map(named),
            pages: vec![(Page::Title, 0)],
            pulse: 0,
            fade: FADE,
            after: None,
            faces: [face; FACES],
            seed: 1,
            time: 0.0,
        }
    }

    fn line(&self, line: usize) -> String {
        self.lines.get(line).cloned().unwrap_or_default()
    }

    pub fn page(&self) -> Page {
        self.pages.last().map_or(Page::Title, |page| page.0)
    }

    fn items(&self) -> Vec<(String, Does)> {
        let line = |line: usize, does: Does| (self.line(line), does);
        match self.page() {
            Page::Title => Vec::new(),
            Page::Main => vec![
                line(START, Does::Order(Order::Start)),
                line(LOAD, Does::Open(Page::Load)),
                line(OPTIONS, Does::Nothing),
                line(TO_LAUNCHER, Does::Order(Order::Quit)),
                line(QUIT, Does::Order(Order::Quit)),
            ],
            Page::Load => {
                let slots = (1..=SLOTS).map(|slot| (format!("{slot}: --:--:--"), Does::Empty));
                std::iter::once(line(LOAD, Does::Nothing)).chain(slots).chain([line(DONE, Does::Leave)]).collect()
            }
        }
    }

    /// The lines on the screen from top to bottom.
    pub fn shown(&self) -> Vec<(String, Look)> {
        let (page, chosen) = self.pages.last().copied().unwrap_or((Page::Title, 0));
        let items = self.items();
        let (first, end) = window(items.len(), chosen);
        let look = |at: usize, does: Does| match does {
            _ if at == 0 && page != Page::Main => Look::Heading,
            _ if at == chosen => Look::Chosen,
            Does::Nothing => Look::Grey,
            _ => Look::Plain,
        };
        let lines = items.into_iter().enumerate();
        let lines = lines.filter(|&(at, _)| (first..end).contains(&at) || (at == 0 && page != Page::Main));
        lines.map(|(at, (text, does))| (text, look(at, does))).collect()
    }

    /// What the title says over the picture: the word and the key.
    pub fn press_line(&self) -> [String; 2] {
        [self.line(PRESS), "[Enter]".to_string()]
    }

    /// What the keys do, at the foot of a menu.
    pub fn prompt(&self) -> String {
        let [confirm, back] = &self.keys;
        let confirm = format!("[Enter] {confirm}");
        if self.page() == Page::Main { confirm } else { format!("{confirm}   [Esc] {back}") }
    }

    /// The colour of the title's words: from grey to yellow and back.
    pub fn pulse(&self) -> [u8; 3] {
        let far = match self.pulse {
            0..10 => 0,
            count @ 10..30 => ((count - 10) << 12) / 20,
            30..40 => 0x1000,
            count => ((60 - count) << 12) / 20,
        };
        [0xC0, ((0xD_2000 - 18 * far) >> 12) as u8, ((0xD_2000 - 146 * far) >> 12) as u8]
    }

    /// How much is taken from each colour of the picture.
    pub fn black(&self) -> f32 {
        let left = self.fade.unsigned_abs() as f32 / FADE as f32;
        if self.after.is_some() { 1.0 - left } else { left }
    }

    /// The picture that each face shows over the sculpture, if any. Each one
    /// stays for two frames.
    pub fn faces(&self) -> [Option<usize>; FACES] {
        self.faces.map(|face| (face.frame >= 2).then_some(face.frame as usize / 2))
    }

    /// A key. True when it is heard: every one sounds the same.
    pub fn press(&mut self, press: Press) -> bool {
        if self.after.is_some() {
            return false;
        }
        if self.page() == Page::Title {
            if press == Press::Accept {
                self.leave_for(After::Page(Page::Main));
            }
            return press == Press::Accept;
        }
        let items = self.items();
        let open = self.pages.len();
        let Some((_, chosen)) = self.pages.last_mut() else { return false };
        let step = match press {
            Press::Up => items.len() - 1,
            Press::Down => 1,
            Press::Back => {
                if open > 1 {
                    self.pages.pop();
                }
                return open > 1;
            }
            Press::Accept => {
                match items[*chosen].1 {
                    Does::Nothing | Does::Empty => return false,
                    Does::Open(page) => self.pages.push((page, 1)),
                    Does::Order(order) => self.leave_for(After::Order(order)),
                    Does::Leave => drop(self.pages.pop()),
                }
                return true;
            }
        };
        let before = *chosen;
        for _ in 0..items.len() {
            *chosen = (*chosen + step) % items.len();
            if items[*chosen].1 != Does::Nothing {
                break;
            }
        }
        *chosen != before
    }

    fn leave_for(&mut self, after: After) {
        (self.after, self.fade) = (Some(after), -FADE);
    }

    /// `seconds` later. What the menu asks once its picture is black.
    pub fn tick(&mut self, seconds: f32) -> Option<Order> {
        self.time += seconds;
        while self.time >= 1.0 / FRAMES {
            self.time -= 1.0 / FRAMES;
            if let Some(order) = self.frame() {
                return Some(order);
            }
        }
        None
    }

    fn frame(&mut self) -> Option<Order> {
        self.pulse = (self.pulse + 1) % 60;
        if self.page() != Page::Title {
            self.move_faces();
        }
        self.fade -= self.fade.signum();
        if self.fade != 0 {
            return None;
        }
        match self.after? {
            After::Order(order) => return Some(order),
            After::Page(page) => (self.pages, self.after, self.fade) = (vec![(page, 0)], None, FADE),
        }
        None
    }

    fn move_faces(&mut self) {
        for face in &mut self.faces {
            if face.rest > 0.0 {
                face.rest -= 1.0 / FRAMES;
            } else if face.turn == 0 {
                self.seed = self.seed.wrapping_mul(214_013).wrapping_add(2_531_011);
                if (self.seed >> 16 & 0x7FFF) % RARE == 0 {
                    face.turn = if face.frame < 0 { 1 } else { -1 };
                    face.clock = face.frame.max(0) as f32;
                }
            } else {
                face.clock += face.turn as f32;
                face.frame = (face.clock as i32).clamp(-1, FACE_LAST);
                if face.frame == -1 || face.frame == FACE_LAST {
                    (face.turn, face.rest) = (0, REST);
                }
            }
        }
    }
}

/// The lines of a long menu that show: the chosen one stays in the middle.
fn window(lines: usize, chosen: usize) -> (usize, usize) {
    if lines <= SHOWN {
        return (0, lines);
    }
    let end = chosen + SHOWN / 2;
    match (end > lines, end.checked_sub(SHOWN - 1)) {
        (true, _) => (lines - SHOWN + 1, lines),
        (_, Some(first)) if first > 0 => (first, end),
        _ => (0, SHOWN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title() -> Title {
        Title::new(&(0..420).map(|line| format!("line {line}\r\n")).collect::<String>(), "CONFIRMED=No\r\nCONFIRM=Yes\r\nBACK=Back\r\n")
    }

    fn main_menu() -> Title {
        let mut title = title();
        assert!(title.press(Press::Accept));
        assert!(!title.press(Press::Accept), "it is leaving");
        for _ in 0..FADE {
            assert_eq!(title.frame(), None);
        }
        title
    }

    #[test]
    fn enter_goes_from_the_title_to_the_menu_through_black() {
        let mut title = title();
        assert!(!title.press(Press::Down));
        title.press(Press::Accept);
        for _ in 0..FADE - 1 {
            title.frame();
        }
        assert_eq!((title.page(), title.black()), (Page::Title, 0.95));
        title.frame();
        assert_eq!((title.page(), title.black()), (Page::Main, 1.0));
        for _ in 0..FADE {
            title.frame();
        }
        assert_eq!(title.black(), 0.0);
    }

    #[test]
    fn the_choice_goes_round_and_leaves_out_what_cannot_be_chosen() {
        let mut title = main_menu();
        let chosen = |title: &Title| title.pages.last().unwrap().1;
        for expected in [1, 3, 4, 0] {
            assert!(title.press(Press::Down));
            assert_eq!(chosen(&title), expected);
        }
        title.press(Press::Up);
        assert_eq!(chosen(&title), 4);
        assert!(!title.press(Press::Back), "the first page stays");
        assert_eq!(title.shown()[2], ("line 31".to_string(), Look::Grey));
    }

    #[test]
    fn starting_a_game_waits_for_the_black() {
        let mut title = main_menu();
        title.press(Press::Accept);
        let orders: Vec<_> = (0..FADE).map(|_| title.frame()).collect();
        assert_eq!(orders.iter().flatten().collect::<Vec<_>>(), [&Order::Start]);
        assert_eq!((orders[FADE as usize - 1], title.black()), (Some(Order::Start), 1.0));
    }

    #[test]
    fn the_slots_roll_under_their_heading() {
        let mut title = main_menu();
        title.press(Press::Down);
        title.press(Press::Accept);
        assert_eq!((title.page(), title.shown().len()), (Page::Load, 10));
        assert_eq!(title.prompt(), "[Enter] Yes   [Esc] Back");
        assert!(!title.press(Press::Accept), "there is no game in it");
        for _ in 0..9 {
            title.press(Press::Down);
        }
        let shown = title.shown();
        assert_eq!((shown[0].1, shown[1].0.as_str(), shown.len()), (Look::Heading, "6: --:--:--", 10));
        assert!(shown.contains(&("10: --:--:--".to_string(), Look::Chosen)));
        assert!(title.press(Press::Back));
        assert_eq!(title.page(), Page::Main);
    }

    #[test]
    fn the_words_of_the_title_go_from_grey_to_yellow() {
        let mut title = title();
        assert_eq!(title.pulse(), [192, 210, 210]);
        title.pulse = 35;
        assert_eq!(title.pulse(), [192, 192, 64]);
    }

    #[test]
    fn a_face_opens_rests_and_closes() {
        let mut title = main_menu();
        title.faces[3].turn = 1;
        (0..16).for_each(|_| title.move_faces());
        assert_eq!((title.faces()[3], title.faces[3].rest > 0.0), (Some(6), true));
        assert_eq!((title.faces()[0], title.faces()[7]), (None, None));
    }
}
