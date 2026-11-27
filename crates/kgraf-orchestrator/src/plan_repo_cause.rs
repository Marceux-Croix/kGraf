//! Whether a repository refusal of a change's plan (`plan_repo`) is the
//! doing of the contract the change started while its delta streamed.
//!
//! The repository checks report text only, so the cause is found the way
//! [`crate::delta::streamed_cause`] finds it for the plan checks: the plan is
//! checked again without the started contract, and the contract is named
//! when the plan then passes. Both passes read the checkout through one
//! [`ReadOnce`], so a file a worker writes between them cannot change the
//! answer: each file is read once and both passes see that read.
//!
//! When the started contract is one of two causes (it and another contract
//! both break a rule only together), removing it lets the plan pass, so it is
//! named. The only effect is that a later cut of it is not counted against
//! the planner route.

use crate::delta::RecordedChange;
use crate::plan::{ContractSpec, PlanError};
use crate::plan_repo::{RepoView, refusal};
use std::cell::RefCell;
use std::collections::HashMap;

/// A view of `inner` that reads each file once: later reads return the
/// first answer.
struct ReadOnce<'a> {
    inner: &'a dyn RepoView,
    exists: RefCell<HashMap<String, bool>>,
    reads: RefCell<HashMap<String, Option<String>>>,
}

impl<'a> ReadOnce<'a> {
    fn new(inner: &'a dyn RepoView) -> Self {
        Self {
            inner,
            exists: RefCell::new(HashMap::new()),
            reads: RefCell::new(HashMap::new()),
        }
    }
}

impl RepoView for ReadOnce<'_> {
    fn exists(&self, rel: &str) -> bool {
        *self
            .exists
            .borrow_mut()
            .entry(rel.to_owned())
            .or_insert_with(|| self.inner.exists(rel))
    }

    fn read(&self, rel: &str) -> Option<String> {
        self.reads
            .borrow_mut()
            .entry(rel.to_owned())
            .or_insert_with(|| self.inner.read(rel))
            .clone()
    }
}

/// The first repository refusal of `specs` (change `change`'s merged plan),
/// and whether the change's streamed contract is its cause.
pub(crate) fn refusal_and_stream_cause(
    specs: &[ContractSpec],
    change: &RecordedChange,
    repo: &dyn RepoView,
) -> Option<(PlanError, bool)> {
    let once = ReadOnce::new(repo);
    let refused = refusal(specs, &[], &once)?;
    let by_stream = !crate::delta::streamed_cause(specs, change, |others, _| {
        refusal(others, &[], &once).is_none()
    })
    .is_empty();
    Some((refused, by_stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::delta::ChangeSource;
    use crate::run_state::WriteTarget;
    use std::cell::Cell;

    /// A checkout in memory that counts its reads.
    #[derive(Default)]
    struct Fake {
        files: HashMap<String, String>,
        reads: Cell<usize>,
    }

    impl RepoView for Fake {
        fn exists(&self, rel: &str) -> bool {
            self.files.contains_key(rel)
        }
        fn read(&self, rel: &str) -> Option<String> {
            self.reads.set(self.reads.get() + 1);
            self.files.get(rel).cloned()
        }
    }

    fn spec(id: &str, acceptance: &str, writes: &[&str]) -> ContractSpec {
        ContractSpec {
            check: None,
            id: id.into(),
            instruction: format!("do {id}"),
            acceptance: acceptance.into(),
            writes: writes
                .iter()
                .map(|p| WriteTarget {
                    path: (*p).into(),
                    node: None,
                })
                .collect(),
            depends_on: vec![],
            slices: vec![],
            tools: vec![],
            route: None,
            attempts: 1,
            task_kind: None,
        }
    }

    /// `d1.ws` writes a workspace whose member `wcl/Cargo.toml` only `d1.bin`
    /// writes, and accepts on `cargo test --workspace`, which loads every
    /// member: refused for `d1.ws`, which does not depend on `d1.bin`.
    fn plan() -> Vec<ContractSpec> {
        let mut ws = spec(
            "d1.ws",
            "Run `cargo test --workspace` locally; it must pass.",
            &["Cargo.toml", "wcl-core/Cargo.toml", "wcl-core/src/lib.rs"],
        );
        ws.instruction = "Create the Cargo workspace at the repository root with `Cargo.toml` \
                          specifying members `[\"wcl-core\", \"wcl\"]`. Create the `wcl-core` \
                          library crate."
            .into();
        vec![
            ws,
            spec(
                "d1.bin",
                "cargo build",
                &["wcl/Cargo.toml", "wcl/src/main.rs"],
            ),
            spec("d1.doc", "cargo build", &["docs/notes.rs"]),
        ]
    }

    fn change_with_stream(streamed: &ContractSpec) -> RecordedChange {
        let mut c = RecordedChange::received(1, ChangeSource::Change, "t", None, 0, 0);
        c.streamed = Some(streamed.clone());
        c
    }

    #[test]
    fn a_repository_refusal_the_started_contract_causes_names_it() {
        let specs = plan();
        let repo = Fake::default();
        let (why, by_stream) =
            refusal_and_stream_cause(&specs, &change_with_stream(&specs[0]), &repo)
                .expect("refused");
        assert!(why.to_string().contains("d1.ws"), "{why}");
        assert!(by_stream, "the plan passes without the started `d1.ws`");
    }

    #[test]
    fn a_repository_refusal_another_contract_causes_does_not_name_it() {
        let specs = plan();
        let repo = Fake::default();
        let (_, by_stream) =
            refusal_and_stream_cause(&specs, &change_with_stream(&specs[2]), &repo)
                .expect("refused");
        assert!(!by_stream, "`d1.doc` has nothing to do with the refusal");
        // No streamed contract: nothing is named.
        let plain = RecordedChange::received(1, ChangeSource::Change, "t", None, 0, 0);
        let (_, by_stream) = refusal_and_stream_cause(&specs, &plain, &repo).expect("refused");
        assert!(!by_stream);
    }

    #[test]
    fn both_passes_see_one_read_of_each_file() {
        let mut repo = Fake::default();
        repo.files
            .insert("wcl-core/src/lib.rs".into(), "pub fn f() {}\n".into());
        let once = ReadOnce::new(&repo);
        assert_eq!(
            once.read("wcl-core/src/lib.rs"),
            once.read("wcl-core/src/lib.rs")
        );
        assert_eq!(once.read("absent.rs"), None);
        once.read("absent.rs");
        assert_eq!(repo.reads.get(), 2, "each file read once");
    }
}
