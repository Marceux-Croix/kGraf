//! Search focus ranking: a pure re-order of a query's hits by how the name matches
//! the query, then by how near each hit sits to where the user is looking.
//!
//! Tiers, best first: the name equals the query, starts with it, contains it, or
//! holds its letters in order (fuzzy). A hit whose name is unknown, or that matched
//! on something other than its name, is [`Tier::Other`]: it follows every named
//! tier and keeps its score order, because distance says nothing about it.
//! Within a named tier the hit nearer to the focus comes first; a tie falls back to
//! the search score, then to the slot, so the order is the same on every run.
//!
//! No scene, no GPU: positions arrive as plain points.

use std::cmp::Ordering;

/// How well a name matches the query text. Lower is better.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Tier {
    Exact,
    Prefix,
    Substring,
    Fuzzy,
    Other,
}

/// The tier of `name` for `query`. Both compare case-insensitively. An empty query
/// matches nothing by name.
pub fn tier(name: &str, query: &str) -> Tier {
    let (name, query) = (name.to_lowercase(), query.to_lowercase());
    if query.is_empty() {
        return Tier::Other;
    }
    if name == query {
        Tier::Exact
    } else if name.starts_with(&query) {
        Tier::Prefix
    } else if name.contains(&query) {
        Tier::Substring
    } else if is_subsequence(&query, &name) {
        Tier::Fuzzy
    } else {
        Tier::Other
    }
}

/// Whether the characters of `needle` occur in `hay` in order.
fn is_subsequence(needle: &str, hay: &str) -> bool {
    let mut h = hay.chars();
    needle.chars().all(|c| h.any(|x| x == c))
}

/// One hit as the ranking reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub slot: u32,
    /// The search score; higher is better.
    pub score: i32,
    pub tier: Tier,
    /// Where it is drawn, when known.
    pub position: Option<[f32; 3]>,
}

fn distance_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}

/// Orders `candidates` best first. Without a `focus`, or for a hit with no position,
/// distance does not count (a hit with no position follows the placed ones of its tier).
pub fn rank(candidates: &mut [Candidate], focus: Option<[f32; 3]>) {
    let dist = |c: &Candidate| match (focus, c.position) {
        (Some(f), Some(p)) if c.tier != Tier::Other => Some(distance_sq(f, p)),
        _ => None,
    };
    candidates.sort_by(|a, b| {
        a.tier
            .cmp(&b.tier)
            .then_with(|| match (dist(a), dist(b)) {
                (Some(x), Some(y)) => x.total_cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            })
            .then(b.score.cmp(&a.score))
            .then(a.slot.cmp(&b.slot))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(slot: u32, score: i32, name: &str, query: &str, x: f32) -> Candidate {
        Candidate {
            slot,
            score,
            tier: tier(name, query),
            position: Some([x, 0.0, 0.0]),
        }
    }

    fn order(v: &[Candidate]) -> Vec<u32> {
        v.iter().map(|c| c.slot).collect()
    }

    #[test]
    fn tiers_run_exact_prefix_substring_fuzzy() {
        assert_eq!(tier("parse", "parse"), Tier::Exact);
        assert_eq!(tier("Parse", "pARSE"), Tier::Exact);
        assert_eq!(tier("parse_config", "parse"), Tier::Prefix);
        assert_eq!(tier("try_parse", "parse"), Tier::Substring);
        assert_eq!(tier("p_a_r_s_e", "parse"), Tier::Fuzzy);
        assert_eq!(tier("render", "parse"), Tier::Other);
        assert_eq!(tier("anything", ""), Tier::Other);
        assert!(Tier::Exact < Tier::Prefix && Tier::Prefix < Tier::Substring);
        assert!(Tier::Substring < Tier::Fuzzy && Tier::Fuzzy < Tier::Other);
    }

    #[test]
    fn a_better_tier_beats_a_nearer_hit_with_a_higher_score() {
        let q = "parse";
        let mut v = vec![
            c(1, 99, "p_a_r_s_e", q, 0.0),
            c(2, 1, "try_parse", q, 1.0),
            c(3, 1, "parse_x", q, 50.0),
            c(4, 1, "parse", q, 90.0),
        ];
        rank(&mut v, Some([0.0, 0.0, 0.0]));
        assert_eq!(order(&v), vec![4, 3, 2, 1]);
    }

    #[test]
    fn within_a_tier_the_nearer_hit_first_and_the_focus_moves_the_order() {
        let q = "parse";
        let make = || {
            vec![
                c(1, 10, "parse_a", q, 0.0),
                c(2, 99, "parse_b", q, 10.0),
                c(3, 50, "parse_c", q, 100.0),
            ]
        };
        let mut v = make();
        rank(&mut v, Some([0.0, 0.0, 0.0]));
        assert_eq!(order(&v), vec![1, 2, 3]);
        let mut v = make();
        rank(&mut v, Some([100.0, 0.0, 0.0]));
        assert_eq!(order(&v), vec![3, 2, 1]);
    }

    #[test]
    fn without_a_focus_the_score_decides_within_a_tier() {
        let q = "parse";
        let mut v = vec![c(1, 10, "parse_a", q, 0.0), c(2, 99, "parse_b", q, 10.0)];
        rank(&mut v, None);
        assert_eq!(order(&v), vec![2, 1]);
    }

    #[test]
    fn other_hits_follow_the_named_tiers_in_score_order_whatever_their_distance() {
        let q = "parse";
        let mut v = vec![
            c(1, 5, "render", q, 0.0),
            c(2, 9, "render", q, 500.0),
            c(3, 1, "p_a_r_s_e", q, 500.0),
        ];
        rank(&mut v, Some([0.0, 0.0, 0.0]));
        assert_eq!(order(&v), vec![3, 2, 1]);
    }

    #[test]
    fn a_hit_with_no_position_follows_the_placed_ones_of_its_tier() {
        let q = "parse";
        let mut none = c(1, 99, "parse_a", q, 0.0);
        none.position = None;
        let mut v = vec![none, c(2, 1, "parse_b", q, 1000.0)];
        rank(&mut v, Some([0.0, 0.0, 0.0]));
        assert_eq!(order(&v), vec![2, 1]);
    }

    #[test]
    fn equal_everything_orders_by_slot() {
        let q = "parse";
        let mut v = vec![c(7, 1, "parse_a", q, 3.0), c(2, 1, "parse_b", q, 3.0)];
        rank(&mut v, Some([0.0, 0.0, 0.0]));
        assert_eq!(order(&v), vec![2, 7]);
    }
}
