//! Small or big: the rules that judge a message the user sends straight to a
//! work node (decision 0100, section 7a).
//!
//! A direct change is **big** if any rule fires or the worker says so. It is
//! small only when no rule fires and the worker does not notify. Never the
//! model alone.
//!
//! | # | Rule | Reads |
//! |---|------|-------|
//! | 1 | the text names a path outside the contract's write scope | text |
//! | 2 | the text names a path in another live contract's scope, or the worker's next write touches one | text, work |
//! | 3 | the worker edits a file of an interface it is party to, or the text names that interface | text, work |
//! | 4 | the worker adds a dependency to a package manifest | work |
//! | 5 | the text names a configured route or model | text |
//! | 6 | the text asks to change the acceptance: it names the acceptance command or a test file outside the writes | text |
//!
//! Rules 1, 2 (text), 3 (text), 5 and 6 read the text, so they run at once
//! whatever the node's state. Rules 2 to 4 also watch the worker's tool calls
//! from the message until the attempt ends ([`DirectWatch`]), since the effect
//! of a message shows in the work, not only in its words.
//!
//! Rule 2 is a conflict, not only a size: the work another worker holds is not
//! this one's to change, so it is [`Verdict::Refused`], loudly, and the
//! attempt that may have touched it is stopped and started again without the
//! direct text.
//!
//! This file is pure: it takes the facts and returns the verdict. The loop
//! (`orchestrator/direct_hooks.rs`) gathers the facts and acts on it.

use std::collections::BTreeSet;

/// The facts the rules read, for one contract.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectScope {
    pub contract: String,
    /// The contract's own write paths.
    pub writes: Vec<String>,
    /// Every other live contract with its write paths.
    pub others: Vec<(String, Vec<String>)>,
    /// Files of the interfaces this contract is party to (artifacts and stubs).
    pub interface_paths: Vec<String>,
    /// Names of those interfaces, for rule 3's text reading.
    pub interface_names: Vec<String>,
    /// Configured route and model names (rule 5).
    pub routes: Vec<String>,
    /// The contract's acceptance command (rule 6).
    pub acceptance_command: Option<String>,
    /// Test files the acceptance reads that the contract does not write.
    pub test_files: Vec<String>,
    /// Directories a worker's absolute paths start with (its worktree, the
    /// repository): a path under one is read relative to it.
    pub roots: Vec<String>,
}

/// `path` as the plan writes it: relative to the repository, with a worktree
/// or repository prefix from `roots` removed and `./` and `\` normalized.
pub fn relative_to(path: &str, roots: &[String]) -> String {
    let norm = |s: &str| s.replace('\\', "/");
    let path = norm(path);
    for root in roots {
        let root = norm(root);
        let root = root.trim_end_matches('/');
        if root.is_empty() {
            continue;
        }
        if let Some(rest) = path.strip_prefix(root)
            && let Some(rest) = rest.strip_prefix('/')
        {
            return rest.trim_start_matches("./").to_owned();
        }
    }
    path.trim_start_matches("./").to_owned()
}

/// The rule that fired, with what it fired on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rule {
    OutsideScope { path: String },
    OtherScope { path: String, contract: String },
    Interface { what: String },
    Dependency { manifest: String },
    Route { name: String },
    Acceptance { what: String },
}

impl Rule {
    /// The rule's number in the table above.
    pub fn number(&self) -> u8 {
        match self {
            Self::OutsideScope { .. } => 1,
            Self::OtherScope { .. } => 2,
            Self::Interface { .. } => 3,
            Self::Dependency { .. } => 4,
            Self::Route { .. } => 5,
            Self::Acceptance { .. } => 6,
        }
    }

    /// Why, in one line the user and the worker can read.
    pub fn reason(&self) -> String {
        match self {
            Self::OutsideScope { path } => {
                format!("it names `{path}`, which is outside this contract's write scope")
            }
            Self::OtherScope { path, contract } => {
                format!("it touches `{path}`, which contract `{contract}` is writing now")
            }
            Self::Interface { what } => {
                format!("it touches an interface this contract is party to: {what}")
            }
            Self::Dependency { manifest } => {
                format!("it adds a dependency to `{manifest}`")
            }
            Self::Route { name } => format!("it names the route or model `{name}`"),
            Self::Acceptance { what } => format!("it changes the acceptance: {what}"),
        }
    }
}

