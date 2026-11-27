//! Edges between folded parents (decision 0068): an edge with an end hidden by the
//! fold is drawn between what carries its ends instead, once per pair of carriers, with
//! a count when several edges share the pair. Unfolding a parent returns its edges to
//! their own ends, because the carriers are recomputed from the fold.
//!
//! The renderer draws a scene edge only when both its ends are drawn, so these are an
//! overlay, painted with egui as the pills and handles are (STG-DRAW-4: faint and neutral,
//! cyan at 55% when it touches the selection; STG-DRAW-3: faint outside a highlight).
//! [`between_carriers`] is O(edges); the project view keeps its result until the fold or
//! the graph changes. Only code-to-code edges are rerouted (waits-on arrows between work
//! nodes have their own marks). The CPU budget draws edges for a selection only, so it
//! draws no reroutes either.

use std::collections::HashMap;

use egui::{Color32, Pos2, Rect, Stroke};

use crate::badges::{dimmed, frame_of, place};
use crate::fold::{Carrier, Fold};
use crate::galaxy::Galaxy;
use crate::palette::{Palette, to_color32};
use crate::scene::{Population, Scene};

/// Most rerouted pairs painted at once, the ones standing for most edges first. Chosen:
/// beyond this the picture is a hairball, and each pair costs a painter shape per frame.
pub const MAX_DRAWN: usize = 3000;
/// A rerouted line's opacity, before the count raises it (STG-DRAW-4: faint).
pub const BASE_ALPHA: f32 = 0.30;
/// A line touching the selection draws in the selection's color at this opacity
/// (STG-DRAW-4).
pub const SELECTED_ALPHA: f32 = 0.55;
/// Lines outside an active highlight draw at this share of their opacity (STG-DRAW-3).
pub const DIM: f32 = 0.15;
/// The count's text size, in points.
pub const COUNT_FONT_SIZE: f32 = 11.0;

/// One drawn line standing for `count` edges between what carries their ends.
/// `from < to`, so a pair has one entry whichever way its edges point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reroute {
    pub from: u32,
    pub to: u32,
    pub count: u32,
}

/// The carrier of one end: the node itself when drawn, else the drawn ancestor the fold
/// hides it in. `None` when neither is drawn (a dead slot, or a node outside the fold
/// the render cap left out).
fn carrier_of(fold: &Fold, drawn: &impl Fn(u32) -> bool, slot: u32) -> Option<u32> {
    if drawn(slot) {
        return Some(slot);
    }
    fold.carrier(slot).filter(|&c| drawn(c))
}

/// The edges with an end the fold hides, folded onto the pairs of carriers they join.
/// An edge inside one carrier is dropped (it joins what is already one node), and so is
/// an edge whose ends are both drawn (the renderer draws it). Sorted by descending
/// count, then by pair, so the order is a function of the graph and the fold.
pub fn between_carriers(scene: &Scene, fold: &Fold, drawn: impl Fn(u32) -> bool) -> Vec<Reroute> {
    let mut pairs: HashMap<(u32, u32), u32> = HashMap::new();
    for (e, edge) in scene.edges().iter().enumerate() {
        if !scene.is_edge_alive(e as u32) {
            continue;
        }
        let (a, b) = (edge.source, edge.target);
        if scene.population(a) != Population::Code || scene.population(b) != Population::Code {
            continue;
        }
        if drawn(a) && drawn(b) {
            continue;
        }
        let (Some(ca), Some(cb)) = (carrier_of(fold, &drawn, a), carrier_of(fold, &drawn, b))
        else {
            continue;
        };
        if ca == cb {
            continue;
        }
        *pairs.entry((ca.min(cb), ca.max(cb))).or_default() += 1;
    }
    let mut out: Vec<Reroute> = pairs
        .into_iter()
        .map(|((from, to), count)| Reroute { from, to, count })
        .collect();
    out.sort_unstable_by(|x, y| {
        y.count
            .cmp(&x.count)
            .then(x.from.cmp(&y.from))
            .then(x.to.cmp(&y.to))
    });
    out
}

