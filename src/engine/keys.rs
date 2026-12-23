//! The keys and mouse buttons that move Raziel, as the player chose them
//! (`docs/notes/menus.md` §7).

use winit::event::MouseButton;
use winit::keyboard::{Key, NamedKey};

use crate::engine::input::InputButton;

/// A key or a button of the mouse: its number in the original's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyId(u8);

const FUNCTIONS: u8 = 62;
const NAMES: [&str; 95] = [
    "Left", "Right", "Up", "Down", "Space", "Tab", "Enter", "Esc", "Shift", "Ctrl", "Alt", "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
    "Num 0", "Num 1", "Num 2", "Num 3", "Num 4", "Num 5", "Num 6", "Num 7", "Num 8", "Num 9", "Num +", "Num -", "Num *", "Num /", "Num .",
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
    "-", "+", "[", "]", "/", "\\", ",", ".", "~", ":", "'", "PgUp", "PgDn", "Home", "End", "Del", "Ins", "Backspace",
    "Mouse L", "Mouse R", "Mouse M",
];

impl KeyId {
    pub const ESCAPE: Self = Self(7);

    /// The one with that name.
    fn named(name: &str) -> Option<Self> {
        NAMES.iter().position(|known| *known == name).map(|at| Self(at as u8))
    }

    /// A key as it is without Shift and the like. `pad` for the block of numbers.
    pub fn of(key: &Key, pad: bool) -> Option<Self> {
        let name = match key {
            Key::Character(text) => {
                let letter = text.chars().next().filter(|_| text.chars().count() == 1)?.to_ascii_uppercase();
                let name = match letter {
                    '=' => "+".to_string(),
                    '`' => "~".to_string(),
                    ';' => ":".to_string(),
                    letter => letter.to_string(),
                };
                if pad { format!("Num {name}") } else { name }
            }
            Key::Named(key) => match key {
                NamedKey::ArrowLeft => "Left",
                NamedKey::ArrowRight => "Right",
                NamedKey::ArrowUp => "Up",
                NamedKey::ArrowDown => "Down",
                NamedKey::Space => "Space",
                NamedKey::Tab => "Tab",
                NamedKey::Enter => "Enter",
                NamedKey::Escape => "Esc",
                NamedKey::Shift => "Shift",
                NamedKey::Control => "Ctrl",
                NamedKey::Alt => "Alt",
                NamedKey::PageUp => "PgUp",
                NamedKey::PageDown => "PgDn",
                NamedKey::Home => "Home",
                NamedKey::End => "End",
                NamedKey::Delete => "Del",
                NamedKey::Insert => "Ins",
                NamedKey::Backspace => "Backspace",
                NamedKey::F1 => "F1",
                NamedKey::F2 => "F2",
                NamedKey::F3 => "F3",
                NamedKey::F4 => "F4",
                NamedKey::F5 => "F5",
                NamedKey::F6 => "F6",
                NamedKey::F7 => "F7",
                NamedKey::F8 => "F8",
                NamedKey::F9 => "F9",
                NamedKey::F10 => "F10",
                NamedKey::F11 => "F11",
                NamedKey::F12 => "F12",
                _ => return None,
            }
            .to_string(),
            _ => return None,
        };
        Self::named(&name)
    }

