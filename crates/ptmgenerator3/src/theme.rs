//! The look of the window: colours, type and the few widgets egui has no variant for.
//!
//! Dark on purpose, whatever the system prefers: the capture happens next to this screen, and
//! its light must not end up in the photographs. The greys have no tint, so that they do not
//! change how the colours of a photograph look. Amber means light, and the one action that is
//! next; blue means selected.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response,
    RichText, Stroke, TextStyle, Theme, Ui, vec2,
};

/// Around the photograph.
pub const STAGE: Color32 = Color32::from_gray(24);
pub const PANEL: Color32 = Color32::from_gray(36);
pub const CONTROL: Color32 = Color32::from_gray(56);
const CONTROL_HOVER: Color32 = Color32::from_gray(70);
pub const LINE: Color32 = Color32::from_gray(52);
pub const TEXT: Color32 = Color32::from_gray(228);
/// 6.5:1 on a panel.
pub const QUIET: Color32 = Color32::from_gray(165);
/// A lamp that is lit.
pub const LAMP: Color32 = Color32::from_rgb(0xF5, 0xBC, 0x4E);
const LAMP_HOVER: Color32 = Color32::from_rgb(0xFF, 0xCF, 0x73);
const ON_LAMP: Color32 = Color32::from_rgb(0x2B, 0x1E, 0x05);
pub const SELECTED: Color32 = Color32::from_rgb(0x6C, 0xB2, 0xF0);
const SELECTED_ROW: Color32 = Color32::from_rgb(0x2B, 0x4A, 0x66);
/// A photograph that never came, and errors.
pub const MISSING: Color32 = Color32::from_rgb(0xFF, 0x7D, 0x6E);

const BUTTON_HEIGHT: f32 = 34.0;

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        let body = |size| FontId::proportional(size);
        style.text_styles = [
            (TextStyle::Small, body(12.0)),
            (TextStyle::Body, body(14.0)),
            (TextStyle::Button, body(14.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
            (TextStyle::Heading, FontId::new(19.0, semibold())),
        ]
        .into();
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(12.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.icon_width = 17.0;
        style.spacing.menu_margin = Margin::same(6);

        let v = &mut style.visuals;
        v.panel_fill = PANEL;
        v.window_fill = Color32::from_gray(44);
        v.window_stroke = Stroke::new(1.0, Color32::from_gray(66));
        v.window_corner_radius = CornerRadius::same(12);
        v.window_shadow = egui::Shadow {
            offset: [0, 8],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        v.menu_corner_radius = CornerRadius::same(8);
        v.extreme_bg_color = STAGE;
        v.faint_bg_color = Color32::from_gray(41);
        v.selection.bg_fill = SELECTED_ROW;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = SELECTED;
        v.error_fg_color = MISSING;
        v.weak_text_color = Some(QUIET);
        let states = [
            (&mut v.widgets.noninteractive, PANEL, LINE, TEXT),
            (&mut v.widgets.inactive, CONTROL, CONTROL, TEXT),
            (
                &mut v.widgets.hovered,
                CONTROL_HOVER,
                CONTROL_HOVER,
                Color32::WHITE,
            ),
            // Also what has the keyboard, so it needs an outline that shows.
            (
                &mut v.widgets.active,
                CONTROL_HOVER,
                SELECTED,
                Color32::WHITE,
            ),
            (&mut v.widgets.open, CONTROL, CONTROL_HOVER, Color32::WHITE),
        ];
        for (widget, fill, outline, text) in states {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0, outline);
            widget.fg_stroke = Stroke::new(1.0, text);
            widget.corner_radius = CornerRadius::same(6);
            widget.expansion = 0.0;
        }
        v.widgets.active.bg_stroke.width = 2.0;
    });
}

/// Pretendard has Korean and Latin made for each other, and comes along so that the window
/// looks the same on every computer. egui's own fonts follow, for symbols it lacks.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let regular = include_bytes!("../../../assets/fonts/Pretendard-Regular.ttf");
    let bold = include_bytes!("../../../assets/fonts/Pretendard-SemiBold.ttf");
    let others = fonts.families[&FontFamily::Proportional].clone();
    for (name, data, family) in [
        ("Pretendard", regular.as_slice(), FontFamily::Proportional),
        ("Pretendard SemiBold", bold.as_slice(), semibold()),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(data)));
        let mut names = vec![name.to_owned()];
        names.extend(others.iter().cloned());
        fonts.families.insert(family, names);
    }
    fonts
}

/// The action that comes next. One at a time.
pub fn primary_button(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for (widget, fill) in [
            (&mut widgets.inactive, LAMP),
            (&mut widgets.hovered, LAMP_HOVER),
            (&mut widgets.active, LAMP_HOVER),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_stroke.color = fill;
            widget.fg_stroke.color = ON_LAMP;
        }
        widgets.active.bg_stroke.color = Color32::WHITE;
        button(ui, RichText::new(text).family(semibold()), enabled)
    })
    .inner
}

pub fn button(ui: &mut Ui, text: impl Into<RichText>, enabled: bool) -> Response {
    let button = egui::Button::new(text.into()).min_size(vec2(88.0, BUTTON_HEIGHT));
    ui.add_enabled(enabled, button)
}