/// A line's width in points: one edge is thin, many are heavier, up to 3 points.
pub fn width_for(count: u32) -> f32 {
    (1.0 + (count.max(1) as f32).log2() * 0.5).min(3.0)
}

/// What to paint for the reroutes: segments and, where an edge stands for several, a
/// count at the middle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Painted {
    pub lines: Vec<([Pos2; 2], Stroke)>,
    pub counts: Vec<(Pos2, u32, Color32)>,
}

/// Where each rerouted line goes, given where each carrier is drawn (`locate`), the
/// selected node, and whether a node lies outside the active highlight (`dim`). A pair
/// with an end not drawn on screen is skipped. Pure, so a test reads it without a window.
pub fn layout(
    reroutes: &[Reroute],
    palette: &Palette,
    locate: &dyn Fn(u32) -> Option<Pos2>,
    selected: Option<u32>,
    dim: &dyn Fn(u32) -> bool,
) -> Painted {
    let mut out = Painted::default();
    for r in reroutes.iter().take(MAX_DRAWN) {
        let (Some(a), Some(b)) = (locate(r.from), locate(r.to)) else {
            continue;
        };
        let touches = selected.is_some_and(|s| s == r.from || s == r.to);
        let (rgb, alpha) = if touches {
            (palette.selection, SELECTED_ALPHA)
        } else {
            (palette.edge, BASE_ALPHA)
        };
        let alpha = if dim(r.from) && dim(r.to) {
            alpha * DIM
        } else {
            alpha
        };
        let color = to_color32(rgb).gamma_multiply(alpha);
        out.lines
            .push(([a, b], Stroke::new(width_for(r.count), color)));
        if r.count > 1 {
            out.counts.push((
                a.lerp(b, 0.5),
                r.count,
                palette.text.gamma_multiply(alpha.max(DIM)),
            ));
        }
    }
    out
}

