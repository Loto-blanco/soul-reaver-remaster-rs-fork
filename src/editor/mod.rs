//! The level editor (`docs/level-editor.md`): `--level-edit`.
//!
//! This part is the state of the window and what each action does. `panels`
//! and `viewport` draw it, `window` connects it to the system.

pub mod document;
mod doors;
mod geometry;
pub mod library;
mod materials;
mod nearby;
mod panels;
pub mod pick;
pub mod view;
mod viewport;
pub mod window;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use document::Document;
use library::{Entry, LevelTextures, Models, Origin, Part};
use view::View;

use crate::level::Tile;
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

/// What the right panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Level,
    Add,
    Textures,
    Geometry,
    Doors,
}

impl Page {
    /// Whether clicks choose walls and floors instead of objects.
    fn on_walls(self) -> bool {
        matches!(self, Self::Textures | Self::Geometry | Self::Doors)
    }
}

/// What the pointer can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Object(usize),
    /// The change that put a piece here.
    Piece(usize),
}

/// An object or a piece on its way with the pointer.
struct Drag {
    held: Held,
    from: [i16; 3],
    /// Where the pointer took hold of it.
    grip: [f32; 3],
    moved: bool,
}

/// How far from an object its copy appears, in world units.
const BESIDE: i16 = 400;

pub struct Editor {
    options: Options,
    title: String,
    models: ModelResolver,
    levels: Vec<Entry>,
    /// What can be added to a level.
    placeable: Models,
    /// The textures it can take.
    level_textures: Vec<LevelTextures>,
    loading: Option<Receiver<Result<Part, String>>>,
    open: Option<Open>,
    selected: Option<usize>,
    hovered: Option<usize>,
    drag: Option<Drag>,
    search: String,
    only: Option<Origin>,
    page: Page,
    model_search: String,
    models_of: Option<Origin>,
    /// The model that the next click places.
    adding: Option<String>,
    /// The texture that is about to be exchanged, and the faces it was chosen
    /// on.
    texture: Option<Tile>,
    faces: BTreeSet<usize>,
    /// The change that put the chosen faces here, when they are a piece.
    piece: Option<usize>,
    /// What was copied, and whether the next click puts it down.
    clip: Option<geometry::Clip>,
    pasting: bool,
    /// Join pieces to the corners of the room.
    snap: bool,
    /// The height of the last ground the pointer was on.
    ground: f32,
    /// This level's doors, and those of the levels they lead to.
    side: doors::Side,
    other_sides: doors::OtherSides,
    /// The number of the chosen door.
    door: Option<i32>,
    /// Where a new door leads, and whether it opens the wall.
    door_to: String,
    door_gap: bool,
    /// The half of a door that is to be made next.
    half: Option<doors::Half>,
    /// The door to show once its level is open.
    arrive: Option<i32>,
    /// Exchange it in the whole level, not only on those faces.
    everywhere: bool,
    palette: materials::Palette,
    pictures: materials::Pictures,
    /// The levels joined to the open one.
    nearby: nearby::Nearby,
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
            placeable: Models::new(),
            level_textures: Vec::new(),
            loading: Some(library::load(options.dat.clone(), experience)),
            open: None,
            selected: None,
            hovered: None,
            drag: None,
            search: String::new(),
            only: None,
            page: Page::Level,
            model_search: String::new(),
            models_of: None,
            adding: None,
            texture: None,
            faces: BTreeSet::new(),
            piece: None,
            clip: None,
            pasting: false,
            snap: true,
            ground: 0.0,
            side: doors::Side::default(),
            other_sides: doors::OtherSides::new(),
            door: None,
            door_to: String::new(),
            door_gap: true,
            half: None,
            arrive: None,
            everywhere: false,
            palette: materials::Palette::default(),
            pictures: materials::Pictures::open(&options.textures),
            nearby: nearby::Nearby::default(),
            follow_floor: true,
            names: false,
            help: false,
            message: ("Elige un nivel de la lista para empezar.".to_string(), false),
            leave: None,
            new_level: None,
            closed: false,
            again: false,
            options,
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
        if let Some(before) = self.open.replace(Open { shown: level.revision, level, view }) {
            self.nearby.forget(&before.level.unit);
        }
        (self.selected, self.hovered, self.drag, self.adding) = (None, None, None, None);
        (self.texture, self.piece, self.pasting) = (None, None, false);
        self.faces.clear();
        self.arrive();
        self.stay();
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

