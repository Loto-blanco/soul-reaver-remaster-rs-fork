//! What the voices of the scenes say, written over the picture
//! (`docs/notes/live-scenes.md`). Presentation only.

use std::path::Path;

use egui::{Align, Color32, FontData, FontDefinitions, FontFamily, FontId, Rect, pos2, vec2};

use crate::engine::backend_wgpu::{Overlay, WgpuBackend};
use crate::engine::cutscene::{self, Cue};

/// A line that is being spoken.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spoken {
    cues: Vec<Cue>,
    start: u64,
    end: u64,
}

impl Spoken {
    /// The text of a voice file that starts at `tick`: the game keeps
    /// `TRACKS/<language>/<name>.OGG` and `TEXT/<language>/<name>.TXT`. The text
    /// is in the chosen language, whatever the voice speaks. `None` without one.
    pub fn of(voice: &Path, tick: u64) -> Option<Self> {
        let root = voice.parent()?.parent()?.parent()?;
        let text = root.join("TEXT").join(cutscene::language()).join(voice.with_extension("TXT").file_name()?);
        let cues = cutscene::parse_cues(&String::from_utf8_lossy(&std::fs::read(text).ok()?));
        let length = cutscene::ogg_duration_ms(&std::fs::read(voice).ok()?)?;
        Some(Self { cues, start: tick, end: tick + cutscene::tick_at_ms(length) })
    }

    /// What is written at `tick`; nothing once the line is over.
    pub fn at(&self, tick: u64) -> &str {
        if tick < self.start || tick >= self.end {
            return "";
        }
        let now = (tick - self.start) * 1000 / 60;
        self.cues.iter().take_while(|cue| cue.start_ms <= now).last().map_or("", |cue| &cue.text)
    }
}

/// Writes text at the bottom of a window.
pub struct Subtitles {
    ctx: egui::Context,
    painter: egui_wgpu::Renderer,
}

impl Subtitles {
    pub fn new(backend: &WgpuBackend) -> Self {
        let ctx = egui::Context::default();
        if let Some(fonts) = fonts(cutscene::language()) {
            ctx.set_fonts(fonts);
        }
        let painter = egui_wgpu::Renderer::new(backend.device(), backend.format(), egui_wgpu::RendererOptions::default());
        Self { ctx, painter }
    }

    /// Lay `text` out for a window of `width` by `height` pixels, and an advice
    /// with how far in it is.
    pub fn write<'a>(&'a mut self, backend: &WgpuBackend, text: &str, advice: Option<(String, f32)>, [width, height]: [u32; 2]) -> Layer<'a> {
        let size = vec2(width as f32, height as f32);
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)), ..Default::default() };
        // The quotes of the files are kept escaped for the text output.
        let text = text.replace("\\\"", "\"");
        let output = self.ctx.run_ui(input, |ui| {
            if let Some((advice, risen)) = &advice {
                write_advice(ui.painter(), size, advice, *risen);
            }
            let letters = (size.y / 22.0).max(12.0);
            let mut job = egui::text::LayoutJob::simple(text.clone(), FontId::proportional(letters), Color32::PLACEHOLDER, size.x * 0.8);
            job.halign = Align::Center;
            let painter = ui.painter().with_clip_rect(Rect::EVERYTHING);
            let lines = painter.layout_job(job);
            let at = pos2(size.x / 2.0, size.y * 0.94 - lines.size().y);
            let edge = (letters / 14.0).max(1.0);
            for aside in [vec2(-edge, 0.0), vec2(edge, 0.0), vec2(0.0, -edge), vec2(0.0, edge), vec2(edge, edge)] {
                painter.galley(at + aside, lines.clone(), Color32::BLACK);
            }
            painter.galley(at, lines, Color32::from_rgb(236, 232, 220));
        });
        Layer::of(&mut self.painter, &self.ctx, backend, output, [width, height])
    }
}

