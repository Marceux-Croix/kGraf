use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use super::*;

/// A `lib-<pkg>` unit with metadata hash `meta`, fingerprint `fp`, built at
/// second `at` (`None`: unknown), naming `deps`.
fn unit(pkg: &str, meta: &str, fp: u64, at: Option<u64>, deps: &[u64]) -> Unit {
    Unit {
        profile_dir: PathBuf::from("debug"),
        package: pkg.into(),
        meta: meta.into(),
        kind: format!("lib-{pkg}"),
        fingerprint: Some(fp),
        deps: deps.to_vec(),
        features: "[]".into(),
        profile: 1,
        compile_kind: 0,
        stamp: at.map(|s| UNIX_EPOCH + Duration::from_secs(s)),
    }
}

fn kept(units: &[Unit], cap: usize) -> Vec<String> {
    let mut v: Vec<String> = kept_metas(units, cap).unwrap().into_iter().collect();
    v.sort();
    v
}

#[test]
fn the_newest_variants_of_a_target_are_kept_and_older_ones_dropped() {
    let units: Vec<Unit> = (1..=5)
        .map(|i| unit("dep", &format!("m{i}"), i, Some(i * 10), &[]))
        .collect();
    assert_eq!(kept(&units, 3), ["m3", "m4", "m5"]);
    assert_eq!(kept(&units, 5).len(), 5, "at the cap, nothing is dropped");
}

#[test]
fn variants_of_different_targets_are_capped_apart() {
    let mut units = vec![
        unit("dep", "a1", 1, Some(1), &[]),
        unit("dep", "a2", 2, Some(2), &[]),
    ];
    let mut test = unit("dep", "t1", 3, Some(0), &[]);
    test.features = "[\"dev\"]".into();
    units.push(test);
    let mut check = unit("dep", "c1", 4, Some(0), &[]);
    check.profile = 2;
    units.push(check);
    let mut other = unit("dep", "r1", 5, Some(0), &[]);
    other.profile_dir = PathBuf::from("release");
    units.push(other);
    assert_eq!(kept(&units, 1), ["a2", "c1", "r1", "t1"]);
}

/// After a revert, cargo reuses an old dependency variant and writes only
/// the unit rebuilt on top of it: the old variant takes that unit's time.
#[test]
fn a_reused_dependency_takes_the_time_of_what_was_built_on_it() {
    let units = vec![
        unit("dep", "old", 1, Some(10), &[]),
        unit("dep", "mid", 2, Some(20), &[]),
        unit("dep", "new", 3, Some(30), &[]),
        unit("app", "top", 9, Some(40), &[1]),
    ];
    assert_eq!(kept(&units, 2), ["new", "old", "top"]);
}

#[test]
fn what_was_built_against_a_dropped_variant_is_dropped() {
    let units = vec![
        unit("dep", "d1", 1, Some(10), &[]),
        unit("dep", "d2", 2, Some(20), &[]),
        // Built against d1 but newer than d1; d1's time becomes 15.
        unit("mid", "x1", 3, Some(15), &[1]),
        unit("mid", "x2", 4, Some(25), &[2]),
        unit("top", "y1", 5, Some(16), &[3]),
    ];
    assert_eq!(kept(&units, 1), ["d2", "x2"]);
}

#[test]
fn an_unknown_time_counts_as_newest() {
    let units = vec![
        unit("dep", "known", 1, Some(99), &[]),
        unit("dep", "unknown", 2, None, &[]),
    ];
    assert_eq!(kept(&units, 1), ["unknown"]);
}

#[test]
fn ties_are_broken_by_hash_not_by_order() {
    let a = vec![
        unit("dep", "b", 1, Some(5), &[]),
        unit("dep", "a", 2, Some(5), &[]),
    ];
    let mut b = a.clone();
    b.reverse();
    assert_eq!(kept(&a, 1), kept(&b, 1));
}

#[test]
fn a_hash_is_kept_while_any_unit_under_it_is_kept() {
    let mut build_script = unit("dep", "m1", 1, Some(1), &[]);
    build_script.kind = "build-script-build-script-build".into();
    let units = vec![
        build_script,
        unit("dep", "m1", 2, Some(1), &[]),
        unit("dep", "m2", 3, Some(2), &[]),
    ];
    assert_eq!(kept(&units, 1), ["m1", "m2"]);
}

#[test]
fn records_that_form_a_cycle_are_refused() {
    let units = vec![
        unit("a", "m1", 1, Some(1), &[2]),
        unit("b", "m2", 2, Some(1), &[1]),
    ];
    let why = kept_metas(&units, 3).unwrap_err();
    assert!(why.contains("cycle"), "{why}");
}

#[test]
fn a_long_chain_is_ordered_without_recursion() {
    let n = 200_000u64;
    let units: Vec<Unit> = (1..=n)
        .map(|i| {
            let deps: Vec<u64> = if i > 1 { vec![i - 1] } else { vec![] };
            unit(&format!("p{i}"), &format!("m{i}"), i, Some(i), &deps)
        })
        .collect();
    assert_eq!(kept_metas(&units, 1).unwrap().len(), n as usize);
}
