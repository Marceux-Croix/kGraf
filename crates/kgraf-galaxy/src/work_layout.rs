//! Where an expanded work node's children sit (pure; no scene, no GPU).
//!
//! A work node rests at its anchor, a pure function of its key
//! ([`crate::project::work_anchor`]). When the user expands one, its children leave
//! their anchors and sit on a ring around it; when it folds, they return. Only the
//! children of expanded nodes get a place other than their anchor, so expanding a
//! node moves no other node (decision 0015: a place derives from identity, never from a
//! solve over the whole graph).
//!
//! - Children are ordered by key, so the same plan gives the same places on every run.
//! - A top-level parent gets a full ring; a nested parent gets the half ring that faces
//!   away from its own parent, so grandchildren do not crowd the parent's siblings.
//! - The ring radius grows with the child count so neighbors on it stay at least
//!   [`CHILD_GAP`] apart, and never falls under [`MIN_RING`].
//!
//! Rings of different expanded nodes are not checked against each other: two rings can
//! touch when their parents are closer than their radii. Anchors are hashed, so that is
//! rare, and a node never moves to fix it.

use std::collections::HashMap;

/// Least center distance between two nodes on one ring (work nodes are drawn at
/// [`crate::project::WORK_SIZE`]; this leaves room for the card border and status dot).
pub const CHILD_GAP: f32 = 42.0;
/// Least ring radius: keeps one or two children clear of their parent.
pub const MIN_RING: f32 = 56.0;

/// One work node as the layout reads it.
#[derive(Debug, Clone)]
pub struct WorkItem<'a> {
    pub slot: u32,
    /// Orders siblings; the plan key.
    pub key: &'a str,
    /// The work node it hangs under, when the plan draws one.
    pub parent: Option<u32>,
    /// Where it rests when its parent is folded.
    pub anchor: [f32; 3],
}

