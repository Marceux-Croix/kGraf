//! Which lease holder a session is.
//!
//! A session and the lease holder of the same worker have different ids: the
//! session is `<run>-<contract>-<round>-<attempt>` and the holder is
//! `<run>/<contract>@<process nonce>`. The graph draws one mark for one agent, so
//! a session graph is renamed to the holders before it is folded.

use std::collections::HashMap;

use kgraf_core::session::{SessionFacts, SessionId, SessionKind};
use kgraf_graph::sessions::SessionGraph;

/// The holder in `holders` that is the same agent as `session`, if one is live.
fn holder_of<'a>(session: &SessionFacts, holders: &[&'a str]) -> Option<&'a str> {
    let run = session.run.as_str();
    let is_same = |holder: &str| match session.kind {
        SessionKind::Worker => session.contract.as_deref().is_some_and(|contract| {
            holder
                .rsplit_once('@')
                .and_then(|(id, _)| id.strip_prefix(run)?.strip_prefix('/'))
                == Some(contract)
        }),
        SessionKind::Orchestrator => holder
            .strip_prefix("orchestrator:")
            .and_then(|rest| rest.strip_prefix(run))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(':')),
        _ => false,
    };
    holders.iter().copied().find(|h| is_same(h))
}

/// `graph` with each session that holds a lease named as its holder is.
pub(crate) fn named_by_holder(graph: &SessionGraph, holders: &[&str]) -> SessionGraph {
    let names: HashMap<&SessionId, SessionId> = graph
        .nodes
        .iter()
        .filter_map(|s| Some((&s.id, SessionId::new(holder_of(s, holders)?))))
        .collect();
    let name = |id: &SessionId| names.get(id).unwrap_or(id).clone();
    let mut out = graph.clone();
    for s in &mut out.nodes {
        s.id = name(&s.id);
        s.parent = s.parent.as_ref().map(name);
    }
    for (parent, child) in &mut out.spawned {
        *parent = name(parent);
        *child = name(child);
    }
    for c in &mut out.connections {
        c.a = name(&c.a);
        c.b = name(&c.b);
    }
    out.paced = graph.paced.iter().map(name).collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_core::RunId;
    use kgraf_core::session::ReasoningVisibility;

    fn session(id: &str, kind: SessionKind, contract: Option<&str>) -> SessionFacts {
        SessionFacts {
            id: SessionId::new(id),
            run: RunId::new("run-1"),
            kind,
            parent: None,
            contract: contract.map(str::to_owned),
            route: None,
            model: None,
            depth: 0,
            transcript: None,
            worktree: None,
            write_scope: Vec::new(),
            reasoning: ReasoningVisibility::Unknown,
            started_ms: 0,
            addressable: true,
        }
    }

    #[test]
    fn a_session_takes_the_name_of_its_own_holder_only() {
        let holders = [
            "run-1/rules@7-1",
            "run-10/rules@7-1",
            "orchestrator:run-10:pid=7",
            "orchestrator:run-1:pid=7",
        ];
        let worker = session("run-1-rules-r0-a0", SessionKind::Worker, Some("rules"));
        let other = session("run-1-report-r0-a0", SessionKind::Worker, Some("report"));
        let lead = session("orchestrator:run-1", SessionKind::Orchestrator, None);
        assert_eq!(holder_of(&worker, &holders), Some("run-1/rules@7-1"));
        assert_eq!(holder_of(&other, &holders), None);
        assert_eq!(holder_of(&lead, &holders), Some("orchestrator:run-1:pid=7"));
    }

    #[test]
    fn edges_and_pacing_follow_the_new_name() {
        let worker = session("run-1-rules-r0-a0", SessionKind::Worker, Some("rules"));
        let child = SessionId::new("child");
        let graph = SessionGraph {
            spawned: vec![(worker.id.clone(), child.clone())],
            paced: std::iter::once(worker.id.clone()).collect(),
            nodes: vec![worker],
            connections: Vec::new(),
        };
        let out = named_by_holder(&graph, &["run-1/rules@7-1"]);
        let holder = SessionId::new("run-1/rules@7-1");
        assert_eq!(out.nodes[0].id, holder);
        assert_eq!(out.spawned, vec![(holder.clone(), child)]);
        assert!(out.paced.contains(&holder));
    }
}
