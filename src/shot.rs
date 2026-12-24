//! `--screenshot`: draws as usual for a while, saves a picture and ends.
use eframe::egui::{ColorImage, Context, ScreenshotCallback, ViewportCommand};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub struct Shot {
    file: PathBuf,
    frames: u32,
    begun: Instant,
    /// When the picture was last asked for.
    asked: Option<Instant>,
}

/// Frames drawn before the picture, so that everything has settled.
const FRAMES: u32 = 120;
/// Fewer are enough after this time: a window that nobody can see is only drawn
/// now and then by some systems.
const SLOW: Duration = Duration::from_secs(8);
const FEW: u32 = 20;
/// After this time a request must have got lost.
const AGAIN: Duration = Duration::from_secs(4);
/// When to give up.
const LONGEST: Duration = Duration::from_secs(40);

impl Shot {
    pub fn new(file: PathBuf) -> Shot {
        Shot { file, frames: 0, begun: Instant::now(), asked: None }
    }

    /// Whether the first frames are over.
    #[cfg(debug_assertions)]
    pub fn settled(&self) -> bool {
        self.frames > FEW
    }

    /// Another window has to settle first.
    pub fn begin_again(&mut self) {
        (self.frames, self.begun, self.asked) = (0, Instant::now(), None);
    }

    /// Called after each frame; ends the program once the picture is there.
    pub fn frame(&mut self, ctx: &Context) {
        self.frames += 1;
        ctx.request_repaint();
        // One frame later than `settled`, so that the robot gets its turn first.
        let ready = self.frames >= FRAMES || (self.frames > FEW + 1 && self.begun.elapsed() > SLOW);
        if ready && self.asked.is_none_or(|t| t.elapsed() > AGAIN) {
            self.asked = Some(Instant::now());
            let file = self.file.clone();
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |image| {
                let done = write_png(&file, &image);
                if let Err(e) = &done {
                    eprintln!("Can't write {}: {e}", file.display());
                }
                std::process::exit(done.is_err() as i32);
            })));
        }
        if self.begun.elapsed() > LONGEST {
            eprintln!("No picture arrived, although the window was drawn {} times.", self.frames);
            std::process::exit(1);
        }
    }
}

fn write_png(file: &Path, img: &ColorImage) -> Result<(), String> {
    if let Some(d) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let f = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let [width, height] = img.resolution();
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), width as u32, height as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b(), 255]).collect();
    let mut w = e.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&bytes).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}
