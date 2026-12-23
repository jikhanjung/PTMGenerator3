//! `--self-test DIR`: opens the real window with a sample, saves what was drawn to DIR and
//! exits with 0 only if everything was there. CI runs it on the packaged program.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use eframe::egui;
use image::{Rgb, RgbImage};
use ptmgenerator3_core::i18n::{KOREAN, Language};

use crate::app::App;

/// Frames to let the window settle once the photograph is there.
const SETTLE: u32 = 10;

pub struct SelfTest {
    app: App,
    directory: PathBuf,
    frames: u32,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

impl SelfTest {
    pub fn new(mut app: App, directory: PathBuf) -> std::io::Result<Self> {
        // A window that never gets a frame would otherwise wait for ever.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(90));
            finish(Err("no result after 90 s".to_owned()));
        });
        std::fs::create_dir_all(&directory)?;
        let photograph = directory.join("sample.jpg");
        let sample = RgbImage::from_fn(1200, 800, |x, y| {
            Rgb([(x * 255 / 1200) as u8, (y * 255 / 800) as u8, 160])
        });
        sample.save(&photograph).map_err(std::io::Error::other)?;
        app.show_sample(Language::Korean, &photograph, 50);
        Ok(Self {
            app,
            directory,
            frames: 0,
            shot: Arc::default(),
        })
    }
}

impl eframe::App for SelfTest {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.logic(ctx, frame);
        ctx.request_repaint();
        if self.app.sample_is_shown() {
            self.frames += 1;
        }
        if self.frames == SETTLE {
            let shot = self.shot.clone();
            ctx.request_screenshot(move |image| {
                *shot.lock().unwrap_or_else(PoisonError::into_inner) = Some(image);
            });
        }
        let image = self
            .shot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(image) = image {
            finish(
                save(&self.directory.join("window.png"), &image)
                    .and_then(|()| check(&image))
                    .and_then(|()| check_korean(ctx)),
            );
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui, frame);
    }
}

fn finish(result: Result<(), String>) -> ! {
    match result {
        Ok(()) => {
            println!("self-test PASSED");
            std::process::exit(0)
        }
        Err(why) => {
            println!("self-test FAILED: {why}");
            std::process::exit(1)
        }
    }
}

fn save(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let (width, height) = (image.width() as u32, image.height() as u32);
    let pixel = |x, y| {
        let p = image.pixels()[y as usize * image.width() + x as usize];
        Rgb([p.r(), p.g(), p.b()])
    };
    RgbImage::from_fn(width, height, pixel)
        .save(path)
        .map_err(|e| e.to_string())
}

/// The sample photograph is all colours; the rest of the window has few.
fn check(image: &egui::ColorImage) -> Result<(), String> {
    let (width, height) = (image.width(), image.height());
    let middle = (height / 3..height * 2 / 3)
        .flat_map(|y| (width / 2..width * 3 / 4).map(move |x| image.pixels()[y * width + x]));
    let colours = middle.collect::<HashSet<_>>().len();
    println!("  window: {width}x{height}, {colours} colours where the photograph is");
    if colours < 1000 {
        return Err("the photograph was not drawn".to_owned());
    }
    Ok(())
}

/// The Korean font comes from the system.
fn check_korean(ctx: &egui::Context) -> Result<(), String> {
    let hangul: String = KOREAN
        .iter()
        .flat_map(|(_, korean)| korean.chars())
        .filter(|c| ('가'..='힣').contains(c))
        .collect();
    let font = egui::FontId::proportional(14.0);
    if !ctx.fonts_mut(|fonts| fonts.has_glyphs(&font, &hangul)) {
        return Err("there is no font for Korean".to_owned());
    }
    println!(
        "  Korean: {} characters have glyphs",
        hangul.chars().count()
    );
    Ok(())
}
