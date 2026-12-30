# Decision 0046: The collision question needed reasoning, which this kind of model does not do

**Status:** Accepted. Its claim about this particular measurement is revised by
[0047](0047-the-local-decider-question-was-answered-and-the-seam-is-rescoped.md).
**Related:** [0045](0045-the-local-decider-loses-to-the-frontier-and-the-seam-stays.md)

## In short

A **decider** (a small model that answers yes or no, picks one or gives a score) answers in one pass, without working through steps. Deciding whether two changes would interfere needs that reasoning. So the question should not have gone to it.

## Context

The cases gave only commit summaries. Answering needs inferring what each change entails and where it
would go. The model category's own documentation says it does not reason step by step. Guessing-level
results fit either a training gap or a wrong question; the definition of the category points to the
latter.

## Decision

A question may go to a decider only if it is **recognition**: the answer is visible in the information given. A question needing knowledge that information does not hold belongs to a reasoning model or a
mechanical check.

## Why

The rule stops an experiment from testing a model on what it is defined not to do. The test set was
chosen for convenience, not fit.

## Consequences and limits

Fine-tuning a small model on this question is unlikely to help, unless the question can be made into
recognition.
