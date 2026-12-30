//! What a run is built from: [`RunConfig`], and the parsing `kgraf orchestrate`
//! did inline (routes, caps, rate limits).
//!
//! The fields are the command's arguments, with the command's defaults, so the
//! command fills one from its flags and the shell loads one from a file
//! ([`RunConfig::load`]). Everything else a run reads comes from the same places for
//! both: the price table named here, `.kgraf/worker.json` for the MCP servers,
//! and each route's credential from its environment variable
//! (`kgraf_fleet::credential_from_env`).

use crate::error::{Error, NotReady, Result, ResultExt};
use kgraf_core::PriceTable;
use kgraf_provider::{
    Provider, RateLimit, RateLimited, RouteLimiter, RouteRecorded, SharedLimiterStore, key_id,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Everything `kgraf orchestrate`'s flags and files provide that is the same
/// for every run of a project. What differs per run (the instruction, a resume, an
/// approved plan, a gate decision) is not here: see [`crate::RunStart`].
///
/// Serialized as JSON with the command's flag names in snake case; a field left
/// out takes the command's default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunConfig {
    /// The project root. Not serialized: [`RunConfig::load`] takes it.
    #[serde(skip)]
    pub root: PathBuf,
    /// Worker routes as `route:model` (`--route`); workers rotate across them.
    pub routes: Vec<String>,
    /// The orchestrator's own `route:model` (`--planner`); default: the first route.
    #[serde(default)]
    pub planner: Option<String>,
    /// Routes of non-generative model kinds as `kind=route:model`
    /// (`--model-route`, decision 0089): `typed-decision`, `embedding`,
    /// `rerank`. They run no worker and plan nothing; the orchestrator is told
    /// them by kind, and their tools (`decide`, `embed`, `rerank`) are offered
    /// in every worker environment of the run. Credentials and pricing are a
    /// route's like any other.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub model_routes: Vec<String>,
    /// Decision points that consult a decider, as `point=route:model`
    /// (`--consult`, decision 0102). The route must be a typed-decision
    /// route in `model_routes`. The decider is asked beside the existing
    /// path and its answer is recorded, never acted on. Empty: nothing is
    /// consulted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consult: Vec<String>,
    /// The JSON price table (`--prices`). Relative paths in a loaded file are
    /// resolved against the file's directory.
    pub prices: PathBuf,
    /// Deprecated (decision 0080: kGraf does not limit
    /// spend). No longer read by [`crate::Host::open`] or its own flag;
    /// accepted here only so an old run file with a cap still set still
    /// loads, with a one-time notice on stderr that it is ignored, rather
    /// than an error (`RunConfig::load`).
    #[serde(default)]
    pub cap_run: Option<f64>,
    /// Deprecated, ignored: see `cap_run`.
    #[serde(default)]
    pub cap_task: Option<f64>,
    /// Deprecated, ignored: see `cap_run`.
    #[serde(default)]
    pub cap_hour: Option<f64>,
    /// Work items in flight at once (`--max-items`, decision 0017).
    #[serde(default = "defaults::max_items")]
    pub max_items: usize,
    /// Live workers at once (`--max-agents`).
    #[serde(default = "defaults::max_agents")]
    pub max_agents: usize,
    /// Model rounds per worker (`--steps`).
    #[serde(default = "defaults::steps")]
    pub steps: u32,
    /// The most progress checkpoints a worker may reach (`--max-checkpoints`,
    /// decision 0096): a worker's round budget is a block that is extended
    /// while it makes measured progress, at most this many blocks. 1 is a
    /// fixed round limit.
    #[serde(default = "defaults::max_checkpoints")]
    pub max_checkpoints: u32,
    /// Output ceiling per worker round (`--max-tokens`).
    #[serde(default = "defaults::max_tokens")]
    pub max_tokens: u32,
    /// The models' context window in tokens (`--window`).
    #[serde(default = "defaults::window")]
    pub window: u64,
    /// Compaction point in percent (`--point`).
    #[serde(default)]
    pub point: Option<u8>,
    /// The acceptance command run in each worker's worktree (`--verify`).
    #[serde(default = "defaults::verify")]
    pub verify: String,
    /// Quality-gate commands (`--gate-command`); empty discovers them.
    #[serde(default)]
    pub gate_commands: Vec<String>,
    /// Warn at run start when `verify` or a configured gate command runs a
    /// program the user's deny or ask rules refuse to workers
    /// (`--warn-rule-conflicts`, the `warn_rule_conflicts` user setting). The
    /// warning never changes the run. Off unless set.
    #[serde(default)]
    pub warn_rule_conflicts: bool,
    /// How long, in seconds, a worker's question waits for the orchestrator's
    /// model to answer it, and how long a connection judgment may run
    /// (`--answer-wait`, the `answer_wait_secs` user setting). Unset derives
    /// it per call from the answering model's recent latencies (decision
    /// 0067). A late answer still reaches the worker.
    #[serde(default)]
    pub answer_wait_secs: Option<u32>,
    /// Longest one gate command, or one run of the acceptance command
    /// (`verify`), may run (`--gate-timeout`, in seconds on disk).
    #[serde(default = "defaults::gate_timeout", with = "seconds")]
    pub gate_timeout: Duration,
    /// `ROUTE=RPM[/BURST][@MAX_WAIT_MS]` per rate-limited route (`--rate-limit`).
    #[serde(default)]
    pub rate_limits: Vec<String>,
    /// Interface contracts (0026-0037): the decomposition writes them, each is
    /// checked in the sandbox before its first party is dispatched
    /// (stub-compile with canaries, two-sided vacuity, the handshake), and
    /// workers may challenge them. **Off by default** until a live run against
    /// a real provider shows them working and their cost is measured;
    /// `--contract-checks` turns them on.
    #[serde(default = "defaults::contract_checks")]
    pub contract_checks: bool,
    /// Longest one contract-check test run may take (`--check-timeout`, in
    /// seconds on disk). A timeout against the stub is not an assertion failure.
    #[serde(default = "defaults::check_timeout", with = "seconds")]
    pub check_timeout: Duration,
    /// Longest one contract-check compile may take
    /// (`--check-compile-timeout`), bounded apart from the test runs: a cold
    /// compile on a loaded machine is slow for reasons that say nothing about
    /// the contract, and two timeouts in a row leave the check inconclusive.
    #[serde(default = "defaults::check_compile_timeout", with = "seconds")]
    pub check_compile_timeout: Duration,
    /// Longest one worker shell command may run (`--shell-timeout`, in
    /// seconds on disk; decision 0084). `None` keeps the worker
    /// configuration's `shell_timeout_secs`, itself 600 s when absent.
    #[serde(default, with = "opt_seconds", skip_serializing_if = "Option::is_none")]
    pub shell_timeout: Option<Duration>,
    /// The run's wall-clock limit (`--time-limit`, in seconds on disk). A
    /// share of it is the planner's time for the optional asks (interface
    /// asks, re-plans), and the rest, less a reserve for verification and the
    /// gate, is every worker's deadline; `None` holds nothing back.
    #[serde(default, with = "opt_seconds", skip_serializing_if = "Option::is_none")]
    pub time_limit: Option<Duration>,
    /// Every agent is an addressable session (decision 0067): registers the
    /// session tools (`ask_user_question`, `spawn_subagent`, `send_message`,
    /// `request_connection`) in every worker environment. **On by default**:
    /// a live run shows the steer, an
    /// orchestrator-answered question and an admitted, merged subagent
    /// together.
    #[serde(default = "defaults::sessions")]
    pub sessions: bool,
    /// Output ceiling of each orchestrator call (`--planner-max-tokens`):
    /// decomposition, re-grounding, the handshake, a challenge review. An
    /// answer cut off at it fails loudly, naming this setting; with contract
    /// checks on, the decomposition carries whole interface files, so it may
    /// need more than the default.
    #[serde(default = "defaults::planner_max_tokens")]
    pub planner_max_tokens: u32,
    /// Reasoning level of every orchestrator call on the planner's route
    /// (`--planner-reasoning`): the `planner` override of [`Self::reasoning`],
    /// kept so a run file that sets it still means the same. Setting both it
    /// and `reasoning.planner` is refused ([`Self::reasoning_levels`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planner_reasoning: Option<kgraf_provider::ReasoningEffort>,
    /// The reasoning level of every model call of the run (decision 0098,
    /// `--reasoning`): a universal level (`all`) and overrides by group
    /// (`planner`, `checks`, `worker`) or by call kind. Empty, the default,
    /// sends no reasoning field on any call. `off` is checked on every
    /// answer; a graded level a measurement found a route does not honor is
    /// refused when the run opens, and one with no measurement is said.
    #[serde(
        default,
        skip_serializing_if = "kgraf_provider::ReasoningLevels::is_empty"
    )]
    pub reasoning: kgraf_provider::ReasoningLevels,
    /// Cross-vendor review at the interface (decision 0079,
    /// `--interface-review`): before a producer attempt is counted verified,
    /// one review call goes to a model on a cross-vendor consumer's route.
    /// **Off by default**; the benefit is unmeasured. When on,
    /// `Host::run` binds a `kgraf_orchestrator::RoutedInterfaceReviewer` on the
    /// run's own routes.
    #[serde(default = "defaults::interface_review")]
    pub interface_review: bool,
    /// Make each straight chain of a plan one contract when its steps run on
    /// one route and one worker can carry it (decision 0014; `--no-collapse-chains` turns it off).
    /// **On by default.**
    #[serde(default = "defaults::collapse_chains")]
    pub collapse_chains: bool,
    /// Start the contracts whose gate has nothing to do on the loop before a
    /// contract whose gate still has a stub to land or a handshake to make,
    /// within one dispatch round (`--early-nonparty`). **Off by default**: it
    /// changes the order rotation hands out routes in.
    #[serde(default = "defaults::early_nonparty")]
    pub early_nonparty: bool,
    /// Vendor/model routing policy (`--routing`, decision 0075). **Rotation by
    /// default**: a three-arm experiment elsewhere in this project depends on
    /// rotation's behavior being unchanged. `fitness` is opt-in
    /// coupling- and measured-capability-aware routing
    /// (`kgraf_orchestrator::routing`).
    #[serde(default)]
    pub routing: kgraf_orchestrator::RoutingPolicy,
    /// `--tbench-bridge-socket`: a Unix socket a Python Harbor shim listens
    /// on. When set, every attempt's shell commands are routed into that
    /// shim's task container instead of the local sandbox, and its file
    /// writes are synced into the container. `None` for a normal run; not
    /// written to a resumed run file unless it was actually set (a run
    /// resumed without this flag stays a normal, unrouted run).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tbench_bridge_socket: Option<PathBuf>,
    /// This run's answer about fetching dependencies (decision 0087): the
    /// command's `--fetch-deps` / `--no-fetch-deps`. Not in `run.json`: a
    /// scheduled or desktop run goes by the project's stored consent.
    #[serde(skip)]
    pub dependency_fetch: crate::deps::RunFetch,
    /// The hosts each ecosystem's sandboxed install may reach (decision 0087).
    /// `None` reads the user's `install_registries`
    /// setting when an install is about to run, so the latest Settings
    /// apply; a test sets it. Not in `run.json`: a user setting, never a
    /// project file a worker could write.
    #[serde(skip)]
    pub install_hosts: Option<crate::deps::InstallHosts>,
    /// What happens to a worker's worktree, and the build output in it, once
    /// nothing needs it (decision 0088): `Delete` (the default) or `Keep`.
    /// One source per surface: the command's `--keep-worktrees`, and in the
    /// desktop app its settings switch. Not in `run.json`, which only the
    /// desktop app reads and where its switch decides; a file that sets
    /// `worktrees` is refused ([`RunConfig::load`]) rather than ignored.
    #[serde(skip)]
    pub worktrees: WorktreeRetention,
    /// `--approve-plan` (decision 0094): with plan review on, approve the
    /// plan without showing it. Command line only: never in `run.json`.
    #[serde(skip)]
    pub approve_plan: bool,
    /// How a run is planned (decision 0100, `--plan`): `auto` sizes the
    /// request first and runs a small one as one contract with no plan call;
    /// `full` plans every request. Unset takes the user's `plan_mode`
    /// setting, then `full`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<kgraf_orchestrator::triage::PlanMode>,
    /// Start a request's one worker beside its triage call when decision
    /// 0100's five conditions hold (`--early-start` / `--no-early-start`).
    /// Unset takes the user's `early_start` setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub early_start: Option<bool>,
    /// A plan's contract may carry a check of its own, run only when the
    /// run's check tests nothing (decision 0100, `--own-checks` /
    /// `--no-own-checks`). Unset takes the user's `own_checks` setting, then
    /// off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_checks: Option<bool>,
    /// The zero-test rule for every contract (decision 0100,
    /// `--zero-test-plans` / `--no-zero-test-plans`). Unset takes the user's
    /// `zero_test_plans` setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_test_plans: Option<bool>,
    /// Planner calls a contract's dispatch waits on run as tasks beside the
    /// loop (decision 0100, `--concurrent-planner` /
    /// `--no-concurrent-planner`). Unset takes the user's
    /// `concurrent_planner` setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrent_planner: Option<bool>,
    /// The delta call's prompt-cache layout (decision 0100, `--cache-layout`
    /// / `--no-cache-layout`). Unset takes the user's `cache_layout`
    /// setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_layout: Option<bool>,
    /// The first contract of a streaming plan starts before the plan ends
    /// (decision 0100, `--plan-streaming` / `--no-plan-streaming`). Unset
    /// takes the user's `plan_streaming` setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_streaming: Option<bool>,
    /// Interactive priority on a shared local server (decision 0100, section
    /// 3; `--local-priority` / `--no-local-priority`): while a user's call
    /// runs, new worker rounds on the local server wait, and with 5 or more
    /// slots one slot stays free for it. Unset is off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_priority: Option<bool>,
    /// Take in the lines the user types while the run runs and apply them to
    /// the plan between loop steps (decision 0100, section 4;
    /// `--live-changes` / `--no-live-changes`). Unset takes the user's
    /// `live_changes` setting, then off: every line is then a note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_changes: Option<bool>,
    /// A completed run waits for the next change until the session closes,
    /// instead of ending. The app's runs only; no flag. Unset takes the
    /// user's `stay_attached` setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stay_attached: Option<bool>,
    /// Hold the last request of a rate-limited route's burst (5 or more) for
    /// the user's own calls (decision 0100; `--interactive-reserve` /
    /// `--no-interactive-reserve`). Unset takes the user's
    /// `interactive_reserve` setting, then off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interactive_reserve: Option<bool>,
    /// The local server's parallel slots (`OLLAMA_NUM_PARALLEL` or the
    /// llama.cpp slot count), as the user configured the server. Unset is
    /// unknown, and interactive priority stays off and says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_slots: Option<u32>,
    /// Chat Completions routes (catalog ids) declared to take a
    /// `prompt_cache_key` field: the cache layout's key is sent to them and
    /// to no other Chat route. Each must be a route of this file, and on a
    /// Chat Completions wire, or the file is refused. The run file is the
    /// record of it; `--resume` reads the file again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prompt_cache_key_routes: Vec<String>,
}

