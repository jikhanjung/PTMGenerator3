//! The dialogs. They only say what the user chose; `app` acts on it.

use eframe::egui::{self, Id, Modal, RichText};
use ptmgenerator3_core::i18n::{Language, fill};
use ptmgenerator3_core::lights::LED_COUNT;
use ptmgenerator3_core::serial::PortInfo;
use ptmgenerator3_core::settings::{MAX_ADJUSTMENT, MAX_POLLING_SECONDS, MAX_RETRIES, Settings};
use ptmgenerator3_core::{build_info, identity};

use crate::theme;

/// Shows a modal dialog. `content` returns the answer once there is one; Escape and a click
/// beside the dialog give `dismissed`.
fn modal<T>(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    dismissed: Option<T>,
    content: impl FnOnce(&mut egui::Ui) -> Option<T>,
) -> Option<T> {
    let frame = egui::Frame::window(&ctx.global_style()).inner_margin(24);
    let response = Modal::new(Id::unique(id)).frame(frame).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.heading(title);
        ui.add_space(10.0);
        content(ui)
    });
    let closed = dismissed.is_some() && response.should_close();
    response.inner.or(if closed { dismissed } else { None })
}

/// The buttons of a dialog, at its lower right; the first one added is the rightmost.
fn buttons<T>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> T) -> T {
    ui.add_space(18.0);
    let size = egui::vec2(ui.available_width(), 34.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, content).inner
}

/// Two buttons; true for the first. The second is the safe one and has the keyboard.
fn proceed_or_cancel(ui: &mut egui::Ui, proceed: &str, cancel: &str) -> Option<bool> {
    buttons(ui, |ui| {
        let cancel = theme::button(ui, cancel, true);
        let proceed = theme::button(ui, proceed, true).clicked();
        if ui.memory(|m| m.focused().is_none()) {
            cancel.request_focus();
        }
        match (proceed, cancel.clicked()) {
            (true, _) => Some(true),
            (_, true) => Some(false),
            _ => None,
        }
    })
}

/// Whether to run without the controller. Nothing would be photographed, so no is the default.
pub fn controller_unavailable(
    ctx: &egui::Context,
    language: Language,
    port: &str,
    reason: Option<&str>,
) -> Option<bool> {
    let t = |text| language.text(text);
    let (title, text) = match reason {
        Some(reason) => (
            t("Serial port unavailable"),
            fill(
                t(
                    "{port} could not be opened, so the LEDs and the camera shutter cannot be triggered. Nothing will be photographed.\n\n{reason}\n\nCheck the controller is connected and not in use by another program, or choose a different port in Edit › Preferences.",
                ),
                &[("port", port), ("reason", reason)],
            ),
        ),
        None => (
            t("No serial port"),
            t(
                "No serial port is configured, so the LEDs and the camera shutter cannot be triggered. Nothing will be photographed.\n\nChoose the controller's port in Edit › Preferences, or continue anyway to try out the interface without hardware.",
            )
            .to_owned(),
        ),
    };
    modal(ctx, "controller", title, Some(false), |ui| {
        ui.label(text);
        proceed_or_cancel(ui, t("Continue anyway"), t("Cancel"))
    })
}

pub fn confirm_quit(ctx: &egui::Context, language: Language) -> Option<bool> {
    let t = |text| language.text(text);
    modal(ctx, "quit", identity::APP_NAME, Some(false), |ui| {
        ui.label(t("A capture is running. Stop it and quit?"));
        proceed_or_cancel(ui, t("Stop and quit"), t("Cancel"))
    })
}

/// True once it has been read.
pub fn error(ctx: &egui::Context, language: Language, text: &str) -> bool {
    modal(ctx, "error", language.text("Error"), Some(()), |ui| {
        ui.label(text);
        let ok = buttons(ui, |ui| {
            theme::primary_button(ui, language.text("OK"), true)
        });
        ok.clicked().then_some(())
    })
    .is_some()
}

/// The progress of the fit; true if the user cancels it. Only the button does.
pub fn fitting(
    ctx: &egui::Context,
    language: Language,
    (done, of): (usize, usize),
    cancelled: bool,
) -> bool {
    let t = |text| language.text(text);
    modal(ctx, "fitting", t("Fitting the PTM..."), None, |ui| {
        let text = t("Fitting the PTM: image {done} of {count}");
        ui.label(fill(
            text,
            &[("done", &done.to_string()), ("count", &of.to_string())],
        ));
        ui.add_space(4.0);
        let progress = egui::ProgressBar::new(done as f32 / of.max(1) as f32);
        ui.add(progress.fill(theme::LAMP).desired_height(8.0));
        let cancel = buttons(ui, |ui| theme::button(ui, t("Cancel"), !cancelled));
        cancel.clicked().then_some(())
    })
    .is_some()
}

pub enum AboutAnswer {
    Close,
    CopyDiagnostics,
}

