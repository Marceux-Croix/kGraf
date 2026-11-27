//! The worker-brief notice for slice names that matched several graph nodes.

use crate::run_state::OpenContract;
use kgraf_graph::NodeRecord;

/// The notice for `name` matching `found`, several nodes: the count and each
/// candidate's qualified name and file, so the planner's spelling can be made
/// exact.
pub(crate) fn ambiguity(name: &str, found: &[NodeRecord]) -> String {
    format!(
        "graph lookup `{name}` matches {} nodes and none was given: {}",
        found.len(),
        found
            .iter()
            .map(|n| format!("{} ({}:{})", n.qualified_name, n.path, n.start_line))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// A section for the worker's brief naming each slice the plan asked for that
/// matched several nodes, with the candidates. None of them was given, so the
/// worker knows its slices are incomplete and can ask for one with
/// `graph_slice` by a qualified name. Empty when no name was ambiguous.
pub fn slice_notice_brief(c: &OpenContract) -> String {
    if c.slice_ambiguities.is_empty() {
        return String::new();
    }
    let mut s = String::from(
        "\n\nNotice: some slices the plan named matched several symbols, so none of them was \
         given. Ask for the one you need with the graph_slice tool by a qualified name:",
    );
    for a in &c.slice_ambiguities {
        s.push_str("\n- ");
        s.push_str(a);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_core::TaskId;

    fn contract() -> OpenContract {
        OpenContract::planned("c1", TaskId::new("t1"), "do it", "ok")
    }

    #[test]
    fn no_ambiguity_adds_nothing() {
        assert_eq!(slice_notice_brief(&contract()), "");
    }

    #[test]
    fn each_ambiguity_is_listed() {
        let mut c = contract();
        c.slice_ambiguities = vec!["`run` matches 2 nodes: a.run (a.rs:1), b.run (b.rs:1)".into()];
        let text = slice_notice_brief(&c);
        assert!(
            text.contains("graph_slice") && text.contains("b.run (b.rs:1)"),
            "{text}"
        );
    }
}
