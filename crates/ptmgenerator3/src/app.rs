//! The main window: the capture table, the buttons, and what the capture thread reports.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Key, Modifiers, ViewportCommand};
use egui_extras::{Column, TableBuilder};
use ptmgenerator3_core::capture_session::StepEvent;
use ptmgenerator3_core::capture_table::{
    CSV_NAME, CaptureSlot, read_csv, rebuild_from_directory, record, write_csv,
};
use ptmgenerator3_core::capture_worker::{CaptureWorker, Command, Event, Plan, RunKind, Timing};
use ptmgenerator3_core::i18n::{Language, fill};
use ptmgenerator3_core::logging::log;
use ptmgenerator3_core::preferences::Preferences;
use ptmgenerator3_core::serial::{PortInfo, SerialController, available_ports};
use ptmgenerator3_core::settings::Settings;
use ptmgenerator3_core::{VERSION, build_info, identity, paths};

use crate::dialogs::{self, AboutAnswer, FormAnswer, PreferencesForm};
use crate::fitting::{FitJob, Outcome};
use crate::preview::Preview;

/// How long a message stays in the status bar.
const BRIEF: Duration = Duration::from_secs(2);
const LONG: Duration = Duration::from_secs(8);

pub fn window_title() -> String {
    format!("{} v{VERSION}", identity::APP_NAME)
}

/// The system's file dialogs, replaced by tests. Both get a title and where to start.
pub struct FileDialogs {
    pub pick_folder: Pick,
    pub save_ptm: Pick,
}

pub type Pick = Box<dyn Fn(&str, &Path) -> Option<PathBuf>>;

/// What the window is made from; tests bring their own.
pub struct Parts {
    pub preferences: Preferences,
    pub make_serial: Box<dyn Fn() -> SerialController>,
    pub list_ports: Box<dyn Fn() -> Vec<PortInfo>>,
    pub timing: Timing,
    pub dialogs: FileDialogs,
}

