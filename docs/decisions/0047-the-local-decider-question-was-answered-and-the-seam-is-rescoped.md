# Decision 0047: A simple file-overlap check does the job, so no small model is used for it

**Status:** Accepted
**Related:** [0020](0020-cochange-is-the-collision-relation.md),
[0042](0042-a-decider-seam-cpu-first-wire-format-targeted-calibration-gated.md),
[0045](0045-the-local-decider-loses-to-the-frontier-and-the-seam-stays.md),
[0046](0046-the-local-decider-negative-is-a-category-error.md)

## In short

Published research shows that one simple fact, how many files both changes touch, predicts merge conflicts about as well as any machine-learned model. kGraf uses that check and no model. So this costs nothing to run.

## Context

A large published study found "files changed in both branches" accounts for 0.93 to 0.98 of the models' predictive weight. Machine-learned models beat a rule using that one fact by only 0.00 to 0.11 in F1 (a 0-to-1 accuracy score). On kGraf's own
150 cases, thresholds fitted on half and scored on the other half:

| Rule or model | Accuracy on unseen cases |
| --- | --- |
| Two or more shared files | 0.611 |
| A shared file is documentation | 0.611 |
| Frontier model | 0.613 |
| Best local decider | 0.500 |

The sample is small (margin about plus or minus 0.05).

The earlier measurement of small local models that answer narrow questions (deciders) also used the models against their own instructions. A known answer-format failure was not avoided. A model meant for fine-tuning was run without it. Probabilities were used without the documented recalibration. One "family" was not a decision model. It says
nothing about those models.

## Decision

- Checks for interference before work starts use the files each task declares it will write (and, secondarily, file type). No model.
- No decider model files ship, and no default list of models.
- A future decider use must have labeled outcomes, have its answer visible in the information given
  ([0046](0046-the-local-decider-negative-is-a-category-error.md)), and beat the best cheap
  structural check.

## Why

A better model could not gain more than a small margin over a check that costs nothing.

## Options rejected

- **Fix the four errors and rerun.** The ceiling makes it not worth the work.
- **Fine-tune on kGraf's history.** Labels exist only for this task.
- **Remove the interface.** It is verified against real servers and other decisions may use it.

## Consequences and limits

The lesson applies widely: do not let a mock, a convenient test set or a license stand in for the
real check, and read your own research first.
