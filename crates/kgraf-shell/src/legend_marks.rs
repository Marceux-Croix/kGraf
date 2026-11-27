//! The legend's entries for plan cards, waiting cards and the waits-on arrow, drawn
//! from the galaxy's own mark shapes ([`kgraf_galaxy::marks`]) so the legend and the
//! graph share one style per mark (STG-7, STG-DRAW-5, STG-DRAW-6).

use egui::{Pos2, Shape, vec2};
use kgraf_galaxy::{Palette, marks};

/// How full the plan card's bar is drawn in the legend.
pub const PROGRESS_FRACTION: f32 = 0.55;

/// A legend entry drawn from the galaxy's marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendMark {
    /// A plan card with its progress bar.
    PlanCard,
    /// A waiting card at half opacity, with the waits-on arrow leaving it.
    WaitingCard,
}

/// The shapes of `mark` in an icon box whose top-left is `icon_min` and whose middle
/// line is at `center_y`.
pub fn shapes(mark: LegendMark, palette: &Palette, icon_min: Pos2, center_y: f32) -> Vec<Shape> {
    let origin = icon_min + vec2(0.0, 1.0);
    match mark {
        LegendMark::PlanCard => {
            marks::plan_card(palette, origin, PROGRESS_FRACTION, palette.progress)
        }
        LegendMark::WaitingCard => {
            let mut v = marks::waiting_card(palette, origin);
            v.extend(marks::waits_on_arrow(
                palette,
                Pos2::new(icon_min.x + marks::WAITING_CARD_SIZE[0] + 1.0, center_y),
            ));
            v
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;
    use kgraf_core::palette::Vision;

    fn at() -> Pos2 {
        Pos2::new(5.0, 7.0)
    }

    #[test]
    fn the_plan_card_entry_is_the_galaxy_plan_card() {
        let p = theme::galaxy_palette(Vision::default());
        let got = shapes(LegendMark::PlanCard, &p, at(), 14.0);
        let want = marks::plan_card(&p, at() + vec2(0.0, 1.0), PROGRESS_FRACTION, p.progress);
        assert_eq!(got, want);
        assert_eq!(got.len(), 3, "card, track and fill");
    }

    #[test]
    fn the_waiting_entry_is_a_dim_card_and_the_waits_on_arrow() {
        let p = theme::galaxy_palette(Vision::default());
        let got = shapes(LegendMark::WaitingCard, &p, at(), 14.0);
        let mut want = marks::waiting_card(&p, at() + vec2(0.0, 1.0));
        want.extend(marks::waits_on_arrow(
            &p,
            Pos2::new(at().x + marks::WAITING_CARD_SIZE[0] + 1.0, 14.0),
        ));
        assert_eq!(got, want);
        assert_eq!(got.len(), 3, "card, stem and head");
    }

    #[test]
    fn the_entries_follow_the_galaxy_palette() {
        let std = theme::galaxy_palette(Vision::Standard);
        let mut changed = std;
        changed.relation_arrow = [1.0, 0.0, 0.0];
        changed.card = [0.0, 1.0, 0.0];
        assert_ne!(
            shapes(LegendMark::WaitingCard, &std, at(), 14.0),
            shapes(LegendMark::WaitingCard, &changed, at(), 14.0)
        );
        assert_ne!(
            shapes(LegendMark::PlanCard, &std, at(), 14.0),
            shapes(LegendMark::PlanCard, &changed, at(), 14.0)
        );
        // The progress fill follows the vision mode's progress color, as the graph's does.
        let mut violet = std;
        violet.progress = egui::Color32::from_rgb(1, 2, 3);
        assert_ne!(
            shapes(LegendMark::PlanCard, &std, at(), 14.0),
            shapes(LegendMark::PlanCard, &violet, at(), 14.0)
        );
    }
}
