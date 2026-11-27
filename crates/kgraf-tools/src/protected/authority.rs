//! The settings keys that grant authority, and the check that a worker's own
//! write to kGraf's settings adds none.
//!
//! In Bypass a worker may write `.kgraf/run.json` and `.kgraf/worker.json`.
//! The host parser accepts any well-formed file, so a worker could write a
//! key that widens what later runs do without asking: an MCP server (a
//! program the host starts outside the sandbox), the commands the shell runs
//! unasked, the files read through hard links, or the commands that decide
//! whether its own work passes. The worker would then have approved its own
//! escalation, past the end of the Bypass window.
//!
//! A write may change any other key. A write may not add, remove or change a
//! key named here: the person changes those in an editor, outside any worker.

use serde_json::Value;

/// The keys of `worker.json` a worker may not change.
const WORKER_KEYS: &[&str] = &["mcp_servers", "build_commands", "hardlink_read_allowed"];

/// The keys of `run.json` a worker may not change.
const RUN_KEYS: &[&str] = &[
    "verify",
    "gate_commands",
    "contract_checks",
    "interface_review",
];

/// The keys of settings file `name` that grant authority.
fn guarded(name: &str) -> &'static [&'static str] {
    match name {
        "worker.json" => WORKER_KEYS,
        "run.json" => RUN_KEYS,
        _ => &[],
    }
}

/// Refuses `after` (the settings file's new bytes) when it differs from
/// `before` (its last good bytes, `None` when the file did not exist) in a
/// key that grants authority. Bytes that are not a JSON object are left to
/// the host's own parser, which refuses them.
pub(super) fn refuse_new_authority(
    name: &str,
    before: Option<&[u8]>,
    after: &[u8],
) -> Result<(), String> {
    let keys = guarded(name);
    let Ok(Value::Object(after)) = serde_json::from_slice::<Value>(after) else {
        return Ok(());
    };
    let before = match before.map(serde_json::from_slice::<Value>) {
        Some(Ok(Value::Object(map))) => Some(map),
        _ => None,
    };
    let changed: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|key| after.get(*key) != before.as_ref().and_then(|map| map.get(*key)))
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    Err(format!(
        "`.kgraf/{name}` keys {} grant authority to later runs; a worker may not change them. \
         Change them in an editor, outside the run.",
        changed
            .iter()
            .map(|k| format!("`{k}`"))
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
