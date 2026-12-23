//! Shows a photograph. Decoding a full-size one takes long enough to notice, so it happens on
//! its own thread; only the latest request counts.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use eframe::egui;
use image::RgbImage;
use ptmgenerator3_core::i18n::{Language, fill};
use ptmgenerator3_core::images::load_preview;

/// Every graphics card can hold a texture this large.
const MAX_SIDE: u32 = 2048;
/// A photograph may be found while the camera software is still writing it.
const ATTEMPTS: u32 = 10;
const RETRY_AFTER: Duration = Duration::from_millis(300);

enum Shown {
    Nothing,
    Loading,
    Picture(egui::TextureHandle),
    Failed(String),
}

pub struct Preview {
    requests: Sender<PathBuf>,
    results: Receiver<(PathBuf, Result<RgbImage, String>)>,
    wanted: Option<PathBuf>,
    shown: Shown,
}

impl Preview {
    pub fn new(ctx: &egui::Context) -> Self {
        let (requests, inbox) = mpsc::channel::<PathBuf>();
        let (outbox, results) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut next = inbox.recv().ok();
            while let Some(mut path) = next.take() {
                let mut attempt = 1;
                loop {
                    if let Some(newer) = inbox.try_iter().last() {
                        (path, attempt) = (newer, 1);
                    }
                    let result = load_preview(&path, MAX_SIDE);
                    if result.is_ok() || attempt == ATTEMPTS {
                        if outbox.send((path, result)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        break;
                    }
                    attempt += 1;
                    match inbox.recv_timeout(RETRY_AFTER) {
                        Ok(newer) => (path, attempt) = (newer, 1),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                next = inbox.recv().ok();
            }
        });
        Self {
            requests,
            results,
            wanted: None,
            shown: Shown::Nothing,
        }
    }

    pub fn show_file(&mut self, path: PathBuf) {
        if self.wanted.as_ref() == Some(&path) && !matches!(self.shown, Shown::Failed(_)) {
            return;
        }
        // The picture before it stays until this one is ready.
        if !matches!(self.shown, Shown::Picture(_)) {
            self.shown = Shown::Loading;
        }
        if self.requests.send(path.clone()).is_err() {
            self.shown = Shown::Failed("the preview thread is gone".to_owned());
        }
        self.wanted = Some(path);
    }

    pub fn clear(&mut self) {
        self.wanted = None;
        self.shown = Shown::Nothing;
    }

    pub fn is_empty(&self) -> bool {
        matches!(self.shown, Shown::Nothing)
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.shown, Shown::Picture(_))
    }

    pub fn receive(&mut self, ctx: &egui::Context) {
        for (path, result) in self.results.try_iter() {
            if self.wanted.as_ref() != Some(&path) {
                continue;
            }
            self.shown = match result {
                Ok(image) => {
                    let size = [image.width() as usize, image.height() as usize];
                    let image = egui::ColorImage::from_rgb(size, image.as_raw());
                    let options = egui::TextureOptions::LINEAR;
                    Shown::Picture(ctx.load_texture("photograph", image, options))
                }
                Err(reason) => Shown::Failed(reason),
            };
        }
    }

    pub fn ui(&self, ui: &mut egui::Ui, language: Language) {
        if let Some(name) = self.wanted.as_ref().and_then(|path| path.file_name()) {
            let name = egui::RichText::new(name.to_string_lossy()).weak();
            egui::Panel::bottom("caption")
                .frame(egui::Frame::new().inner_margin(egui::Margin {
                    top: 12,
                    ..Default::default()
                }))
                .show_separator_line(false)
                .show(ui, |ui| ui.vertical_centered(|ui| ui.label(name)));
        }
        ui.centered_and_justified(|ui| match &self.shown {
            Shown::Nothing => {}
            Shown::Loading => {
                ui.spinner();
            }
            Shown::Picture(texture) => {
                ui.add(
                    egui::Image::new(texture)
                        .shrink_to_fit()
                        .alt_text("photograph"),
                );
            }
            Shown::Failed(reason) => {
                let text = language.text("The photograph could not be shown: {reason}");
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    fill(text, &[("reason", reason)]),
                );
            }
        });
    }
}