    /// Place an object and choose it.
    fn add(&mut self, name: &str, position: [i16; 3], facing: i16) {
        if let Some(open) = &mut self.open {
            let added = open.level.add(name, position, facing);
            self.selected = added.as_ref().ok().copied().or(self.selected);
            self.report(added.map(drop), &format!("{name} añadido."));
        }
    }

    /// One more of the chosen object, beside it.
    fn duplicate(&mut self) {
        let Some(open) = &self.open else { return };
        let Some(object) = self.selected.and_then(|object| open.level.facts.objects.objects.get(object)) else { return };
        let [x, y, z] = object.position;
        let (name, facing) = (object.name.clone(), object.rotation[2]);
        self.add(&name, [x.saturating_add(BESIDE), y, z], facing);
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
        while let Some(found) = self.loading.as_ref().map(Receiver::try_recv) {
            match found {
                Ok(Ok(Part::Levels(levels))) => self.levels = levels,
                Ok(Ok(Part::Contents(models, textures))) => (self.placeable, self.level_textures) = (models, textures),
                Ok(Err(error)) => self.message = (error, true),
                Err(TryRecvError::Disconnected) => self.loading = None,
                Err(TryRecvError::Empty) => break,
            }
        }
        if let Some(open) = &mut self.open
            && open.shown != open.level.revision
        {
            open.shown = open.level.revision;
            let outcome = open.view.update(&open.level, &mut self.models);
            self.check_chosen_faces();
            self.read_doors();
            self.report(outcome, "");
        }
        self.look_around();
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

    #[test]
    fn a_chosen_model_goes_where_the_ground_is_clicked() {
        let mut desk = Desk::new();
        desk.editor.adding = Some("marker".to_string());
        let ground = TORCH + vec2(150.0, 100.0);
        desk.button(ground, true);
        desk.button(ground, false);
        let objects = &desk.editor.open.as_ref().expect("a level").level.facts.objects.objects;
        let [x, y, z] = objects[1].position;
        assert!(objects[1].name == "marker" && x > 50 && y < -50 && z == 0, "nearer and to the right: {x} {y} {z}");
        assert_eq!((desk.editor.selected, desk.editor.adding.clone()), (Some(1), None));

        desk.key(Key::D, Modifiers::COMMAND);
        let objects = &desk.editor.open.as_ref().expect("a level").level.facts.objects.objects;
        assert_eq!((objects.len(), objects[2].position), (3, [x + super::BESIDE, y, z]));
        assert_eq!(desk.editor.selected, Some(2));

        desk.editor.adding = Some("marker".to_string());
        desk.key(Key::Escape, Modifiers::NONE);
        assert_eq!((desk.editor.adding.clone(), desk.editor.selected), (None, Some(2)), "escape stops adding first");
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
    fn a_double_click_on_a_level_beside_goes_to_it() {
        let mut desk = Desk::new();
        let (nearby, door) = super::nearby::Nearby::with_a_box("lair36");
        (desk.editor.nearby, desk.editor.side.doors) = (nearby, vec![door]);
        desk.frame([]);
        desk.frame([]);
        let open = desk.editor.open.as_ref().expect("a level");
        assert_eq!((desk.editor.nearby.places.len(), open.view.beside_count()), (1, 1));
        let before = open.level.revision;
        let at = (0..300).step_by(10).map(|x| TORCH + vec2(x as f32, 0.0)).find(|&at| {
            desk.frame([Event::PointerMoved(at)]);
            desk.editor.nearby.hovered.is_some()
        });
        let at = at.expect("to the right");
        for pressed in [true, false, true, false] {
            assert!(!desk.editor.message.1, "not with one click");
            desk.button(at, pressed);
        }
        let open = desk.editor.open.as_ref().expect("a level");
        assert_eq!((open.level.revision, desk.editor.selected), (before, None), "this level was not clicked");
        assert_eq!(desk.editor.message.0, "there is no level lair36", "the one it went to");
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