/// The place of every work node: its anchor, except children of expanded nodes, which
/// sit on their parent's ring. `expanded` says whether a node shows its children.
pub fn place(items: &[WorkItem<'_>], expanded: impl Fn(u32) -> bool) -> HashMap<u32, [f32; 3]> {
    let mut at: HashMap<u32, [f32; 3]> = items.iter().map(|i| (i.slot, i.anchor)).collect();
    let mut kids: HashMap<u32, Vec<&WorkItem<'_>>> = HashMap::new();
    for i in items {
        if let Some(p) = i.parent
            && at.contains_key(&p)
        {
            kids.entry(p).or_default().push(i);
        }
    }
    for k in kids.values_mut() {
        k.sort_unstable_by(|a, b| a.key.cmp(b.key));
    }
    // Top down from the nodes with no drawn parent, so a parent's place is final before
    // its children are placed. A cycle has no root and stays at its anchors. The
    // children of a folded node rest at their anchors, and so do their own children.
    let mut stack: Vec<(u32, Option<[f32; 3]>)> = items
        .iter()
        .filter(|i| i.parent.is_none_or(|p| !at.contains_key(&p)))
        .map(|i| (i.slot, None))
        .collect();
    while let Some((slot, from)) = stack.pop() {
        let Some(children) = kids.get(&slot) else {
            continue;
        };
        if !expanded(slot) {
            continue;
        }
        let here = at[&slot];
        for (child, p) in children.iter().zip(ring(here, from, children.len())) {
            at.insert(child.slot, p);
        }
        stack.extend(children.iter().map(|c| (c.slot, Some(here))));
    }
    at
}

/// `n` places around `center`. `from` is the place of the center's own parent: the ring
/// is then the half facing away from it.
fn ring(center: [f32; 3], from: Option<[f32; 3]>, n: usize) -> Vec<[f32; 3]> {
    if n == 0 {
        return Vec::new();
    }
    let (arc, mid) = match from {
        None => (std::f32::consts::TAU, 0.0),
        Some(f) => {
            let (dx, dy) = (center[0] - f[0], center[1] - f[1]);
            let out = if dx == 0.0 && dy == 0.0 {
                0.0
            } else {
                dy.atan2(dx)
            };
            (std::f32::consts::PI, out)
        }
    };
    // Neighbors are one chord apart: 2 r sin(step / 2). Solve for the least r.
    let step = arc / n as f32;
    let radius = if n > 1 {
        CHILD_GAP / (2.0 * (step / 2.0).sin())
    } else {
        MIN_RING
    }
    .max(MIN_RING);
    (0..n)
        .map(|i| {
            let angle = if from.is_none() {
                mid + step * i as f32
            } else {
                // Centered on `mid`, ends inset half a step.
                mid - arc / 2.0 + step * (i as f32 + 0.5)
            };
            [
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
                center[2],
            ]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(slot: u32, key: &str, parent: Option<u32>, x: f32) -> WorkItem<'_> {
        WorkItem {
            slot,
            key,
            parent,
            anchor: [x, 0.0, 260.0],
        }
    }

    fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    fn keys(prefix: &str, n: u32) -> Vec<String> {
        (0..n).map(|i| format!("{prefix}{i:02}")).collect()
    }

    fn family<'a>(names: &'a [String]) -> Vec<WorkItem<'a>> {
        let mut v = vec![item(0, "p", None, 0.0), item(100, "other", None, 500.0)];
        for (i, k) in names.iter().enumerate() {
            v.push(item(1 + i as u32, k, Some(0), 1000.0 + 10.0 * i as f32));
        }
        v
    }

    #[test]
    fn a_folded_tree_rests_at_its_anchors() {
        let names = keys("p/c", 5);
        let v = family(&names);
        let at = place(&v, |_| false);
        for i in &v {
            assert_eq!(at[&i.slot], i.anchor);
        }
    }

    #[test]
    fn expanding_moves_only_the_children_of_the_expanded_node() {
        let names = keys("p/c", 5);
        let v = family(&names);
        let folded = place(&v, |_| false);
        let open = place(&v, |s| s == 0);
        for i in &v {
            let is_child = i.parent == Some(0);
            assert_eq!(
                open[&i.slot] == folded[&i.slot],
                !is_child,
                "slot {} child={is_child}",
                i.slot
            );
        }
        // Byte-identical for everything else, not merely close.
        assert_eq!(open[&0].map(f32::to_bits), folded[&0].map(f32::to_bits));
        assert_eq!(open[&100].map(f32::to_bits), folded[&100].map(f32::to_bits));
    }

    #[test]
    fn children_sit_near_the_parent_and_clear_of_each_other_for_any_count() {
        for n in [1u32, 2, 3, 7, 24, 60] {
            let names = keys("p/c", n);
            let v = family(&names);
            let at = place(&v, |s| s == 0);
            let parent = at[&0];
            let kids: Vec<[f32; 3]> = (1..=n).map(|s| at[&s]).collect();
            for (i, &a) in kids.iter().enumerate() {
                assert!(dist(a, parent) >= CHILD_GAP, "n={n}: clear of the parent");
                assert!(dist(a, parent) < 20.0 * CHILD_GAP, "n={n}: near the parent");
                for &b in &kids[i + 1..] {
                    assert!(dist(a, b) >= CHILD_GAP - 0.01, "n={n}: {a:?} {b:?}");
                }
            }
        }
    }

    #[test]
    fn nested_children_face_away_from_the_grandparent_and_clear_each_other() {
        let names = keys("p/a/", 6);
        let mut v = vec![item(0, "p", None, 0.0), item(1, "p/a", Some(0), 900.0)];
        for (i, k) in names.iter().enumerate() {
            v.push(item(10 + i as u32, k, Some(1), 700.0));
        }
        let at = place(&v, |s| s <= 1);
        let (gp, p) = (at[&0], at[&1]);
        let out = [p[0] - gp[0], p[1] - gp[1]];
        let kids: Vec<[f32; 3]> = (10..16).map(|s| at[&s]).collect();
        for (i, &a) in kids.iter().enumerate() {
            let d = [a[0] - p[0], a[1] - p[1]];
            assert!(d[0] * out[0] + d[1] * out[1] > 0.0, "{a:?} faces outward");
            assert!(dist(a, p) >= CHILD_GAP);
            for &b in &kids[i + 1..] {
                assert!(dist(a, b) >= CHILD_GAP - 0.01);
            }
        }
    }

    #[test]
    fn input_order_does_not_change_the_places() {
        let names = keys("p/c", 9);
        let v = family(&names);
        let mut r = v.clone();
        r.reverse();
        assert_eq!(place(&v, |s| s == 0), place(&r, |s| s == 0));
    }

    #[test]
    fn a_cycle_stays_at_its_anchors() {
        let v = vec![item(0, "a", Some(1), 0.0), item(1, "b", Some(0), 90.0)];
        let at = place(&v, |_| true);
        assert_eq!(at[&0], v[0].anchor);
        assert_eq!(at[&1], v[1].anchor);
    }
}