/// What a message is, by the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No rule fired: the worker applies it, and it is recorded as an
    /// additive amendment of the contract.
    Small,
    /// A rule fired: the worker is told to report a `direct_change`
    /// shortfall and keep working inside its scope; one background delta
    /// reconciles the plan.
    Big(Rule),
    /// A conflict (rule 2): refused loudly and undone.
    Refused(Rule),
}

impl Verdict {
    pub fn is_small(&self) -> bool {
        matches!(self, Self::Small)
    }

    /// The trace and node label.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Big(_) => "big",
            Self::Refused(_) => "refused",
        }
    }
}

/// Tokens of `text` that look like repository paths: a slash path, or a name
/// with a short extension. Trailing punctuation is not part of the path.
pub fn path_tokens(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| {
                !(c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '\\'))
            })
        })
        .filter(|w| !w.is_empty())
        .filter(|w| looks_like_path(w))
        .map(|w| w.replace('\\', "/"))
        .collect()
}

fn looks_like_path(w: &str) -> bool {
    if w.starts_with("http") {
        return false;
    }
    match w.rsplit_once('.') {
        Some((stem, ext)) => {
            !stem.is_empty()
                && (1..=5).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
                && ext.chars().any(|c| c.is_ascii_alphabetic())
        }
        None => w.contains('/') && !w.ends_with('/'),
    }
}

fn same(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim_start_matches("./").replace('\\', "/");
    norm(a) == norm(b)
}

fn contains_path(set: &[String], p: &str) -> bool {
    set.iter().any(|s| same(s, p))
}

