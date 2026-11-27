//! The work-card marks on the graph: a plan card's progress bar, a waiting card at half
//! opacity and the head of each waits-on arrow (STG-DRAW-5, STG-DRAW-6). What to mark
//! is derived here from the plan nodes the model already holds (their states, parents
//! and `blocked_by` edges), as pure data. The shapes come from [`crate::marks`], the
//! one style source the legend also draws from, so the graph cannot drift from the
//! legend. [`draw`] projects each mark and paints it over the rendered frame.
//!
//! - **Progress** of a node with children is the share of its children that are
//!   verified (`Done`, `GatePassed`). A leaf is full when verified and empty while in
//!   flight. Other nodes carry no bar.
//! - **A waiting card** marks a node that waits and has no progress of its own.
//! - **One arrow head per waits-on edge**, at the waited-on end, pointing at it.

use egui::{Pos2, Rect, Shape};

use crate::badges::{dimmed, frame_of, place};
use crate::fold::Carrier;
use crate::galaxy::Galaxy;
use crate::marks;
use crate::palette::Palette;
use crate::plan::WorkState;
use crate::project::ProjectModel;

/// Gap, in points, between a node's drawn core and its card below it.
pub const CARD_GAP: f32 = 2.0;
/// Gap, in points, between a waited-on node's drawn core and the arrow tip.
pub const HEAD_GAP: f32 = 1.5;
/// Marks of nodes outside an active highlight draw at this opacity (STG-DRAW-3).
pub const MARK_DIM: f32 = 0.40;

/// Which card a work node carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CardKind {
    /// A plan card with its bar `fraction` full (0..=1).
    Plan { fraction: f32 },
    /// A waiting card at half opacity.
    Waiting,
}

/// What to draw for a plan overlay: a card per marked node, an edge per waits-on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorkMarks {
    /// Scene slot and card, sorted by slot.
    pub cards: Vec<(u32, CardKind)>,
    /// Scene slots of (waiting node, node it waits on), sorted.
    pub waits_on: Vec<(u32, u32)>,
}

fn is_verified(s: WorkState) -> bool {
    matches!(s, WorkState::Done | WorkState::GatePassed)
}

fn is_waiting(s: WorkState) -> bool {
    matches!(
        s,
        WorkState::Blocked
            | WorkState::Waiting
            | WorkState::HeldByCap
            | WorkState::Colliding
            | WorkState::GatePending
    )
}

impl WorkMarks {
    /// Derives the marks from the model's plan nodes and their blocking edges.
    pub fn derive(model: &ProjectModel) -> Self {
        // (children, verified children) per parent key. One pass over the plan.
        let mut kids: std::collections::HashMap<&str, (usize, usize)> = Default::default();
        for (n, _) in model.plan_nodes() {
            if let Some(p) = n.parent.as_deref().filter(|p| *p != n.key)
                && model.plan_slot(p).is_some()
            {
                let e = kids.entry(p).or_default();
                e.0 += 1;
                e.1 += usize::from(is_verified(n.state));
            }
        }
        let mut cards: Vec<(u32, CardKind)> = model
            .plan_nodes()
            .filter_map(|(n, slot)| {
                let progress = match kids.get(n.key.as_str()) {
                    Some(&(total, done)) => Some(done as f32 / total as f32),
                    None if is_verified(n.state) => Some(1.0),
                    None if matches!(n.state, WorkState::InFlight | WorkState::GateRunning) => {
                        Some(0.0)
                    }
                    None => None,
                };
                let kind = match progress {
                    Some(fraction) => CardKind::Plan { fraction },
                    None if is_waiting(n.state) => CardKind::Waiting,
                    None => return None,
                };
                Some((slot, kind))
            })
            .collect();
        cards.sort_by_key(|c| c.0);
        let mut waits_on = model.plan_edge_slots();
        waits_on.sort_unstable();
        Self { cards, waits_on }
    }
}

/// Where a slot is drawn: its center and drawn core radius, in points.
pub type Locate<'a> = &'a dyn Fn(u32) -> Option<(Pos2, f32)>;

