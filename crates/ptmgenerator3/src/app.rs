//! The main window: the capture table, the buttons, and what the capture thread reports.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Key, Modifiers, RichText, ViewportCommand};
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
use crate::dome::{self, Lamp};
use crate::fitting::{FitJob, Outcome};
use crate::preview::Preview;
use crate::theme;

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
    /// The lamp that is on.
    firing: Option<usize>,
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
        theme::install(&cc.egui_ctx);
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
            firing: None,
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
        self.firing = match &event {
            Event::Step {
                led,
                event: StepEvent::Preparing | StepEvent::Waiting | StepEvent::Retaking,
            } => Some(*led),
            _ => None,
        };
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
        let picked = (self.parts.dialogs.pick_folder)(self.t("Open Folder"), &self.monitor_root);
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

    /// The menus, and the folder all of this is about.
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(self.t("File"), |ui| {
                let open = egui::Button::new(self.t("Open Folder"))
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
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                // Menus have flat, narrow buttons; this is an ordinary one.
                ui.set_style(ui.ctx().global_style());
                let open = egui::Button::new(self.t("Open Folder"));
                if ui.add_enabled(self.idle(), open).clicked() {
                    self.open_directory();
                }
                // Once shots land in a subfolder, that is the one that matters.
                let path = self.working_directory().display().to_string();
                ui.add(egui::Label::new(path).truncate().halign(Align::RIGHT));
            });
        });
    }

    /// What can be done now. Only that: a button that cannot apply is not there.
    fn actions(&mut self, ui: &mut egui::Ui) {
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            match self.run {
                Run::Idle => {
                    let idle = self.idle();
                    let photographed = self.slots.iter().any(CaptureSlot::usable);
                    // Without a port, choosing one comes first.
                    let ready = self.settings.serial_port.is_some();
                    let ptm = self.t("Generate PTM");
                    let generate = match photographed {
                        true => theme::primary_button(ui, ptm, idle),
                        false => theme::button(ui, ptm, false),
                    };
                    if generate.clicked() {
                        self.generate(ui.ctx());
                    }
                    let all = self.t("Take All Pictures");
                    let take_all = match ready && !photographed {
                        true => theme::primary_button(ui, all, idle),
                        false => theme::button(ui, all, idle),
                    };
                    if take_all.clicked() {
                        self.start(RunKind::All);
                    }
                    let selected = !self.selected.is_empty();
                    if selected && theme::button(ui, self.t("Retake Picture"), idle).clicked() {
                        self.start(RunKind::Retake);
                    }
                    if theme::button(ui, self.t("Test Shot"), idle).clicked() {
                        self.start(RunKind::Test);
                    }
                }
                Run::Paused(_) => {
                    if theme::primary_button(ui, self.t("Continue"), true).clicked() {
                        self.send(Command::Continue);
                    }
                    self.stop_button(ui);
                }
                Run::Running(kind) => {
                    if kind != RunKind::Test && theme::button(ui, self.t("Pause"), true).clicked() {
                        self.send(Command::Pause);
                    }
                    self.stop_button(ui);
                }
                Run::Starting => self.stop_button(ui),
            }
            // What is left of the bar tells what is happening.
            ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                self.status(ui)
            });
        });
    }

    fn stop_button(&self, ui: &mut egui::Ui) {
        if theme::button(ui, self.t("Stop"), true).clicked() {
            self.send(Command::Stop);
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        if let Some((_, until)) = &self.status {
            if *until <= now {
                self.status = None;
            } else {
                ui.ctx().request_repaint_after(*until - now);
            }
        }
        if let Some((text, _)) = &self.status {
            ui.add(egui::Label::new(text).truncate());
        }
    }

    fn lamps(&self) -> Vec<Lamp> {
        let mut lamps = vec![Lamp::Waiting; self.settings.number_of_leds];
        for slot in &self.slots {
            if let Some(lamp) = lamps.get_mut(slot.led_index) {
                *lamp = match (slot.captured(), slot.include) {
                    (false, _) => Lamp::Missing,
                    (true, false) => Lamp::LeftOut,
                    (true, true) => Lamp::Captured,
                };
            }
        }
        if let Some(lamp) = self.firing.and_then(|led| lamps.get_mut(led)) {
            *lamp = Lamp::Firing;
        }
        lamps
    }

    fn dome(&mut self, ui: &mut egui::Ui) {
        // Leaves room for the table in a low window.
        let side = ui.available_width().min(ui.available_height() * 0.5);
        let lamps = self.lamps();
        let row_of = |led| self.slots.iter().position(|s| s.led_index == led);
        let chosen = |led| row_of(led).is_some_and(|row| self.selected.contains(&row));
        let turn = self.settings.light_position_adjustment;
        let (response, pointed) = ui
            .vertical_centered(|ui| dome::show(ui, self.t("Dome"), side, turn, &lamps, chosen))
            .inner;
        let clicked = pointed.filter(|_| response.clicked()).and_then(row_of);
        if let Some(row) = clicked {
            self.select(row, ui.input(|i| i.modifiers));
            self.scroll_to = Some(row);
        }
        let taken = self
            .slots
            .iter()
            .filter(|s| s.captured())
            .count()
            .to_string();
        let of = lamps.len().to_string();
        let text = fill(
            self.t("{count} of {total} photographed"),
            &[("count", &taken), ("total", &of)],
        );
        ui.vertical_centered(|ui| ui.label(RichText::new(text).family(theme::semibold())));
    }

    fn table(&mut self, ui: &mut egui::Ui) {
        let mut clicked = None;
        let no_photograph = self.t("No photograph");
        let mut builder = TableBuilder::new(ui)
            .cell_layout(egui::Layout::left_to_right(Align::Center))
            .sense(egui::Sense::click())
            .auto_shrink(false)
            // The table gives way in a low window, not the buttons below it.
            .min_scrolled_height(0.0)
            .column(Column::exact(30.0))
            .column(Column::exact(28.0))
            .column(Column::remainder().clip(true));
        if let Some(row) = self.scroll_to.take() {
            builder = builder.scroll_to_row(row, None);
        }
        let include = self.t("Use this photograph");
        builder.body(|body| {
            body.rows(28.0, self.slots.len(), |mut row| {
                let index = row.index();
                let slot = &mut self.slots[index];
                row.set_selected(self.selected.contains(&index));
                let captured = slot.captured();
                row.col(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let number = RichText::new((slot.led_index + 1).to_string()).weak();
                        ui.add(egui::Label::new(number).selectable(false));
                    });
                });
                row.col(|ui| {
                    // There is nothing to use of a shot that never arrived.
                    ui.add_enabled(captured, egui::Checkbox::without_text(&mut slot.include))
                        .on_hover_text(include);
                });
                row.col(|ui| {
                    let text = match (captured, slot.include) {
                        (true, true) => RichText::new(&slot.filename),
                        (true, false) => RichText::new(&slot.filename).weak(),
                        (false, _) => RichText::new(no_photograph).color(theme::MISSING),
                    };
                    ui.add(egui::Label::new(text).selectable(false).truncate());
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

    /// Instead of a photograph, while there is none: what to do first.
    fn first_steps(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() / 2.0 - 60.0).max(0.0));
            ui.set_max_width(440.0);
            if self.settings.serial_port.is_none() {
                ui.heading(self.t("Connect the dome"));
                ui.label(self.t("Choose the port its controller is plugged into."));
                ui.add_space(8.0);
                if theme::primary_button(ui, self.t("Choose the port"), true).clicked() {
                    self.open_preferences();
                }
            } else {
                ui.heading(self.t("Ready to photograph"));
                ui.label(
                    self.t(
                        "Open the folder your camera software saves to, then take all pictures.",
                    ),
                );
            }
        });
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
        let bar = |vertical| {
            egui::Frame::new()
                .fill(theme::PANEL)
                .inner_margin(egui::Margin::symmetric(14, vertical))
        };
        egui::Panel::top("top")
            .frame(bar(6))
            .show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("actions")
            .frame(bar(12))
            .show(ui, |ui| {
                // The height of the buttons, which come and go.
                ui.allocate_ui(egui::vec2(ui.available_width(), 34.0), |ui| {
                    self.actions(ui)
                });
            });
        egui::Panel::left("shots")
            .frame(bar(14))
            .default_size(300.0)
            .min_size(220.0)
            .show(ui, |ui| {
                self.dome(ui);
                ui.add_space(8.0);
                self.table(ui);
            });
        let stage = egui::Frame::new().fill(theme::STAGE).inner_margin(20);
        egui::CentralPanel::default().frame(stage).show(ui, |ui| {
            if self.preview.is_empty() {
                self.first_steps(ui);
            } else {
                self.preview.ui(ui, self.language());
            }
        });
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