impl Parts {
    pub fn real(preferences: Preferences) -> Self {
        let dialogs = FileDialogs {
            pick_folder: Box::new(|title, start| {
                rfd::FileDialog::new()
                    .set_title(title)
                    .set_directory(start)
                    .pick_folder()
            }),
            save_ptm: Box::new(|title, start| {
                let picked = rfd::FileDialog::new()
                    .set_title(title)
                    .set_directory(start)
                    .add_filter("PTM", &["ptm"])
                    .save_file()?;
                // Not every platform's dialog adds it.
                Some(match picked.extension() {
                    Some(_) => picked,
                    None => picked.with_extension("ptm"),
                })
            }),
        };
        Self {
            preferences,
            make_serial: Box::new(SerialController::default),
            list_ports: Box::new(available_ports),
            timing: Timing::default(),
            dialogs,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Idle,
    /// Asked for, but the serial port is not open yet.
    Starting,
    Running(RunKind),
    Paused(RunKind),
}

enum Dialog {
    Controller { plan: Plan, reason: Option<String> },
    Error(String),
    Preferences(Box<PreferencesForm>),
    About,
    Quit,
}

pub struct App {
    parts: Parts,
    settings: Settings,
    worker: Option<CaptureWorker>,
    run: Run,
    /// How many shots the present run is about.
    planned: usize,
    /// The folder the user chose; watched with everything beneath it until a shot lands.
    monitor_root: PathBuf,
    /// The folder shots are arriving in, discovered from the first one. Tethering software
    /// files them into a dated subfolder that does not exist before the day's first shot.
    capture_directory: Option<PathBuf>,
    slots: Vec<CaptureSlot>,
    selected: BTreeSet<usize>,
    /// Where a selection with Shift starts.
    anchor: usize,
    scroll_to: Option<usize>,
    preview: Preview,
    fit: Option<FitJob>,
    /// The last one is on screen.
    dialogs: Vec<Dialog>,
    status: Option<(String, Instant)>,
    quitting: bool,
    graphics: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, parts: Parts) -> Self {
        let settings = Settings::load(&parts.preferences);
        let graphics = cc
            .wgpu_render_state
            .as_ref()
            .map_or_else(String::new, |state| {
                let info = state.adapter.get_info();
                format!("{} ({:?}, {:?})", info.name, info.backend, info.device_type)
            });
        log(&format!("Graphics: {graphics}"));
        let mut app = Self {
            worker: None,
            settings,
            parts,
            run: Run::Idle,
            planned: 0,
            monitor_root: paths::home(),
            capture_directory: None,
            slots: Vec::new(),
            selected: BTreeSet::new(),
            anchor: 0,
            scroll_to: None,
            preview: Preview::new(&cc.egui_ctx),
            fit: None,
            dialogs: Vec::new(),
            status: None,
            quitting: false,
            graphics,
        };
        app.start_worker(&cc.egui_ctx);
        app
    }

    fn start_worker(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        let serial = (self.parts.make_serial)();
        let wake = move || ctx.request_repaint();
        self.worker = Some(CaptureWorker::spawn(serial, self.parts.timing, wake));
    }

    fn language(&self) -> Language {
        self.settings.language
    }

    fn t(&self, english: &'static str) -> &'static str {
        self.language().text(english)
    }

    fn say(&mut self, message: String, how_long: Duration) {
        self.status = Some((message, Instant::now() + how_long));
    }

    fn report_error(&mut self, message: String) {
        log(&message);
        self.dialogs.push(Dialog::Error(message));
    }

    /// Where this run's files belong.
    fn working_directory(&self) -> &Path {
        self.capture_directory
            .as_deref()
            .unwrap_or(&self.monitor_root)
    }

    fn idle(&self) -> bool {
        self.run == Run::Idle && self.fit.is_none()
    }

    // -- capture ------------------------------------------------------------

    fn send(&self, command: Command) {
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    fn start(&mut self, kind: RunKind) {
        let leds: Vec<usize> = match kind {
            RunKind::All => (0..self.settings.number_of_leds).collect(),
            RunKind::Retake => self.selected.iter().copied().collect(),
            RunKind::Test => Vec::new(),
        };
        let plan = Plan {
            kind,
            leds,
            port: self.settings.serial_port.clone(),
            without_controller: false,
            monitor_root: self.monitor_root.clone(),
            // A new run finds out again where shots land: the dated subfolder changes daily.
            capture_directory: match kind {
                RunKind::All => None,
                RunKind::Retake | RunKind::Test => self.capture_directory.clone(),
            },
            max_retakes: self.settings.retry_count,
            post_shutter_polling: Duration::from_secs_f64(self.settings.post_shutter_polling),
        };
        self.start_plan(plan);
    }

    fn start_plan(&mut self, plan: Plan) {
        self.run = Run::Starting;
        self.planned = plan.leds.len();
        self.say(self.t("Opening the serial port...").to_owned(), LONG);
        self.send(Command::Start(plan));
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::ControllerUnavailable { plan, reason } => {
                self.run = Run::Idle;
                let message = match (&reason, &plan.port) {
                    (Some(_), Some(port)) => {
                        fill(self.t("Could not open {port}"), &[("port", port)])
                    }
                    _ => self.t("No serial port configured").to_owned(),
                };
                self.say(message, LONG);
                self.dialogs.push(Dialog::Controller { plan, reason });
            }
            Event::Started(kind) => {
                self.run = Run::Running(kind);
                self.status = None;
                match kind {
                    // Only now: a run that was refused leaves the table as it was.
                    RunKind::All => {
                        self.clear_table();
                        self.capture_directory = None;
                    }
                    RunKind::Test => {
                        self.say(self.t("Testing the shutter...").to_owned(), LONG * 3)
                    }
                    RunKind::Retake => {}
                }
            }
            Event::Adopted(directory) => {
                let name = directory.display().to_string();
                self.say(
                    fill(
                        self.t("Capturing into {directory}"),
                        &[("directory", &name)],
                    ),
                    LONG,
                );
                self.capture_directory = Some(directory);
            }
            Event::Step { led, event } => {
                let text = match event {
                    StepEvent::Preparing => "LED {led}: firing",
                    StepEvent::Waiting => "LED {led}: waiting for the photograph",
                    StepEvent::Captured => "LED {led}: captured",
                    StepEvent::Retaking => "LED {led}: retaking",
                    StepEvent::GaveUp => "LED {led}: no photograph arrived",
                };
                self.say(fill(self.t(text), &[("led", &(led + 1).to_string())]), LONG);
            }
            Event::Recorded { led, path } => {
                let slot = match &path {
                    Some(path) => CaptureSlot::captured_at(led, path),
                    None => CaptureSlot::missing(led),
                };
                record(&mut self.slots, slot);
                self.scroll_to = Some(led);
                if let Some(path) = path {
                    self.preview.show_file(path);
                }
            }
            Event::Paused => {
                self.pause();
                self.say(self.t("Paused").to_owned(), BRIEF);
            }
            Event::Continued => {
                if let Run::Paused(kind) = self.run {
                    self.run = Run::Running(kind);
                }
                self.say(self.t("Continued").to_owned(), BRIEF);
            }
            Event::ControllerLost(reason) => {
                self.pause();
                let text = self.t(
                    "The controller stopped responding, so the capture is paused.\n\n{reason}\n\nCheck the cable, then press Continue.",
                );
                self.report_error(fill(text, &[("reason", &reason)]));
            }
            Event::Stopped => {
                self.run = Run::Idle;
                self.say(self.t("Stopped").to_owned(), BRIEF);
            }
            Event::Finished => {
                self.run = Run::Idle;
                let count = self.planned.to_string();
                self.say(
                    fill(self.t("All pictures ({count}) taken"), &[("count", &count)]),
                    LONG,
                );
                // Without a single photograph there is nothing to reopen, and the folder may
                // hold the table of a run that did work.
                if self.slots.iter().any(CaptureSlot::captured) {
                    self.save_table();
                }
            }
            Event::TestShot(path) => {
                self.run = Run::Idle;
                let message = match &path {
                    Some(path) => {
                        let name = path.display().to_string();
                        fill(self.t("New image detected: {path}"), &[("path", &name)])
                    }
                    None => self.t("Failed to get image file").to_owned(),
                };
                self.say(message, LONG);
                if let Some(path) = path {
                    self.preview.show_file(path);
                }
            }
        }
    }

    fn pause(&mut self) {
        if let Run::Running(kind) = self.run {
            self.run = Run::Paused(kind);
        }
    }

    // -- capture table ------------------------------------------------------

    fn clear_table(&mut self) {
        self.slots.clear();
        self.selected.clear();
        self.anchor = 0;
        self.preview.clear();
    }

    fn save_table(&mut self) {
        let path = self.working_directory().join(CSV_NAME);
        if let Err(e) = write_csv(&path, &self.slots) {
            self.report_io("Could not write {path}: {reason}", &path, &e);
        }
    }

    fn report_io(&mut self, text: &'static str, path: &Path, e: &std::io::Error) {
        let (path, reason) = (path.display().to_string(), e.to_string());
        self.report_error(fill(self.t(text), &[("path", &path), ("reason", &reason)]));
    }

    fn open_directory(&mut self) {
        let picked = (self.parts.dialogs.pick_folder)(self.t("Open Directory"), &self.monitor_root);
        let Some(directory) = picked else { return };
        self.monitor_root = directory;
        // A previous run's folder is not this run's folder.
        self.capture_directory = None;
        self.clear_table();
        let table = self.monitor_root.join(CSV_NAME);
        let has_table = table.exists();
        let loaded = if has_table {
            read_csv(&table)
        } else {
            rebuild_from_directory(&self.monitor_root)
        };
        match loaded {
            Err(e) => {
                let path = if has_table {
                    table
                } else {
                    self.monitor_root.clone()
                };
                self.report_io("Could not read {path}: {reason}", &path, &e);
            }
            Ok(slots) if has_table || slots.len() == self.settings.number_of_leds => {
                self.slots = slots;
                if !has_table {
                    self.save_table();
                }
                self.select(0, Modifiers::NONE);
            }
            Ok(_) => {
                let text = "Image files not found or not enough images in the directory.";
                self.say(self.t(text).to_owned(), LONG);
            }
        }
    }

    /// A click on a row: alone, with Ctrl or Command to add or remove it, with Shift for all
    /// rows from the last one clicked.
    fn select(&mut self, row: usize, modifiers: Modifiers) {
        let Some(slot) = self.slots.get(row) else {
            return;
        };
        if slot.captured() {
            self.preview.show_file(slot.path());
        }
        if modifiers.shift {
            self.selected = (self.anchor.min(row)..=self.anchor.max(row)).collect();
            return;
        }
        self.anchor = row;
        if !modifiers.command {
            self.selected = BTreeSet::from([row]);
        } else if !self.selected.remove(&row) {
            self.selected.insert(row);
        }
    }

    fn arrow_keys(&mut self, ctx: &egui::Context) {
        if !self.dialogs.is_empty() || self.fit.is_some() || self.slots.is_empty() {
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let step = ctx.input_mut(|i| {
            i32::from(i.consume_key(Modifiers::NONE, Key::ArrowDown))
                - i32::from(i.consume_key(Modifiers::NONE, Key::ArrowUp))
        });
        let row = match step {
            1 if self.selected.is_empty() => 0,
            1 => (self.anchor + 1).min(self.slots.len() - 1),
            -1 => self.anchor.saturating_sub(1),
            _ => return,
        };
        self.select(row, Modifiers::NONE);
        self.scroll_to = Some(row);
    }

    // -- PTM ----------------------------------------------------------------

    fn generate(&mut self, ctx: &egui::Context) {
        if !self.slots.iter().any(CaptureSlot::usable) {
            self.report_error(self.t("No images to process.").to_owned());
            return;
        }
        let start = self.working_directory();
        let picked = (self.parts.dialogs.save_ptm)(self.t("Save PTM file"), start);
        if let Some(destination) = picked {
            let adjustment = self.settings.light_position_adjustment;
            self.fit = Some(FitJob::start(
                ctx,
                self.slots.clone(),
                adjustment,
                destination,
            ));
        }
    }

    fn fit_ended(&mut self, outcome: Outcome, destination: &Path) {
        match outcome {
            Outcome::Saved(lp) => {
                let name = destination.display().to_string();
                log(&format!("Wrote {name} (light positions: {})", lp.display()));
                self.say(fill(self.t("Saved {path}"), &[("path", &name)]), LONG);
            }
            Outcome::Cancelled => self.say(self.t("PTM generation cancelled").to_owned(), LONG),
            Outcome::NoImages => self.report_error(self.t("No images to process.").to_owned()),
            Outcome::Failed(reason) => {
                let text = self.t("The images could not be fitted: {reason}");
                self.report_error(fill(text, &[("reason", &reason)]));
            }
        }
    }

    // -- preferences and about ----------------------------------------------

    fn open_preferences(&mut self) {
        self.dialogs
            .push(Dialog::Preferences(Box::new(PreferencesForm {
                settings: self.settings.clone(),
                ports: (self.parts.list_ports)(),
            })));
    }

    fn save_settings(&mut self) {
        self.settings.store(&mut self.parts.preferences);
        if let Err(e) = self.parts.preferences.save() {
            let text = self.t("The preferences could not be saved: {reason}");
            self.report_error(fill(text, &[("reason", &e.to_string())]));
        }
    }

    fn diagnostics(&self) -> String {
        format!(
            "{} {}\nOS: {} {}\ngraphics: {}\nserial port: {}\npreferences: {}\nlog: {}",
            identity::APP_NAME,
            build_info::summary(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.graphics,
            self.settings.serial_port.as_deref().unwrap_or("none"),
            paths::preferences_path().display(),
            paths::log_path_today().display(),
        )
    }

    // -- the window ---------------------------------------------------------

    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(self.t("File"), |ui| {
                let open = egui::Button::new(self.t("Open Directory"))
                    .shortcut_text(ui.ctx().format_shortcut(&OPEN));
                if ui.add_enabled(self.idle(), open).clicked() {
                    self.open_directory();
                }
                if ui.button(self.t("Quit")).clicked() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
            });
            ui.menu_button(self.t("Edit"), |ui| {
                if ui.button(self.t("Preferences")).clicked() {
                    self.open_preferences();
                }
            });
            ui.menu_button(self.t("Help"), |ui| {
                if ui.button(self.t("About")).clicked() {
                    self.dialogs.push(Dialog::About);
                }
            });
        });
    }

    fn directory_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(self.t("Directory"));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let open = egui::Button::new(self.t("Open Directory"));
                if ui.add_enabled(self.idle(), open).clicked() {
                    self.open_directory();
                }
                // Read only, but it can be selected and copied.
                let mut shown = self.monitor_root.display().to_string();
                ui.add(
                    egui::TextEdit::singleline(&mut shown.as_str()).desired_width(f32::INFINITY),
                )
                .on_hover_text(std::mem::take(&mut shown));
            });
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui) {
        let idle = self.idle();
        ui.columns(6, |columns| {
            let mut button = |column: usize, text: &str, enabled: bool| {
                let ui = &mut columns[column];
                let size = egui::vec2(ui.available_width(), 28.0);
                ui.vertical_centered_justified(|ui| {
                    ui.add_enabled(enabled, egui::Button::new(text).min_size(size))
                })
                .inner
                .clicked()
            };
            if button(0, self.t("Test Shot"), idle) {
                self.start(RunKind::Test);
            }
            if button(1, self.t("Take All Pictures"), idle) {
                self.start(RunKind::All);
            }
            if button(
                2,
                self.t("Retake Picture"),
                idle && !self.selected.is_empty(),
            ) {
                self.start(RunKind::Retake);
            }
            let (text, command, possible) = match self.run {
                Run::Paused(_) => ("Continue", Command::Continue, true),
                Run::Running(kind) => ("Pause", Command::Pause, kind != RunKind::Test),
                Run::Idle | Run::Starting => ("Pause", Command::Pause, false),
            };
            if button(3, self.t(text), possible) {
                self.send(command);
            }
            if button(4, self.t("Stop"), self.run != Run::Idle) {
                self.send(Command::Stop);
            }
            if button(5, self.t("Generate PTM"), idle) {
                self.generate(columns[5].ctx());
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
        let (include, filename) = (self.t("Include"), self.t("Filename"));
        let mut builder = TableBuilder::new(ui)
            .striped(true)
            .sense(egui::Sense::click())
            .auto_shrink(false)
            .column(Column::exact(32.0))
            .column(Column::auto().at_least(56.0))
            .column(Column::remainder().clip(true));
        if let Some(row) = self.scroll_to.take() {
            builder = builder.scroll_to_row(row, None);
        }
        builder
            .header(22.0, |mut header| {
                for title in ["#", include, filename] {
                    header.col(|ui| {
                        ui.strong(title);
                    });
                }
            })
            .body(|body| {
                body.rows(row_height, self.slots.len(), |mut row| {
                    let index = row.index();
                    let slot = &mut self.slots[index];
                    row.set_selected(self.selected.contains(&index));
                    let captured = slot.captured();
                    row.col(|ui| {
                        ui.add(egui::Label::new((index + 1).to_string()).selectable(false));
                    });
                    row.col(|ui| {
                        // There is nothing to include of a shot that never arrived.
                        ui.add_enabled(captured, egui::Checkbox::without_text(&mut slot.include));
                    });
                    row.col(|ui| {
                        ui.add(
                            egui::Label::new(&slot.filename)
                                .selectable(false)
                                .truncate(),
                        );
                    });
                    if row.response().clicked() {
                        clicked = Some(index);
                    }
                });
            });
        if let Some(row) = clicked {
            let modifiers = ui.input(|i| i.modifiers);
            self.select(row, modifiers);
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        if let Some((_, until)) = &self.status {
            if *until <= now {
                self.status = None;
            } else {
                ui.ctx().request_repaint_after(*until - now);
            }
        }
        // A space, so that the bar keeps its height.
        ui.label(self.status.as_ref().map_or(" ", |(text, _)| text));
    }

    fn show_dialog(&mut self, ctx: &egui::Context) {
        let language = self.language();
        if let Some(fit) = &self.fit {
            if dialogs::fitting(ctx, language, fit.progress, fit.is_cancelled()) {
                fit.cancel();
            }
            return;
        }
        let Some(mut dialog) = self.dialogs.pop() else {
            return;
        };
        let answered = match &mut dialog {
            Dialog::Error(text) => dialogs::error(ctx, language, text),
            Dialog::About => match dialogs::about(ctx, language) {
                Some(AboutAnswer::CopyDiagnostics) => {
                    ctx.copy_text(self.diagnostics());
                    false
                }
                answer => answer.is_some(),
            },
            Dialog::Quit => match dialogs::confirm_quit(ctx, language) {
                Some(true) => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                    true
                }
                answer => answer.is_some(),
            },
            Dialog::Controller { plan, reason } => {
                let port = plan.port.as_deref().unwrap_or_default();
                match dialogs::controller_unavailable(ctx, language, port, reason.as_deref()) {
                    Some(true) => {
                        self.start_plan(Plan {
                            without_controller: true,
                            ..plan.clone()
                        });
                        true
                    }
                    answer => answer.is_some(),
                }
            }
            Dialog::Preferences(form) => match form.show(ctx, language) {
                Some(FormAnswer::Accept) => {
                    self.settings = form.settings.clone();
                    self.save_settings();
                    true
                }
                Some(FormAnswer::RefreshPorts) => {
                    form.ports = (self.parts.list_ports)();
                    false
                }
                answer => answer.is_some(),
            },
        };
        if !answered {
            self.dialogs.push(dialog);
        }
    }

    /// Puts a photograph into the table without a capture; for the self-test.
    pub(crate) fn show_sample(&mut self, language: Language, photograph: &Path, rows: usize) {
        self.settings.language = language;
        self.slots = (0..rows)
            .map(|led| CaptureSlot::captured_at(led, photograph))
            .collect();
        self.select(0, Modifiers::NONE);
    }

    pub(crate) fn sample_is_shown(&self) -> bool {
        self.preview.is_ready()
    }
}

const OPEN: egui::KeyboardShortcut = egui::KeyboardShortcut::new(Modifiers::COMMAND, Key::O);

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Some(event) = self.worker.as_ref().and_then(CaptureWorker::try_event) {
            self.handle(event);
        }
        if self.worker.as_ref().is_some_and(CaptureWorker::is_gone) {
            self.start_worker(ctx);
            self.run = Run::Idle;
            let text = "The capture ended with an internal error, see the log.";
            self.report_error(self.t(text).to_owned());
        }
        self.preview.receive(ctx);
        if let Some(outcome) = self.fit.as_mut().and_then(FitJob::receive)
            && let Some(fit) = self.fit.take()
        {
            self.fit_ended(outcome, &fit.destination);
        }

        let (closing, maximized, size) = ctx.input(|i| {
            let viewport = i.viewport();
            (
                viewport.close_requested(),
                viewport.maximized,
                viewport.inner_rect.map(|r| r.size()),
            )
        });
        self.settings.maximized = maximized.unwrap_or(self.settings.maximized);
        if let (false, Some(size)) = (self.settings.maximized, size)
            && size.x >= 1.0
            && size.y >= 1.0
        {
            self.settings.geometry[2..].copy_from_slice(&[size.x, size.y]);
        }
        if closing && self.run != Run::Idle && !self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if !self.dialogs.iter().any(|d| matches!(d, Dialog::Quit)) {
                self.dialogs.push(Dialog::Quit);
            }
        }
        if self.idle() && self.dialogs.is_empty() && ctx.input_mut(|i| i.consume_shortcut(&OPEN)) {
            self.open_directory();
        }
        self.arrow_keys(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("menu").show(ui, |ui| self.menu(ui));
        egui::Panel::top("directory").show(ui, |ui| {
            ui.add_space(4.0);
            self.directory_row(ui);
            ui.add_space(4.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::bottom("buttons").show(ui, |ui| {
            ui.add_space(6.0);
            self.buttons(ui);
            ui.add_space(6.0);
        });
        egui::Panel::left("table")
            .default_size(300.0)
            .min_size(200.0)
            .show(ui, |ui| {
                // Shots can land in a subfolder of the directory above, so where they are
                // really going has its own line.
                if let Some(directory) = &self.capture_directory {
                    ui.label(directory.display().to_string());
                }
                self.table(ui);
            });
        egui::CentralPanel::default().show(ui, |ui| self.preview.ui(ui, self.language()));
        self.show_dialog(ui.ctx());
    }

    fn on_exit(&mut self) {
        // Turns the LEDs off and waits for it.
        self.worker = None;
        self.fit = None;
        self.save_settings();
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
