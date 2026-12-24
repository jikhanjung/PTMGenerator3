//! PTMGenerator3: automated Polynomial Texture Mapping capture.
//!
//! `PTMGenerator3 [--version | --self-test DIR]`
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use ptmgenerator3_app::app::{App, Parts, window_title};
use ptmgenerator3_app::self_test::SelfTest;
use ptmgenerator3_app::start;
use ptmgenerator3_core::identity::APP_NAME;
use ptmgenerator3_core::logging::log;
use ptmgenerator3_core::preferences::Preferences;
use ptmgenerator3_core::settings::Settings;
use ptmgenerator3_core::{VERSION, build_info, logging, paths, self_test};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("{APP_NAME} {VERSION}");
            ExitCode::SUCCESS
        }
        Some("--self-test") => {
            println!("{APP_NAME} {} self-test", build_info::summary());
            let directory = PathBuf::from(args.get(1).map_or(".", String::as_str));
            if !self_test::run() {
                return ExitCode::FAILURE;
            }
            run(Some(directory))
        }
        Some(other) => {
            eprintln!("Unknown argument {other}. Usage: {APP_NAME} [--version | --self-test DIR]");
            ExitCode::from(2)
        }
        None => run(None),
    }
}

/// Opens the window. With a directory, tests it instead of handing it to the user.
fn run(test_directory: Option<PathBuf>) -> ExitCode {
    let testing = test_directory.is_some();
    if !testing {
        logging::init();
    }
    install_panic_hook(!testing);
    log(&format!("{APP_NAME} {}", build_info::summary()));

    // A test neither reads the user's preferences nor leaves any behind.
    let preferences = if testing {
        Preferences::default()
    } else {
        Preferences::open()
    };
    let settings = Settings::load(&preferences);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(window_title())
        .with_app_id(APP_NAME)
        .with_min_inner_size([800.0, 480.0]);
    if settings.remember_geometry && !testing {
        // Not the position: the screen it was on may be gone, and the window with it.
        let [_, _, width, height] = settings.geometry;
        viewport = viewport
            .with_inner_size([width, height])
            .with_maximized(settings.maximized);
    } else {
        viewport = viewport.with_inner_size([1400.0, 800.0]);
    }
    match eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/PTMGenerator3.png")) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => log(&format!("The icon cannot be read: {e}")),
    }
    // Taken when a window opens.
    let preferences = RefCell::new(Some(preferences));
    let opened = || preferences.borrow().is_none();
    let result = start::run(opened, |wgpu_options| {
        let options = eframe::NativeOptions {
            viewport: viewport.clone(),
            renderer: eframe::Renderer::Wgpu,
            wgpu_options,
            ..Default::default()
        };
        eframe::run_native(
            APP_NAME,
            options,
            Box::new(|cc| {
                let preferences = preferences.take().ok_or("the window was open before")?;
                let app = App::new(cc, Parts::real(preferences));
                Ok(match &test_directory {
                    Some(directory) => Box::new(SelfTest::new(app, directory.clone())?),
                    None => Box::new(app) as Box<dyn eframe::App>,
                })
            }),
        )
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log(&format!("The window could not be opened: {e}"));
            if !testing {
                show_error(&format!(
                    "The window could not be opened. A newer graphics driver may help.\n\n{e}"
                ));
            }
            ExitCode::FAILURE
        }
    }
}

/// The global error hook (desktop/code-quality.md §3): a panic anywhere reaches the log, and
/// one that takes the window with it says so, instead of the window silently disappearing.
fn install_panic_hook(show: bool) {
    let default = std::panic::take_hook();
    let main_thread = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        log(&format!(
            "{APP_NAME} {} crashed: {info}\n{backtrace}",
            build_info::summary()
        ));
        default(info);
        if show && std::thread::current().id() == main_thread {
            show_error(&format!("{APP_NAME} has to close: {info}"));
        }
    }));
}

fn show_error(message: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(APP_NAME)
        .set_description(format!(
            "{message}\n\nLog: {}",
            paths::log_path_today().display()
        ))
        .show();
}