/// Keys a run file may not set (decision 0094): the permission mode, its
/// allow set and rules, plan review, the bypass switches and the
/// script-construct switches are the user's alone, set from the desktop
/// control, the user-level permissions file or the command line. A project
/// file a worker could write never sets them.
pub const USER_ONLY_KEYS: &[&str] = &[
    "permission_mode",
    "mode",
    "permissions",
    "allow",
    "deny",
    "ask",
    "plan_review",
    "approve_plan",
    "bypass",
    "allow_bypass",
    "disable_bypass",
    "bypass_warning_accepted",
    "may_grant",
    "container_sandbox",
    "script_constructs",
];

/// The run-file key [`RunConfig::load`] refuses (decision 0088).
const WORKTREES_KEY: &str = "worktrees";

/// Whether a worker's worktree, with the build output inside it, is deleted
/// after use (decision 0088).
///
/// A worktree a live worker, a stopped or resumable run, a pending merge or a
/// conflict resolver still needs is kept whichever way this is set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorktreeRetention {
    /// Remove the worktree and everything in it once nothing needs it.
    #[default]
    Delete,
    /// Keep worktrees and their builds on disk for the user to inspect or
    /// reuse; the user removes them (`kgraf clean`).
    Keep,
}

impl WorktreeRetention {
    /// `true` for [`WorktreeRetention::Delete`].
    pub fn deletes(self) -> bool {
        self == Self::Delete
    }

    /// The setting as a switch: on means delete after use.
    pub fn from_delete(delete: bool) -> Self {
        if delete { Self::Delete } else { Self::Keep }
    }
}

/// The command's defaults, in one place (`main.rs`'s clap attributes name the same
/// values; a test holds the two together).
pub mod defaults {
    use std::time::Duration;
    pub fn max_items() -> usize {
        4
    }
    pub fn max_agents() -> usize {
        8
    }
    pub fn steps() -> u32 {
        crate::limits::DEFAULT_ROUNDS_ORCHESTRATED
    }
    pub fn max_checkpoints() -> u32 {
        crate::limits::DEFAULT_MAX_CHECKPOINTS
    }
    pub fn max_tokens() -> u32 {
        crate::limits::DEFAULT_WORKER_MAX_TOKENS
    }
    pub fn window() -> u64 {
        crate::limits::DEFAULT_WINDOW
    }
    pub fn verify() -> String {
        "cargo test --workspace".to_owned()
    }
    pub fn gate_timeout() -> Duration {
        Duration::from_secs(1800)
    }
    /// Off until shown live with a real provider and measured. Kept off
    /// by decision 0078: measured at about $0.021 per interface, but no live
    /// run with checks on has reached dispatch (the default planner ceiling
    /// cut off the decomposition; the replayed handshake holds on a real
    /// shared-file overlap).
    pub fn contract_checks() -> bool {
        false
    }
    /// Off: unmeasured (decision 0079).
    pub fn interface_review() -> bool {
        false
    }
    /// On: a chain gains no parallelism (decision 0014).
    pub fn collapse_chains() -> bool {
        true
    }
    /// Off: it changes which route a contract gets under rotation.
    pub fn early_nonparty() -> bool {
        false
    }
    /// The orchestrator's `SandboxRunner` default for test runs.
    pub fn check_timeout() -> Duration {
        Duration::from_secs(600)
    }
    /// The orchestrator's `SandboxRunner` default for compiles.
    pub fn check_compile_timeout() -> Duration {
        Duration::from_secs(600)
    }
    /// On by default (decision 0067): one live run (with
    /// the run's own caps sized from a dry run of the reservation math) shows
    /// a steer reaching the worker, a question the orchestrator itself
    /// answers (a ledgered answer call whose answer is the tool result), and
    /// a subagent that is admitted, runs, and merges its work back, all in
    /// one run. `--sessions false` (or `"sessions": false` in a run file)
    /// turns it off.
    pub fn sessions() -> bool {
        true
    }
    /// The orchestrator's output ceiling; a model with a lower supported
    /// output limit lowers it for that run, with a notice.
    pub fn planner_max_tokens() -> u32 {
        crate::limits::DEFAULT_PLANNER_MAX_TOKENS
    }
}