/// Paints `reroutes` over the rendered galaxy in `rect`. Nothing on the CPU budget.
pub fn draw(ui: &egui::Ui, rect: Rect, galaxy: &Galaxy, reroutes: &[Reroute], palette: &Palette) {
    if reroutes.is_empty() || galaxy.budget() == crate::RenderBudget::Cpu {
        return;
    }
    let (frame, ppp) = frame_of(ui, rect, galaxy);
    let locate = |s: u32| place(galaxy, &frame, rect, ppp, Carrier::Node(s)).map(|(c, _)| c);
    let dim = |s: u32| dimmed(galaxy, Carrier::Node(s));
    let selected = galaxy.selection().map(|s| s.selected());
    let painted = layout(reroutes, palette, &locate, selected, &dim);
    let painter = ui.painter_at(rect);
    for (pts, stroke) in painted.lines {
        painter.line_segment(pts, stroke);
    }
    for (at, n, color) in painted.counts {
        painter.text(
            at,
            egui::Align2::CENTER_CENTER,
            n.to_string(),
            egui::FontId::proportional(COUNT_FONT_SIZE),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold::{Hierarchy, auto_expand, resolve};
    use crate::scene::{EdgeInput, NodeInput, SceneInput};

    fn node() -> NodeInput {
        NodeInput {
            position: [0.0; 3],
            size: 1.0,
            color: [0.5; 3],
        }
    }

    fn edge(a: u32, b: u32) -> EdgeInput {
        EdgeInput {
            source: a,
            target: b,
            color: [0.5; 3],
            intensity: 0.2,
        }
    }

    /// Roots 0 and 1; 0 holds 2, 3; 1 holds 4, 5. Edges: 2-4, 3-4, 5-2 (between the
    /// parents), 2-3 (inside parent 0), 0-1 (between the parents themselves).
    fn world() -> (Scene, Hierarchy) {
        let scene = Scene::new(SceneInput {
            nodes: (0..6).map(|_| node()).collect(),
            edges: vec![edge(2, 4), edge(3, 4), edge(5, 2), edge(2, 3), edge(0, 1)],
        })
        .expect("scene");
        let mut h = Hierarchy::default();
        h.set(0, None, 0);
        h.set(1, None, 1);
        for (s, p) in [(2, 0), (3, 0), (4, 1), (5, 1)] {
            assert!(h.set(s, Some(p), u64::from(s)));
        }
        (scene, h)
    }

    fn fold_with(h: &Hierarchy, open: &[u32]) -> Fold {
        let auto = auto_expand(h, |_| true, 2);
        let overrides = open.iter().map(|&s| (s, true)).collect();
        resolve(h, |_| true, &auto, &overrides)
    }

    fn drawn_by(fold: &Fold) -> impl Fn(u32) -> bool + '_ {
        |s| !fold.is_hidden(s)
    }

    #[test]
    fn edges_between_folded_parents_draw_once_per_pair_with_a_count() {
        let (scene, h) = world();
        let fold = fold_with(&h, &[]);
        assert!(fold.is_hidden(2) && fold.is_hidden(4));
        let r = between_carriers(&scene, &fold, drawn_by(&fold));
        // Three child edges and the parents' own edge join the pair (0, 1); the edge
        // inside parent 0 joins nothing new.
        assert_eq!(
            r,
            vec![Reroute {
                from: 0,
                to: 1,
                count: 3
            }]
        );
    }

    #[test]
    fn unfolding_a_parent_returns_its_edges_to_their_own_ends() {
        let (scene, h) = world();
        // Parent 1 open: its children are drawn, parent 0 stays folded around 2 and 3.
        let fold = fold_with(&h, &[1]);
        let r = between_carriers(&scene, &fold, drawn_by(&fold));
        assert_eq!(
            r,
            vec![
                Reroute {
                    from: 0,
                    to: 4,
                    count: 2
                },
                Reroute {
                    from: 0,
                    to: 5,
                    count: 1
                },
            ]
        );
        // Everything open: every edge has both ends drawn, so nothing is rerouted.
        let fold = fold_with(&h, &[0, 1]);
        assert!(between_carriers(&scene, &fold, drawn_by(&fold)).is_empty());
    }

    #[test]
    fn a_dead_edge_and_a_node_the_cap_left_out_are_not_rerouted() {
        let (mut scene, h) = world();
        let fold = fold_with(&h, &[]);
        let e = scene.insert_edge(edge(3, 5)).expect("edge");
        scene.remove_edge(e).expect("remove");
        let none_drawn = |_: u32| false;
        assert!(between_carriers(&scene, &fold, none_drawn).is_empty());
        // The dead edge adds nothing to the pair.
        let r = between_carriers(&scene, &fold, drawn_by(&fold));
        assert_eq!(r.iter().map(|r| r.count).sum::<u32>(), 3);
    }

    #[test]
    fn layout_marks_the_selection_dims_outside_a_highlight_and_counts_many() {
        let pal = Palette::default();
        let reroutes = [
            Reroute {
                from: 0,
                to: 1,
                count: 3,
            },
            Reroute {
                from: 1,
                to: 2,
                count: 1,
            },
        ];
        let at = |s: u32| Some(Pos2::new(10.0 * s as f32, 0.0));
        let plain = layout(&reroutes, &pal, &at, None, &|_| false);
        assert_eq!(plain.lines.len(), 2);
        assert_eq!(plain.counts.len(), 1, "only the shared pair shows a count");
        assert_eq!(plain.counts[0].0, Pos2::new(5.0, 0.0));
        assert_eq!(plain.counts[0].1, 3);
        assert!(plain.lines[0].1.width > plain.lines[1].1.width);

        let sel = layout(&reroutes, &pal, &at, Some(0), &|_| false);
        assert_ne!(
            sel.lines[0].1.color, plain.lines[0].1.color,
            "cyan on touch"
        );
        assert_eq!(sel.lines[1].1.color, plain.lines[1].1.color);

        let dim = layout(&reroutes, &pal, &at, None, &|_| true);
        assert!(dim.lines[0].1.color.a() < plain.lines[0].1.color.a());

        let gone = |s: u32| (s != 1).then(|| Pos2::new(s as f32, 0.0));
        assert!(
            layout(&reroutes, &pal, &gone, None, &|_| false)
                .lines
                .is_empty()
        );
    }
}