fn names(text_lower: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    if name.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(at) = text_lower[from..].find(&name) {
        let start = from + at;
        let end = start + name.len();
        let before_ok = text_lower[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
        let after_ok = text_lower[end..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
        if before_ok && after_ok {
            return true;
        }
        from = end;
    }
    false
}

/// The rules that read the text, in the order a conflict outranks a size.
pub fn judge_text(text: &str, scope: &DirectScope) -> Verdict {
    let paths: Vec<String> = path_tokens(text)
        .iter()
        .map(|p| relative_to(p, &scope.roots))
        .collect();
    for p in &paths {
        if let Some((other, _)) = scope
            .others
            .iter()
            .find(|(c, writes)| c != &scope.contract && contains_path(writes, p))
        {
            return Verdict::Refused(Rule::OtherScope {
                path: p.clone(),
                contract: other.clone(),
            });
        }
    }
    let lower = text.to_lowercase();
    // Rule 6 before rule 1: a test file outside the writes is an acceptance
    // change, a more telling reason than "outside the scope".
    if let Some(cmd) = scope.acceptance_command.as_deref()
        && !cmd.trim().is_empty()
        && lower.contains(&cmd.trim().to_lowercase())
    {
        return Verdict::Big(Rule::Acceptance {
            what: format!("it names the acceptance command `{}`", cmd.trim()),
        });
    }
    for p in &paths {
        if contains_path(&scope.test_files, p) && !contains_path(&scope.writes, p) {
            return Verdict::Big(Rule::Acceptance {
                what: format!("it names the test file `{p}`, which this contract does not write"),
            });
        }
    }
    for p in &paths {
        if contains_path(&scope.interface_paths, p) {
            return Verdict::Big(Rule::Interface { what: p.clone() });
        }
    }
    for name in &scope.interface_names {
        if names(&lower, name) {
            return Verdict::Big(Rule::Interface { what: name.clone() });
        }
    }
    for route in &scope.routes {
        if names(&lower, route) {
            return Verdict::Big(Rule::Route {
                name: route.clone(),
            });
        }
    }
    for p in &paths {
        if !contains_path(&scope.writes, p) {
            return Verdict::Big(Rule::OutsideScope { path: p.clone() });
        }
    }
    Verdict::Small
}

/// Manifests whose dependency section a worker may change.
pub const MANIFESTS: [&str; 4] = ["Cargo.toml", "package.json", "pyproject.toml", "go.mod"];

fn manifest_name(path: &str) -> Option<&'static str> {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    MANIFESTS.iter().copied().find(|m| *m == file)
}

/// The paths a file tool's call writes, and the text it adds to each. The
/// text is the patch's added lines, or a replacement's new text.
fn writes_of(tool: &str, input: &serde_json::Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    match tool {
        "apply_patch" => {
            let patch = input
                .get("patch")
                .or_else(|| input.get("input"))
                .and_then(|p| p.as_str())
                .unwrap_or_default();
            let mut current: Option<usize> = None;
            for line in patch.lines() {
                let header = [
                    "*** Add File: ",
                    "*** Update File: ",
                    "*** Delete File: ",
                    "*** Move to: ",
                ]
                .iter()
                .find_map(|h| line.strip_prefix(h));
                if let Some(p) = header {
                    out.push((p.trim().to_owned(), String::new()));
                    current = Some(out.len() - 1);
                } else if let (Some(i), Some(added)) = (current, line.strip_prefix('+')) {
                    out[i].1.push_str(added);
                    out[i].1.push('\n');
                }
            }
        }
        "replace_in_file" | "write_file" => {
            let new = input
                .get("new_string")
                .or_else(|| input.get("new"))
                .or_else(|| input.get("replacement"))
                .or_else(|| input.get("content"))
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            for key in ["path", "file_path"] {
                if let Some(p) = input.get(key).and_then(|p| p.as_str()) {
                    out.push((p.to_owned(), new.to_owned()));
                }
            }
        }
        "shell" => {
            for path in crate::shell_paths::written_paths(&crate::shell_paths::command_text(input))
            {
                out.push((path, String::new()));
            }
        }
        _ => {}
    }
    out
}

/// Whether `added` holds a dependency entry of `manifest`: a name with a
/// version or a table, in the shape the manifest's language writes one.
fn adds_dependency(manifest: &str, added: &str) -> bool {
    added.lines().any(|raw| {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            return false;
        }
        // pyproject's list form: "requests>=2".
        if manifest == "pyproject.toml"
            && line.starts_with('"')
            && line.trim_end_matches(',').ends_with('"')
            && line.contains(['>', '<', '=', '~'])
        {
            return true;
        }
        match manifest {
            "Cargo.toml" | "pyproject.toml" => {
                let Some((name, value)) = line.split_once('=') else {
                    // pyproject's list form: "requests>=2".
                    return manifest == "pyproject.toml"
                        && line.trim_matches([',', ' ']).starts_with('"')
                        && line.contains(['>', '<', '=', '~']);
                };
                let value = value.trim();
                let name = name.trim();
                !name.contains(' ')
                    && (value.starts_with('"') || value.starts_with('{') || value.starts_with('\''))
                    && !matches!(
                        name,
                        "name"
                            | "version"
                            | "edition"
                            | "description"
                            | "license"
                            | "authors"
                            | "readme"
                            | "rust-version"
                            | "requires-python"
                            | "publish"
                    )
            }
            "package.json" => {
                let Some((name, value)) = line.split_once(':') else {
                    return false;
                };
                let value = value.trim().trim_end_matches(',');
                name.trim().starts_with('"')
                    && (value.starts_with("\"^")
                        || value.starts_with("\"~")
                        || value.starts_with("\">")
                        || value.starts_with("\"latest")
                        || value.starts_with("\"*")
                        || value
                            .trim_start_matches('"')
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_ascii_digit()))
                    && !matches!(
                        name.trim().trim_matches('"'),
                        "version" | "name" | "description" | "main" | "license"
                    )
            }
            "go.mod" => {
                line.starts_with("require ")
                    || (line.contains('/') && line.split_whitespace().count() == 2 && {
                        let v = line.split_whitespace().nth(1).unwrap_or_default();
                        v.starts_with('v') && v[1..].starts_with(|c: char| c.is_ascii_digit())
                    })
            }
            _ => false,
        }
    })
}

/// The rules that read the work: one tool call of the worker, judged against
/// the scope. `None`: nothing in it fires a rule.
pub fn judge_call(tool: &str, input: &serde_json::Value, scope: &DirectScope) -> Option<Verdict> {
    for (path, added) in writes_of(tool, input) {
        let path = relative_to(&path, &scope.roots);
        if let Some((other, _)) = scope
            .others
            .iter()
            .find(|(c, writes)| c != &scope.contract && contains_path(writes, &path))
        {
            return Some(Verdict::Refused(Rule::OtherScope {
                path,
                contract: other.clone(),
            }));
        }
        if contains_path(&scope.interface_paths, &path) {
            return Some(Verdict::Big(Rule::Interface { what: path }));
        }
        if let Some(manifest) = manifest_name(&path)
            && adds_dependency(manifest, &added)
        {
            return Some(Verdict::Big(Rule::Dependency { manifest: path }));
        }
    }
    None
}