mod seconds {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::time::Duration;
    pub fn serialize<S: Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u64(d.as_secs())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
        u64::deserialize(d).map(Duration::from_secs)
    }
}

mod opt_seconds {
    use serde::{Deserialize, Deserializer, Serializer};
    use std::time::Duration;
    pub fn serialize<S: Serializer>(d: &Option<Duration>, s: S) -> Result<S::Ok, S::Error> {
        match d {
            Some(d) => s.serialize_some(&d.as_secs()),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Duration>, D::Error> {
        Option::<u64>::deserialize(d).map(|o| o.map(Duration::from_secs))
    }
}

impl RunConfig {
    /// The context thresholds this run's workers stop and compact by: the
    /// window and the compaction point, wherever the point came from (the
    /// desktop slider, `--point`, the run file). The one place a run's
    /// settings become thresholds.
    pub fn context(&self) -> Result<kgraf_runtime::ContextConfig, kgraf_runtime::ThresholdError> {
        kgraf_runtime::ContextConfig::for_model_with_user_point(self.window, self.point)
    }

    /// A configuration with the command's defaults for everything but what the
    /// command requires.
    pub fn new(root: impl Into<PathBuf>, routes: Vec<String>, prices: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            routes,
            planner: None,
            model_routes: Vec::new(),
            consult: Vec::new(),
            prices: prices.into(),
            cap_run: None,
            cap_task: None,
            cap_hour: None,
            max_items: defaults::max_items(),
            max_agents: defaults::max_agents(),
            steps: defaults::steps(),
            max_checkpoints: defaults::max_checkpoints(),
            max_tokens: defaults::max_tokens(),
            window: defaults::window(),
            point: None,
            verify: defaults::verify(),
            gate_commands: Vec::new(),
            warn_rule_conflicts: crate::limits::DEFAULT_WARN_RULE_CONFLICTS,
            answer_wait_secs: None,
            gate_timeout: defaults::gate_timeout(),
            rate_limits: Vec::new(),
            contract_checks: defaults::contract_checks(),
            check_timeout: defaults::check_timeout(),
            check_compile_timeout: defaults::check_compile_timeout(),
            shell_timeout: None,
            time_limit: None,
            sessions: defaults::sessions(),
            planner_max_tokens: defaults::planner_max_tokens(),
            planner_reasoning: None,
            reasoning: kgraf_provider::ReasoningLevels::new(),
            interface_review: defaults::interface_review(),
            collapse_chains: defaults::collapse_chains(),
            early_nonparty: defaults::early_nonparty(),
            routing: kgraf_orchestrator::RoutingPolicy::default(),
            tbench_bridge_socket: None,
            dependency_fetch: crate::deps::RunFetch::Stored,
            install_hosts: None,
            worktrees: WorktreeRetention::default(),
            approve_plan: false,
            plan: None,
            early_start: None,
            own_checks: None,
            zero_test_plans: None,
            concurrent_planner: None,
            cache_layout: None,
            plan_streaming: None,
            local_priority: None,
            live_changes: None,
            stay_attached: None,
            interactive_reserve: None,
            local_slots: None,
            prompt_cache_key_routes: Vec::new(),
        }
    }

    /// Read a configuration file for the project at `root`. Parsing only: the
    /// values are checked by [`RunConfig::check_configured`] and by
    /// [`crate::Host::open`], exactly as the command's flags are.
    ///
    /// An old file that still sets `cap_run`, `cap_task` or `cap_hour` loads
    /// without error (decision 0080: kGraf does not limit spend, so those
    /// fields are deprecated, not removed from the format). The values stay on
    /// the config; each run says they are ignored as a start notice
    /// ([`crate::Notice::CapsIgnored`]).
    pub fn load(root: impl Into<PathBuf>, path: &Path) -> Result<Self> {
        Self::load_with(root, path, &crate::limits::UserLimits::default())
    }

    /// [`RunConfig::load`], where a limit the file does not set takes the
    /// user's setting before the built-in default (the file, like a flag,
    /// outranks the setting). The five limits are `steps`, `max_checkpoints`,
    /// `max_tokens`, `planner_max_tokens` and `window`.
    pub fn load_with(
        root: impl Into<PathBuf>,
        path: &Path,
        user: &crate::limits::UserLimits,
    ) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_step(|| format!("cannot read {}", path.display()))?;
        // Said plainly, rather than as serde's "unknown field": the key was
        // once documented here, and a user who set it must learn where the
        // choice lives now.
        if serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .is_some_and(|v| v.get(WORKTREES_KEY).is_some())
        {
            return Err(Error::Invalid(format!(
                "{} sets `{WORKTREES_KEY}`, which a run file does not choose: in the desktop \
                 app, Settings > Runs > \"Delete worker worktrees after use\" decides for \
                 every run it starts, and `kgraf orchestrate` and `kgraf schedule run-now` \
                 take `--keep-worktrees`. Remove the key.",
                path.display()
            )));
        }
        if let Some(key) = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| {
                USER_ONLY_KEYS
                    .iter()
                    .find(|k| v.get(**k).is_some())
                    .copied()
            })
        {
            return Err(Error::Invalid(format!(
                "{} sets `{key}`, which only you set: permission settings come from the \
                 desktop's permission control, the user-level permissions file, or the command \
                 line, never from a project file a worker could write. Remove the key.",
                path.display()
            )));
        }
        let mut config: RunConfig = serde_json::from_str(&text)
            .with_step(|| format!("{} is not a run configuration", path.display()))?;
        config.root = root.into();
        // The file's `planner_reasoning` becomes its `planner` override before
        // the user's setting is merged under it, so the file still outranks
        // the setting there (and a file that sets both is refused here).
        config.reasoning = config
            .reasoning_levels()
            .map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))?;
        config.planner_reasoning = None;
        config.apply_user_limits(user, &text);
        if config.prices.is_relative()
            && let Some(dir) = path.parent()
        {
            config.prices = dir.join(&config.prices);
        }
        config
            .check_prompt_cache_key_routes()
            .map_err(|e| Error::Invalid(format!("{}: {e}", path.display())))?;
        Ok(config)
    }

    /// Refuse a `prompt_cache_key_routes` entry that is not a route of this
    /// run, or not a Chat Completions route (fail loud: a declaration that
    /// reaches nothing is a mistake, not a setting).
    pub fn check_prompt_cache_key_routes(&self) -> std::result::Result<(), String> {
        let named: Vec<&str> = self
            .routes
            .iter()
            .chain(self.planner.iter())
            .filter_map(|spec| spec.split_once(':').map(|(route, _)| route))
            .collect();
        for id in &self.prompt_cache_key_routes {
            if !named.contains(&id.as_str()) {
                return Err(format!(
                    "`prompt_cache_key_routes` names `{id}`, which is not a route of this run \
                     (routes: {})",
                    named.join(", ")
                ));
            }
            kgraf_fleet::check_prompt_cache_key_route(id).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Whether route `route` is declared to take `prompt_cache_key`.
    pub fn declares_prompt_cache_key(&self, route: &str) -> bool {
        self.prompt_cache_key_routes.iter().any(|r| r == route)
    }

    /// Set each limit that the run file `text` leaves out to the user's
    /// setting, when there is one.
    pub(crate) fn apply_user_limits(&mut self, user: &crate::limits::UserLimits, text: &str) {
        let file: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        let unset = |key: &str| file.get(key).is_none();
        if unset("steps")
            && let Some(v) = user.rounds
        {
            self.steps = v;
        }
        if unset("max_checkpoints")
            && let Some(v) = user.max_checkpoints
        {
            self.max_checkpoints = v;
        }
        if unset("max_tokens")
            && let Some(v) = user.worker_max_tokens
        {
            self.max_tokens = v;
        }
        if unset("planner_max_tokens")
            && let Some(v) = user.planner_max_tokens
        {
            self.planner_max_tokens = v;
        }
        if unset("window")
            && let Some(v) = user.window
        {
            self.window = v;
        }
        if unset("warn_rule_conflicts")
            && let Some(v) = user.warn_rule_conflicts
        {
            self.warn_rule_conflicts = v;
        }
        if unset("point")
            && let Some(v) = user.compaction_point
        {
            self.point = Some(v);
        }
        if unset("answer_wait_secs")
            && let Some(v) = user.answer_wait_secs
        {
            self.answer_wait_secs = Some(v);
        }
        if unset("plan") {
            self.plan = self.plan.or(user.plan_mode);
        }
        if unset("early_start") {
            self.early_start = self.early_start.or(user.early_start);
        }
        if unset("own_checks") {
            self.own_checks = self.own_checks.or(user.own_checks);
        }
        if unset("zero_test_plans") {
            self.zero_test_plans = self.zero_test_plans.or(user.zero_test_plans);
        }
        if unset("concurrent_planner") {
            self.concurrent_planner = self.concurrent_planner.or(user.concurrent_planner);
        }
        if unset("cache_layout") {
            self.cache_layout = self.cache_layout.or(user.cache_layout);
        }
        if unset("plan_streaming") {
            self.plan_streaming = self.plan_streaming.or(user.plan_streaming);
        }
        if unset("local_priority") {
            self.local_priority = self.local_priority.or(user.local_priority);
        }
        if unset("live_changes") {
            self.live_changes = self.live_changes.or(user.live_changes);
        }
        if unset("stay_attached") {
            self.stay_attached = self.stay_attached.or(user.stay_attached);
        }
        if unset("interactive_reserve") {
            self.interactive_reserve = self.interactive_reserve.or(user.interactive_reserve);
        }
        if unset("local_slots") {
            self.local_slots = self.local_slots.or(user.local_slots);
        }
        // Scope by scope: a scope the file sets wins, one it leaves out takes
        // the user's setting (decision 0098).
        self.reasoning = self.reasoning.over(user.reasoning);
    }

    /// The small-request settings this run takes (decision 0100): the flag or
    /// run file, else the user's setting (merged by [`Self::load_with`]),
    /// else `full` with no early start.
    pub fn small_requests(&self) -> kgraf_orchestrator::triage::SmallRequestConfig {
        kgraf_orchestrator::triage::SmallRequestConfig {
            plan: self.plan.unwrap_or_default(),
            early_start: self.early_start.unwrap_or(false),
        }
    }

    /// The run's reasoning setting, with `planner_reasoning` read as the
    /// `planner` override. Both set is refused: one of them would be
    /// ignored.
    pub fn reasoning_levels(&self) -> Result<kgraf_provider::ReasoningLevels> {
        use kgraf_provider::{ReasoningGroup, ReasoningScope};
        let planner = ReasoningScope::Group(ReasoningGroup::Planner);
        match (self.planner_reasoning, self.reasoning.get(planner)) {
            (None, _) => Ok(self.reasoning),
            (Some(level), None) => Ok(self.reasoning.with(planner, level.into())),
            (Some(level), Some(other)) => Err(Error::Invalid(format!(
                "the planner's reasoning level is set twice: `planner_reasoning`                  (`--planner-reasoning`) is `{level}` and `reasoning.planner` is `{other}`;                  set one"
            ))),
        }
    }

    /// Whole-process readiness: can this configuration run anything at all? Routes
    /// present and well formed, rate limits well formed and on used routes, the
    /// context window and compaction point valid, the concurrency limits nonzero,
    /// the price table readable (no spend cap: decision 0080). Reads the price
    /// table and nothing
    /// else; writes nothing, **except** that a non-empty, otherwise-valid
    /// `rate_limits` opens (and, on first use, creates) the per-user shared rate
    /// limit store ([`limiters`], decision 0072): that open is itself the
    /// fail-loud check this method exists to do, the file it creates is the same
    /// one `Host::open` would create moments later, and opening it touches no
    /// project state. Per-route facts (catalog, credential, prices) are
    /// [`crate::Host::check_ready`]'s.
    ///
    /// Delegates to [`Self::check_configured_with_store`] with
    /// [`production_rate_limit_store_path`], the real per-user file; that
    /// method takes the path explicitly only so this crate's own tests can each
    /// point at a temporary file instead (no test may touch the
    /// real user directory).
    pub fn check_configured(&self) -> Result<(), NotReady> {
        // Resolved lazily: `limiters` never touches `store_path` at all when
        // `rate_limits` is empty, so an empty-rate-limits caller (most of
        // them) must not pay `production_rate_limit_store_path`'s test-mode
        // panic (or, in production, an unnecessary directory resolution)
        // just because this method happened to be called.
        let store_path = if self.rate_limits.is_empty() {
            None
        } else {
            production_rate_limit_store_path()
        };
        self.check_configured_with_store(store_path.as_deref())
    }

    /// [`Self::check_configured`] with the shared rate limit store's path given
    /// explicitly.
    pub(crate) fn check_configured_with_store(
        &self,
        store_path: Option<&Path>,
    ) -> Result<(), NotReady> {
        if self.routes.is_empty() {
            return Err(NotReady::NoRoutes);
        }
        let invalid = |e: Error| NotReady::Invalid(e.to_string());
        let (_, used) = self.planner_and_used().map_err(invalid)?;
        self.context()
            .map_err(|e| NotReady::Invalid(e.to_string()))?;
        kgraf_orchestrator::Limits::new(self.max_items, self.max_agents)
            .map_err(|e| NotReady::Invalid(e.to_string()))?;
        limiters(&self.rate_limits, &used, store_path).map_err(invalid)?;
        self.check_bounds().map_err(invalid)?;
        read_prices(&self.prices).map_err(|e| NotReady::PricesUnreadable {
            path: self.prices.clone(),
            detail: format!("{e:#}"),
        })?;
        Ok(())
    }

    /// The contract-check bounds, when checks are on: a zero bound would time
    /// out every check, which reads as a run with checks that never pass. And
    /// the worker shell timeout, when set (decision 0084): zero kills every
    /// command.
    pub(crate) fn check_bounds(&self) -> Result<()> {
        if self.contract_checks {
            for (flag, bound) in [
                ("--check-timeout", self.check_timeout),
                ("--check-compile-timeout", self.check_compile_timeout),
            ] {
                if bound.is_zero() {
                    return Err(Error::Invalid(format!(
                        "{flag} must be at least one second: every contract check would time out"
                    )));
                }
            }
        }
        if self.max_checkpoints == 0 {
            return Err(Error::Invalid(
                "--max-checkpoints must be at least 1: 1 keeps the fixed round limit".into(),
            ));
        }
        // An empty command runs as a no-op shell and passes, so an empty
        // acceptance or gate command would accept everything.
        if self.verify.trim().is_empty() {
            return Err(Error::Invalid(
                "--verify must not be empty: an empty acceptance command passes every attempt"
                    .into(),
            ));
        }
        if self.gate_commands.iter().any(|c| c.trim().is_empty()) {
            return Err(Error::Invalid(
                "--gate-command must not be empty: an empty gate command passes without \
                 checking anything"
                    .into(),
            ));
        }
        // The gate timeout also bounds the acceptance command: zero kills both.
        if self.gate_timeout.is_zero() {
            return Err(Error::Invalid(
                "--gate-timeout must be at least one second: every gate and acceptance command \
                 would be killed"
                    .into(),
            ));
        }
        // Decision 0084: a zero shell timeout would kill every worker command.
        if self.shell_timeout.is_some_and(|t| t.is_zero()) {
            return Err(Error::Invalid(
                "--shell-timeout must be at least one second: every worker shell command \
                 would be killed"
                    .into(),
            ));
        }
        if self.time_limit.is_some_and(|t| t.is_zero()) {
            return Err(Error::Invalid(
                "--time-limit must be at least one second: the planner would have no time".into(),
            ));
        }
        Ok(())
    }

    /// The interactive-priority setting this file gives a run (decision 0100,
    /// section 3). Off unless `local_priority` is true. A shared local server
    /// is one the planner's route and a worker route both name, by route or
    /// by address, on routes that need no credential; `local_slots` is what the user configured on
    /// the server, and unset means unknown.
    pub fn local_priority_config(&self) -> kgraf_orchestrator::local_priority::PriorityConfig {
        let shared_local_route = (|| {
            let first = self.routes.first()?;
            let planner = RouteSpec::parse(self.planner.as_deref().unwrap_or(first)).ok()?;
            let shared = self.routes.iter().any(|r| {
                split_route(r).is_ok_and(|(route, _)| {
                    crate::local_server::same_local_server(&planner.route, &route)
                })
            });
            Some(shared)
        })()
        .unwrap_or(false);
        kgraf_orchestrator::local_priority::PriorityConfig {
            enabled: self.local_priority.unwrap_or(false),
            slots: self.local_slots,
            shared_local_route,
        }
    }

    /// The planner route, and every route the run uses (the planner's included).
    pub(crate) fn planner_and_used(&self) -> Result<(RouteSpec, BTreeSet<String>)> {
        let first = self
            .routes
            .first()
            .ok_or_else(|| Error::Invalid("give at least one --route route:model".into()))?;
        // Worker and planner routes do generative work only (decision 0089): a
        // kind prefix there is refused, never read as part of the route id.
        for spec in self.routes.iter().chain(self.planner.iter()) {
            generative_only(spec)?;
        }
        let planner = RouteSpec::parse(self.planner.as_deref().unwrap_or(first))?;
        let mut used = BTreeSet::from([planner.route.clone()]);
        for spec in &self.routes {
            used.insert(split_route(spec)?.0);
        }
        // A model route is a used route too (decision 0089): `--rate-limit`
        // paces its calls as it paces a worker's.
        for spec in self.model_route_specs()? {
            used.insert(spec.route.route);
        }
        Ok((planner, used))
    }

    /// [`Self::model_routes`], parsed: each names a non-generative kind, and no
    /// `kind=route:model` repeats.
    pub fn model_route_specs(&self) -> Result<Vec<ModelRouteSpec>> {
        let mut out: Vec<ModelRouteSpec> = Vec::with_capacity(self.model_routes.len());
        for spec in &self.model_routes {
            let parsed = ModelRouteSpec::parse(spec)?;
            if out.contains(&parsed) {
                return Err(Error::Invalid(format!(
                    "model route `{spec}` is given twice"
                )));
            }
            out.push(parsed);
        }
        Ok(out)
    }

    /// [`Self::consult`], parsed and checked against the model routes.
    pub fn consult_specs(&self) -> Result<Vec<kgraf_orchestrator::consult::ConsultSpec>> {
        crate::consult_config::consult_specs(&self.consult, &self.model_route_specs()?)
    }
}

/// Refuse a kind prefix on a worker or planner route.
fn generative_only(spec: &str) -> Result<()> {
    let (kind, rest) = kgraf_core::split_kind_prefix(spec)
        .map_err(|e| Error::Invalid(format!("`{spec}`: {e}")))?;
    if rest.len() == spec.len() {
        // No prefix (an `=` inside the model name is not one).
        return Ok(());
    }
    if kind.is_generative() {
        return Err(Error::Invalid(format!(
            "`{spec}`: --route and --planner take no kind prefix; they are generative already"
        )));
    }
    Err(Error::Invalid(format!(
        "`{spec}` names the {kind} kind, but --route and --planner run generative work only; \
         declare a {kind} route with --model-route (`model_routes` in run.json)"
    )))
}

/// A non-generative route: `kind=route:model` (decision 0089).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRouteSpec {
    pub kind: kgraf_core::ModelKind,
    pub route: RouteSpec,
}

