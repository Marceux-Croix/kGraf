//! Named fault points on persistence steps, for crash and error tests.
//!
//! A step that writes durable state (a run record, a landing journal, a ref
//! move) calls [`check`] with its catalogued name and a scope (the run id or
//! the attempt name). In a build without this crate's `test-support` feature
//! (every release build) [`check`] is an inlined `Ok(())` and the registry
//! does not exist, so the points cost nothing and cannot fire.
//!
//! In a test build, [`arm`] makes the next pass through one point, for one
//! scope, return a [`Fault`]. It fires once and then disarms, so the test can
//! "restart" (drop its in-memory state, reopen what is on disk) and resume
//! through the same point. A fault placed between two durable writes models a
//! kill at that instant: everything before it is on disk, nothing after it is.
//!
//! The scope keeps tests that run in parallel apart: a point armed for run
//! `r-a` never fires for run `r-b`. The registry is process-wide only so a
//! point reached on a blocking-pool thread still sees what a test armed on its
//! own thread; it exists only in test builds.
//!
//! Method from Omnigraph's named failpoints (MIT, `ModernRelay/omnigraph`,
//! `crates/omnigraph-seams`): each crate lists its points in a catalog, and a
//! guard test fires every catalogued point. The `fail` crate was not taken:
//! its points are global by name with no scope, so parallel tests would
//! trip each other, and it needs a feature flag on every crate that uses it.

/// A fault fired at a named point.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("injected fault at failpoint `{name}`")]
pub struct Fault {
    pub name: &'static str,
}

/// Pass the point `name` for `scope`. `Err` only when a test armed it.
#[inline(always)]
pub fn check(name: &'static str, scope: &str) -> Result<(), Fault> {
    #[cfg(any(test, feature = "test-support"))]
    {
        registry::take(name, scope)
    }
    #[cfg(not(any(test, feature = "test-support")))]
    {
        let _ = (name, scope);
        Ok(())
    }
}

#[cfg(any(test, feature = "test-support"))]
pub use registry::{Armed, arm, fired};

#[cfg(any(test, feature = "test-support"))]
mod registry {
    use super::Fault;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Point {
        armed: bool,
        fired: u32,
    }

    /// (name, scope) -> state. Test builds only (see the module doc).
    static POINTS: Mutex<BTreeMap<(&'static str, String), Point>> = Mutex::new(BTreeMap::new());

    fn points() -> std::sync::MutexGuard<'static, BTreeMap<(&'static str, String), Point>> {
        // A test that panicked while holding the lock left valid data.
        POINTS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn take(name: &'static str, scope: &str) -> Result<(), Fault> {
        let mut points = points();
        match points.get_mut(&(name, scope.to_owned())) {
            Some(p) if p.armed => {
                p.armed = false;
                p.fired += 1;
                Err(Fault { name })
            }
            _ => Ok(()),
        }
    }

    /// Arms `name` for `scope` until it fires once or the guard drops.
    #[must_use = "the point disarms when the guard drops"]
    pub struct Armed {
        name: &'static str,
        scope: String,
    }

    impl Armed {
        /// Whether the point has fired since it was armed.
        pub fn fired(&self) -> bool {
            fired(self.name, &self.scope) > 0
        }
    }

    impl Drop for Armed {
        fn drop(&mut self) {
            points().remove(&(self.name, std::mem::take(&mut self.scope)));
        }
    }

    /// Make the next pass through `name` for `scope` fail.
    pub fn arm(name: &'static str, scope: &str) -> Armed {
        points().insert(
            (name, scope.to_owned()),
            Point {
                armed: true,
                fired: 0,
            },
        );
        Armed {
            name,
            scope: scope.to_owned(),
        }
    }

    /// How often `name` fired for `scope` while armed.
    pub fn fired(name: &'static str, scope: &str) -> u32 {
        points()
            .get(&(name, scope.to_owned()))
            .map_or(0, |p| p.fired)
    }
}

#[cfg(test)]
#[path = "failpoint_tests.rs"]
mod tests;
