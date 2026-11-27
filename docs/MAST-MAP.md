# MAST failure modes and the tests that pin them

MAST is the multi-agent system failure taxonomy of Cemri et al., "Why Do
Multi-Agent LLM Systems Fail?" (arXiv:2503.13657). It names 14 failure modes in
three categories, found in 1,642 traces of 7 multi-agent systems. This file maps
each mode to the kGraf mechanism that prevents or detects it and to the test that
pins that mechanism. A mode with no pinning test is marked GAP, with what a test
would need.

Mode names and numbers are from the paper's Figure 1 and Appendix A. The paper
calls category 1 "System Design Issues". Earlier versions of the paper called it
"Specification Issues".

A test is written `file::test name`. Paths are under `crates/<crate>/tests/`
unless the entry says `lib`, which is a unit test inside the crate source. Each
test listed here passes on the tree that holds this file. A test pins a
mechanism, not a model: no test here claims that a model never makes the
mistake. Where the mistake is in the model's own text, the mechanism detects its
effect (a repeat, an out-of-scope write, a claim the verifier refuses), not its
cause.

## Summary

| Mode | Name | Pinned by | Status |
|---|---|---|---|
| 1.1 | Disobey task specification | acceptance checks run before and after work | covered |
| 1.2 | Disobey role specification | write scope and tool allowlist refuse the call | covered |
| 1.3 | Step repetition | stall detection; resume without repeat | covered |
| 1.4 | Loss of conversation history | append-only transcript, byte-prefix requests, compaction | covered |
| 1.5 | Unaware of termination conditions | step budget, stall stop, time limit, held gate | covered |
| 2.1 | Conversation reset | resume from the transcript and the run record | covered |
| 2.2 | Fail to ask for clarification | question tool answered by the orchestrator | partial, GAP |
| 2.3 | Task derailment | re-grounding on the user's words; write scope | covered |
| 2.4 | Information withholding | reports as data; unreported refusals filed | covered |
| 2.5 | Ignored other agent's input | injection at round boundaries; repeats still stall | covered |
| 2.6 | Reasoning-action mismatch | a claim is checked against the tree | covered |
| 3.1 | Premature termination | no completion without a write; verified unfinished work | covered |
| 3.2 | No or incomplete verification | contract checks, vacuity checks, verifier | covered |
| 3.3 | Incorrect verification | checks tried against stub and reference; flaky recompute | partial, GAP |

## Category 1: system design

### 1.1 Disobey task specification

Mechanism: each work unit carries an acceptance check, and the check is itself
tested before any worker is paid. A check that asserts nothing, or that no
implementation can satisfy, is refused. The verifier's acceptance text reaches
the worker's brief, so the worker and the judge read the same words. A consumer
that expects another signature than its producer fails the stub compile.

Tests:
- `kgraf-orchestrator/contract_checks::a_test_that_asserts_nothing_fails_vacuity_against_the_stub`
- `kgraf-orchestrator/contract_checks::a_consumer_expecting_another_signature_fails_stub_compile_naming_the_files`
- `kgraf-orchestrator/orchestrator::the_verifiers_acceptance_brief_reaches_the_workers_brief`

### 1.2 Disobey role specification

Mechanism: a worker's role is a write scope and a tool set. A write outside the
declared scope, or into repository metadata, is refused at the tool. A write
into another live work unit's scope stops the attempt, and the restart omits the
text that caused it.

Tests:
- `kgraf-runtime/worker_loop::writes_outside_the_declared_scope_or_in_the_repository_metadata_are_refused`
- `kgraf-orchestrator/direct_node::a_write_into_anothers_scope_stops_the_attempt_and_restarts_without_the_text`

### 1.3 Step repetition

Mechanism: the worker loop counts identical calls by a digest of the tool name
and input, and the third identical call ends the attempt as a stall. A restarted
run reads its record and does not repeat a paid call. A retry brief names the
failed command of the previous attempt and only that one.

Tests:
- `kgraf-runtime/worker_loop::a_repeated_identical_call_ends_the_run_as_a_stall`
- `kgraf-orchestrator/restart::a_killed_run_resumes_from_its_record_without_repeating_a_paid_call`
- `kgraf-orchestrator/retry_brief_digest::the_retry_brief_carries_the_previous_attempts_failed_command_and_only_that_one`