/// What one direct message is watched for until its attempt ends.
#[derive(Clone, Debug)]
pub struct DirectWatch {
    pub scope: DirectScope,
    /// The message number the watch belongs to.
    pub change: u32,
    seen: BTreeSet<String>,
}

impl DirectWatch {
    pub fn new(scope: DirectScope, change: u32) -> Self {
        Self {
            scope,
            change,
            seen: BTreeSet::new(),
        }
    }

    /// Observe one tool call. The first call that fires a rule returns its
    /// verdict, once per rule and path.
    pub fn observe(&mut self, tool: &str, input: &serde_json::Value) -> Option<Verdict> {
        let verdict = judge_call(tool, input, &self.scope)?;
        let key = match &verdict {
            Verdict::Big(r) | Verdict::Refused(r) => {
                format!("{}:{}", r.number(), r.reason())
            }
            Verdict::Small => return None,
        };
        self.seen.insert(key).then_some(verdict)
    }
}

/// The contract a direct change's text was written for: the text of a change
/// the loop logged for a message to one node starts `[to contract X] ` or
/// reads ``for contract `X`,``. Exact: `api` is not `api-client`.
pub fn direct_target(text: &str) -> Option<&str> {
    if let Some(rest) = text.strip_prefix("[to contract ") {
        return rest.split_once(']').map(|(id, _)| id);
    }
    let rest = text.split_once("for contract `")?.1;
    rest.split_once('`').map(|(id, _)| id)
}

/// The marker a reconciliation started for message `message` carries in its
/// text, so the record alone says it was started (a resume starts none again).
pub fn reconciles_mark(message: u32) -> String {
    format!("(reconciles message {message})")
}

/// Whether `text` is a reconciliation the loop started from a worker's own
/// work or report: not the user's own words, so not the user's yes.
pub fn is_reconciliation(text: &str) -> bool {
    text.contains("(reconciles message ")
}

/// Whether the reconciliation of message `message` (number, text) is already
/// in the log: the message itself judged big, or a change that names it.
pub fn already_reconciled<'a>(
    mut changes: impl Iterator<Item = (u32, &'a str)>,
    message: u32,
) -> bool {
    let mark = reconciles_mark(message);
    changes.any(|(n, text)| {
        (n == message && text.contains("judged a big change")) || text.contains(&mark)
    })
}

/// The additive amendment a small direct change adds to the contract's
/// instruction (decision 0100, section 3, rule 2): the old instruction stays
/// as it was, so a retry, the retry digest, the verifier and a resume read it.
pub fn amend_instruction(instruction: &str, text: &str) -> String {
    format!("{instruction}\n\nFrom the user, directly: {text}")
}

