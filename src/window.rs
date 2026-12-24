//! Opens the window. Should the graphics card stop working, another window goes on
//! with the same comparisons.
use crate::app::App;
#[cfg(not(any(windows, target_os = "macos")))]
use crate::desktop;
#[cfg(debug_assertions)]
use crate::robot::Robot;
use crate::shot::Shot;
use crate::{icons, theme};
use eframe::egui::{Ui, ViewportBuilder, ViewportCommand};
use eframe::{CreationContext, NativeOptions};
#[cfg(not(any(windows, target_os = "macos")))]
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// A window. What it shows belongs to somebody else and outlives it.
struct Window<'a> {
    app: &'a mut App,
    shot: Option<&'a mut Shot>,
    #[cfg(windows)]
    card: Option<Card>,
    /// The graphics card stopped, so this window is of no use any more.
    lost: &'a mut bool,
    #[cfg(debug_assertions)]
    robot: &'a mut Robot,
}

impl eframe::App for Window<'_> {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        *self.lost |= !self.works();
        if *self.lost {
            // It isn't the person who closes it, so nobody is asked about unsaved changes.
            return ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
        self.app.frame(ui);
        if let Some(s) = &mut self.shot {
            #[cfg(debug_assertions)]
            if s.settled() && !self.robot.done() {
                return ui.ctx().request_repaint();
            }
            s.frame(ui.ctx());
        }
    }

    /// In test builds the robot can use the window: for pictures of dialogs.
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, _: &eframe::egui::Context, input: &mut eframe::egui::RawInput) {
        if self.shot.as_ref().is_some_and(|s| s.settled()) {
            self.robot.play(input);
        }
    }

    #[cfg(not(windows))]
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app.end();
    }

    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.app.end();
    }
}

impl Window<'_> {
    fn begin(&mut self, cc: &CreationContext) {
        theme::begin(&cc.egui_ctx);
        #[cfg(windows)]
        {
            self.card = Card::new(cc);
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        if self.shot.is_some() {
            use winit::raw_window_handle::HasWindowHandle;
            let _ = cc.window_handle().ok().and_then(|w| desktop::stay_behind(w.as_raw()));
        }
    }

    /// Whether something can still be drawn. Only Windows tells.
    fn works(&mut self) -> bool {
        #[cfg(debug_assertions)]
        if std::mem::take(&mut self.robot.lose) {
            #[cfg(windows)]
            self.card.iter().for_each(|c| c.state.device.destroy());
            #[cfg(not(windows))]
            return false;
        }
        #[cfg(windows)]
        return self.card.as_ref().is_none_or(|c| c.works());
        #[cfg(not(windows))]
        true
    }
}

/// The graphics card. It stops when its driver is updated or hangs, for example. If
/// nobody notices before the next frame is drawn, the library ends the program, and
/// with it everything that isn't saved.
#[cfg(windows)]
struct Card {
    state: eframe::egui_wgpu::RenderState,
    probe: wgpu::Buffer,
}

#[cfg(windows)]
impl Card {
    fn new(cc: &CreationContext) -> Option<Card> {
        let state = cc.wgpu_render_state.clone()?;
        // One wrong frame is no reason to end the program either.
        state.device.on_uncaptured_error(std::sync::Arc::new(|e| eprintln!("{e}")));
        let usage = wgpu::BufferUsages::COPY_DST;
        let probe =
            state.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: PROBE.get(), usage, mapped_at_creation: false });
        Some(Card { state, probe })
    }

    /// Asks for memory in the way every frame does.
    fn works(&self) -> bool {
        self.state.queue.write_buffer_with(&self.probe, 0, PROBE).is_some()
    }
}

#[cfg(windows)]
const PROBE: wgpu::BufferSize = wgpu::BufferSize::new(wgpu::COPY_BUFFER_ALIGNMENT).unwrap();

/// How often another window is tried. A new driver may need some seconds.
const TRIES: u32 = 6;

/// Shows the window until the person closes it, or until the picture is taken.
pub fn run(app: &mut App, mut shot: Option<Shot>) -> Result<(), String> {
    #[cfg(debug_assertions)]
    let mut robot = Robot::default();
    #[cfg(debug_assertions)]
    robot.plan(&std::env::var("SIDEWISE_ROBOT").unwrap_or_default());
    let (mut opened, mut failed) = (false, 0);
    loop {
        let (begun, mut lost) = (Instant::now(), false);
        let options = options(app, shot.is_some());
        let mut window = Window {
            app: &mut *app,
            shot: shot.as_mut(),
            #[cfg(windows)]
            card: None,
            lost: &mut lost,
            #[cfg(debug_assertions)]
            robot: &mut robot,
        };
        let end = eframe::run_native(
            "Sidewise",
            options,
            Box::new(|cc| {
                window.begin(cc);
                Ok(Box::new(window))
            }),
        );
        let why = match end {
            Ok(()) if !lost => return Ok(()),
            Ok(()) => "The graphics card stopped.".into(),
            Err(e) => e.to_string(),
        };
        opened |= lost;
        failed = if begun.elapsed() > Duration::from_secs(20) { 0 } else { failed + 1 };
        if !opened || failed > TRIES {
            return Err(why);
        }
        eprintln!("The window is opened again: {why}");
        std::thread::sleep(Duration::from_millis(500) * failed);
        app.move_over();
        if let Some(s) = &mut shot {
            s.begin_again();
        }
    }
}

fn options(app: &App, picture: bool) -> NativeOptions {
    let mut view = ViewportBuilder::default()
        .with_title("Sidewise")
        .with_app_id("sidewise")
        .with_icon(icons::window_icon())
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([760.0, 460.0]);
    if let Some(p) = app.place().filter(|_| !picture) {
        view = view.with_inner_size(p.size.map(|s| s.clamp(460.0, 8000.0))).with_maximized(p.full);
    }
    #[cfg(debug_assertions)]
    if let Some((w, h)) =
        std::env::var("SIDEWISE_SIZE").ok().and_then(|s| Some((s.split_once('x')?.0.parse().ok()?, s.split_once('x')?.1.parse().ok()?)))
    {
        view = view.with_inner_size([w, h]);
    }
    if picture {
        view = view.with_active(false);
        if cfg!(windows) {
            view = view.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = NativeOptions { viewport: view, ..Default::default() };
    draw_with(&mut options, picture);
    #[cfg(target_os = "macos")]
    if picture {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    match desktop::choose() {
        desktop::System::X11 => {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                b.with_x11();
            }));
        }
        desktop::System::Wayland => crate::outside::DROPS.store(false, Ordering::Relaxed),
        desktop::System::Only => {}
    }
    options
}

/// Chooses how the window is drawn. A picture doesn't wait for the screen.
#[cfg(not(windows))]
fn draw_with(options: &mut NativeOptions, picture: bool) {
    options.glow_options.vsync = !picture;
}

#[cfg(windows)]
fn draw_with(options: &mut NativeOptions, picture: bool) {
    use eframe::egui_wgpu::WgpuSetup;
    if picture {
        options.wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // Texts are no reason to wake up the strong graphics card of a laptop.
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
}
