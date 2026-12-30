//! The variant cap: which recorded units a kept build folder keeps when one
//! target has more variants than [`VARIANT_CAP`].
//!
//! A target is a key of (profile folder, package, unit kind, features,
//! profile, compile kind). Its variants differ only by what they were built
//! against: a changed dependency version, source or flag gives the same key a
//! new metadata hash, and cargo never removes the old one. Per key, the
//! [`VARIANT_CAP`] newest variants are kept and the rest are dropped.
//!
//! Recency: a unit's time is the newest of its hash file's modification time
//! and the times of the units that depend on it. Cargo writes the hash file
//! only when it builds the unit; a unit it reuses unchanged keeps its old
//! time, so a reused dependency takes the time of the newer unit built
//! against it. A unit whose time cannot be read counts as newest.
//!
//! Known risk (accepted, decision 0088): a variant that is current but was
//! last built before [`VARIANT_CAP`] newer variants of its key (a revert to
//! a state several dependency changes back, with nothing rebuilt on top of
//! it) is dropped, and the next build of that state compiles it again.
//!
//! A unit built against a dropped unit is dropped too: cargo rebuilds it once
//! its dependency is rebuilt. A metadata hash is removed only when every unit
//! recorded under it is dropped. Records whose dependencies form a cycle
//! (cargo writes none) are refused.

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use crate::cargo_fingerprints::Unit;

/// The variants kept per target.
pub const VARIANT_CAP: usize = 3;

/// The metadata hashes `units` keep under a cap of `cap` variants per
/// target, or why the records are refused. `units` must hold each
/// fingerprint at most once (`build_prune::current_metas` checks that).
pub fn kept_metas(units: &[Unit], cap: usize) -> Result<HashSet<String>, String> {
    let by_fp: HashMap<u64, usize> = units
        .iter()
        .enumerate()
        .filter_map(|(i, u)| u.fingerprint.map(|fp| (fp, i)))
        .collect();
    let deps: Vec<Vec<usize>> = units
        .iter()
        .map(|u| {
            u.deps
                .iter()
                .filter_map(|fp| by_fp.get(fp).copied())
                .collect()
        })
        .collect();
    let order = dependents_first(&deps)?;
    let time = effective_times(units, &deps, &order);
    let mut dropped = capped(units, &time, cap);
    // Dependencies before dependents: a unit built against a dropped one
    // is dropped.
    for &i in order.iter().rev() {
        if !dropped[i] && deps[i].iter().any(|&d| dropped[d]) {
            dropped[i] = true;
        }
    }
    let mut kept: HashSet<String> = HashSet::new();
    for (i, unit) in units.iter().enumerate() {
        if !dropped[i] {
            kept.insert(unit.meta.clone());
        }
    }
    Ok(kept)
}

/// The units in an order where each comes before every unit it depends on,
/// or an error when the records form a cycle.
fn dependents_first(deps: &[Vec<usize>]) -> Result<Vec<usize>, String> {
    let mut named = vec![0usize; deps.len()];
    for list in deps {
        for &d in list {
            named[d] += 1;
        }
    }
    let mut ready: Vec<usize> = (0..deps.len()).filter(|&i| named[i] == 0).collect();
    let mut order = Vec::with_capacity(deps.len());
    while let Some(i) = ready.pop() {
        order.push(i);
        for &d in &deps[i] {
            named[d] -= 1;
            if named[d] == 0 {
                ready.push(d);
            }
        }
    }
    if order.len() != deps.len() {
        return Err("the records' dependencies form a cycle".into());
    }
    Ok(order)
}

/// Each unit's time: the newest of its own and its dependents' (`None`:
/// unknown, which counts as newest).
fn effective_times(
    units: &[Unit],
    deps: &[Vec<usize>],
    order: &[usize],
) -> Vec<Option<SystemTime>> {
    let mut time: Vec<Option<SystemTime>> = units.iter().map(|u| u.stamp).collect();
    for &i in order {
        let t = time[i];
        for &d in &deps[i] {
            time[d] = newest(time[d], t);
        }
    }
    time
}

fn newest(a: Option<SystemTime>, b: Option<SystemTime>) -> Option<SystemTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        _ => None,
    }
}

/// For each unit, whether it is past the cap of its target.
fn capped(units: &[Unit], time: &[Option<SystemTime>], cap: usize) -> Vec<bool> {
    type Key<'a> = (&'a std::path::Path, &'a str, &'a str, &'a str, u64, u64);
    let mut by_key: HashMap<Key<'_>, Vec<usize>> = HashMap::new();
    for (i, u) in units.iter().enumerate() {
        let key = (
            u.profile_dir.as_path(),
            u.package.as_str(),
            u.kind.as_str(),
            u.features.as_str(),
            u.profile,
            u.compile_kind,
        );
        by_key.entry(key).or_default().push(i);
    }
    let mut dropped = vec![false; units.len()];
    for list in by_key.values_mut() {
        if list.len() <= cap {
            continue;
        }
        // Newest first; unknown time first of all; ties by hash, so the
        // choice does not depend on listing order.
        list.sort_by(|&a, &b| {
            let rank = |t: Option<SystemTime>| (t.is_some(), std::cmp::Reverse(t));
            rank(time[a])
                .cmp(&rank(time[b]))
                .then_with(|| units[a].meta.cmp(&units[b].meta))
        });
        for &i in &list[cap..] {
            dropped[i] = true;
        }
    }
    dropped
}

#[cfg(test)]
#[path = "variant_cap_tests.rs"]
mod tests;