/// The shapes of `marks`, given where each slot is drawn. A mark whose node is not
/// drawn is skipped; an arrow needs both ends. Pure, so a test reads the shapes
/// without a window.
pub fn shapes(
    marks: &WorkMarks,
    palette: &Palette,
    locate: Locate<'_>,
    alpha_of: &dyn Fn(u32) -> f32,
) -> Vec<Shape> {
    let mut out = Vec::new();
    for &(slot, kind) in &marks.cards {
        let Some((c, r)) = locate(slot) else { continue };
        let size = match kind {
            CardKind::Plan { .. } => marks::PLAN_CARD_SIZE,
            CardKind::Waiting => marks::WAITING_CARD_SIZE,
        };
        let origin = Pos2::new(c.x - size[0] / 2.0, c.y + r + CARD_GAP);
        let mut s = match kind {
            CardKind::Plan { fraction } => {
                marks::plan_card(palette, origin, fraction, palette.progress)
            }
            CardKind::Waiting => marks::waiting_card(palette, origin),
        };
        fade(&mut s, alpha_of(slot));
        out.extend(s);
    }
    for &(from, to) in &marks.waits_on {
        let (Some((a, _)), Some((b, rb))) = (locate(from), locate(to)) else {
            continue;
        };
        let dir = b - a;
        if dir.length() <= f32::EPSILON {
            continue;
        }
        let tip = b - dir.normalized() * (rb + HEAD_GAP);
        let mut s = vec![marks::waits_on_head(palette, tip, dir)];
        fade(&mut s, alpha_of(from).min(alpha_of(to)));
        out.extend(s);
    }
    out
}

fn fade(shapes: &mut [Shape], alpha: f32) {
    if alpha < 1.0 {
        for s in shapes {
            fade_one(s, alpha);
        }
    }
}

fn fade_one(s: &mut Shape, alpha: f32) {
    match s {
        Shape::Rect(r) => {
            r.fill = r.fill.gamma_multiply(alpha);
            r.stroke.color = r.stroke.color.gamma_multiply(alpha);
        }
        Shape::Path(p) => {
            // The head has no outline, so only its fill fades.
            p.fill = p.fill.gamma_multiply(alpha);
        }
        _ => {}
    }
}

