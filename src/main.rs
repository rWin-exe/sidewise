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
mod picker;
#[cfg(any(test, debug_assertions))]
mod robot;
mod session;
mod settings;
mod shot;
mod text;
mod theme;
mod when;
mod widgets;

use eframe::egui::{Context, ViewportBuilder};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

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
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.app.frame(ctx);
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
    fn raw_input_hook(&mut self, _: &Context, input: &mut eframe::egui::RawInput) {
        if self.shot.as_ref().is_some_and(|s| s.settled()) {
            self.robot.play(input);
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.app.st.save_place();
    }
}

fn main() {
    let args = match args::read(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    if let Some(t) = args.say {
        print!("{t}");
        return;
    }
    let taking = args.shot.is_some();
    let mut st = settings::Settings::load();
    st.keep = !taking;
    let mut view = ViewportBuilder::default()
        .with_title("Sidewise")
        .with_app_id("sidewise")
        .with_icon(icons::window_icon())
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([760.0, 460.0]);
    if let Some(p) = st.place.filter(|_| !taking) {
        view = view.with_inner_size(p.size.map(|s| s.clamp(460.0, 8000.0))).with_maximized(p.full);
    }
    #[cfg(debug_assertions)]
    if let Some((w, h)) = std::env::var("SIDEWISE_SIZE").ok().and_then(|s| Some((s.split_once('x')?.0.parse().ok()?, s.split_once('x')?.1.parse().ok()?))) {
        view = view.with_inner_size([w, h]);
    }
    if taking {
        view = view.with_active(false);
        if cfg!(windows) {
            view = view.with_window_level(eframe::egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport: view, vsync: !taking, ..Default::default() };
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
        desktop::System::Wayland => widgets::DROPS.store(false, Ordering::Relaxed),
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
            let mut app = app::App::new(st);
            if let (Some([mine, base, theirs]), Some(result)) = (&args.merge, &args.result) {
                app.merge_tool([mine, base, theirs], result)?;
            } else if let Some(three) = args.example {
                app.example(three);
            } else {
                app.open(&args.paths);
            }
            app.name_sides(&args.titles);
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
        eprintln!("The window can't be opened: {e}");
        std::process::exit(3);
    }
    std::process::exit(code.load(Ordering::Relaxed));
}