### 1.4 Loss of conversation history

Mechanism: the transcript is append-only and each request is a byte prefix of
the next, so no round silently drops earlier text. Compaction keeps the first
instruction verbatim and archives the history it replaces, and a resume keeps
the archive.

Tests:
- `kgraf-runtime/steer::each_request_is_a_byte_prefix_of_the_next_across_an_injection`
- `kgraf-runtime/compaction::a_worker_that_cannot_hand_back_compacts_once_and_goes_on_from_the_verbatim_instruction`
- `kgraf-runtime/compaction::the_pre_compaction_history_is_intact_and_a_resume_keeps_the_archive`

### 1.5 Unaware of termination conditions

Mechanism: every worker has a step budget, with a warning at three rounds left
and a final round that cannot start a call. A stall ends the attempt. A run has an
optional time limit: workers stop before it and the tree they leave is verified.
A gate that keeps failing is held, and its dependents never start.

Tests:
- `kgraf-runtime/worker_loop::the_step_budget_warns_at_three_left_and_a_final_round_tool_call_yields_no_answer`
- `kgraf-orchestrator/time_limit::a_slow_worker_under_a_time_limit_stops_before_it_and_its_tree_is_verified`
- `kgraf-orchestrator/coordination::a_gate_that_keeps_failing_is_held_and_its_dependents_never_run`

## Category 2: inter-agent misalignment

### 2.1 Conversation reset

Mechanism: a cancelled or killed worker resumes from its stored transcript with
the partial usage settled, never from an empty dialogue. A stopped session stays
held across a restart until the user resumes it.

Tests:
- `kgraf-runtime/worker_loop::a_cancel_mid_stream_settles_the_partial_usage_releases_and_resumes_from_the_transcript`
- `kgraf-orchestrator/sessions_restart::a_stopped_session_stays_held_across_a_restart_until_resume_session`

### 2.2 Fail to ask for clarification

Mechanism: a worker has a question tool. The orchestrator answers first from the
instruction log, and only a question it cannot answer reaches the user. At the
plan level, an assumption that no stated fact anchors is raised as a warning
before the parties dispatch.

Tests:
- `kgraf-orchestrator/session_question_flow::a_worker_question_through_the_tool_is_answered_by_the_orchestrator_first`
- `kgraf-host lib::tests::a_hosted_run_answers_a_workers_question_through_the_planner_first`
- `kgraf-orchestrator/contract_flow::an_unanchored_assumption_is_a_warning_and_the_parties_dispatch`

GAP: no test covers a worker that proceeds on a wrong assumption without asking.
That is a property of the model, and the effect is caught later by the
acceptance check (mode 3.2), not at the moment of the guess. A test would need a
recorded model exchange in which the instruction is ambiguous, and a measure of
how often each route asks. That belongs in a live benchmark, not a unit test.

### 2.3 Task derailment

Mechanism: at each resume and at a fixed cadence, the orchestrator re-reads the
user's original words and holds a step that no longer serves them. A worker
cannot leave its write scope.

Tests:
- `kgraf-orchestrator/orchestrator::re_grounding_holds_a_step_that_no_longer_serves_the_original_instruction`
- `kgraf-orchestrator/malformed_answer_retry::a_re_grounding_malformed_every_time_holds_after_the_bound_and_says_so`
- `kgraf-runtime/worker_loop::writes_outside_the_declared_scope_or_in_the_repository_metadata_are_refused`

### 2.4 Information withholding

Mechanism: a worker's report reaches its dependents as data and is a graph node
that readers can subscribe to. A refusal the worker never reports is filed by
kGraf after the second identical refusal. A message that never reached its
recipient is traced and reported to its sender.

Tests:
- `kgraf-orchestrator/coordination::a_report_reaches_dependents_as_data_and_readers_by_subscription_and_is_a_graph_node`
- `kgraf-runtime/kgraf_files_shortfall::the_same_command_refused_twice_without_a_report_is_filed_by_kgraf`
- `kgraf-orchestrator/mailbox_injection::a_message_never_delivered_is_traced_and_reported_to_its_sender`

### 2.5 Ignored other agent's input

