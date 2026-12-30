# MAST failure modes and the tests that cover them

This page is for readers who want to know how kGraf guards against the common ways that
systems of several AI agents fail, and where it does not. For each failure you get the guard,
the test that checks it, and any gap.

**MAST** is a list of multi-agent failure types from Cemri et al., "Why Do Multi-Agent LLM
Systems Fail?" ([arXiv:2503.13657](https://arxiv.org/abs/2503.13657)). It names 14 failure
modes in three categories, found in 1,642 recorded runs of 7 multi-agent systems.

## The short version

- 12 of the 14 modes have a test for the kGraf guard against them.
- Two are only partly covered: asking for clarification (2.2) and verification that is wrong
  (3.3).
- A test checks a guard, not a model. No test claims that a model never makes the mistake.
  Where the mistake is in the model's own text, kGraf detects its effect (a repeated call, a
  write outside the task's files, a claim the checks reject), not its cause.

## Terms

- **Orchestrator:** the agent that plans the work and hands it out.
- **Contract:** one task of the plan, with the files it may change and its check.
- **Worker:** an agent that does one contract.
- **Write scope:** the files a worker may change.
- **Acceptance check:** the test or command that decides whether a contract is done.
- **Contract checks:** optional checks, run before work starts, of the **interface** between two
  contracts (the code one writes and the other uses).
- **Verifier:** the part that runs the checks and judges a worker's result.
- **Gate:** a check that other contracts wait for. A **held** gate is one kGraf has stopped
  retrying, so those contracts do not start.
- **Stall:** a worker that repeats the same call.
- **Compaction:** shortening a long conversation by replacing old parts with a summary.
- **Wire:** the request format a model provider accepts.
- **Stub:** a placeholder implementation. A check that passes against it proves nothing. The
  test names call this **vacuity**. The **reference** is a correct implementation that the
  check must accept.
- **GAP:** a failure mode, or part of one, that no test covers.
- **Transcript:** the stored record of a worker's conversation.

Tests are written `crate/file::test name`, under `crates/<crate>/tests/`. An entry that says
`lib` is a unit test in the crate source.

## Summary

Mode names and numbers follow the paper's Figure 1 and Appendix A.

| Mode | Name | Guard | Status |
|---|---|---|---|
| 1.1 | Disobey task specification | acceptance checks run before and after work | covered |
| 1.2 | Disobey role specification | write scope and tool allowlist refuse the call | covered |
| 1.3 | Step repetition | stall detection; resume without repeat | covered |
| 1.4 | Loss of conversation history | transcript only grows, requests only add text, compaction | covered |
| 1.5 | Unaware of termination conditions | step budget, stall stop, time limit, held gate | covered |
| 2.1 | Conversation reset | resume from the transcript and the run record | covered |
| 2.2 | Fail to ask for clarification | question tool answered by the orchestrator | partial, GAP |
| 2.3 | Task derailment | rereading the user's words; write scope | covered |
| 2.4 | Information withholding | worker reports passed on; kGraf reports unreported refusals | covered |
| 2.5 | Ignored other agent's input | messages added between rounds; repeats still stall | covered |
| 2.6 | Reasoning-action mismatch | a claim is checked against the tree | covered |
| 3.1 | Premature termination | no completion without a write; verified unfinished work | covered |
| 3.2 | No or incomplete verification | contract checks, rejecting checks that cannot fail, verifier | covered |
| 3.3 | Incorrect verification | checks tried against stub and reference; unstable results marked flaky | partial, GAP |

## Category 1: system design

### 1.1 Disobey task specification

Mechanism: each contract carries an acceptance check. With contract checks on, the
check is itself tested before any worker starts. A check that asserts nothing, or
that no implementation can satisfy, is refused. The verifier's acceptance text is
in the worker's instructions, so the worker and the judge read the same words. If
one contract expects a function signature that the other does not provide, the
stub fails to compile.

Tests:
- `kgraf-orchestrator/contract_checks::a_test_that_asserts_nothing_fails_vacuity_against_the_stub`
- `kgraf-orchestrator/contract_checks::a_consumer_expecting_another_signature_fails_stub_compile_naming_the_files`
- `kgraf-orchestrator/orchestrator::the_verifiers_acceptance_brief_reaches_the_workers_brief`

### 1.2 Disobey role specification

Mechanism: a worker's role is a write scope and a tool set. A write outside the
declared scope, or into repository metadata, is refused at the tool. A write
into the files of another running contract stops the attempt. The restart leaves
out the text that caused it.

