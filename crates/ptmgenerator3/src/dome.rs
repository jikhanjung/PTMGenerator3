//! The dome from above: every lamp where it is, showing what became of its photograph.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Response, Sense, Stroke, Ui, vec2};
use ptmgenerator3_core::lights::light_vectors;

use crate::theme::{self, LAMP, LINE, MISSING, QUIET, SELECTED};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lamp {
    /// Not photographed yet.
    Waiting,
    /// On right now.
    Firing,
    Captured,
    /// Photographed, but not to be used.
    LeftOut,
    Missing,
}

/// Where each lamp is on a disc of radius 1: straight above the specimen is the centre, the
/// horizon the rim. The angle is what grows evenly outwards, so the lowest lamps do not crowd.
pub fn positions(adjustment: i32) -> Vec<egui::Vec2> {
    let place = |[x, y, z]: [f64; 3]| {
        let flat = x.hypot(y).max(1e-9);
        let r = z.clamp(-1.0, 1.0).acos() / std::f64::consts::FRAC_PI_2;
        // The screen's y goes down.
        vec2((x / flat * r) as f32, (-y / flat * r) as f32)
    };
    light_vectors(adjustment).into_iter().map(place).collect()
}

/// Draws `lamps` in LED order; the response is over all of it, the number is the lamp the
/// pointer is on.
pub fn show(
    ui: &mut Ui,
    name: &str,
    side: f32,
    adjustment: i32,
    lamps: &[Lamp],
    selected: impl Fn(usize) -> bool,
) -> (Response, Option<usize>) {
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, name));
    let centre = rect.center();
    let size = side / 2.0 / 15.0;
    let radius = side / 2.0 - size * 1.6;
    let painter = ui.painter_at(rect);
    painter.circle(
        centre,
        side / 2.0 - 1.0,
        theme::STAGE,
        Stroke::new(1.0, LINE),
    );

    let places: Vec<Pos2> = positions(adjustment)
        .into_iter()
        .take(lamps.len())
        .map(|p| centre + p * radius)
        .collect();
    let pointed = response.hover_pos().and_then(|pointer| {
        let nearest = (0..places.len()).min_by(|&a, &b| {
            places[a]
                .distance(pointer)
                .total_cmp(&places[b].distance(pointer))
        })?;
        (places[nearest].distance(pointer) <= size * 1.6).then_some(nearest)
    });

    for (led, (&at, &lamp)) in places.iter().zip(lamps).enumerate() {
        match lamp {
            Lamp::Waiting => {
                painter.circle_stroke(at, size * 0.8, Stroke::new(1.2, Color32::from_gray(105)));
            }
            Lamp::Captured => {
                painter.circle_filled(at, size, LAMP);
            }
            Lamp::LeftOut => {
                painter.circle_filled(at, size * 0.8, Color32::from_gray(80));
            }
            Lamp::Missing => {
                let arm = size * 0.65;
                let stroke = Stroke::new(2.0, MISSING);
                painter.line_segment([at - vec2(arm, arm), at + vec2(arm, arm)], stroke);
                painter.line_segment([at - vec2(arm, -arm), at + vec2(arm, -arm)], stroke);
            }
            Lamp::Firing => {
                for (spread, strength) in [(4.6, 14), (3.4, 26), (2.4, 48), (1.7, 90)] {
                    let [r, g, b, _] = LAMP.to_array();
                    let glow = Color32::from_rgba_unmultiplied(r, g, b, strength);
                    painter.circle_filled(at, size * spread, glow);
                }
                painter.circle_filled(at, size * 1.15, Color32::from_rgb(0xFF, 0xF4, 0xDC));
            }
        }
        if selected(led) {
            painter.circle_stroke(at, size * 1.45, Stroke::new(2.0, SELECTED));
        } else if pointed == Some(led) {
            painter.circle_stroke(at, size * 1.45, Stroke::new(1.5, Color32::WHITE));
        }
    }
    if let Some(led) = pointed {
        let text = (led + 1).to_string();
        let font = FontId::proportional(12.0);
        // Towards the centre, where there is always room.
        let inward = (centre - places[led]).normalized();
        let at = places[led] + inward * size * 3.4;
        let galley = painter.layout_no_wrap(text.clone(), font.clone(), QUIET);
        let back = egui::Rect::from_center_size(at, galley.size() + vec2(10.0, 4.0));
        painter.rect_filled(back, 4.0, theme::CONTROL);
        painter.text(at, Align2::CENTER_CENTER, text, font, theme::TEXT);
    }
    (response, pointed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lamps_are_on_the_disc_and_do_not_overlap() {
        let places = positions(-15);
        assert_eq!(places.len(), 50);
        for (i, a) in places.iter().enumerate() {
            assert!(a.length() < 1.0);
            for b in &places[..i] {
                assert!((*a - *b).length() > 2.0 / 15.0, "{a:?} {b:?}");
            }
        }
    }
}
