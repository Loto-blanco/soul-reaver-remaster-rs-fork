//! What the voices of the scenes say, written over the picture
//! (`docs/notes/live-scenes.md`). Presentation only.

use std::path::Path;

use egui::{FontData, FontDefinitions, FontFamily};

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

/// The letters of Chinese and Japanese come from the system's fonts: the usual
/// ones do not have them.
pub fn fonts(language: &str) -> Option<FontDefinitions> {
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
