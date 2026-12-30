//! The catalog of this crate's failpoints (`kgraf_core::failpoint`).
//!
//! Each name is passed once, as a literal, to `kgraf_core::failpoint::check`
//! at the step it names; a guard test checks that every name here is wired
//! exactly once and fired by a test. Release builds compile every point out.
//!
//! Run state (`store.rs`), scope: the run id.
//! - `run_state.save.before_write`: before the record and mirror transaction.
//! - `run_state.save.after_write`: after that transaction committed.
//! - `run_state.active.set` / `run_state.active.clear`: before the resume
//!   marker is written or cleared.
//! - `run_state.resume.mirror`: on resume, after the record is read and
//!   before a stale plan mirror is written again.
//!
//! Landing (`land_flow.rs`), scope: the run branch (`kgraf/<run>`).
//! - `land.journal.before_write`: the merge commit is built, the journal is
//!   not yet saved; no ref has moved.
//! - `land.journal.after_write`: the journal is saved, no ref has moved.
//! - `land.move.before`: right before the target ref moves.
//! - `land.move.after`: the target moved; the journal does not say so yet.
//! - `land.target_moved.before_write`: before the journal records the move.
//! - `land.fold.before`: the move is recorded; the run branch is not folded.
//! - `land.close.before_write`: folded; the journal is not closed yet.

/// Every failpoint this crate passes.
pub const CATALOG: &[&str] = &[
    "run_state.save.before_write",
    "run_state.save.after_write",
    "run_state.active.set",
    "run_state.active.clear",
    "run_state.resume.mirror",
    "land.journal.before_write",
    "land.journal.after_write",
    "land.move.before",
    "land.move.after",
    "land.target_moved.before_write",
    "land.fold.before",
    "land.close.before_write",
];