    pub fn of_mouse(button: MouseButton) -> Option<Self> {
        Self::named(match button {
            MouseButton::Left => "Mouse L",
            MouseButton::Right => "Mouse R",
            MouseButton::Middle => "Mouse M",
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        NAMES[self.0 as usize]
    }

    /// Whether an action can have it: Enter, Esc and the F keys are the game's.
    fn free(self) -> bool {
        !matches!(self.0, 6 | 7) && !(FUNCTIONS..FUNCTIONS + 12).contains(&self.0)
    }
}

/// What a key does. The numbers are the original's; the texts of the advice use
/// them too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Action {
    Forward,
    Left,
    Back,
    Right,
    Jump,
    Act,
    Devour,
    Aim,
    Map,
    Crouch,
    Look,
    Sneak,
    Glyphs,
}

pub const ACTIONS: [Action; 13] = [
    Action::Forward,
    Action::Left,
    Action::Back,
    Action::Right,
    Action::Jump,
    Action::Act,
    Action::Devour,
    Action::Aim,
    Action::Map,
    Action::Crouch,
    Action::Look,
    Action::Sneak,
    Action::Glyphs,
];

impl Action {
    /// `None` for what the engine cannot do yet. The menu of the glyphs is not
    /// there: its key shifts realm, which is one of them.
    pub fn button(self) -> Option<InputButton> {
        Some(match self {
            Self::Forward => InputButton::Forward,
            Self::Left => InputButton::Left,
            Self::Back => InputButton::Back,
            Self::Right => InputButton::Right,
            Self::Jump => InputButton::Jump,
            Self::Act => InputButton::Action,
            Self::Devour => InputButton::Devour,
            Self::Aim => InputButton::Throw,
            Self::Crouch => InputButton::Crouch,
            Self::Glyphs => InputButton::Shift,
            Self::Map | Self::Look | Self::Sneak => return None,
        })
    }
}

/// The key of each action. No key is for two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keys([KeyId; 13]);

impl Default for Keys {
    /// The original's own.
    fn default() -> Self {
        let names = ["W", "A", "S", "D", "Space", "Mouse L", "E", "Q", "C", "Ctrl", "Mouse R", "Shift", "Tab"];
        Self(names.map(|name| KeyId::named(name).unwrap_or(KeyId::ESCAPE)))
    }
}

impl Keys {
    pub fn of(&self, action: Action) -> KeyId {
        self.0[action as usize]
    }

    /// What `key` does, if the engine can do it.
    pub fn button(&self, key: KeyId) -> Option<InputButton> {
        ACTIONS.into_iter().find(|action| self.of(*action) == key)?.button()
    }

    /// Give a key to an action. The one that had it takes the old key.
    /// Returns whether it can be given.
    pub fn assign(&mut self, action: Action, key: KeyId) -> bool {
        if !key.free() {
            return false;
        }
        let old = std::mem::replace(&mut self.0[action as usize], key);
        for other in ACTIONS.into_iter().filter(|other| *other != action) {
            if self.of(other) == key {
                self.0[other as usize] = old;
            }
        }
        true
    }

    /// A line of the options' file: the number of the action and its key.
    pub fn read(&mut self, action: &str, key: &str) {
        let action = action.parse().ok().and_then(|number: usize| ACTIONS.get(number));
        if let (Some(action), Some(key)) = (action, KeyId::named(key)) {
            self.assign(*action, key);
        }
    }

    pub fn text(&self) -> String {
        ACTIONS.iter().map(|action| format!("key_{}={}\n", *action as u8, self.of(*action).name())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_its_name_in_the_original() {
        let letter = |text: &str, pad: bool| KeyId::of(&Key::Character(text.into()), pad).map(KeyId::name);
        assert_eq!((letter("w", false), letter("7", true), letter("7", false)), (Some("W"), Some("Num 7"), Some("7")));
        assert_eq!((letter("=", false), letter("ñ", false)), (Some("+"), None));
        let known = |name: &str| KeyId::named(name).expect("a key").0;
        assert_eq!((known("0"), known("A"), known("Num 0"), known("F1"), known("Backspace")), (11, 21, 47, FUNCTIONS, 91));
        assert_eq!(KeyId::of(&Key::Named(NamedKey::Escape), false), Some(KeyId::ESCAPE));
    }

    #[test]
    fn no_key_is_for_two_actions_and_some_are_for_none() {
        let mut keys = Keys::default();
        let named = |name: &str| KeyId::named(name).expect("a key");
        assert_eq!(keys.button(named("Mouse L")), Some(InputButton::Action));
        assert_eq!(keys.button(named("Shift")), None, "he cannot sneak yet");
        assert!(keys.assign(Action::Jump, named("E")));
        assert_eq!((keys.of(Action::Jump).name(), keys.of(Action::Devour).name()), ("E", "Space"));
        assert!(!keys.assign(Action::Jump, KeyId::ESCAPE) && !keys.assign(Action::Jump, named("F5")));
        assert!(keys.assign(Action::Forward, named("Up")));
        assert_eq!(keys.button(named("W")), None);

        let mut back = Keys::default();
        for line in keys.text().lines() {
            let (action, key) = line.strip_prefix("key_").and_then(|line| line.split_once('=')).expect("a line");
            back.read(action, key);
        }
        assert_eq!(back, keys);
        back.read("99", "W");
        back.read("1", "nothing");
        assert_eq!(back, keys);
    }
}