Tests:
- `kgraf-runtime/worker_loop::writes_outside_the_declared_scope_or_in_the_repository_metadata_are_refused`
- `kgraf-orchestrator/direct_node::a_write_into_anothers_scope_stops_the_attempt_and_restarts_without_the_text`

### 1.3 Step repetition

Mechanism: the worker loop counts identical calls by a hash of the tool name
and input, and the third identical call ends the attempt as a stall. A restarted
run reads its record and does not repeat a paid call. The instructions for a retry
name the failed command of the previous attempt and no other.

Tests:
- `kgraf-runtime/worker_loop::a_repeated_identical_call_ends_the_run_as_a_stall`
- `kgraf-orchestrator/restart::a_killed_run_resumes_from_its_record_without_repeating_a_paid_call`
- `kgraf-orchestrator/retry_brief_digest::the_retry_brief_carries_the_previous_attempts_failed_command_and_only_that_one`

### 1.4 Loss of conversation history

Mechanism: kGraf only adds to the transcript. Each request begins with the exact
bytes of the one before it, so no round silently drops earlier text. Compaction keeps the first
instruction word for word and saves the history it replaces. A resumed run keeps
that saved history.

Tests:
- `kgraf-runtime/steer::each_request_is_a_byte_prefix_of_the_next_across_an_injection`
- `kgraf-runtime/compaction::a_worker_that_cannot_hand_back_compacts_once_and_goes_on_from_the_verbatim_instruction`
- `kgraf-runtime/compaction::the_pre_compaction_history_is_intact_and_a_resume_keeps_the_archive`

### 1.5 Unaware of termination conditions

Mechanism: every worker has a step budget, with a warning at three rounds left
and a final round that cannot start a call. A stall ends the attempt. A run has an
optional time limit: workers stop before it and the tree they leave is verified.
A gate that keeps failing is held, and the contracts that wait for it never start.

Tests:
- `kgraf-runtime/worker_loop::the_step_budget_warns_at_three_left_and_a_final_round_tool_call_yields_no_answer`
- `kgraf-orchestrator/time_limit::a_slow_worker_under_a_time_limit_stops_before_it_and_its_tree_is_verified`
- `kgraf-orchestrator/coordination::a_gate_that_keeps_failing_is_held_and_its_dependents_never_run`

## Category 2: inter-agent misalignment

### 2.1 Conversation reset

Mechanism: a cancelled or killed worker resumes from its stored transcript, never
from an empty conversation. The tokens it had already used are recorded. A
session you stopped stays stopped across a restart until you resume it.

Tests:
- `kgraf-runtime/worker_loop::a_cancel_mid_stream_settles_the_partial_usage_releases_and_resumes_from_the_transcript`
- `kgraf-orchestrator/sessions_restart::a_stopped_session_stays_held_across_a_restart_until_resume_session`

### 2.2 Fail to ask for clarification

Mechanism: a worker has a question tool. The orchestrator answers first from the
instruction log, and only a question it cannot answer reaches the user. When the
plan rests on an assumption that no stated fact supports, kGraf warns before the
workers involved start.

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

Mechanism: at each resume, and at regular points during a run, the orchestrator
rereads the user's original words. It holds back a step that no longer serves them. A worker
cannot leave its write scope.

Tests:
- `kgraf-orchestrator/orchestrator::re_grounding_holds_a_step_that_no_longer_serves_the_original_instruction`
- `kgraf-orchestrator/malformed_answer_retry::a_re_grounding_malformed_every_time_holds_after_the_bound_and_says_so`
- `kgraf-runtime/worker_loop::writes_outside_the_declared_scope_or_in_the_repository_metadata_are_refused`

### 2.4 Information withholding

Mechanism: a worker's report reaches the contracts that depend on it as data.
The report is also a node in the graph that readers can subscribe to. If a worker
is refused the same thing twice and does not report it, kGraf reports it. A
message that never reached its recipient is logged, and its sender is told.

Tests:
- `kgraf-orchestrator/coordination::a_report_reaches_dependents_as_data_and_readers_by_subscription_and_is_a_graph_node`
- `kgraf-runtime/kgraf_files_shortfall::the_same_command_refused_twice_without_a_report_is_filed_by_kgraf`
- `kgraf-orchestrator/mailbox_injection::a_message_never_delivered_is_traced_and_reported_to_its_sender`

### 2.5 Ignored other agent's input

