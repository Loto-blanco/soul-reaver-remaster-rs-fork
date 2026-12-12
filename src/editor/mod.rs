//! The level editor (`docs/level-editor.md`): `--level-edit`.
//!
//! This part is the state of the window and what each action does. `panels`
//! and `viewport` draw it, `window` connects it to the system.

pub mod document;
pub mod library;
mod panels;
pub mod pick;
pub mod view;
mod viewport;
pub mod window;

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use document::Document;
use library::{Entry, Origin};
use view::View;

use crate::level_edit::Experience;
use crate::object::ModelResolver;

/// What `--level-edit` was asked to open.
pub struct Options {
    pub dat: PathBuf,
    pub textures: PathBuf,
    /// The folder of the experience.
    pub folder: PathBuf,
    pub unit: Option<String>,
}

struct Open {
    level: Document,
    view: View,
    /// The revision of the level the view shows.
    shown: u64,
}

/// What waits for an answer about unsaved changes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Leave {
    Close,
    Open(String),
    New { base: String, unit: String },
}

/// An object on its way with the pointer.
struct Drag {
    object: usize,
    from: [i16; 3],
    /// Where the pointer took hold of it.
    grip: [f32; 3],
    moved: bool,
}

pub struct Editor {
    options: Options,
    title: String,
    models: ModelResolver,
    levels: Vec<Entry>,
    loading: Option<Receiver<Result<Vec<Entry>, String>>>,
    open: Option<Open>,
    selected: Option<usize>,
    hovered: Option<usize>,
    drag: Option<Drag>,
    search: String,
    only: Option<Origin>,
    /// Keep a moved object as high over the floor as it was.
    follow_floor: bool,
    names: bool,
    help: bool,
    /// The last thing that happened, and whether it went wrong.
    message: (String, bool),
    leave: Option<Leave>,
    /// The base and the name of the level that is being created.
    new_level: Option<(String, String)>,
    closed: bool,
    /// Something changed after its panel was drawn: draw once more.
    again: bool,
}

impl Editor {
    pub fn new(options: Options) -> Result<Self, String> {
        let experience = Experience::load(&options.folder)?;
        let models = ModelResolver::load(&options.dat).map_err(|error| error.to_string())?;
        let first = options.unit.clone();
        let mut editor = Self {
            title: experience.title.clone(),
            models,
            levels: Vec::new(),
            loading: Some(library::load(options.dat.clone(), experience)),
            options,
            open: None,
            selected: None,
            hovered: None,
            drag: None,
            search: String::new(),
            only: None,
            follow_floor: true,
            names: false,
            help: false,
            message: ("Elige un nivel de la lista para empezar.".to_string(), false),
            leave: None,
            new_level: None,
            closed: false,
            again: false,
        };
        if let Some(unit) = first {
            editor.open_now(Document::open(&editor.options.dat, &editor.options.folder, &unit))?;
        }
        Ok(editor)
    }

    /// Show the outcome of an action.
    fn report(&mut self, outcome: Result<(), String>, done: &str) {
        self.again = true;
        match outcome {
            Ok(()) if done.is_empty() => {}
            Ok(()) => self.message = (done.to_string(), false),
            Err(error) => self.message = (error, true),
        }
    }

    fn is_saved(&self) -> bool {
        self.open.as_ref().is_none_or(|open| open.level.is_saved())
    }

    fn open_now(&mut self, level: Result<Document, String>) -> Result<(), String> {
        let level = level?;
        let view = View::new(&level, &mut self.models)?;
        let objects = level.facts.objects.objects.len();
        self.message = (format!("{}: {objects} objetos.", level.unit), false);
        self.open = Some(Open { shown: level.revision, level, view });
        (self.selected, self.hovered, self.drag) = (None, None, None);
        Ok(())
    }

    /// Do `leave` now, or ask first when there are unsaved changes.
    fn ask(&mut self, leave: Leave) {
        if self.is_saved() { self.go(leave) } else { self.leave = Some(leave) }
    }

