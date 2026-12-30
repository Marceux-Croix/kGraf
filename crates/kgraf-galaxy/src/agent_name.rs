//! The name of an agent as a person reads it.

/// The short name of a lease holder. A worker's holder is
/// `<run>/<contract>@<process nonce>`, and its name is the contract, such as
/// `receipt-line`. The orchestrator's is `orchestrator:<run>...`, and its name is
/// `orchestrator`. Any other text is its own name.
pub fn agent_name(holder: &str) -> &str {
    if holder == "orchestrator" || holder.starts_with("orchestrator:") {
        return "orchestrator";
    }
    let id = holder.rsplit_once('@').map_or(holder, |(id, _)| id);
    match id.rsplit_once('/') {
        Some((_, name)) if !name.is_empty() => name,
        _ => id,
    }
}

#[cfg(test)]
mod tests {
    use super::agent_name;

    #[test]
    fn a_holder_reads_as_its_contract_or_role() {
        assert_eq!(agent_name("run-17/receipt-line@96462-179"), "receipt-line");
        assert_eq!(
            agent_name("orchestrator:run-17:pid=96462:start=17"),
            "orchestrator"
        );
        assert_eq!(agent_name("indexer"), "indexer");
        assert_eq!(agent_name("run-17/"), "run-17/");
    }
}
