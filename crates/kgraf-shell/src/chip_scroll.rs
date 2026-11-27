//! A sideways-scrolling chip bar with previous and next arrows (style guide
//! CMP-CHIP-3).
//!
//! When the chips do not fit, the bar scrolls sideways. A previous icon button sits at
//! the start of the bar and a next icon button at the end. Each sits in a 72 point
//! area: the outer half is solid `--base`, then a 36 point fade to transparent. An
//! arrow is hidden when there is nothing more to scroll on its side.

use egui::{Color32, Rect, Ui, pos2, vec2};

use crate::chrome;
use crate::icons;
use crate::layout::gradient_h;
use crate::theme::Palette;

/// Width of an arrow's area.
pub const AREA_W: f32 = 72.0;
/// The solid part of the area, on the outer side.
pub const SOLID_W: f32 = 36.0;
/// How far one arrow press scrolls, as a share of the visible width.
pub const STEP_SHARE: f32 = 0.8;

/// Which arrows show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrows {
    pub previous: bool,
    pub next: bool,
}

/// The arrows for a bar scrolled to `offset`, with `content_w` of chips in `view_w`.
pub fn arrows(offset: f32, content_w: f32, view_w: f32) -> Arrows {
    Arrows {
        previous: offset > 0.5,
        next: offset + view_w < content_w - 0.5,
    }
}

/// The offset after one arrow press: `dir` is -1 for previous and 1 for next.
pub fn pressed_offset(offset: f32, content_w: f32, view_w: f32, dir: f32) -> f32 {
    let max = (content_w - view_w).max(0.0);
    (offset + dir * view_w * STEP_SHARE).clamp(0.0, max)
}

/// Shows `add_contents` in a horizontal scroll area with the arrows over its ends.
/// `id` names the bar. Returns the arrows that showed this frame.
pub fn show(ui: &mut Ui, p: &Palette, id: &str, add_contents: impl FnOnce(&mut Ui)) -> Arrows {
    let ctx = ui.ctx().clone();
    let target_key = egui::Id::new(("chip_scroll_target", id));
    let target: Option<f32> = ctx.data_mut(|d| d.remove_temp(target_key));
    let mut area = egui::ScrollArea::horizontal()
        .id_salt(id)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    if let Some(t) = target {
        area = area.horizontal_scroll_offset(t);
    }
    let bar = ui.available_rect_before_wrap();
    let out = area.show(ui, add_contents);
    let (offset, content_w, view_w) = (
        out.state.offset.x,
        out.content_size.x,
        out.inner_rect.width(),
    );
    let shown = arrows(offset, content_w, view_w);
    let mut press = 0.0;
    for (dir, on) in [(-1.0, shown.previous), (1.0, shown.next)] {
        if !on {
            continue;
        }
        let area_rect = if dir < 0.0 {
            Rect::from_min_size(bar.min, vec2(AREA_W, bar.height()))
        } else {
            Rect::from_min_size(
                pos2(bar.right() - AREA_W, bar.top()),
                vec2(AREA_W, bar.height()),
            )
        };
        // The outer half solid, then a fade toward the chips.
        let (solid, fade) = if dir < 0.0 {
            (
                Rect::from_min_size(area_rect.min, vec2(SOLID_W, area_rect.height())),
                Rect::from_min_size(
                    pos2(area_rect.left() + SOLID_W, area_rect.top()),
                    vec2(AREA_W - SOLID_W, area_rect.height()),
                ),
            )
        } else {
            (
                Rect::from_min_size(
                    pos2(area_rect.right() - SOLID_W, area_rect.top()),
                    vec2(SOLID_W, area_rect.height()),
                ),
                Rect::from_min_size(area_rect.min, vec2(AREA_W - SOLID_W, area_rect.height())),
            )
        };
        ui.painter().rect_filled(solid, 0.0, p.base);
        let (from, to) = if dir < 0.0 {
            (p.base, Color32::TRANSPARENT)
        } else {
            (Color32::TRANSPARENT, p.base)
        };
        gradient_h(ui.painter(), fade, from, to);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_center_size(solid.center(), vec2(40.0, 40.0))),
        );
        let (icon_tip, angle) = if dir < 0.0 {
            ("Previous chips", std::f32::consts::PI)
        } else {
            ("Next chips", 0.0)
        };
        if chrome::icon_button_ex(&mut child, p, icons::CHEVRON_RIGHT, icon_tip, None, angle)
            .clicked()
        {
            press = dir;
        }
    }
    if press != 0.0 {
        let to = pressed_offset(offset, content_w, view_w, press);
        ctx.data_mut(|d| d.insert_temp(target_key, to));
        ctx.request_repaint();
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    #[test]
    fn arrows_hide_when_there_is_nothing_more_on_their_side() {
        let both = arrows(100.0, 1000.0, 300.0);
        assert!(both.previous && both.next);
        let start = arrows(0.0, 1000.0, 300.0);
        assert!(!start.previous && start.next);
        let end = arrows(700.0, 1000.0, 300.0);
        assert!(end.previous && !end.next);
        let fits = arrows(0.0, 200.0, 300.0);
        assert!(!fits.previous && !fits.next, "no arrows when the chips fit");
    }

    #[test]
    fn a_press_scrolls_most_of_a_view_and_never_past_the_ends() {
        assert_eq!(pressed_offset(0.0, 1000.0, 300.0, 1.0), 240.0);
        assert_eq!(pressed_offset(240.0, 1000.0, 300.0, -1.0), 0.0);
        assert_eq!(pressed_offset(600.0, 1000.0, 300.0, 1.0), 700.0);
        assert_eq!(pressed_offset(0.0, 100.0, 300.0, 1.0), 0.0);
    }

    fn bar(chips: usize) -> Harness<'static> {
        Harness::builder()
            .with_size(vec2(300.0, 52.0))
            .build_ui(move |ui| {
                if !crate::theme::ensure(ui.ctx()) {
                    return;
                }
                let p = Palette::dark();
                show(ui, &p, "test_chips", |ui| {
                    ui.horizontal(|ui| {
                        for i in 0..chips {
                            ui.label(format!("chip number {i}"));
                        }
                    });
                });
            })
    }

    /// CMP-CHIP-3 end to end: overflowing chips show only the next arrow; pressing it
    /// scrolls and shows the previous arrow; a bar that fits shows none.
    #[test]
    fn overflowing_chips_get_arrows_that_scroll_the_bar() {
        let mut h = bar(20);
        h.run();
        h.run();
        assert!(h.query_by_label("Next chips").is_some());
        assert!(h.query_by_label("Previous chips").is_none(), "at the start");
        h.get_by_label("Next chips").click();
        h.run();
        h.run();
        assert!(h.query_by_label("Previous chips").is_some(), "scrolled");
        h.get_by_label("Previous chips").click();
        h.run();
        h.run();
        assert!(
            h.query_by_label("Previous chips").is_none(),
            "back at the start"
        );

        let mut fits = bar(1);
        fits.run();
        fits.run();
        assert!(fits.query_by_label("Next chips").is_none());
        assert!(fits.query_by_label("Previous chips").is_none());
    }
}
