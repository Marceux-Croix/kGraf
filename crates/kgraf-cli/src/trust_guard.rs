//! The refusal of trust commands inside a sandboxed child.
//!
//! A sandboxed child carries `kgraf_sandbox::SANDBOXED_CHILD_ENV`. The
//! commands that change trust (allow rules, dependency consent, permission
//! grants, plan and gate approval) refuse when it is set, so a worker that
//! runs `kgraf allow` from its shell does not grant itself authority.
//!
//! This is defense in depth behind the sandbox, not the boundary: a worker can
//! unset a variable in its own shell. What keeps the stores out of a worker's
//! reach is the write confinement of the sandbox and the checks in the stores.
//! The marker covers a sandbox that is missing or partial.

use anyhow::{Result, bail};
use kgraf_sandbox::SANDBOXED_CHILD_ENV;

/// Refuse `what` when this process runs inside a sandboxed child.
pub fn refuse_in_sandbox(what: &str) -> Result<()> {
    refuse_if_marked(std::env::var_os(SANDBOXED_CHILD_ENV).is_some(), what)
}

/// Refuse `what` when `marked` is true. Split from [`refuse_in_sandbox`] so a
/// test does not set a process-wide variable.
pub fn refuse_if_marked(marked: bool, what: &str) -> Result<()> {
    if marked {
        bail!(
            "refused: {what} changes what kGraf trusts, and this command runs inside a \
             sandboxed worker shell ({SANDBOXED_CHILD_ENV} is set). Run it yourself, outside \
             the worker."
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_process_is_refused_and_the_message_names_why() {
        let err = refuse_if_marked(true, "`kgraf allow`").expect_err("refused");
        let text = err.to_string();
        assert!(text.contains("`kgraf allow`"), "{text}");
        assert!(text.contains(SANDBOXED_CHILD_ENV), "{text}");
    }

    #[test]
    fn an_unmarked_process_is_let_through() {
        refuse_if_marked(false, "`kgraf allow`").expect("allowed");
    }
}