Mechanism: a note, an answer or a peer message is injected at the next round
boundary, after the tool results, once. Its effect on the model is not
observable, so the mechanism does not claim uptake. It keeps the failure cheap:
a worker that ignores the note and repeats a call still ends as a stall, and the
retry brief carries the failure forward.

Tests:
- `kgraf-runtime/steer::the_note_follows_the_tool_results_and_the_notice_in_one_user_turn`
- `kgraf-runtime/ignored_note_stall::a_note_the_worker_ignores_does_not_hide_its_repeats_and_is_in_the_history_once`
- `kgraf-orchestrator/retry_brief_digest::the_retry_brief_carries_the_previous_attempts_failed_command_and_only_that_one`

### 2.6 Reasoning-action mismatch

Mechanism: what the model says it did does not count. An announcement with no
tool call gets a notice that quotes it, then a forced tool call where the wire
form allows one. Text that claims progress changes no progress measure. A progress
claim in the run record that the verifier no longer accepts is dropped on
resume.

Tests:
- `kgraf-runtime/announce_without_tool_call::an_announcement_gets_a_notice_that_quotes_it_and_names_the_tool_and_then_a_forced_call`
- `kgraf-runtime/progress_gate::model_text_claiming_progress_changes_nothing`
- `kgraf-orchestrator/orchestrator::a_progress_claim_the_verifier_no_longer_accepts_is_dropped_on_resume`

## Category 3: task verification

### 3.1 Premature termination

Mechanism: an end of turn with no tool call is not a completion for a work unit
that writes files. A worker that stalls or spends its budget after changing files
is verified as unfinished work, not discarded and not trusted. A failing gate
blocks its dependents and produces a remediation node.

Tests:
- `kgraf-runtime/compaction::an_announcement_with_no_tool_call_is_not_a_completion_when_the_contract_writes`
- `kgraf-orchestrator verify (lib)::tests::only_a_stalled_or_spent_worker_that_changed_files_is_verified_unfinished`
- `kgraf-orchestrator/coordination::a_failing_gate_blocks_its_dependents_and_produces_a_remediation_node`

### 3.2 No or incomplete verification

Mechanism: no work unit merges until a verifier has judged its tree. Contract
checks run in stages (stub compile, vacuity against the stub, run against the
reference), and parallel attempts on different providers are selected by the
verifier, not by the attempts' own claims.

Tests:
- `kgraf-orchestrator/contract_checks::a_sound_rust_contract_passes_every_stage_in_order_and_leaves_the_base_untouched`
- `kgraf-orchestrator/contract_checks::a_test_that_asserts_nothing_fails_vacuity_against_the_stub`
- `kgraf-orchestrator/orchestrator::the_verifier_selects_among_parallel_attempts_on_different_providers`

### 3.3 Incorrect verification

Mechanism: the checks are themselves checked. A test nothing can satisfy fails
against the reference. A test that only catches a placeholder is caught by a
wrong stub. A verdict that changes when computed again is flaky, not an
overturn. A review overturns a contract only with a verbatim passage.

Tests:
- `kgraf-orchestrator/contract_checks::a_test_nothing_can_satisfy_fails_against_the_reference`
- `kgraf-orchestrator/contract_checks::the_wrong_stub_catches_a_test_that_only_catches_a_placeholder`
- `kgraf-orchestrator/contract_checks::a_recompute_that_disagrees_with_itself_is_flaky_not_an_overturn`
- `kgraf-orchestrator/contract_flow::a_review_overturns_only_with_a_verbatim_passage_and_a_recompute_is_mechanical`

GAP: when a time-limited run stops a worker and the contract's check is one that
checks nothing (for example `true`), the tree is accepted on that check and a
notice says so
(`kgraf-orchestrator/time_limit::a_tree_stopped_at_the_limit_is_accepted_by_a_check_that_checks_nothing`
pins the accepted path and the notice). The acceptance is a deliberate choice,
but it is a weak verification. A test of the stricter rule would need a
second verification source for a limit-stopped tree, such as a derived compile
check, and a decision on whether to hold the tree without one.

## Gaps in short

- 2.2: the model's choice not to ask is not mechanically detectable. Measure it
  live per route.
- 3.3: a limit-stopped tree can be accepted on a check that checks nothing.
  Needs a rule for what to do when no real check exists.
- 2.5: uptake of a note is not observable. The mechanism pins delivery and the
  repeat guard only.
