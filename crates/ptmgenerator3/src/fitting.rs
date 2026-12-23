//! The fit on its own thread, so the window stays alive and can cancel it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::JoinHandle;

use eframe::egui;
use ptmgenerator3_core::capture_table::CaptureSlot;
use ptmgenerator3_core::fit::FitError;
use ptmgenerator3_core::generate::{GenerateError, generate};
use ptmgenerator3_core::lights::light_vectors;

enum Message {
    Progress(usize, usize),
    Done(Result<PathBuf, GenerateError>),
}

pub struct FitJob {
    messages: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub destination: PathBuf,
    /// Photographs read, and how many there are.
    pub progress: (usize, usize),
}

pub enum Outcome {
    /// Where the .lp file went.
    Saved(PathBuf),
    Cancelled,
    NoImages,
    Failed(String),
}

impl FitJob {
    pub fn start(
        ctx: &egui::Context,
        slots: Vec<CaptureSlot>,
        adjustment: i32,
        destination: PathBuf,
    ) -> Self {
        let (outbox, messages) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let total = slots.iter().filter(|s| s.usable()).count();
        let (ctx, cancelled, target) = (ctx.clone(), cancel.clone(), destination.clone());
        let thread = std::thread::spawn(move || {
            let result = generate(&slots, &light_vectors(adjustment), &target, |done, of| {
                let _ = outbox.send(Message::Progress(done, of));
                ctx.request_repaint();
                !cancelled.load(Ordering::Relaxed)
            });
            let _ = outbox.send(Message::Done(result));
            ctx.request_repaint();
        });
        Self {
            messages,
            cancel,
            thread: Some(thread),
            destination,
            progress: (0, total),
        }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The outcome, once there is one.
    pub fn receive(&mut self) -> Option<Outcome> {
        loop {
            return match self.messages.try_recv() {
                Ok(Message::Progress(done, of)) => {
                    self.progress = (done, of);
                    continue;
                }
                Ok(Message::Done(Ok(lp))) => Some(Outcome::Saved(lp)),
                Ok(Message::Done(Err(GenerateError::Fit(FitError::Cancelled)))) => {
                    Some(Outcome::Cancelled)
                }
                Ok(Message::Done(Err(GenerateError::NoImages))) => Some(Outcome::NoImages),
                Ok(Message::Done(Err(e))) => Some(Outcome::Failed(e.to_string())),
                Err(TryRecvError::Empty) => None,
                // The thread panicked; the log has the details.
                Err(TryRecvError::Disconnected) => {
                    Some(Outcome::Failed("internal error, see the log".to_owned()))
                }
            };
        }
    }
}

impl Drop for FitJob {
    /// Waits, so that quitting does not leave a half-written file behind.
    fn drop(&mut self) {
        self.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