impl ModelRouteSpec {
    /// Parse `kind=route:model`. A spec with no kind, or the generative kind,
    /// is refused: generative routes are `--route` and `--planner`.
    pub fn parse(spec: &str) -> Result<Self> {
        let (kind, rest) = kgraf_core::split_kind_prefix(spec)
            .map_err(|e| Error::Invalid(format!("`{spec}`: {e}")))?;
        if kind.is_generative() {
            return Err(Error::Invalid(format!(
                "model route `{spec}` names no non-generative kind; write kind=route:model with \
                 a kind of {}; generative routes go in --route",
                kgraf_core::KINDS
                    .iter()
                    .filter(|k| !k.kind.is_generative())
                    .map(|k| k.kind.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        Ok(Self {
            kind,
            route: RouteSpec::parse(rest)?,
        })
    }
}

impl std::fmt::Display for ModelRouteSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}={}", self.kind, self.route)
    }
}

/// Build the run's non-generative routes from the catalog, each with its own
/// credential through `lookup`, behind its route's limiter where `--rate-limit`
/// sets one: the same limiter the route's generative calls take, bound to the
/// same key, so a route's embedding calls and its worker calls share one pace.
/// A route that does not serve its kind, or has no credential, raises.
pub(crate) fn model_routes_from(
    specs: &[ModelRouteSpec],
    limiters: &Limiters,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<kgraf_provider::ModelRoutes> {
    let mut routes = Vec::with_capacity(specs.len());
    for spec in specs {
        let entry = kgraf_fleet::entry(&spec.route.route).settings()?;
        let credential = kgraf_fleet::credential_from(entry, &lookup)
            .map_err(|e| Error::Credential(crate::error::Chained::bare(Box::new(e))))?;
        let route =
            kgraf_fleet::build_kind(spec.kind, &spec.route.route, &credential, &spec.route.model)
                .settings()?;
        routes.push(match limiters.get(&spec.route.route) {
            Some(limiter) => {
                limiter.bind_key(&key_id(&credential));
                route.with_limiter(limiter.clone())
            }
            None => route,
        });
    }
    Ok(kgraf_provider::ModelRoutes::new(routes))
}

/// Read and parse a price table, as the command did.
pub fn read_prices(path: &Path) -> Result<PriceTable> {
    let mut table: PriceTable = serde_json::from_str(
        &std::fs::read_to_string(path).with_step(|| format!("cannot read {}", path.display()))?,
    )
    .step("the price table is not valid JSON")?;
    // A route that names a user-chosen deployment is priced only under its
    // `<model>@<route>` key, never by a bare model entry that may not be it.
    for route in kgraf_fleet::route_scoped_price_routes() {
        table.require_route_scoped(route);
    }
    Ok(table)
}

/// A provider route and a model on it: `route:model`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RouteSpec {
    /// The catalog route id (`kgraf providers`).
    pub route: String,
    pub model: String,
}

impl RouteSpec {
    pub fn parse(spec: &str) -> Result<Self> {
        let (route, model) = split_route(spec)?;
        Ok(Self { route, model })
    }
}

impl std::fmt::Display for RouteSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.route, self.model)
    }
}