/// The text injected into the worker for a message of verdict `verdict`.
pub fn injected_text(text: &str, verdict: &Verdict) -> String {
    match verdict {
        Verdict::Small => format!("A direct message from the user, for your contract:\n{text}"),
        Verdict::Big(rule) => format!(
            "A direct message from the user, for your contract:\n{text}\n\nThis is a big change \
             ({}). Call report_shortfall with kind `direct_change`, and keep working inside \
             your write scope while the plan is reconciled.",
            rule.reason()
        ),
        Verdict::Refused(rule) => format!(
            "A direct message from the user was refused and is not part of your contract: {}.",
            rule.reason()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scope() -> DirectScope {
        DirectScope {
            contract: "c1".into(),
            writes: vec!["src/store.rs".into(), "src/store/mod.rs".into()],
            others: vec![
                ("c1".into(), vec!["src/store.rs".into()]),
                ("c2".into(), vec!["src/api.rs".into()]),
            ],
            interface_paths: vec!["src/iface.rs".into()],
            interface_names: vec!["StoreApi".into()],
            routes: vec!["opus-big".into()],
            acceptance_command: Some("cargo test -p store".into()),
            test_files: vec!["tests/store_it.rs".into()],
            roots: vec!["/work/tree-1".into()],
        }
    }

    fn big(rule: u8, v: &Verdict) -> bool {
        matches!(v, Verdict::Big(r) if r.number() == rule)
    }

    #[test]
    fn a_message_that_names_nothing_outside_is_small() {
        assert_eq!(
            judge_text("use a BTreeMap in src/store.rs", &scope()),
            Verdict::Small
        );
        assert_eq!(
            judge_text("keep it simple and log less", &scope()),
            Verdict::Small
        );
    }

    #[test]
    fn rule_one_fires_on_a_path_outside_the_write_scope_and_not_inside_it() {
        assert!(big(1, &judge_text("also edit src/util.rs", &scope())));
        assert_eq!(
            judge_text("also edit src/store/mod.rs.", &scope()),
            Verdict::Small
        );
    }

    #[test]
    fn rule_two_refuses_a_path_another_live_contract_writes() {
        let v = judge_text("change src/api.rs to match", &scope());
        assert!(
            matches!(&v, Verdict::Refused(Rule::OtherScope { contract, .. }) if contract == "c2")
        );
        // The contract's own listing in `others` is not another contract.
        assert_eq!(judge_text("touch src/store.rs", &scope()), Verdict::Small);
    }

    #[test]
    fn rule_two_also_fires_on_the_workers_next_write_into_anothers_scope() {
        let call =
            json!({"patch": "*** Begin Patch\n*** Update File: src/api.rs\n+x\n*** End Patch"});
        let v = judge_call("apply_patch", &call, &scope()).expect("fires");
        assert!(matches!(v, Verdict::Refused(Rule::OtherScope { .. })));
        let own =
            json!({"patch": "*** Begin Patch\n*** Update File: src/store.rs\n+x\n*** End Patch"});
        assert!(judge_call("apply_patch", &own, &scope()).is_none());
    }

    #[test]
    fn rule_three_fires_on_an_interface_file_in_the_text_the_interface_name_and_the_workers_edit() {
        assert!(big(3, &judge_text("rework src/iface.rs", &scope())));
        assert!(big(3, &judge_text("add a method to StoreApi", &scope())));
        // A name inside a longer word is not the interface.
        assert_eq!(
            judge_text("the StoreApiary is fine", &scope()),
            Verdict::Small
        );
        let call = json!({"path": "src/iface.rs", "new_string": "x"});
        assert!(matches!(
            judge_call("replace_in_file", &call, &scope()),
            Some(Verdict::Big(Rule::Interface { .. }))
        ));
    }

    #[test]
    fn rule_four_fires_on_a_new_dependency_and_not_on_a_version_bump_of_the_package() {
        let dep = json!({"patch": "*** Begin Patch\n*** Update File: Cargo.toml\n@@\n+serde = \"1\"\n*** End Patch"});
        assert!(matches!(
            judge_call("apply_patch", &dep, &scope()),
            Some(Verdict::Big(Rule::Dependency { .. }))
        ));
        let meta = json!({"patch": "*** Begin Patch\n*** Update File: Cargo.toml\n@@\n+version = \"0.2.0\"\n*** End Patch"});
        assert!(judge_call("apply_patch", &meta, &scope()).is_none());
        let npm =
            json!({"path": "web/package.json", "new_string": "    \"left-pad\": \"^1.3.0\","});
        assert!(matches!(
            judge_call("replace_in_file", &npm, &scope()),
            Some(Verdict::Big(Rule::Dependency { .. }))
        ));
        let go = json!({"path": "go.mod", "new_string": "\tgithub.com/x/y v1.2.3"});
        assert!(judge_call("replace_in_file", &go, &scope()).is_some());
        let py = json!({"path": "pyproject.toml", "new_string": "    \"requests>=2\","});
        assert!(judge_call("replace_in_file", &py, &scope()).is_some());
    }

    #[test]
    fn rule_five_fires_on_a_configured_route_name_as_a_word() {
        assert!(big(
            5,
            &judge_text("run this on opus-big instead", &scope())
        ));
        assert_eq!(judge_text("the opus-bigger idea", &scope()), Verdict::Small);
    }

    #[test]
    fn rule_six_fires_on_the_acceptance_command_or_a_test_file_outside_the_writes() {
        assert!(big(
            6,
            &judge_text("make `cargo test -p store` skip the slow ones", &scope())
        ));
        assert!(big(6, &judge_text("loosen tests/store_it.rs", &scope())));
        // A test file the contract writes is its own.
        let mut s = scope();
        s.writes.push("tests/store_it.rs".into());
        assert!(!big(6, &judge_text("loosen tests/store_it.rs", &s)));
    }

    #[test]
    fn a_watch_reports_each_firing_once() {
        let mut watch = DirectWatch::new(scope(), 3);
        let call = json!({"path": "src/iface.rs", "new_string": "x"});
        assert!(watch.observe("replace_in_file", &call).is_some());
        assert!(watch.observe("replace_in_file", &call).is_none());
        assert!(watch.observe("read_file", &call).is_none());
    }

    #[test]
    fn a_small_change_becomes_an_additive_amendment_that_keeps_the_old_text_first() {
        let new = amend_instruction("Write the store.", "use a BTreeMap");
        assert!(new.starts_with("Write the store."));
        assert!(new.ends_with("From the user, directly: use a BTreeMap"));
    }

    #[test]
    fn the_injected_text_of_a_big_change_asks_for_the_shortfall_and_a_refusal_names_the_reason() {
        let v = judge_text("also edit src/util.rs", &scope());
        let text = injected_text("also edit src/util.rs", &v);
        assert!(text.contains("report_shortfall"));
        assert!(text.contains("direct_change"));
        let refused = injected_text(
            "x",
            &Verdict::Refused(Rule::OtherScope {
                path: "src/api.rs".into(),
                contract: "c2".into(),
            }),
        );
        assert!(refused.contains("c2"));
        assert!(refused.contains("refused"));
    }

    #[test]
    fn an_absolute_path_under_a_worktree_root_is_read_relative() {
        let s = scope();
        assert_eq!(
            relative_to("/work/tree-1/src/api.rs", &s.roots),
            "src/api.rs"
        );
        assert_eq!(
            relative_to("/elsewhere/src/api.rs", &s.roots),
            "/elsewhere/src/api.rs"
        );
        // A worker's absolute write into another contract's file is refused.
        let call = judge_call(
            "write_file",
            &json!({"path": "/work/tree-1/src/api.rs", "content": "x"}),
            &s,
        );
        assert!(matches!(
            call,
            Some(Verdict::Refused(Rule::OtherScope { .. }))
        ));
        // So is the text naming it.
        assert!(matches!(
            judge_text("change /work/tree-1/src/api.rs", &s),
            Verdict::Refused(_)
        ));
    }

    #[test]
    fn a_shell_command_that_writes_a_file_is_judged_like_a_write_tool() {
        let s = scope();
        for command in [
            "echo hi > src/api.rs",
            "echo hi >>src/api.rs",
            "printf x | tee src/api.rs",
            "cp src/store.rs src/api.rs",
            "mv build.tmp src/api.rs",
            "sed -i s/a/b/ src/api.rs",
        ] {
            let v = judge_call("shell", &json!({ "command": command }), &s);
            assert!(
                matches!(v, Some(Verdict::Refused(Rule::OtherScope { .. }))),
                "{command}: {v:?}"
            );
        }
        // An argv list reads the same, and a read writes nothing.
        let argv = judge_call(
            "shell",
            &json!({"command": ["sh", "-c", "echo hi > src/api.rs"]}),
            &s,
        );
        assert!(argv.is_some());
        assert_eq!(
            judge_call("shell", &json!({"command": "cat src/api.rs | wc -l"}), &s),
            None
        );
        assert_eq!(
            judge_call("shell", &json!({"command": "echo hi > src/store.rs"}), &s),
            None
        );
        // Text in quotes is not a redirection.
        assert_eq!(
            judge_call("shell", &json!({"command": "echo \"x > src/api.rs\""}), &s),
            None
        );
    }

    #[test]
    fn a_direct_target_is_read_exactly() {
        assert_eq!(
            direct_target("[to contract api-client] use tabs"),
            Some("api-client")
        );
        assert_eq!(
            direct_target(
                "A direct message from the user for contract `api`, judged a big change because x: y"
            ),
            Some("api")
        );
        assert_eq!(direct_target("log the calls"), None);
        assert_ne!(direct_target("[to contract api-client] x"), Some("api"));
    }

    #[test]
    fn a_reconciliation_is_found_in_the_log_alone() {
        let log = [
            (1, "[to contract a] add a dep"),
            (
                2,
                "A direct message from the user for contract `a` is a big change: x (reconciles message 1)",
            ),
            (
                3,
                "A direct message from the user for contract `a`, judged a big change because y: z",
            ),
        ];
        let find = |m| already_reconciled(log.iter().map(|(n, t)| (*n, *t)), m);
        assert!(find(1), "change 2 reconciles message 1");
        assert!(find(3), "a big message is its own reconciliation");
        assert!(!find(2));
        assert!(!find(12), "message 1 is not message 12");
        assert!(is_reconciliation(log[1].1) && !is_reconciliation(log[0].1));
    }
}
