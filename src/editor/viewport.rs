//! The level in the middle of the window: looking around, choosing and moving.

use egui::{Align2, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

use super::panels::{ACCENT, WARM};
use super::pick::Ray;
use super::view::{Hit, View};
use super::{Drag, Editor, Held, Page};
use crate::engine::perception::turned;

/// An object is not dragged farther than this in one go: near the horizon a
/// small step of the pointer would send it out of the level.
const LONGEST_DRAG: f32 = 20_000.0;
/// Nothing is put down farther away than this.
const FARTHEST: f32 = 40_000.0;
/// How long the arrow of the facing is, in world units.
const ARROW: f32 = 500.0;

impl Editor {
    pub(super) fn viewport(&mut self, ui: &mut Ui) -> Rect {
        let area = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(area, Sense::click_and_drag());
        let Some(open) = &mut self.open else {
            let text = if self.loading.is_some() { "Leyendo los niveles del juego..." } else { "Elige un nivel a la izquierda" };
            ui.painter().text(area.center(), Align2::CENTER_CENTER, text, FontId::proportional(20.0), Color32::GRAY);
            return area;
        };
        open.view.aspect = area.width().max(1.0) / area.height().max(1.0);

        let to_view = |at: Pos2| [
            (at.x - area.center().x) / area.width() * 2.0,
            (area.center().y - at.y) / area.height() * 2.0,
        ];
        let on_object = |view: &View, at: Pos2| {
            let ray = view.ray(to_view(at))?;
            match view.hit(&ray)? {
                (Hit::Object(object), distance) => Some((object, ray.at(distance))),
                (Hit::Room, _) => None,
            }
        };

        self.nearby.hovered = response
            .hover_pos()
            .filter(|_| self.drag.is_none() && self.adding.is_none() && !self.pasting)
            .and_then(|at| Self::beside(&open.view, &open.view.ray(to_view(at))?));
        let away = self.nearby.hovered.is_some();
        self.hovered = match response.hover_pos() {
            Some(at) if !away && self.drag.is_none() && self.adding.is_none() && !self.page.on_walls() => on_object(&open.view, at).map(|(object, _)| object),
            _ => None,
        };
        let spot = self.adding.as_ref().and(response.hover_pos()).and_then(|at| {
            let ray = open.view.ray(to_view(at))?;
            Some(ray.at(open.view.hit_room(&ray)?).map(|value| value.round() as i16))
        });
        let part = |view: &View, at: Option<Pos2>| at.and_then(|at| view.ray(to_view(at))).and_then(|ray| view.part(&ray));
        let shift = ui.input(|input| input.modifiers.shift);
        let mut put = None;
        if let (true, Some(clip)) = (self.pasting, &self.clip) {
            // Outside the room there is no ground: keep the height it had.
            let ray = response.hover_pos().and_then(|at| open.view.ray(to_view(at)));
            let at = ray.and_then(|ray| {
                if let Some(hit) = open.view.hit_room(&ray) {
                    self.ground = ray.at(hit)[2];
                    return Some(ray.at(hit));
                }
                let at = ray.at(ray.height(self.ground)?);
                at.iter().zip(ray.from).all(|(at, from)| (at - from).abs() < FARTHEST).then_some(at)
            });
            put = at.map(|at| at.map(|value| value.round() as i16));
            put = put.map(|place| if self.snap { clip.snapped(&open.view, place) } else { place });
            clip.show(&mut open.view, put);
        } else {
            open.view.show_ghost(self.adding.as_deref().zip(spot), &mut self.models);
        }
        if away {
            // Another level is in front: it is only to look at.
        } else if response.clicked() && self.pasting {
            if let Some(place) = put {
                self.put_piece(place);
                self.pasting = shift;
            }
        } else if response.clicked() {
            match (self.adding.clone(), spot) {
                (None, _) if self.page == Page::Textures => {
                    let faces = part(&open.view, response.interact_pointer_pos()).unwrap_or_default();
                    if let Some(tile) = faces.first().and_then(|&face| open.view.texture_of(face)) {
                        (self.faces, self.texture, self.piece) = (faces, Some(tile), None);
                    }
                }
                (None, _) if self.page == Page::Doors => {
                    let faces = part(&open.view, response.interact_pointer_pos()).unwrap_or_default();
                    if !shift {
                        self.faces.clear();
                    }
                    (self.piece, self.door) = (None, None);
                    self.faces.extend(faces);
                }
                (None, _) if self.page == Page::Geometry => {
                    if let Some(faces) = part(&open.view, response.interact_pointer_pos()) {
                        self.choose(faces, shift);
                    }
                }
                (None, _) => self.selected = self.hovered,
                (Some(_), None) => {}
                (Some(name), Some(spot)) => {
                    self.add(&name, spot, 0);
                    // Shift goes on placing the same one.
                    if !shift {
                        self.adding = None;
                    }
                }
            }
        }
        let Some(open) = &self.open else { return area };
        let pressed = ui.input(|input| input.pointer.press_origin());
        if response.drag_started_by(egui::PointerButton::Primary)
            && !self.pasting
            && !away
            && self.page == Page::Geometry
            && let Some(ray) = pressed.and_then(|at| open.view.ray(to_view(at)))
            && let Some(faces) = open.view.part(&ray)
            && let Some((held, from)) = self.piece_under(&faces)
            && let Some(grip) = open.view.hit_room(&ray).map(|at| ray.at(at))
        {
            self.drag = Some(Drag { held, from, grip, moved: false });
            self.choose(faces, false);
        }
        let Some(open) = &mut self.open else { return area };
        if response.drag_started_by(egui::PointerButton::Primary)
            && self.adding.is_none()
            && !away
            && !self.page.on_walls()
            && let Some((object, grip)) = pressed.and_then(|at| on_object(&open.view, at))
        {
            let from = open.level.facts.objects.objects[object].position;
            self.drag = Some(Drag { held: Held::Object(object), from, grip, moved: false });
            self.selected = Some(object);
        }
        if !response.dragged() {
            self.drag = None;
        }

        match self.drag.take() {
            Some(mut drag) => {
                let ray = response.interact_pointer_pos().and_then(|at| open.view.ray(to_view(at)));
                let target = ray.and_then(|ray| match shift {
                    true => lifted(&drag, &ray),
                    // A piece is a floor itself.
                    false => slid(&drag, &ray, &open.view, self.follow_floor && matches!(drag.held, Held::Object(_))),
                });
                if let Some(target) = target {
                    let before = open.level.revision;
                    let outcome = match drag.held {
                        Held::Object(object) => open.level.place(object, target, drag.moved),
                        Held::Piece(piece) => self.drag_piece(piece, target, drag.moved),
                    };
                    drag.moved |= self.open.as_ref().is_some_and(|open| open.level.revision != before);
                    self.report(outcome, "");
                }
                self.drag = Some(drag);
            }
            // Whatever does not move an object looks around.
            None if response.dragged() => {
                let delta = response.drag_delta();
                open.view.camera.look(delta.x, delta.y);
            }
            None => {}
        }

        self.fly(ui, response.hovered());
        self.draw_marks(ui, area);
        if let Some(place) = self.nearby.hovered.filter(|_| response.double_clicked()) {
            self.go_beside(place, true);
        }
        area
    }

    /// The keys and the wheel move the camera.
    fn fly(&mut self, ui: &Ui, hovered: bool) {
        let Some(open) = &mut self.open else { return };
        let ctx = ui.ctx();
        let (wheel, seconds) = ctx.input(|input| (input.smooth_scroll_delta().y, input.stable_dt));
        if hovered && wheel != 0.0 {
            open.view.fly(wheel / 25.0, 0.0, 0.0, 0.1, false);
        }
        if ctx.egui_wants_keyboard_input() || ctx.input(|input| input.modifiers.command) {
            return;
        }
        let [forward, strafe, rise] = ctx.input(|input| {
            let axis = |more, less| f32::from(u8::from(input.key_down(more))) - f32::from(u8::from(input.key_down(less)));
            [axis(Key::W, Key::S), axis(Key::D, Key::A), axis(Key::E, Key::Q)]
        });
        if [forward, strafe, rise] != [0.0; 3] {
            let fast = ctx.input(|input| input.modifiers.shift);
            open.view.fly(forward, strafe, rise, seconds, fast);
            ctx.request_repaint();
        }
    }

    /// The box and the facing of the chosen object, and the names.
    fn draw_marks(&self, ui: &Ui, area: Rect) {
        let Some(open) = &self.open else { return };
        let painter = ui.painter_at(area);
        let at = |point: [f32; 3]| {
            let [x, y] = open.view.project(point)?;
            Some(area.center() + vec2(x * area.width() / 2.0, -y * area.height() / 2.0))
        };
        let line = |from: [f32; 3], to: [f32; 3], stroke: Stroke| {
            if let (Some(from), Some(to)) = (at(from), at(to)) {
                painter.line_segment([from, to], stroke);
            }
        };
        for (index, place) in self.nearby.places.iter().enumerate() {
            let hovered = self.nearby.hovered == Some(index);
            let color = if hovered { ACCENT } else { Color32::LIGHT_GRAY };
            for [from, to] in place.doors.last().map(|door| super::nearby::rim(&door.faces)).unwrap_or_default() {
                let [from, to] = [from, to].map(|point| point.map(|value| value as f32));
                line(from, to, Stroke::new(if hovered { 2.5 } else { 1.0 }, color));
            }
            if let Some(middle) = open.view.middle_of(index).and_then(&at) {
                let text = painter.layout_no_wrap(place.name.clone(), FontId::proportional(if hovered { 18.0 } else { 14.0 }), color);
                let place = Rect::from_center_size(middle, text.size());
                painter.rect_filled(place.expand(3.0), 3.0, Color32::from_black_alpha(170));
                painter.galley(place.min, text, color);
            }
        }
        if self.page.on_walls() {
            for [a, b, c] in open.view.outline(&self.faces) {
                if let (Some(a), Some(b), Some(c)) = (at(a), at(b), at(c)) {
                    painter.add(egui::Shape::convex_polygon(vec![a, b, c], ACCENT.gamma_multiply(0.15), Stroke::NONE));
                }
                for (from, to) in [(a, b), (b, c), (c, a)] {
                    line(from, to, Stroke::new(2.0, ACCENT));
                }
            }
        }
        if self.page == Page::Doors {
            for (name, faces, chosen) in self.door_marks() {
                let color = if chosen { ACCENT } else { WARM };
                for [a, b, c] in &faces {
                    // The third side is the diagonal of the opening.
                    for (from, to) in [(a, b), (a, c)] {
                        line(*from, *to, Stroke::new(if chosen { 3.0 } else { 1.5 }, color));
                    }
                }
                let corners = faces.as_flattened();
                let count = corners.len().max(1) as f32;
                let middle = std::array::from_fn(|axis| corners.iter().map(|corner| corner[axis]).sum::<f32>() / count);
                if let (Some(place), false) = (at(middle), corners.is_empty()) {
                    painter.text(place, Align2::CENTER_CENTER, name, FontId::proportional(15.0), color);
                }
            }
        }
        for (index, object) in open.level.facts.objects.objects.iter().enumerate() {
            let (chosen, hovered) = (self.selected == Some(index), self.hovered == Some(index));
            let Some(corners) = open.view.corners(index) else { continue };
            if chosen || hovered {
                let stroke = if chosen { Stroke::new(2.0, ACCENT) } else { Stroke::new(1.0, Color32::LIGHT_GRAY) };
                for (from, bit) in (0..8usize).flat_map(|from| [1, 2, 4].map(|bit| (from, bit))) {
                    if from & bit == 0 {
                        line(corners[from], corners[from | bit], stroke);
                    }
                }
            }
            if chosen {
                let base = object.position.map(f32::from);
                let [x, y] = turned([0, -1, 0], object.rotation[2].into()).map(|part| part as f32 / 4096.0 * ARROW);
                let tip = [base[0] + x, base[1] + y, base[2]];
                let wing = |side: f32| [base[0] + x * 0.8 - y * side, base[1] + y * 0.8 + x * side, base[2]];
                for (from, to) in [(base, tip), (wing(0.1), tip), (wing(-0.1), tip)] {
                    line(from, to, Stroke::new(3.0, WARM));
                }
            }
            if chosen || hovered || self.names {
                let top = [(corners[0][0] + corners[7][0]) / 2.0, (corners[0][1] + corners[7][1]) / 2.0, corners[7][2]];
                if let Some(Pos2 { x, y }) = at(top) {
                    let color = if chosen { ACCENT } else { Color32::WHITE };
                    let text = painter.layout_no_wrap(object.name.clone(), FontId::proportional(13.0), color);
                    let place = Rect::from_min_size(pos2(x - text.size().x / 2.0, y - 22.0), text.size());
                    painter.rect_filled(place.expand(3.0), 3.0, Color32::from_black_alpha(170));
                    painter.galley(place.min, text, color);
                }
            }
        }
    }
}

/// Along the ground, as high over the floor as it was when asked.
fn slid(drag: &Drag, ray: &Ray, view: &View, follow_floor: bool) -> Option<[i16; 3]> {
    let point = ray.at(ray.height(drag.grip[2])?);
    let (x, y) = (point[0] - drag.grip[0], point[1] - drag.grip[1]);
    if x.abs().max(y.abs()) > LONGEST_DRAG {
        return None;
    }
    let from = drag.from.map(i32::from);
    let mut to = [from[0] + x.round() as i32, from[1] + y.round() as i32, from[2]];
    if follow_floor
        && let (Some(old), Some(new)) = (view.floor(from), view.floor(to))
    {
        to[2] += new - old;
    }
    Some(to.map(|value| value.clamp(i16::MIN.into(), i16::MAX.into()) as i16))
}

/// Straight up and down: the height where the ray passes the object.
fn lifted(drag: &Drag, ray: &Ray) -> Option<[i16; 3]> {
    let (across, along) = (ray.step[0], ray.step[1]);
    let flat = across * across + along * along;
    let distance = (across * (drag.grip[0] - ray.from[0]) + along * (drag.grip[1] - ray.from[1])) / flat;
    let up = ray.at(distance)[2] - drag.grip[2];
    let [x, y, z] = drag.from;
    // The cast keeps the height inside the field.
    let seen = distance.is_finite() && distance > 0.0 && up.abs() <= LONGEST_DRAG;
    seen.then(|| [x, y, (f32::from(z) + up).round() as i16])
}

#[cfg(test)]
mod tests {
    use super::{Drag, Held, lifted};
    use crate::editor::pick::Ray;

    #[test]
    fn lifting_follows_the_pointer_up() {
        let drag = Drag { held: Held::Object(0), from: [0, 100, 10], grip: [0.0, 100.0, 50.0], moved: false };
        let ray = Ray { from: [0.0, -100.0, 50.0], step: [0.0, 1.0, 0.5] };
        assert_eq!(lifted(&drag, &ray), Some([0, 100, 110]));
        assert_eq!(lifted(&drag, &Ray { step: [0.0, 0.0, 1.0], ..ray }), None, "straight up");
        assert_eq!(lifted(&drag, &Ray { step: [0.0, -1.0, 0.0], ..ray }), None, "behind");
    }
}
