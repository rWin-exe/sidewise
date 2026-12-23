#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Sidewise: compares and merges files and folders side by side.
mod app;
mod args;
mod command;
#[cfg(target_os = "linux")]
mod desktop;
mod disk;
mod files;
mod folders;
mod icons;
mod note;
mod outside;
mod paths;
mod picker;
#[cfg(any(test, debug_assertions))]
mod robot;
mod session;
mod settings;
mod shot;
#[cfg(test)]
mod testing;
mod text;
mod theme;
mod view;
mod when;
mod widgets;

use eframe::egui::{Ui, ViewportBuilder};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

/// The window while it runs.
struct Running {
    app: app::App,
    shot: Option<shot::Shot>,
    /// What the program ends with.
    code: Arc<AtomicI32>,
    #[cfg(debug_assertions)]
    robot: robot::Robot,
}

impl eframe::App for Running {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.app.frame(ui);
        let ctx = ui.ctx();
        self.code.store(self.app.code, Ordering::Relaxed);
        if let Some(s) = &mut self.shot {
            #[cfg(debug_assertions)]
            if s.settled() && !self.robot.done() {
                return ctx.request_repaint();
            }
            s.frame(ctx);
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

/// A program with a window has no console of its own on Windows. For what is
/// printed it borrows the one it was started from, if there is one.
#[cfg(windows)]
fn borrow_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // Safety: takes a plain number, and failing has no consequences.
    unsafe { AttachConsole(PARENT) };
}

/// Chooses how the window is drawn. A picture doesn't wait for the screen.
#[cfg(not(windows))]
fn draw_with(options: &mut eframe::NativeOptions, picture: bool) {
    options.glow_options.vsync = !picture;
}

#[cfg(windows)]
fn draw_with(options: &mut eframe::NativeOptions, picture: bool) {
    use eframe::egui_wgpu::WgpuSetup;
    if picture {
        options.wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    if let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        // Texts are no reason to wake up the strong graphics card of a laptop.
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
}

/// Ends the program before there is a window.
fn give_up(why: &str, code: i32) -> ! {
    eprintln!("{why}");
    std::process::exit(code)
}

fn main() {
    #[cfg(windows)]
    borrow_console();
    let args = match args::read(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => give_up(&e, 2),
    };
    if let Some(t) = args.say {
        print!("{t}");
        return;
    }
    let taking = args.shot.is_some();
    let kept = settings::Kept::open(!taking);
    let place = kept.settings().place;
    let mut app = app::App::new(kept);
    // The other program waits for an answer, so nothing must keep it from one.
    if let (Some([mine, base, theirs]), Some(result)) = (&args.merge, &args.result) {
        app.merge_tool([mine, base, theirs], result).unwrap_or_else(|e| give_up(&e, 2));
    } else if let Some(three) = args.example {
        app.example(three);
    } else {
        app.open(&args.paths);
    }
    app.name_sides(&args.titles);
    std::thread::spawn(|| disk::remove_old_pages(&std::env::temp_dir()));
    let mut view = ViewportBuilder::default()
        .with_title("Sidewise")
        .with_app_id("sidewise")
        .with_icon(icons::window_icon())
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([760.0, 460.0]);
    if let Some(p) = place.filter(|_| !taking) {
        view = view.with_inner_size(p.size.map(|s| s.clamp(460.0, 8000.0))).with_maximized(p.full);
    }
    #[cfg(debug_assertions)]
    if let Some((w, h)) =
        std::env::var("SIDEWISE_SIZE").ok().and_then(|s| Some((s.split_once('x')?.0.parse().ok()?, s.split_once('x')?.1.parse().ok()?)))
    {
        view = view.with_inner_size([w, h]);
    }
    if taking {
        view = view.with_active(false);
        if cfg!(windows) {
            view = view.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut options = eframe::NativeOptions { viewport: view, ..Default::default() };
    draw_with(&mut options, taking);
    #[cfg(target_os = "macos")]
    if taking {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::EventLoopBuilderExtMacOS;
            b.with_activate_ignoring_other_apps(false);
        }));
    }
    #[cfg(target_os = "linux")]
    match desktop::choose() {
        desktop::System::X11 => {
            options.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::x11::EventLoopBuilderExtX11;
                b.with_x11();
            }));
        }
        desktop::System::Wayland => outside::DROPS.store(false, Ordering::Relaxed),
        desktop::System::Only => {}
    }
    let code = Arc::new(AtomicI32::new(0));
    let told = code.clone();
    let run = eframe::run_native(
        "Sidewise",
        options,
        Box::new(move |cc| {
            theme::begin(&cc.egui_ctx);
            #[cfg(target_os = "linux")]
            if taking {
                use winit::raw_window_handle::HasWindowHandle;
                let _ = cc.window_handle().ok().and_then(|w| desktop::stay_behind(w.as_raw()));
            }
            #[cfg(debug_assertions)]
            let mut robot = robot::Robot::default();
            #[cfg(debug_assertions)]
            robot.plan(&std::env::var("SIDEWISE_ROBOT").unwrap_or_default());
            Ok(Box::new(Running {
                app,
                shot: args.shot.map(shot::Shot::new),
                code: told,
                #[cfg(debug_assertions)]
                robot,
            }))
        }),
    );
    if let Err(e) = run {
        give_up(&format!("The window can't be opened: {e}"), 3);
    }
    std::process::exit(code.load(Ordering::Relaxed));
}