impl std::str::FromStr for RouteSpec {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Self::parse(s)
    }
}

/// `route:model`.
pub(crate) fn split_route(spec: &str) -> Result<(String, String)> {
    let not = || Error::Invalid(format!("`{spec}` is not route:model"));
    let (r, m) = spec.split_once(':').ok_or_else(not)?;
    if r.is_empty() || m.is_empty() {
        return Err(not());
    }
    Ok((r.to_owned(), m.to_owned()))
}

/// Route name to its shared limiter: every provider built for a route
/// passes the same limiter, since a vendor's limit is per endpoint and key.
pub(crate) type Limiters = BTreeMap<String, Arc<RouteLimiter>>;

/// The real per-user shared rate limit store path
/// (`kgraf_provider::default_store_path`), used only by this crate's two
/// production call sites ([`RunConfig::check_configured`] and
/// [`crate::Host::open`]).
///
/// **Never callable from this crate's own tests.** A test that resolved the
/// default store would write a real `rate-limits.sqlite3` into the actual
/// per-user data directory. `kgraf_provider::default_store_path`
/// already panics under its own crate's `cfg(test)`, which does not cover a
/// *dependent* crate's tests (this one): when `kgraf-host` is the crate under
/// test, `kgraf-provider` is compiled as an ordinary, non-test dependency, so
/// its own guard never fires here. This wrapper adds the matching guard on
/// this crate's side of the same two call sites, so no test in this crate,
/// present or future, can reach the real directory through either of them:
/// `#[cfg(test)]` panics instead of resolving anything.
#[cfg(not(test))]
pub(crate) fn production_rate_limit_store_path() -> Option<PathBuf> {
    kgraf_provider::default_store_path()
}

/// [`production_rate_limit_store_path`]'s test build: see its doc comment.
#[cfg(test)]
pub(crate) fn production_rate_limit_store_path() -> Option<PathBuf> {
    panic!(
        "a test in kgraf-host resolved the real per-user rate limit store path; pass an \
         explicit store path instead (RunConfig::check_configured_with_store, or limiters's \
         store_path parameter)"
    );
}

/// Parse `--rate-limit ROUTE=RPM[/BURST][@MAX_WAIT_MS]`. A limit on a route the
/// run does not use is refused: an ignored parameter must raise.
///
/// Every limiter is built on the shared, cross-process store at `store_path`
/// (decision 0072). Both production callers
/// ([`RunConfig::check_configured_with_store`] and [`crate::Host::open`]) pass
/// [`production_rate_limit_store_path`], the one per-user file every kGraf
/// process on this machine shares; this function takes the path rather than
/// resolving it itself only so this crate's tests can each point at their own
/// temporary file instead of the real user's shared state.
/// There is no path here that falls back to a process-local `governor`
/// limiter: `RouteLimiter::new` (in-process only) exists solely for
/// `kgraf-provider`'s own tests and bench. If `store_path` is `None` (no
/// per-user data directory on this machine) or the store cannot be opened,
/// the run refuses to start rather than silently limiting only within this
/// process.
///
/// **Every spec is parsed and validated first, in one pass over `specs`, with
/// no disk access at all; the shared store is opened only once every spec has
/// passed**: an invalid `--rate-limit` (a bad route, an
/// unused route, a duplicate, a bad limit) must not have already created a
/// file on disk before it is reported.
pub(crate) fn limiters(
    specs: &[String],
    used: &BTreeSet<String>,
    store_path: Option<&Path>,
) -> Result<Limiters> {
    limiters_reserving(specs, used, store_path, false)
}

/// [`limiters`], with `interactive_reserve` says whether each route this
/// process registers holds the last request of its burst for the user's own
/// calls. The setting is written to the shared row, so it binds every
/// process on the route's key.
pub(crate) fn limiters_reserving(
    specs: &[String],
    used: &BTreeSet<String>,
    store_path: Option<&Path>,
    interactive_reserve: bool,
) -> Result<Limiters> {
    if specs.is_empty() {
        return Ok(Limiters::new());
    }
    let mut parsed = Vec::with_capacity(specs.len());
    let mut seen = BTreeSet::new();
    for spec in specs {
        let (route, limit) = spec.split_once('=').ok_or_else(|| {
            Error::Invalid(format!("`{spec}` is not ROUTE=RPM[/BURST][@MAX_WAIT_MS]"))
        })?;
        if !used.contains(route) {
            return Err(Error::Invalid(format!(
                "--rate-limit names route `{route}`, which no --route or --planner uses"
            )));
        }
        if !seen.insert(route.to_owned()) {
            return Err(Error::Invalid(format!(
                "--rate-limit gives route `{route}` twice"
            )));
        }
        let limit = RateLimit::parse(limit).lift()?;
        parsed.push((route.to_owned(), limit));
    }

    let path = store_path.ok_or_else(|| {
        Error::Invalid(
            "no per-user data directory is available on this machine, so a --rate-limit cannot \
             be enforced across processes"
                .into(),
        )
    })?;
    let store = Arc::new(
        SharedLimiterStore::open(path)
            .map_err(|e| Error::Invalid(format!("cannot open the shared rate limit store: {e}")))?
            .with_interactive_reserve(interactive_reserve),
    );
    let mut out = Limiters::new();
    for (route, limit) in parsed {
        out.insert(
            route.clone(),
            RouteLimiter::new_shared(route, limit, store.clone()).lift()?,
        );
    }
    Ok(out)
}