    fn go(&mut self, leave: Leave) {
        let (dat, folder) = (&self.options.dat, &self.options.folder);
        let level = match leave {
            Leave::Close => {
                self.closed = true;
                return;
            }
            Leave::Open(unit) => Document::open(dat, folder, &unit),
            Leave::New { base, unit } => Document::create(dat, folder, &base, &unit),
        };
        let outcome = self.open_now(level);
        self.report(outcome, "");
    }

    pub fn ask_to_close(&mut self) {
        self.ask(Leave::Close);
    }

    /// Change the open level and show what came of it.
    fn change(&mut self, change: impl FnOnce(&mut Document) -> Result<(), String>) {
        if let Some(open) = &mut self.open {
            let outcome = change(&mut open.level);
            let count = open.level.facts.objects.objects.len();
            self.selected = self.selected.filter(|&object| object < count);
            self.report(outcome, "");
        }
    }

    fn save(&mut self) -> bool {
        let Some(open) = &mut self.open else { return true };
        let unit = open.level.unit.clone();
        let outcome = open.level.save();
        let saved = outcome.is_ok();
        if saved && !self.levels.iter().any(|entry| entry.name == unit) {
            self.levels.insert(0, Entry { name: unit.clone(), origin: Origin::New });
        }
        self.report(outcome, &format!("{unit} guardado."));
        saved
    }

    fn remove_selected(&mut self) {
        if let Some(object) = self.selected.take() {
            self.change(|level| level.remove(object));
        }
    }

    /// Save and start the game in this level, in a window of its own.
    fn play(&mut self) {
        let Some(open) = &self.open else { return };
        let unit = open.level.unit.clone();
        if !open.level.facts.objects.objects.iter().any(|object| object.name.eq_ignore_ascii_case("raziel")) {
            self.message = ("Este nivel no tiene inicio: le falta un objeto raziel.".to_string(), true);
            return;
        }
        if !self.is_saved() && !self.save() {
            return;
        }
        let started = std::env::current_exe().and_then(|program| {
            std::process::Command::new(program)
                .args(["--play", "--camera", "player", "--unit", &unit, "--bigfile"])
                .arg(&self.options.dat)
                .arg("--textures")
                .arg(&self.options.textures)
                .arg("--experience")
                .arg(&self.options.folder)
                .spawn()
        });
        self.report(started.map(drop).map_err(|error| error.to_string()), &format!("Probando {unit}."));
    }

