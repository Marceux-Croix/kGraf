//! The direct-message mark on a work node: a node that holds a message the user sent
//! straight to it shows one small status dot, so there is no second place to look
//! (STG-DRAW-1: one shape per population; CMP-BDG-2: an 8 px status dot).
//!
//! - **Open**: the message waits for the work to take it or for a background
//!   reconciliation. A ring in the neutral state color (COL-5: waiting is gray).
//! - **Answered**: the node took the message. A filled dot in the neutral color.
//! - **Refused**: nothing applied the message, so the user must act. A filled dot in
//!   the needs-input color (COL-3). It is never orange: the node itself did not fail
//!   (CMP-BDG-2).
//!
//! Color is never the only signal (COL-9): the shapes differ (ring or disc) and each
//! dot has a tooltip and an accessible name that say the state in words.
//!
//! What to mark is derived by the shell from the run records and handed over as a map
//! from a work node's key; this module draws it. The shapes are pure data, so a test
//! reads them without a window.

use std::collections::HashMap;

use egui::{Pos2, Rect, Shape, Stroke, vec2};

use crate::badges::{dimmed, frame_of, place};
use crate::fold::Carrier;
use crate::galaxy::Galaxy;
use crate::palette::{Palette, to_color32};
use crate::project::ProjectModel;

/// The dot's diameter in points (CMP-BDG-2: 8 px).
pub const DOT_DIAMETER: f32 = 8.0;
/// The ring's stroke width.
pub const RING_STROKE: f32 = 1.5;
/// Gap between the node's drawn core and the dot, in points.
pub const DOT_GAP: f32 = 2.0;
/// Marks of nodes outside an active highlight draw at this opacity (STG-DRAW-3).
pub const MARK_DIM: f32 = 0.40;

/// Where the direct messages to one node stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DirectState {
    /// Waiting for the work or for a reconciliation.
    Open,
    /// Taken by the node.
    Answered,
    /// Not applied; the user must act.
    Refused,
}

impl DirectState {
    /// The words a label, tooltip or accessible name carries.
    pub fn word(self) -> &'static str {
        match self {
            DirectState::Open => "open",
            DirectState::Answered => "answered",
            DirectState::Refused => "refused",
        }
    }
}

/// The mark of one node: the most urgent state of its direct messages, and how many
/// messages it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectMark {
    pub state: DirectState,
    pub count: usize,
}

impl DirectMark {
    /// The tooltip and accessible name.
    pub fn tip(&self) -> String {
        let n = self.count;
        let s = if n == 1 { "" } else { "s" };
        format!("{n} direct message{s}: {}", self.state.word())
    }
}

/// Where a slot is drawn: its center and drawn core radius, in points.
pub type Locate<'a> = &'a dyn Fn(u32) -> Option<(Pos2, f32)>;

/// The center of the dot of a node drawn at `center` with core radius `radius`: left
/// of the core, clear of the count pill (top right) and the failed pill (top left).
pub fn dot_center(center: Pos2, radius: f32) -> Pos2 {
    center + vec2(-(radius + DOT_GAP + DOT_DIAMETER / 2.0), 0.0)
}

/// The shapes of the marks, given the scene slot of each key and where each slot is
/// drawn. A key with no slot, or a slot not drawn, is skipped. Sorted by slot, so the
/// order is stable.
pub fn shapes(
    marks: &HashMap<String, DirectMark>,
    slot_of: &dyn Fn(&str) -> Option<u32>,
    palette: &Palette,
    locate: Locate<'_>,
    alpha_of: &dyn Fn(u32) -> f32,
) -> Vec<(u32, DirectMark, Shape)> {
    let mut at: Vec<(u32, DirectMark)> = marks
        .iter()
        .filter_map(|(k, m)| Some((slot_of(k)?, *m)))
        .collect();
    at.sort_by_key(|(s, _)| *s);
    let mut out = Vec::new();
    for (slot, mark) in at {
        let Some((c, r)) = locate(slot) else { continue };
        let alpha = alpha_of(slot);
        let center = dot_center(c, r);
        let radius = DOT_DIAMETER / 2.0;
        let neutral = to_color32(palette.state_neutral).gamma_multiply(alpha);
        let shape = match mark.state {
            DirectState::Open => Shape::circle_stroke(
                center,
                radius - RING_STROKE / 2.0,
                Stroke::new(RING_STROKE, neutral),
            ),
            DirectState::Answered => Shape::circle_filled(center, radius, neutral),
            DirectState::Refused => Shape::circle_filled(
                center,
                radius,
                to_color32(palette.state_needs_input).gamma_multiply(alpha),
            ),
        };
        out.push((slot, mark, shape));
    }
    out
}