/// An advice slides in from under the picture to five sixths of its height, on
/// a dark strip with pointed ends. The original places it on a screen of 512 by
/// 240 points.
fn write_advice(painter: &egui::Painter, size: egui::Vec2, text: &str, risen: f32) {
    let painter = painter.with_clip_rect(Rect::EVERYTHING);
    let point = size.y / 240.0;
    let font = FontId::proportional((point * 11.0).max(12.0));
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, Color32::from_gray(236), size.x * 0.8);
    job.halign = Align::Center;
    let letters = painter.layout_job(job);
    let middle = pos2(size.x / 2.0, (252.0 - 52.0 * risen + 6.0) * point);
    let half = vec2(letters.size().x / 2.0 + 10.0 * point, letters.size().y / 2.0 + point);
    let tip = half.x + 7.0 * point;
    let strip = [(-tip, 0.0), (-half.x, -half.y), (half.x, -half.y), (tip, 0.0), (half.x, half.y), (-half.x, half.y)];
    let strip = strip.map(|(x, y)| middle + vec2(x, y)).to_vec();
    painter.add(egui::Shape::convex_polygon(strip, Color32::from_black_alpha(190), egui::Stroke::NONE));
    painter.galley(middle - vec2(0.0, letters.size().y / 2.0), letters, Color32::PLACEHOLDER);
}

/// The letters of Chinese and Japanese come from the system's fonts: the usual
/// ones do not have them.
fn fonts(language: &str) -> Option<FontDefinitions> {
    let file = match language {
        "CN" => "msyh.ttc",
        "JA" => "msgothic.ttc",
        _ => return None,
    };
    let folder = std::env::var_os("WINDIR")?;
    let data = std::fs::read(Path::new(&folder).join("Fonts").join(file)).ok()?;
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(file.to_string(), FontData::from_owned(data).into());
    fonts.families.entry(FontFamily::Proportional).or_default().push(file.to_string());
    Some(fonts)
}

/// Shapes of `egui`, ready to be drawn over a picture.
pub struct Layer<'a> {
    pub painter: &'a mut egui_wgpu::Renderer,
    pub jobs: Vec<egui::ClippedPrimitive>,
    pub screen: egui_wgpu::ScreenDescriptor,
}

impl<'a> Layer<'a> {
    /// Ready what `ctx` drew for a window of `size` pixels.
    pub fn of(painter: &'a mut egui_wgpu::Renderer, ctx: &egui::Context, backend: &WgpuBackend, output: egui::FullOutput, size: [u32; 2]) -> Self {
        for (id, images) in &output.textures_delta.set {
            for image in images {
                painter.update_texture(backend.device(), backend.queue(), *id, image);
            }
        }
        for id in &output.textures_delta.free {
            painter.free_texture(id);
        }
        let scale = output.pixels_per_point;
        let jobs = ctx.tessellate(output.shapes, scale);
        Self { painter, jobs, screen: egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: scale } }
    }
}

impl Overlay for Layer<'_> {
    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        self.painter.update_buffers(device, queue, encoder, &self.jobs, &self.screen);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("text and panels"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            multiview_mask: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        self.painter.render(&mut pass.forget_lifetime(), &self.jobs, &self.screen);
    }
}

#[cfg(test)]
mod tests {
    use super::Spoken;
    use crate::engine::cutscene::parse_cues;

    #[test]
    fn each_part_of_a_line_shows_until_the_next_one_or_the_end() {
        let cues = parse_cues("[0:00:000] One.\n[0:01:500] Two\nand three.\n[0:03:000]\n[0:04:000] Last.");
        let spoken = Spoken { cues, start: 600, end: 900 };
        let at = [599, 600, 689, 690, 779, 780, 840, 899, 900].map(|tick| spoken.at(tick));
        assert_eq!(at, ["", "One.", "One.", "Two and three.", "Two and three.", "", "Last.", "Last.", ""]);
    }

    #[test]
    fn a_voice_without_a_text_is_not_written() {
        assert_eq!(Spoken::of(std::path::Path::new("nowhere/TRACKS/EN/RAZORC01.OGG"), 0), None);
    }
}
