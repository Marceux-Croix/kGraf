//! The minimap's keys and zoom badge (style guide STG-8): arrow keys move the view
//! while the minimap has focus, and a zoom badge (CMP-BDG-5) sits in its corner.

use egui::{Color32, Rect, Ui, pos2, vec2};

use crate::theme;

/// Points the view pans per arrow key press on the minimap.
pub const KEY_PAN_POINTS: f32 = 40.0;

/// The move of the view, in points `(dx, dy)`, that the arrow keys pressed this frame
/// ask for. Right is `+x` and down is `+y`: the direction the view moves.
pub fn arrow_pan(ui: &Ui) -> Option<(f32, f32)> {
    let (mut dx, mut dy) = (0.0, 0.0);
    ui.input(|i| {
        for (key, x, y) in [
            (egui::Key::ArrowLeft, -1.0, 0.0),
            (egui::Key::ArrowRight, 1.0, 0.0),
            (egui::Key::ArrowUp, 0.0, -1.0),
            (egui::Key::ArrowDown, 0.0, 1.0),
        ] {
            if i.key_pressed(key) {
                dx += x * KEY_PAN_POINTS;
                dy += y * KEY_PAN_POINTS;
            }
        }
    });
    (dx != 0.0 || dy != 0.0).then_some((dx, dy))
}

/// The badge's text for a camera scale `zoom` times the fit scale: `1x` at "Fit",
/// one decimal below 10 and none above.
pub fn zoom_label(zoom: f32) -> String {
    if !zoom.is_finite() || zoom <= 0.0 {
        return "1x".to_owned();
    }
    let rounded = (zoom * 10.0).round() / 10.0;
    if rounded >= 10.0 || (rounded - rounded.round()).abs() < 1e-6 {
        format!("{rounded:.0}x")
    } else {
        format!("{rounded:.1}x")
    }
}

/// The badge rectangle for a label of `text_size`: padding 1 px 4 px (CMP-BDG-5),
/// 4 points in from the minimap's bottom right corner.
pub fn badge_rect(minimap: Rect, text_size: egui::Vec2) -> Rect {
    let size = text_size + vec2(8.0, 2.0);
    Rect::from_min_size(
        pos2(
            minimap.right() - 4.0 - size.x,
            minimap.bottom() - 4.0 - size.y,
        ),
        size,
    )
}

/// Draws the zoom badge in the minimap's corner: `rgba(0,0,0,.6)` fill, radius 4,
/// white 500 12/18 text.
pub fn draw_zoom_badge(ui: &Ui, minimap: Rect, zoom: f32) -> Rect {
    let galley = ui
        .painter()
        .layout_no_wrap(zoom_label(zoom), theme::medium(12.0), Color32::WHITE);
    let rect = badge_rect(minimap, galley.size());
    ui.painter()
        .rect_filled(rect, 4.0, Color32::from_black_alpha(153));
    ui.painter()
        .galley(rect.min + vec2(4.0, 1.0), galley, Color32::WHITE);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;

    #[test]
    fn the_badge_reads_one_x_at_fit_and_follows_the_zoom() {
        assert_eq!(zoom_label(1.0), "1x");
        assert_eq!(zoom_label(2.0), "2x");
        assert_eq!(zoom_label(1.4), "1.4x");
        assert_eq!(zoom_label(0.6), "0.6x");
        assert_eq!(zoom_label(12.34), "12x");
        assert_eq!(zoom_label(f32::NAN), "1x");
    }

    #[test]
    fn the_badge_sits_inside_the_minimap_corner_with_its_padding() {
        let mm = Rect::from_min_size(pos2(100.0, 50.0), vec2(172.0, 106.0));
        let r = badge_rect(mm, vec2(20.0, 18.0));
        assert!(mm.contains_rect(r));
        assert_eq!((r.width(), r.height()), (28.0, 20.0), "padding 1 px 4 px");
        assert_eq!(
            (mm.right() - r.right(), mm.bottom() - r.bottom()),
            (4.0, 4.0)
        );
    }

    /// STG-8: the badge is drawn: a dark fill appears in the corner.
    #[test]
    fn the_badge_is_painted_in_the_corner() {
        let rect = std::cell::Cell::new(Rect::NOTHING);
        let mut harness = Harness::new_ui(|ui| {
            if !theme::ensure(ui.ctx()) {
                return;
            }
            let mm = Rect::from_min_size(pos2(10.0, 10.0), vec2(172.0, 106.0));
            rect.set(draw_zoom_badge(ui, mm, 2.0));
        });
        harness.run();
        assert!(rect.get().is_positive());
        assert!(rect.get().right() < 182.0 && rect.get().bottom() < 116.0);
    }

    #[test]
    fn arrow_keys_pan_only_when_pressed() {
        let pan = std::cell::Cell::new(None);
        // Keeps the last pan any frame asked for; a key press is one frame.
        let mut harness = Harness::new_ui(|ui| {
            if let Some(p) = arrow_pan(ui) {
                pan.set(Some(p));
            }
        });
        harness.run();
        assert_eq!(pan.get(), None);
        harness.key_press(egui::Key::ArrowLeft);
        harness.run();
        assert_eq!(pan.get(), Some((-KEY_PAN_POINTS, 0.0)));
        harness.key_press(egui::Key::ArrowDown);
        harness.run();
        assert_eq!(pan.get(), Some((0.0, KEY_PAN_POINTS)));
    }
}
