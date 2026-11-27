//! Settings > Permissions > "Warn about rule conflicts": what the open project's
//! verify and gate commands run that the user's deny or ask rules block.
//!
//! The finding is [`kgraf_host::rule_conflicts::find`], the same function a run
//! uses at its start. This module reads the project's commands from its run
//! file, asks that function once, and remembers the answer until the switch,
//! the rules or the commands change, so the warning is worked out when the
//! project opens or a setting changes and never once per frame or per run.
//!
//! Style: the warning sits under the switch as error text, 400 12/18 `--danger`
//! (CMP-FLD-4). A note (CMP-SET-6) states fixed behavior and is not for a warning.

use std::path::Path;

use kgraf_host::RunConfig;
use kgraf_host::rule_conflicts::find;
use kgraf_tools::permissions::UserRules;

/// The commands of a project's run file that the warning looks at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RunCommands {
    pub verify: String,
    pub gates: Vec<String>,
}

/// Reads the verify and gate commands from `run_json`. A file that is missing
/// or does not parse gives none: the routes list already shows that error.
pub(crate) fn read_commands(root: &Path, run_json: &Path) -> RunCommands {
    match RunConfig::load(root, run_json) {
        Ok(c) => RunCommands {
            verify: c.verify,
            gates: c.gate_commands,
        },
        Err(_) => RunCommands::default(),
    }
}

/// The sentences to show. Nothing when `enabled` is false, when no rule
/// blocks a program of a command, or when there are no commands.
pub(crate) fn sentences(enabled: bool, rules: &UserRules, commands: &RunCommands) -> Vec<String> {
    if !enabled {
        return Vec::new();
    }
    let mut list: Vec<(&'static str, &str)> = Vec::new();
    if !commands.verify.trim().is_empty() {
        list.push(("verify", commands.verify.as_str()));
    }
    list.extend(commands.gates.iter().map(|g| ("gate", g.as_str())));
    find(rules, &list).iter().map(|c| c.sentence()).collect()
}

/// The last answer and what it was worked out from.
#[derive(Default)]
pub(crate) struct Memo {
    key: Option<(bool, UserRules, RunCommands)>,
    lines: Vec<String>,
    /// How many times the finding ran; a test reads it.
    #[cfg(test)]
    pub(crate) runs: usize,
}

impl Memo {
    /// [`sentences`], worked out again only when an input changed.
    pub(crate) fn get(
        &mut self,
        enabled: bool,
        rules: &UserRules,
        commands: &RunCommands,
    ) -> &[String] {
        let fresh = self
            .key
            .as_ref()
            .is_some_and(|(e, r, c)| *e == enabled && r == rules && c == commands);
        if !fresh {
            self.lines = sentences(enabled, rules, commands);
            self.key = Some((enabled, rules.clone(), commands.clone()));
            #[cfg(test)]
            {
                self.runs += 1;
            }
        }
        &self.lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_tools::permissions::Rule;

    fn rules(deny: &[&str]) -> UserRules {
        UserRules {
            deny: deny.iter().map(|r| Rule::parse(r).expect("rule")).collect(),
            ask: Vec::new(),
        }
    }

    fn cmds(verify: &str, gates: &[&str]) -> RunCommands {
        RunCommands {
            verify: verify.into(),
            gates: gates.iter().map(|g| (*g).into()).collect(),
        }
    }

    const PY: &str = "Your verify command runs python3 and your rules block python3 for workers. \
        kGraf will continue to block workers from accessing python3 and will run your verify \
        command directly, without AI.";

    #[test]
    fn off_shows_nothing_even_with_a_conflict() {
        let r = rules(&["shell(python3*)"]);
        assert!(sentences(false, &r, &cmds("python3 check.py", &[])).is_empty());
    }

    #[test]
    fn on_shows_the_exact_text_for_each_blocked_program() {
        let r = rules(&["shell(python3*)"]);
        assert_eq!(sentences(true, &r, &cmds("python3 check.py", &[])), [PY]);
        // A shell wrapper and a chained command name the same program.
        assert_eq!(
            sentences(true, &r, &cmds("sh -c \"python3 check.py\"", &[])),
            [PY]
        );
        assert_eq!(
            sentences(true, &r, &cmds("make && python3 check.py", &[])),
            [PY]
        );
    }

    #[test]
    fn no_blocked_program_no_rules_or_no_command_shows_nothing() {
        let r = rules(&["shell(python3*)"]);
        assert!(sentences(true, &r, &cmds("cargo test --workspace", &[])).is_empty());
        assert!(sentences(true, &UserRules::default(), &cmds("python3 x.py", &[])).is_empty());
        assert!(sentences(true, &r, &cmds("", &[])).is_empty());
    }

    #[test]
    fn a_gate_command_is_named_as_a_gate() {
        let r = rules(&["shell(python3*)"]);
        let out = sentences(true, &r, &cmds("cargo test", &["python3 lint.py"]));
        assert_eq!(out.len(), 1);
        assert!(
            out[0].starts_with("Your gate command runs python3"),
            "{out:?}"
        );
    }

    #[test]
    fn the_finding_runs_again_only_when_an_input_changes() {
        let r = rules(&["shell(python3*)"]);
        let c = cmds("python3 check.py", &[]);
        let mut memo = Memo::default();
        for _ in 0..5 {
            assert_eq!(memo.get(true, &r, &c), [PY]);
        }
        assert_eq!(memo.runs, 1, "five frames, one finding");
        assert!(memo.get(false, &r, &c).is_empty());
        assert_eq!(memo.runs, 2, "the switch changed");
        assert!(memo.get(true, &UserRules::default(), &c).is_empty());
        assert_eq!(memo.runs, 3, "the rules changed");
    }

    #[test]
    fn commands_are_read_from_the_run_file() {
        let dir = tempfile::tempdir().expect("tmp");
        let file = dir.path().join("run.json");
        std::fs::write(
            &file,
            r#"{"routes": ["kimi:model"], "prices": "p.json",
                "verify": "python3 check.py", "gate_commands": ["make lint"]}"#,
        )
        .expect("write");
        let c = read_commands(dir.path(), &file);
        assert_eq!(c, cmds("python3 check.py", &["make lint"]));
        assert_eq!(
            read_commands(dir.path(), &dir.path().join("none.json")),
            RunCommands::default()
        );
    }
}
