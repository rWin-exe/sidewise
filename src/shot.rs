//! `--screenshot`: draws as usual for a while, saves a picture and ends.
use eframe::egui::{ColorImage, Context, Event, ViewportCommand};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct Shot {
    file: PathBuf,
    frames: u32,
    begun: Instant,
}

/// Frames drawn before the picture, so that everything has settled.
const FRAMES: u32 = 120;

impl Shot {
    pub fn new(file: PathBuf) -> Shot {
        Shot { file, frames: 0, begun: Instant::now() }
    }

    /// Whether the first frames are over.
    #[cfg(debug_assertions)]
    pub fn settled(&self) -> bool {
        self.frames > 20
    }

    /// Called after each frame; ends the program once the picture is there.
    pub fn frame(&mut self, ctx: &Context) {
        self.frames += 1;
        ctx.request_repaint();
        // Ask again now and then, in case the first request got lost.
        if self.frames >= FRAMES && self.frames.is_multiple_of(60) {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot);
        }
        let image =
            ctx.input(|i| i.events.iter().find_map(|e| if let Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        if let Some(image) = image {
            let done = write_png(&self.file, &image);
            if let Err(e) = &done {
                eprintln!("Can't write {}: {e}", self.file.display());
            }
            std::process::exit(done.is_err() as i32);
        }
        if self.begun.elapsed() > Duration::from_secs(40) {
            eprintln!("No picture arrived.");
            std::process::exit(1);
        }
    }
}

fn write_png(file: &Path, img: &ColorImage) -> Result<(), String> {
    if let Some(d) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), img.size[0] as u32, img.size[1] as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b(), 255]).collect();
    let mut w = e.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&bytes).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}