Mechanism: a note, an answer or a message from another worker is added once, after
the next tool results. kGraf cannot see whether the model uses it. It keeps the
failure cheap:
a worker that ignores the note and repeats a call still ends as a stall, and the
instructions for the retry mention the failure.

Tests:
- `kgraf-runtime/steer::the_note_follows_the_tool_results_and_the_notice_in_one_user_turn`
- `kgraf-runtime/ignored_note_stall::a_note_the_worker_ignores_does_not_hide_its_repeats_and_is_in_the_history_once`
- `kgraf-orchestrator/retry_brief_digest::the_retry_brief_carries_the_previous_attempts_failed_command_and_only_that_one`

### 2.6 Reasoning-action mismatch

Mechanism: what the model says it did does not count. An announcement with no
tool call gets a notice that quotes it. Where the wire allows, the next reply
must then call a tool. Text that claims progress changes no progress measure. When
a run resumes, kGraf drops a saved claim of progress that the verifier no longer
accepts.

Tests:
- `kgraf-runtime/announce_without_tool_call::an_announcement_gets_a_notice_that_quotes_it_and_names_the_tool_and_then_a_forced_call`
- `kgraf-runtime/progress_gate::model_text_claiming_progress_changes_nothing`
- `kgraf-orchestrator/orchestrator::a_progress_claim_the_verifier_no_longer_accepts_is_dropped_on_resume`

## Category 3: task verification

### 3.1 Premature termination

Mechanism: for a contract that writes files, a reply with no tool call does not
mean the work is done. A worker that stalls or spends its budget after changing files
is verified as unfinished work, not discarded and not trusted. A failing gate
blocks the contracts that wait for it, and kGraf creates a task to fix it.

Tests:
- `kgraf-runtime/compaction::an_announcement_with_no_tool_call_is_not_a_completion_when_the_contract_writes`
- `kgraf-orchestrator verify (lib)::tests::only_a_stalled_or_spent_worker_that_changed_files_is_verified_unfinished`
- `kgraf-orchestrator/coordination::a_failing_gate_blocks_its_dependents_and_produces_a_remediation_node`

### 3.2 No or incomplete verification

Mechanism: no work merges until a verifier has judged the files the worker
changed. Contract checks run in stages: compile the stub, confirm the test fails
against the stub, then confirm it passes against the reference. When several
providers try the same task, the verifier picks the winner. The workers' own claims
do not.

Tests:
- `kgraf-orchestrator/contract_checks::a_sound_rust_contract_passes_every_stage_in_order_and_leaves_the_base_untouched`
- `kgraf-orchestrator/contract_checks::a_test_that_asserts_nothing_fails_vacuity_against_the_stub`
- `kgraf-orchestrator/orchestrator::the_verifier_selects_among_parallel_attempts_on_different_providers`

### 3.3 Incorrect verification

Mechanism: the checks are themselves checked. A test nothing can satisfy fails
against the reference. A second stub returns plausible but wrong values. It
catches a test that only notices an empty placeholder. If running a check again
gives a different result, kGraf calls it flaky and does not reject the contract. A
review can reject a contract only by quoting a passage word for word.

Tests:
- `kgraf-orchestrator/contract_checks::a_test_nothing_can_satisfy_fails_against_the_reference`
- `kgraf-orchestrator/contract_checks::the_wrong_stub_catches_a_test_that_only_catches_a_placeholder`
- `kgraf-orchestrator/contract_checks::a_recompute_that_disagrees_with_itself_is_flaky_not_an_overturn`
- `kgraf-orchestrator/contract_flow::a_review_overturns_only_with_a_verbatim_passage_and_a_recompute_is_mechanical`

GAP: a run with a time limit may stop a worker whose contract's check tests
nothing (for example `true`). kGraf then accepts the changed files on that check,
and a notice says so
(`kgraf-orchestrator/time_limit::a_tree_stopped_at_the_limit_is_accepted_by_a_check_that_checks_nothing`
checks the accepted path and the notice). This is a weak check. A stricter rule would need a
second way to check such work, such as a compile check. Without one, kGraf would
have to hold the work back.

## Gaps in short

- 2.2: code cannot detect that a model chose not to ask. Measure it on each route
  with a real model.
- 3.3: work stopped by the time limit can be accepted on a check that tests nothing.
  There is no rule yet for work with no real check.
- 2.5: kGraf cannot see whether a model uses a note. It only delivers the note
  and stops repeated calls.