pub fn about(ctx: &egui::Context, language: Language) -> Option<AboutAnswer> {
    let t = |text| language.text(text);
    modal(
        ctx,
        "about",
        identity::APP_NAME,
        Some(AboutAnswer::Close),
        |ui| {
            ui.label(identity::TAGLINE);
            ui.label(RichText::new(build_info::summary()).weak());
            ui.add_space(10.0);
            ui.label(identity::VENDOR);
            ui.label(identity::COPYRIGHT);
            let licence = t("Distributed under the terms of the {licence} License.");
            ui.label(fill(licence, &[("licence", identity::LICENSE)]));
            ui.hyperlink(identity::HOMEPAGE);
            buttons(ui, |ui| {
                let ok = theme::primary_button(ui, t("OK"), true).clicked();
                if theme::button(ui, t("Copy diagnostics"), true).clicked() {
                    return Some(AboutAnswer::CopyDiagnostics);
                }
                ok.then_some(AboutAnswer::Close)
            })
        },
    )
}

/// The preferences being edited. Nothing changes until OK.
pub struct PreferencesForm {
    pub settings: Settings,
    pub ports: Vec<PortInfo>,
}

pub enum FormAnswer {
    Accept,
    Cancel,
    RefreshPorts,
}

impl PreferencesForm {
    fn port_label(&self, name: &str) -> String {
        match self.ports.iter().find(|p| p.name == name) {
            Some(port) if !port.description.is_empty() => {
                format!("{} - {}", port.name, port.description)
            }
            _ => name.to_owned(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, language: Language) -> Option<FormAnswer> {
        let t = |text| language.text(text);
        modal(
            ctx,
            "preferences",
            t("Preferences"),
            Some(FormAnswer::Cancel),
            |ui| {
                let mut answer = None;
                egui::Grid::new("form")
                    .num_columns(2)
                    .spacing([24.0, 12.0])
                    .show(ui, |ui| {
                        ui.label(t("Language"));
                        let chosen = &mut self.settings.language;
                        egui::ComboBox::from_id_salt("language")
                            .selected_text(chosen.name())
                            .show_ui(ui, |ui| {
                                for language in Language::ALL {
                                    ui.selectable_value(chosen, language, language.name());
                                }
                            });
                        ui.end_row();

                        ui.label(t("Serial Port"));
                        ui.horizontal(|ui| {
                            self.port_combo(ui, t("None"));
                            if ui.button(t("Refresh")).clicked() {
                                answer = Some(FormAnswer::RefreshPorts);
                            }
                        });
                        ui.end_row();

                        let mut number = |label: &'static str, field: egui::DragValue<'_>| {
                            let label = ui.label(t(label));
                            ui.add(field).labelled_by(label.id);
                            ui.end_row();
                        };
                        let s = &mut self.settings;
                        number(
                            "Number of LEDs",
                            egui::DragValue::new(&mut s.number_of_leds).range(1..=LED_COUNT),
                        );
                        number(
                            "Retry Count",
                            egui::DragValue::new(&mut s.retry_count).range(0..=MAX_RETRIES),
                        );
                        number(
                            "Post Shutter Polling",
                            egui::DragValue::new(&mut s.post_shutter_polling)
                                .range(0.0..=MAX_POLLING_SECONDS)
                                .speed(0.05)
                                .max_decimals(2)
                                .suffix(" s"),
                        );
                        number(
                            "Light Position Adjustment",
                            egui::DragValue::new(&mut s.light_position_adjustment)
                                .range(-MAX_ADJUSTMENT..=MAX_ADJUSTMENT)
                                .suffix("°"),
                        );
                    });
                buttons(ui, |ui| {
                    if theme::primary_button(ui, t("OK"), true).clicked() {
                        answer = Some(FormAnswer::Accept);
                    }
                    if theme::button(ui, t("Cancel"), true).clicked() {
                        answer = Some(FormAnswer::Cancel);
                    }
                });
                answer
            },
        )
    }

    /// The port chosen before stays on offer while its board is unplugged: PTMGenerator2
    /// forgot it when the dialog was closed with OK.
    fn port_combo(&mut self, ui: &mut egui::Ui, none: &str) {
        let current = self.settings.serial_port.clone();
        let mut names: Vec<String> = self.ports.iter().map(|p| p.name.clone()).collect();
        if let Some(name) = &current
            && !names.contains(name)
        {
            names.push(name.clone());
        }
        let shown = current
            .as_deref()
            .map_or(none.to_owned(), |name| self.port_label(name));
        egui::ComboBox::from_id_salt("port")
            .width(200.0)
            .truncate()
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.settings.serial_port, None, none);
                for name in names {
                    let label = self.port_label(&name);
                    ui.selectable_value(&mut self.settings.serial_port, Some(name), label);
                }
            });
    }
}
