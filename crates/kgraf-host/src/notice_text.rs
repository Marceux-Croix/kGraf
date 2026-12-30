//! The words of a run-start [`Notice`]: one short label and one plain text.
//! The command line and the desktop app print the same words.

use crate::Notice;

impl Notice {
    /// The notice's label (one or two words) and its text.
    pub fn label_and_text(&self) -> (&'static str, String) {
        match self {
            Notice::Cleaned(removed) => match &removed.cause {
                kgraf_sandbox::OrphanCause::NotRemoved { reason } => (
                    "not removed",
                    format!("{}: {reason}; remove it by hand", removed.path.display()),
                ),
                cause => ("cleaned", format!("{} ({cause:?})", removed.path.display())),
            },
            Notice::Stranded { path, name } => (
                "stranded",
                format!(
                    "{}: its owner ran on another machine or in another PID namespace \
                     (or its host or process cannot be read); check, then run `kgraf clean {name}`",
                    path.display()
                ),
            ),
            Notice::CleanedMcpHome(path) => (
                "cleaned",
                format!("{} (a dead process's MCP home)", path.display()),
            ),
            Notice::CleanedCheckScratch(path) => (
                "cleaned",
                format!(
                    "{} (a dead process's contract-check scratch)",
                    path.display()
                ),
            ),
            Notice::AncestorReadRefused(detail) => ("sandbox", detail.clone()),
            Notice::NoWorkerConfig(path) => (
                "config",
                format!("none ({} is absent): no MCP servers", path.display()),
            ),
            Notice::McpServer {
                route,
                server,
                report,
            } => ("mcp", format!("{route}: {server}: {report:?}")),
            Notice::EstimatedSpend {
                call,
                model,
                amount,
                reason,
            } => (
                "estimated",
                format!("ledger call {call} ({model}) at {amount}: {reason}"),
            ),
            Notice::PrefixChanged { route, change } => (
                "cache miss",
                format!(
                    "{route}: its shared prefix differs from the last run's in this process \
                     ({} -> {}); the first calls pay a cache write",
                    change.old, change.new
                ),
            ),
            Notice::DependenciesFetched { registry, summary } => (
                "fetched",
                format!("dependencies from {registry} (decision 0087): {summary}"),
            ),
            Notice::DependenciesUnchecked(why) => (
                "deps",
                format!(
                    "the offline dependency check could not decide, so nothing was fetched: {why}"
                ),
            ),
            Notice::DependenciesNotInstalled(missing) => {
                ("deps", format!("not installed: {}", missing.join("; ")))
            }
            Notice::DependenciesInstalled { ecosystem, summary } => (
                "installed",
                format!("{ecosystem} dependencies (decision 0087): {summary}"),
            ),
            Notice::GateCommands(commands) if commands.is_empty() => (
                "gates",
                "none: no test command was configured or found, so the run has no quality gate"
                    .to_owned(),
            ),
            Notice::GateCommands(commands) => ("gates", commands.join("; ")),
            Notice::AcceptanceNarrowed {
                command,
                added_gate,
            } => (
                "accept",
                format!(
                    "each contract runs the tests of its own files from `{command}`; the whole \
                     command runs on the merged result as a root gate{}",
                    if *added_gate { " (added)" } else { "" }
                ),
            ),
            Notice::AcceptanceWhole {
                command,
                added_gate,
            } => (
                "accept",
                format!(
                    "each contract runs `{command}` whole; it also runs on the merged result \
                     as a root gate{}, and it is deferred to that gate for a contract that cannot \
                     pass it before the plan's other contracts merge",
                    if *added_gate { " (added)" } else { "" }
                ),
            ),
            Notice::OutputCapClamped { which, clamp } => ("clamped", clamp.sentence(which)),
            Notice::Reasoning(sentence) => ("reasoning", sentence.clone()),
            Notice::RuleConflict(conflict) => ("notice", conflict.sentence()),
            Notice::ChecksNetworkOpen(sentence) | Notice::ShellNetworkOpen(sentence) => {
                ("sandbox", sentence.clone())
            }
            Notice::RuleMatchesNoTool(sentence)
            | Notice::LocalServer(sentence)
            | Notice::VerifyVacuous(sentence)
            | Notice::CapsIgnored(sentence)
            | Notice::LocalPriorityOff(sentence) => ("notice", sentence.clone()),
            Notice::GraphEmpty { root, files_seen } => (
                "graph",
                format!(
                    "empty after indexing {} ({files_seen} file(s) seen): no graph slices \
                     for this run, likely no supported language in the tree",
                    root.display()
                ),
            ),
        }
    }

    /// The notice as one sentence for the desktop app: the label is left out
    /// where it says only that this is a notice.
    pub fn sentence(&self) -> String {
        match self.label_and_text() {
            ("notice", text) => text,
            (label, text) => format!("{label}: {text}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_shows_words_and_no_type_names() {
        assert_eq!(
            Notice::GateCommands(vec!["pytest -q".into()]).sentence(),
            "gates: pytest -q"
        );
        assert_eq!(
            Notice::LocalServer("the server is old".into()).sentence(),
            "the server is old"
        );
    }
}