/// Paints the direct marks of `marks` over the rendered galaxy in `rect`, each with a
/// tooltip and an accessible name (COL-9).
pub fn draw(
    ui: &egui::Ui,
    rect: Rect,
    galaxy: &Galaxy,
    model: &ProjectModel,
    marks: &HashMap<String, DirectMark>,
    palette: &Palette,
) {
    if marks.is_empty() {
        return;
    }
    let (frame, ppp) = frame_of(ui, rect, galaxy);
    let locate = |s: u32| place(galaxy, &frame, rect, ppp, Carrier::Node(s));
    let alpha = |s: u32| {
        if dimmed(galaxy, Carrier::Node(s)) {
            MARK_DIM
        } else {
            1.0
        }
    };
    let slot_of = |k: &str| model.plan_slot(k);
    let painter = ui.painter_at(rect);
    for (slot, mark, shape) in shapes(marks, &slot_of, palette, &locate, &alpha) {
        painter.add(shape);
        let Some((c, r)) = locate(slot) else { continue };
        let side = DOT_DIAMETER + 4.0;
        let hit = Rect::from_center_size(dot_center(c, r), vec2(side, side));
        let tip = mark.tip();
        let resp = ui.interact(
            hit,
            ui.id().with(("direct_mark", slot)),
            egui::Sense::hover(),
        );
        let named = tip.clone();
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, named.clone())
        });
        resp.on_hover_text(tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Color32;
    use kgraf_core::palette::{STAGE, Semantic, Surface, Vision};

    fn palette() -> Palette {
        Palette::from_semantic(
            &Semantic::for_surface(Surface::Stage, Vision::default()),
            &STAGE,
        )
    }

    fn one(state: DirectState, count: usize) -> HashMap<String, DirectMark> {
        HashMap::from([("r1/c1".to_owned(), DirectMark { state, count })])
    }

    fn at(slot_key: &'static str) -> impl Fn(&str) -> Option<u32> {
        move |k| (k == slot_key).then_some(7)
    }

    fn drawn(_: u32) -> Option<(Pos2, f32)> {
        Some((Pos2::new(100.0, 50.0), 6.0))
    }

    fn circle(s: &Shape) -> &egui::epaint::CircleShape {
        match s {
            Shape::Circle(c) => c,
            other => panic!("not a circle: {other:?}"),
        }
    }

    #[test]
    fn an_open_mark_is_a_neutral_ring_beside_its_node() {
        let p = palette();
        let s = shapes(
            &one(DirectState::Open, 1),
            &at("r1/c1"),
            &p,
            &drawn,
            &|_| 1.0,
        );
        assert_eq!(s.len(), 1);
        let c = circle(&s[0].2);
        assert_eq!(c.fill, Color32::TRANSPARENT, "a ring, not a disc");
        assert_eq!(c.stroke.color, to_color32(p.state_neutral));
        assert!(c.center.x < 100.0 - 6.0, "left of the core: {:?}", c.center);
    }

    #[test]
    fn an_answered_mark_is_a_filled_neutral_dot() {
        let p = palette();
        let s = shapes(
            &one(DirectState::Answered, 1),
            &at("r1/c1"),
            &p,
            &drawn,
            &|_| 1.0,
        );
        let c = circle(&s[0].2);
        assert_eq!(c.fill, to_color32(p.state_neutral));
        assert_eq!(c.radius, DOT_DIAMETER / 2.0);
    }

    #[test]
    fn a_refused_mark_takes_the_needs_input_color_never_orange() {
        let p = palette();
        let s = shapes(
            &one(DirectState::Refused, 2),
            &at("r1/c1"),
            &p,
            &drawn,
            &|_| 1.0,
        );
        let c = circle(&s[0].2);
        assert_eq!(c.fill, to_color32(p.state_needs_input));
        assert_ne!(c.fill, to_color32(p.state_danger));
    }

    #[test]
    fn a_key_with_no_node_or_a_node_not_drawn_has_no_shape() {
        let p = palette();
        let m = one(DirectState::Open, 1);
        assert!(shapes(&m, &at("other"), &p, &drawn, &|_| 1.0).is_empty());
        assert!(shapes(&m, &at("r1/c1"), &p, &|_| None, &|_| 1.0).is_empty());
        assert!(shapes(&HashMap::new(), &at("r1/c1"), &p, &drawn, &|_| 1.0).is_empty());
    }

    #[test]
    fn a_dimmed_node_dims_its_mark() {
        let p = palette();
        let m = one(DirectState::Answered, 1);
        let bright = shapes(&m, &at("r1/c1"), &p, &drawn, &|_| 1.0);
        let dim = shapes(&m, &at("r1/c1"), &p, &drawn, &|_| MARK_DIM);
        assert_ne!(circle(&bright[0].2).fill, circle(&dim[0].2).fill);
    }

    #[test]
    fn the_tip_says_the_state_and_the_count_in_words() {
        let m = DirectMark {
            state: DirectState::Open,
            count: 1,
        };
        assert_eq!(m.tip(), "1 direct message: open");
        let m = DirectMark {
            state: DirectState::Refused,
            count: 3,
        };
        assert_eq!(m.tip(), "3 direct messages: refused");
    }
}