    /// Bring the window up to date before a frame is drawn.
    fn refresh(&mut self) {
        let found = self.loading.as_ref().map(Receiver::try_recv);
        match found {
            Some(Ok(Ok(levels))) => (self.levels, self.loading) = (levels, None),
            Some(Ok(Err(error))) => (self.message, self.loading) = ((error, true), None),
            Some(Err(TryRecvError::Disconnected)) => self.loading = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        if let Some(open) = &mut self.open
            && open.shown != open.level.revision
        {
            open.shown = open.level.revision;
            let outcome = open.view.update(&open.level, &mut self.models);
            self.report(outcome, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2, vec2};

    use super::{Editor, Leave, Open, Options, View, document::Document};
    use crate::level_edit::tests::unit;

    /// The editor on a level with one object, `torch`, at 0, 0, 0.
    struct Desk {
        editor: Editor,
        ctx: egui::Context,
        folder: tempfile::TempDir,
    }

    impl Desk {
        fn new() -> Self {
            let folder = tempfile::tempdir().expect("tempdir");
            let dat = folder.path().join("BIGFILE.DAT");
            let entry = [1, 0, unit().len() as u32, 20].into_iter().flat_map(u32::to_le_bytes);
            std::fs::write(&dat, entry.chain(*b"IR35").chain(unit()).collect::<Vec<_>>()).expect("write");
            std::fs::write(folder.path().join("experience.txt"), "title Plus").expect("write");
            let options = Options { textures: dat.clone(), folder: folder.path().to_path_buf(), dat, unit: None };
            let mut editor = Editor::new(options).expect("opens");
            let level = Document::open(&editor.options.dat, folder.path(), "lair35").expect("opens");
            let view = View::over_a_floor(&level, &mut editor.models);
            editor.open = Some(Open { shown: level.revision, level, view });
            let mut desk = Self { editor, ctx: egui::Context::default(), folder };
            desk.frame([]);
            desk
        }

        fn frame(&mut self, events: impl IntoIterator<Item = Event>) {
            let events = events.into_iter().collect();
            let screen_rect = Some(egui::Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0)));
            let input = egui::RawInput { events, screen_rect, focused: true, ..Default::default() };
            self.ctx.run_ui(input, |ui| { self.editor.ui(ui); }).drop_without_applying_deltas();
        }

        fn button(&mut self, pos: Pos2, pressed: bool) {
            let button = Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame([Event::PointerMoved(pos), button]);
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
            self.frame([event(true)]);
            self.frame([event(false)]);
        }

        fn torch(&self) -> Option<[i16; 3]> {
            let open = self.editor.open.as_ref().expect("a level");
            open.level.facts.objects.objects.first().map(|object| object.position)
        }
    }

    /// The middle of the level's part of the window, where the torch is.
    const TORCH: Pos2 = pos2(560.0, 410.0);

    #[test]
    fn an_object_is_chosen_and_dragged_with_the_pointer() {
        let mut desk = Desk::new();
        desk.button(TORCH, true);
        desk.button(TORCH, false);
        assert_eq!(desk.editor.selected, Some(0));

        desk.button(TORCH, true);
        for step in 1..=8 {
            desk.frame([Event::PointerMoved(TORCH + vec2(step as f32 * 10.0, 0.0))]);
        }
        desk.button(TORCH + vec2(80.0, 0.0), false);
        let [x, y, z] = desk.torch().expect("the torch");
        assert!(x > 50 && y.abs() < 5 && z == 0, "to the right along the ground: {x} {y} {z}");

        desk.key(Key::Z, Modifiers::COMMAND);
        assert_eq!(desk.torch(), Some([0; 3]), "one undo takes the whole drag back");
    }

    #[test]
    fn the_ground_is_not_an_object() {
        let mut desk = Desk::new();
        let ground = TORCH + vec2(200.0, 150.0);
        desk.button(ground, true);
        desk.button(ground, false);
        assert_eq!(desk.editor.selected, None);
        desk.button(ground, true);
        let before = desk.editor.open.as_ref().expect("a level").view.camera;
        desk.frame([Event::PointerMoved(ground + vec2(60.0, 0.0))]);
        desk.button(ground + vec2(60.0, 0.0), false);
        assert_ne!(desk.editor.open.as_ref().expect("a level").view.camera, before, "it looks around instead");
        assert!(desk.editor.is_saved());
    }

    #[test]
    fn keys_turn_remove_and_save() {
        let mut desk = Desk::new();
        desk.editor.selected = Some(0);
        desk.key(Key::R, Modifiers::NONE);
        desk.key(Key::S, Modifiers::COMMAND);
        let file = desk.folder.path().join("lair35.level");
        assert_eq!(std::fs::read_to_string(&file).expect("reads"), "turn 0 512\n");
        desk.key(Key::Delete, Modifiers::NONE);
        assert_eq!((desk.torch(), desk.editor.selected), (None, None));
    }

    #[test]
    fn unsaved_changes_are_asked_about() {
        let mut desk = Desk::new();
        desk.editor.ask_to_close();
        assert!(desk.editor.closed, "nothing to lose");
        desk.editor.closed = false;
        desk.editor.selected = Some(0);
        desk.key(Key::R, Modifiers::NONE);
        desk.editor.ask_to_close();
        assert!(!desk.editor.closed && desk.editor.leave == Some(Leave::Close));
        desk.frame([]);
        desk.key(Key::Escape, Modifiers::NONE);
        assert!(!desk.editor.closed && desk.editor.leave.is_none(), "escape stays");
    }
}