/// The route's provider, with the environment lookup given. A missing credential is
/// [`Error::Credential`]: a scheduler disables the schedule with that reason.
#[cfg(test)]
pub(crate) fn provider_from(
    route: &str,
    model: &str,
    limiters: &Limiters,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Arc<dyn Provider>> {
    provider_from_declared(route, model, limiters, lookup, false)
}

/// [`provider_from`] for a route the run file declares to take
/// `prompt_cache_key` (`prompt_cache_key`).
pub(crate) fn provider_from_declared(
    route: &str,
    model: &str,
    limiters: &Limiters,
    lookup: impl Fn(&str) -> Option<String>,
    prompt_cache_key: bool,
) -> Result<Arc<dyn Provider>> {
    let entry = kgraf_fleet::entry(route).settings()?;
    let credential = kgraf_fleet::credential_from(entry, lookup)
        .map_err(|e| Error::Credential(crate::error::Chained::bare(Box::new(e))))?;
    provider_with_declared(route, &credential, model, limiters, prompt_cache_key)
}

/// The route's provider from `credential`. A catalog entry that cannot be
/// configured is a settings failure: it fails the same way every time.
#[cfg(test)]
pub(crate) fn provider_with(
    route: &str,
    credential: &str,
    model: &str,
    limiters: &Limiters,
) -> Result<Arc<dyn Provider>> {
    provider_with_declared(route, credential, model, limiters, false)
}

pub(crate) fn provider_with_declared(
    route: &str,
    credential: &str,
    model: &str,
    limiters: &Limiters,
    prompt_cache_key: bool,
) -> Result<Arc<dyn Provider>> {
    let provider: Arc<dyn Provider> = Arc::from(
        kgraf_fleet::build_declared(
            route,
            credential,
            vec![model.to_owned()],
            kgraf_core::legacy::env_var,
            prompt_cache_key,
        )
        .settings()?,
    );
    Ok(limited(provider, route, credential, limiters))
}

/// The route's limiter around a provider, when one is configured, and a route
/// recorder otherwise, so every call's ledger row names its route whether or not
/// the route is limited. The one place `--rate-limit` reaches a provider, so its
/// test covers the wiring.
///
/// Binds the shared limiter's key to `key_id(credential)` (never the
/// credential itself) before the provider it wraps can be called: a route's
/// credential does not change mid-run, so the first bind is the only one that
/// matters, and it always happens here, before `RateLimited` hands the
/// provider to any caller.
pub(crate) fn limited(
    provider: Arc<dyn Provider>,
    route: &str,
    credential: &str,
    limiters: &Limiters,
) -> Arc<dyn Provider> {
    match limiters.get(route) {
        Some(limiter) => {
            limiter.bind_key(&key_id(credential));
            Arc::new(RateLimited::new(provider, limiter.clone()))
        }
        None => Arc::new(RouteRecorded::new(provider, route)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decision 0088: a run file does not choose whether worktrees are kept.
    /// Without the key it loads with the default; with it, whatever the
    /// value, it is refused, naming where the choice is made, never ignored.
    /// A configuration serialized back out never carries the key.
    #[test]
    fn a_run_file_that_sets_worktrees_is_refused_not_ignored() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        let load = |body: &str| {
            std::fs::write(&path, body).expect("write");
            RunConfig::load("/project", &path)
        };
        let base = r#""routes": ["ollama:llama3"], "prices": "p.json""#;
        let plain = load(&format!("{{{base}}}")).expect("load");
        assert_eq!(plain.worktrees, WorktreeRetention::Delete);
        for value in ["\"keep\"", "\"delete\"", "\"sometimes\""] {
            let refused = load(&format!(r#"{{{base}, "worktrees": {value}}}"#))
                .expect_err("the key is refused")
                .to_string();
            assert!(
                refused.contains("worktrees")
                    && refused.contains("--keep-worktrees")
                    && refused.contains("Delete worker worktrees after use"),
                "{refused}"
            );
        }
        let mut keep = plain;
        keep.worktrees = WorktreeRetention::Keep;
        let text = serde_json::to_string(&keep).expect("json");
        assert!(!text.contains("worktrees"), "{text}");
    }

    #[test]
    fn a_loaded_file_takes_the_commands_defaults_and_resolves_prices_beside_it() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        std::fs::write(
            &path,
            r#"{"routes": ["ollama:llama3"], "prices": "prices.json"}"#,
        )
        .expect("write");
        let loaded = RunConfig::load("/project", &path).expect("load");
        let mut expected = RunConfig::new(
            "/project",
            vec!["ollama:llama3".into()],
            dir.path().join("prices.json"),
        );
        assert_eq!(loaded, expected);
        std::fs::write(
            &path,
            r#"{"routes": [], "prices": "/p", "cap_run": 1, "typo": 1}"#,
        )
        .expect("write");
        assert!(
            RunConfig::load("/project", &path).is_err(),
            "an unknown field is refused, never ignored"
        );
        expected.gate_timeout = Duration::from_secs(60);
        let round = serde_json::to_string(&expected).expect("json");
        assert!(round.contains(r#""gate_timeout":60"#), "{round}");
    }

    /// Decision 0080: kGraf does not limit spend. An old run file that still
    /// sets `cap_run`, `cap_task` or `cap_hour` loads without error, exactly
    /// as one with none set, since decision 0080 deprecated the fields but
    /// kept them in the format for this reason.
    #[test]
    fn an_old_file_with_deprecated_caps_still_loads() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        std::fs::write(
            &path,
            r#"{"routes": ["ollama:llama3"], "prices": "prices.json",
                "cap_run": 2.5, "cap_task": 0.5, "cap_hour": 1.0}"#,
        )
        .expect("write");
        let loaded = RunConfig::load("/project", &path).expect("an old cap never errors");
        assert_eq!(loaded.cap_run, Some(2.5));
        assert_eq!(loaded.cap_task, Some(0.5));
        assert_eq!(loaded.cap_hour, Some(1.0));
    }

    #[test]
    fn configured_checks_what_the_whole_process_needs() {
        // A store path under this test's own tempdir, never
        // `check_configured()`'s real per-user default. No assertion below may
        // be changed to call `check_configured()` directly.
        let dir = tempfile::tempdir().expect("dir");
        let prices = dir.path().join("prices.json");
        let store_path_buf = dir.path().join("rate-limits.sqlite3");
        let store_path = Some(store_path_buf.as_path());
        let mut c = RunConfig::new(dir.path(), vec![], &prices);
        assert_eq!(
            c.check_configured_with_store(store_path),
            Err(NotReady::NoRoutes)
        );
        c.routes = vec!["kimi".into()];
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(_))
        ));
        c.routes = vec!["ollama:llama3".into()];
        c.rate_limits = vec!["kimi=60".into()];
        assert!(
            matches!(
                c.check_configured_with_store(store_path),
                Err(NotReady::Invalid(m)) if m.contains("kimi")
            ),
            "a limit on an unused route, rejected before the store is ever opened"
        );
        assert!(
            !store_path_buf.exists(),
            "an invalid --rate-limit must not have already created the store file"
        );
        c.rate_limits.clear();
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::PricesUnreadable { .. })
        ));
        std::fs::write(&prices, "{}").expect("write");
        assert_eq!(c.check_configured_with_store(store_path), Ok(()));
        // Decision 0080: kGraf does not limit spend, so a deprecated cap of
        // any value, even zero, is never itself a readiness failure.
        c.cap_task = Some(0.0);
        assert_eq!(c.check_configured_with_store(store_path), Ok(()));
        c.cap_task = None;
        c.point = Some(200);
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(_))
        ));
        c.point = None;
        c.max_agents = 0;
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(_))
        ));
        c.max_agents = 1;
        // Decision 0084: a zero shell timeout would kill every worker command.
        c.shell_timeout = Some(Duration::ZERO);
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(m)) if m.contains("--shell-timeout")
        ));
        c.shell_timeout = Some(Duration::from_secs(1));
        assert_eq!(c.check_configured_with_store(store_path), Ok(()));

        // An empty acceptance or gate command passes everything; a zero gate
        // timeout kills everything.
        let original = c.clone();
        c.verify = "  ".into();
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(m)) if m.contains("--verify")
        ));
        c = original.clone();
        c.gate_commands = vec!["cargo test".into(), String::new()];
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(m)) if m.contains("--gate-command")
        ));
        c = original.clone();
        c.gate_timeout = Duration::ZERO;
        assert!(matches!(
            c.check_configured_with_store(store_path),
            Err(NotReady::Invalid(m)) if m.contains("--gate-timeout")
        ));
        assert_eq!(original.check_configured_with_store(store_path), Ok(()));
    }

    /// Decision 0084: `shell_timeout` in a run file is seconds, absent is
    /// `None` (the worker configuration decides), and it round-trips.
    #[test]
    fn a_run_files_shell_timeout_is_seconds_and_optional() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "shell_timeout": 900}"#,
        )
        .expect("write");
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(c.shell_timeout, Some(Duration::from_secs(900)));
        let back: RunConfig =
            serde_json::from_str(&serde_json::to_string(&c).expect("ser")).expect("de");
        assert_eq!(back.shell_timeout, Some(Duration::from_secs(900)));
        std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#).expect("write");
        assert_eq!(
            RunConfig::load(dir.path(), &path)
                .expect("load")
                .shell_timeout,
            None
        );
    }

    /// The public `check_configured()` (no rate limits
    /// configured) never touches the shared store at all, so it is safe to
    /// call directly even in a test; this is the one test allowed to call it,
    /// specifically to pin that "no rate limits configured" never opens
    /// anything.
    #[test]
    fn check_configured_with_no_rate_limits_never_touches_the_shared_store() {
        let dir = tempfile::tempdir().expect("dir");
        let prices = dir.path().join("prices.json");
        std::fs::write(&prices, "{}").expect("write");
        let c = RunConfig::new(dir.path(), vec!["kimi:model".into()], &prices);
        assert_eq!(c.rate_limits, Vec::<String>::new());
        assert_eq!(c.check_configured(), Ok(()));
    }

    /// A test that calls the *public*
    /// `check_configured()` (never `check_configured_with_store`) with a
    /// valid, used `--rate-limit` must not silently touch the user's real
    /// per-user data directory; `production_rate_limit_store_path` must
    /// panic instead.
    #[test]
    #[should_panic(expected = "resolved the real per-user rate limit store path")]
    fn check_configured_refuses_to_resolve_the_real_store_path_in_a_test() {
        let dir = tempfile::tempdir().expect("dir");
        let prices = dir.path().join("prices.json");
        std::fs::write(&prices, "{}").expect("write");
        let mut c = RunConfig::new(dir.path(), vec!["kimi:model".into()], &prices);
        c.rate_limits = vec!["kimi=60".into()];
        let _ = c.check_configured();
    }

    /// Decision 0089: generative work never reaches a non-generative route.
    #[test]
    fn a_kind_prefix_on_a_worker_or_planner_route_is_refused_naming_model_route() {
        let mut c = RunConfig::new("/p", vec!["embedding=openai:e".into()], "p.json");
        let err = c.planner_and_used().expect_err("refused").to_string();
        assert!(
            err.contains("--model-route") && err.contains("embedding"),
            "{err}"
        );
        c.routes = vec!["ollama:llama3".into()];
        c.planner = Some("typed-decision=systemone:jev-latest".into());
        assert!(c.planner_and_used().is_err());
        c.planner = Some("generative=ollama:llama3".into());
        assert!(
            c.planner_and_used().is_err(),
            "a redundant prefix is refused too"
        );
        c.planner = None;
        // An `=` inside a model name is not a prefix.
        c.routes = vec!["ollama:llama3=q4".into()];
        c.planner_and_used().expect("plain generative route");
    }

    #[test]
    fn a_model_route_must_name_a_non_generative_kind_once() {
        let mut c = RunConfig::new("/p", vec!["ollama:llama3".into()], "p.json");
        c.model_routes = vec!["openai:text-embedding-3-small".into()];
        let err = c.model_route_specs().expect_err("no kind").to_string();
        assert!(err.contains("typed-decision, embedding, rerank"), "{err}");
        c.model_routes = vec!["generative=ollama:llama3".into()];
        assert!(c.model_route_specs().is_err());
        c.model_routes = vec!["world=ollama:m".into()];
        assert!(
            c.model_route_specs().is_err(),
            "an unregistered kind raises"
        );
        c.model_routes = vec!["embedding=openai:e".into(), "embedding=openai:e".into()];
        assert!(c.model_route_specs().is_err(), "a repeat raises");
        c.model_routes = vec!["embedding=openai:e".into(), "rerank=llama-cpp:r".into()];
        let specs = c.model_route_specs().expect("parsed");
        assert_eq!(specs[0].kind, kgraf_core::ModelKind::EMBEDDING);
        assert_eq!(specs[1].route.route, "llama-cpp");
        assert_eq!(specs[1].to_string(), "rerank=llama-cpp:r");
        // The planner check runs it too, so `check_configured` and `open` refuse.
        c.model_routes = vec!["openai:e".into()];
        assert!(c.planner_and_used().is_err());
    }

    #[test]
    fn model_routes_load_from_a_run_file_and_are_left_out_when_empty() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        std::fs::write(
            &path,
            r#"{"routes": ["ollama:llama3"], "prices": "p.json",
                "model_routes": ["embedding=ollama:nomic-embed-text"]}"#,
        )
        .expect("write");
        let loaded = RunConfig::load("/project", &path).expect("load");
        assert_eq!(
            loaded.model_routes,
            vec!["embedding=ollama:nomic-embed-text"]
        );
        let mut plain = loaded.clone();
        plain.model_routes.clear();
        let text = serde_json::to_string(&plain).expect("json");
        assert!(!text.contains("model_routes"), "{text}");
    }

    #[test]
    fn model_routes_are_built_with_their_own_credentials_and_offer_their_tools() {
        let specs = vec![
            ModelRouteSpec::parse("embedding=openai:text-embedding-3-small").expect("e"),
            ModelRouteSpec::parse("typed-decision=systemone:jev-latest").expect("d"),
        ];
        // No credential for the remote route: raised, naming the variable.
        let err = model_routes_from(&specs, &Limiters::new(), |_| None).expect_err("no key");
        assert!(matches!(err, Error::Credential(_)), "{err}");
        let routes = model_routes_from(&specs, &Limiters::new(), |name| {
            (name == "KGRAF_OPENAI_API_KEY").then(|| "sk-test-model-kinds-000000".to_owned())
        })
        .expect("built");
        assert_eq!(
            routes.kinds(),
            vec![
                kgraf_core::ModelKind::TYPED_DECISION,
                kgraf_core::ModelKind::EMBEDDING
            ]
        );
        let ledger = std::sync::Arc::new(kgraf_provider::Ledger::open_in_memory().expect("ledger"));
        let calls = kgraf_tools::ModelCalls::new(ledger, std::sync::Arc::new(routes));
        let names: Vec<String> = kgraf_tools::model_tools(&calls)
            .iter()
            .map(|t| t.name().to_owned())
            .collect();
        assert_eq!(names, vec!["decide", "embed"]);
        // A route that does not serve the kind is refused at build.
        let wrong = vec![ModelRouteSpec::parse("embedding=anthropic:m").expect("parse")];
        assert!(
            model_routes_from(&wrong, &Limiters::new(), |_| Some(
                "k-000000000000000000".into()
            ))
            .is_err()
        );
    }

    #[test]
    fn a_rate_limit_on_a_model_route_is_accepted_and_paces_that_route() {
        let dir = tempfile::tempdir().expect("dir");
        let store = dir.path().join("rate-limits.sqlite3");
        let prices = dir.path().join("prices.json");
        let mut c = RunConfig::new(dir.path(), vec!["ollama:llama3".into()], &prices);
        c.model_routes = vec!["embedding=tei:bge".into(), "rerank=tei:bge".into()];
        let (_, used) = c.planner_and_used().expect("used");
        assert!(used.contains("tei"), "{used:?}");
        let paced = limiters(&["tei=60".into()], &used, Some(&store)).expect("limiters");
        let routes = model_routes_from(&c.model_route_specs().expect("specs"), &paced, |_| None)
            .expect("built");
        assert_eq!(routes.iter().count(), 2);
        for route in routes.iter() {
            let limiter = route.limiter().expect("paced");
            assert!(Arc::ptr_eq(limiter, &paced["tei"]), "one shared limiter");
        }
        // A limit on a route neither kind of route uses is still refused.
        assert!(limiters(&["kimi=60".into()], &used, Some(&store)).is_err());
    }

    #[test]
    fn readiness_names_an_unserved_kind_an_unknown_route_and_a_missing_key() {
        use crate::host::check_model_routes;
        let spec = |s: &str| ModelRouteSpec::parse(s).expect("parse");
        let none = |_: &str| None;
        let err = check_model_routes(&[spec("embedding=anthropic:m")], Some(&none))
            .expect_err("not served");
        assert!(
            err.to_string().contains("does not serve embedding"),
            "{err}"
        );
        assert!(matches!(
            check_model_routes(&[spec("rerank=nowhere:m")], Some(&none)),
            Err(NotReady::UnknownRoute { .. })
        ));
        assert!(matches!(
            check_model_routes(&[spec("embedding=openai:e")], Some(&none)),
            Err(NotReady::MissingCredential { .. })
        ));
        check_model_routes(&[spec("typed-decision=systemone:jev-latest")], Some(&none))
            .expect("a local route needs no key");
    }

    /// Interactive priority is off unless the file turns it on, and it takes
    /// the planner's route as a shared local server only when a worker uses
    /// that same local route.
    /// The user's setting turns it on for a run file that is silent; the file
    /// outranks the setting either way.
    #[test]
    fn the_user_setting_turns_local_priority_on_and_the_run_file_outranks_it() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        let user = crate::limits::UserLimits {
            local_priority: Some(true),
            ..Default::default()
        };
        std::fs::write(&path, r#"{"routes": ["ollama:m"], "prices": "p.json"}"#).expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(c.local_priority, Some(true));
        assert!(c.local_priority_config().enabled);
        std::fs::write(
            &path,
            r#"{"routes": ["ollama:m"], "prices": "p.json", "local_priority": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(c.local_priority, Some(false), "the file wins");
        assert!(!c.local_priority_config().enabled);
    }

    /// The server is the unit, not the route name: a planner on one catalog
    /// route and a worker on another at the same address share slots.
    #[test]
    fn two_routes_at_one_local_address_share_the_server() {
        let mut c = RunConfig::new("/p", vec!["tei:m".into()], "p.json");
        c.planner = Some("llama-cpp:m".into());
        assert!(c.local_priority_config().shared_local_route);
        c.routes = vec!["ollama:m".into()];
        assert!(!c.local_priority_config().shared_local_route);
    }

    /// The three live-change switches: a run file that leaves one out takes
    /// the user's setting, a run file that names one keeps its own, and with
    /// neither they stay unset.
    #[test]
    fn the_live_change_switches_take_the_run_file_then_the_user_setting() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        let user = crate::limits::UserLimits {
            live_changes: Some(true),
            stay_attached: Some(true),
            interactive_reserve: Some(true),
            ..Default::default()
        };
        std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#).expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(
            (c.live_changes, c.stay_attached, c.interactive_reserve),
            (Some(true), Some(true), Some(true))
        );
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(
            (c.live_changes, c.stay_attached, c.interactive_reserve),
            (None, None, None)
        );
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "live_changes": false,
                "stay_attached": false, "interactive_reserve": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(
            (c.live_changes, c.stay_attached, c.interactive_reserve),
            (Some(false), Some(false), Some(false)),
            "the file wins"
        );
    }

    #[test]
    fn local_priority_is_off_by_default_and_reads_the_shared_local_route() {
        let mut c = RunConfig::new("/p", vec!["ollama:llama3".into()], "p.json");
        let off = c.local_priority_config();
        assert!(!off.enabled, "off by default");
        assert_eq!(off.slots, None, "the slot count is unknown until set");
        assert!(off.shared_local_route, "planner and worker share ollama");
        c.local_priority = Some(true);
        c.local_slots = Some(4);
        let on = c.local_priority_config();
        assert_eq!((on.enabled, on.slots), (true, Some(4)));
        // A hosted planner shares no local server.
        c.planner = Some("kimi:k".into());
        assert!(!c.local_priority_config().shared_local_route);
        // The planner is local but no worker runs on its route.
        c.planner = Some("ollama:llama3".into());
        c.routes = vec!["kimi:k".into()];
        assert!(!c.local_priority_config().shared_local_route);
        // The run file's keys parse; an absent key is unset.
        let parsed: RunConfig = serde_json::from_str(
            r#"{"routes": ["ollama:m"], "prices": "p.json",
                "local_priority": true, "local_slots": 6}"#,
        )
        .expect("parse");
        assert_eq!(
            (parsed.local_priority, parsed.local_slots),
            (Some(true), Some(6))
        );
    }

    /// Decision 0100's two settings: the run file's `plan` and `early_start`
    /// outrank the user's settings, which outrank `full` with no early
    /// start; a file with neither and no setting plans as before.
    #[test]
    fn the_small_request_settings_take_the_run_file_then_the_user_setting() {
        use kgraf_orchestrator::triage::{PlanMode, SmallRequestConfig};
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        let user = crate::limits::UserLimits {
            plan_mode: Some(PlanMode::Auto),
            early_start: Some(true),
            ..Default::default()
        };
        std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#).expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(
            c.small_requests(),
            SmallRequestConfig {
                plan: PlanMode::Auto,
                early_start: true
            }
        );
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "plan": "full", "early_start": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(
            c.small_requests(),
            SmallRequestConfig::default(),
            "the file wins"
        );
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(c.small_requests(), SmallRequestConfig::default());
        assert_eq!((c.own_checks, c.zero_test_plans), (None, None));
        assert_eq!(c.concurrent_planner, None);
        let opt_in = crate::limits::UserLimits {
            own_checks: Some(true),
            zero_test_plans: Some(true),
            concurrent_planner: Some(true),
            cache_layout: None,
            plan_streaming: None,
            ..Default::default()
        };
        let c = RunConfig::load_with(dir.path(), &path, &opt_in).expect("load");
        assert_eq!(
            (c.own_checks, c.zero_test_plans, c.concurrent_planner),
            (Some(true), Some(true), Some(true)),
            "the user setting reaches a run file that names none"
        );
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "own_checks": false, "zero_test_plans": false, "concurrent_planner": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &opt_in).expect("load");
        assert_eq!(
            (c.own_checks, c.zero_test_plans, c.concurrent_planner),
            (Some(false), Some(false), Some(false)),
            "the run file wins"
        );
        std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#).expect("write");
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(
            c.small_requests(),
            SmallRequestConfig::default(),
            "no setting, no file key"
        );
        // The cache layout: the user setting reaches a file that names no
        // key, and the file's key outranks it.
        assert_eq!(c.cache_layout, None);
        let layout = crate::limits::UserLimits {
            cache_layout: Some(true),
            ..Default::default()
        };
        let c = RunConfig::load_with(dir.path(), &path, &layout).expect("load");
        assert_eq!(c.cache_layout, Some(true));
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "cache_layout": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &layout).expect("load");
        assert_eq!(c.cache_layout, Some(false), "the run file wins");
        // Plan streaming: same order.
        std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#).expect("write");
        let streaming = crate::limits::UserLimits {
            plan_streaming: Some(true),
            ..Default::default()
        };
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(c.plan_streaming, None);
        let c = RunConfig::load_with(dir.path(), &path, &streaming).expect("load");
        assert_eq!(c.plan_streaming, Some(true));
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "plan_streaming": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &streaming).expect("load");
        assert_eq!(c.plan_streaming, Some(false), "the run file wins");
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "plan": "small"}"#,
        )
        .expect("write");
        assert!(
            RunConfig::load(dir.path(), &path).is_err(),
            "an unknown mode is refused"
        );
    }

    /// A limit the run file leaves out takes the user's setting, then the
    /// default; a limit the file names stays the file's (like a flag).
    #[test]
    fn a_run_file_outranks_the_user_setting_which_outranks_the_default() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        let user = crate::limits::UserLimits {
            rounds: Some(55),
            max_checkpoints: Some(4),
            worker_max_tokens: Some(2_048),
            planner_max_tokens: Some(65_536),
            window: Some(200_000),
            warn_rule_conflicts: Some(true),
            compaction_point: Some(60),
            answer_wait_secs: Some(600),
            reasoning: kgraf_provider::ReasoningLevels::new(),
            plan_mode: None,
            early_start: None,
            own_checks: None,
            zero_test_plans: None,
            concurrent_planner: None,
            cache_layout: None,
            plan_streaming: None,
            local_priority: None,
            live_changes: None,
            stay_attached: None,
            interactive_reserve: None,
            local_slots: None,
        };
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "steps": 9, "window": 64000}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(c.steps, 9, "the file wins");
        assert_eq!(c.window, 64_000, "the file wins");
        assert_eq!(c.max_tokens, 2_048, "the setting fills what the file omits");
        assert_eq!(c.planner_max_tokens, 65_536);
        assert_eq!(
            c.max_checkpoints, 4,
            "the setting fills what the file omits"
        );
        assert!(
            c.warn_rule_conflicts,
            "the setting fills what the file omits"
        );
        assert_eq!(
            c.answer_wait_secs,
            Some(600),
            "the setting fills what the file omits"
        );
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(c.max_checkpoints, 10, "no setting: default");
        assert!(!c.warn_rule_conflicts, "off by default");
        assert_eq!(c.answer_wait_secs, None, "no setting: measured per call");
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "warn_rule_conflicts": false}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert!(!c.warn_rule_conflicts, "the file wins");
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "max_checkpoints": 2}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(c.max_checkpoints, 2, "the file wins");
        assert_eq!(c.point, Some(60), "the setting fills what the file omits");
        std::fs::write(
            &path,
            r#"{"routes": ["kimi:model"], "prices": "p.json", "point": 40}"#,
        )
        .expect("write");
        let c = RunConfig::load_with(dir.path(), &path, &user).expect("load");
        assert_eq!(c.point, Some(40), "the file wins");
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(c.point, Some(40));
        std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#).expect("write");
        let c = RunConfig::load(dir.path(), &path).expect("load");
        assert_eq!(c.point, None, "no setting: the runtime's default");
        assert_eq!(c.max_tokens, defaults::max_tokens(), "no setting: default");
        assert_eq!(c.planner_max_tokens, 32_768);
        assert_eq!(c.max_tokens, 16_384);
    }

    /// A run file declares which Chat Completions routes take
    /// `prompt_cache_key`; a name that is not a route of the run, is unknown,
    /// or is on another wire refuses the file.
    #[test]
    fn prompt_cache_key_routes_are_checked_when_the_run_file_is_read() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("run.json");
        let load = |routes: &str, declared: &str| {
            std::fs::write(
                &path,
                format!(
                    r#"{{"routes": {routes}, "prices": "p.json", "prompt_cache_key_routes": {declared}}}"#
                ),
            )
            .expect("write");
            RunConfig::load(dir.path(), &path)
        };
        let ok = load(r#"["kimi:model"]"#, r#"["kimi"]"#).expect("a chat route of the run");
        assert!(ok.declares_prompt_cache_key("kimi"));
        assert!(!ok.declares_prompt_cache_key("deepseek"));
        let none = RunConfig::load(dir.path(), &{
            std::fs::write(&path, r#"{"routes": ["kimi:model"], "prices": "p.json"}"#)
                .expect("write");
            path.clone()
        })
        .expect("load");
        assert!(!none.declares_prompt_cache_key("kimi"), "off by default");
        let msg = |r: Result<RunConfig>| r.expect_err("refused").to_string();
        assert!(
            msg(load(r#"["kimi:model"]"#, r#"["deepseek"]"#)).contains("not a route of this run")
        );
        assert!(msg(load(r#"["nope:model"]"#, r#"["nope"]"#)).contains("unknown provider"));
        assert!(msg(load(r#"["openai:model"]"#, r#"["openai"]"#)).contains("cannot be declared"));
    }
}