/// Paints the work-card marks of `model` over the rendered galaxy in `rect`.
pub fn draw(ui: &egui::Ui, rect: Rect, galaxy: &Galaxy, model: &ProjectModel, palette: &Palette) {
    let marks = WorkMarks::derive(model);
    if marks.cards.is_empty() && marks.waits_on.is_empty() {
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
    let painter = ui.painter_at(rect);
    for s in shapes(&marks, palette, &locate, &alpha) {
        painter.add(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{BlockKind, PlanNode};
    use crate::scene::Scene;
    use egui::epaint::RectShape;
    use egui::vec2;
    use kgraf_graph::snapshot::GraphSnapshot;

    fn node(key: &str, state: WorkState, parent: Option<&str>, on: &[&str]) -> PlanNode {
        PlanNode {
            key: key.into(),
            state,
            label: key.into(),
            blocked_by: on
                .iter()
                .map(|k| ((*k).to_owned(), BlockKind::Dependency))
                .collect(),
            asks: 0,
            parent: parent.map(str::to_owned),
        }
    }

    fn model(nodes: &[PlanNode]) -> ProjectModel {
        let (mut m, mut scene): (ProjectModel, Scene) =
            ProjectModel::build(&GraphSnapshot::default()).expect("build");
        m.set_plan(&mut scene, nodes).expect("plan");
        m
    }

    fn at(slot: u32) -> Option<(Pos2, f32)> {
        Some((Pos2::new(100.0 + 50.0 * slot as f32, 80.0), 6.0))
    }

    fn rect_of(s: &Shape) -> &RectShape {
        match s {
            Shape::Rect(r) => r,
            other => panic!("not a rect: {other:?}"),
        }
    }

    /// One parent with a verified and an unverified child, and a waiting node that
    /// waits on the unverified child.
    fn plan() -> Vec<PlanNode> {
        vec![
            node("p", WorkState::InFlight, None, &[]),
            node("p.a", WorkState::Done, Some("p"), &[]),
            node("p.b", WorkState::Planned, Some("p"), &[]),
            node("w", WorkState::Blocked, None, &["p.b"]),
        ]
    }

    fn heads(shapes: &[Shape], pal: &Palette) -> usize {
        let c = crate::palette::to_color32(pal.relation_arrow);
        shapes
            .iter()
            .filter(|s| matches!(s, Shape::Path(p) if p.fill == c))
            .count()
    }

    #[test]
    fn progress_is_the_share_of_verified_children() {
        let m = model(&plan());
        let marks = WorkMarks::derive(&m);
        let p = m.plan_slot("p").expect("p");
        let card = marks.cards.iter().find(|c| c.0 == p).expect("card");
        assert_eq!(card.1, CardKind::Plan { fraction: 0.5 });
        // A verified leaf is full; a leaf not started has no bar.
        let a = m.plan_slot("p.a").expect("a");
        assert!(marks.cards.contains(&(a, CardKind::Plan { fraction: 1.0 })));
        let b = m.plan_slot("p.b").expect("b");
        assert!(marks.cards.iter().all(|c| c.0 != b));
    }

    #[test]
    fn a_waiting_contract_and_a_waits_on_edge_draw_from_the_legend_marks() {
        let m = model(&plan());
        let pal = Palette::default();
        let marks = WorkMarks::derive(&m);
        let (p, w, b) = (
            m.plan_slot("p").expect("p"),
            m.plan_slot("w").expect("w"),
            m.plan_slot("p.b").expect("b"),
        );
        assert_eq!(marks.waits_on, vec![(w, b)]);
        let drawn = shapes(&marks, &pal, &at, &|_| 1.0);

        // The waiting card is the legend's waiting card at its place.
        let (c, r) = at(w).expect("at");
        let origin = Pos2::new(c.x - marks::WAITING_CARD_SIZE[0] / 2.0, c.y + r + CARD_GAP);
        let want = marks::waiting_card(&pal, origin);
        assert!(drawn.contains(&want[0]), "waiting card at half opacity");

        // The plan card's bar is half full, in the palette's progress color.
        let (c, r) = at(p).expect("at");
        let origin = Pos2::new(c.x - marks::PLAN_CARD_SIZE[0] / 2.0, c.y + r + CARD_GAP);
        let want = marks::plan_card(&pal, origin, 0.5, pal.progress);
        for s in &want {
            assert!(drawn.contains(s), "plan card shape {s:?}");
        }
        let track = rect_of(&want[1]).rect.width();
        assert!((rect_of(&want[2]).rect.width() - track * 0.5).abs() < 1e-4);

        // One head per edge, at the waited-on node, pointing at it.
        assert_eq!(heads(&drawn, &pal), marks.waits_on.len());
        let (wa, _) = at(w).expect("at");
        let (bb, rb) = at(b).expect("at");
        let tip = bb - (bb - wa).normalized() * (rb + HEAD_GAP);
        assert!(drawn.contains(&marks::waits_on_head(&pal, tip, bb - wa)));
    }

    #[test]
    fn a_node_that_is_not_drawn_has_no_mark_and_an_arrow_needs_both_ends() {
        let m = model(&plan());
        let pal = Palette::default();
        let marks = WorkMarks::derive(&m);
        let w = m.plan_slot("w").expect("w");
        let locate = |s: u32| if s == w { None } else { at(s) };
        let drawn = shapes(&marks, &pal, &locate, &|_| 1.0);
        assert_eq!(heads(&drawn, &pal), 0);
        let (c, r) = at(w).expect("at");
        let origin = Pos2::new(c.x - marks::WAITING_CARD_SIZE[0] / 2.0, c.y + r + CARD_GAP);
        assert!(!drawn.contains(&marks::waiting_card(&pal, origin)[0]));
    }

    #[test]
    fn a_highlight_dims_the_marks_outside_it() {
        let m = model(&plan());
        let pal = Palette::default();
        let marks = WorkMarks::derive(&m);
        let full = shapes(&marks, &pal, &at, &|_| 1.0);
        let dim = shapes(&marks, &pal, &at, &|_| MARK_DIM);
        assert_eq!(full.len(), dim.len());
        assert_ne!(full, dim);
    }

    #[test]
    fn a_head_has_the_legend_size_whatever_its_direction() {
        let tip = Pos2::new(10.0, 10.0);
        let [a, b, t] = marks::arrow_head_toward(tip, vec2(0.0, 3.0));
        assert_eq!(t, tip);
        assert!(((a - b).length() - 2.0 * marks::ARROW_HEAD_HALF_HEIGHT).abs() < 1e-4);
        assert!(((t - a.lerp(b, 0.5)).length() - marks::ARROW_HEAD_LENGTH).abs() < 1e-4);
        // Pointing right it is the legend's head, base to tip.
        let [la, lb, lt] = marks::arrow_head_points(Pos2::new(5.5, 10.0));
        let [ra, rb, rt] = marks::arrow_head_toward(tip, vec2(1.0, 0.0));
        assert_eq!(lt, rt);
        assert!((la.x - ra.x).abs() < 1e-4 && (lb.x - rb.x).abs() < 1e-4);
        assert!((la.y - ra.y).abs() < 1e-4 || (la.y - rb.y).abs() < 1e-4);
    }
}
