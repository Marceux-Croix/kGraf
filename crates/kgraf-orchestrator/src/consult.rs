//! A configured decider consulted at a decision point, in shadow (decision
//! 0102).
//!
//! A run may name, per decision point, a typed-decision route the
//! orchestrator consults there (`--consult triage=systemone:<model>`). The
//! decider is asked beside the path that already makes the decision, and its
//! answer is recorded next to that path's answer; it decides nothing. The
//! pairs are the measurement decision 0045 asks for before a model answers a
//! question.
//!
//! One point exists: `triage`, the one-or-split call of `--plan auto`
//! (decision 0100, section 6). Its state is the request and the files it
//! names, recognition over the supplied state (decision 0046).
//!
//! ```text
//!   triage call spawned --consult named--> decide call beside it (same task)
//!       answered in time    --> Answered, compared with the triage answer
//!       error               --> Failed, a notice; the triage call decides
//!       deadline or run stop --> row stop fired, row settles cancelled,
//!                                TimedOut or Stopped; the triage call decides
//! ```

use std::time::{Duration, Instant};

use kgraf_decide::{Answer, AnswerSpace, Question, State};

use crate::model_kinds::ModelKindCalls;
use crate::triage::AnswerSize;

/// The longest a consult may take. The triage call's own deadline caps it
/// further. A local decider answers in well under this; a longer wait would
/// hold the triage answer back for a value nothing acts on.
pub const CONSULT_MAX_MS: u64 = 5_000;

/// The triage question's id on the wire.
pub const TRIAGE_QUESTION: &str = "fits_one_worker";
/// The option that matches a triage "one".
pub const OPTION_ONE: &str = "one worker";
/// The option that matches a triage "split".
pub const OPTION_PLAN: &str = "a full plan";

/// A decision point a decider may be consulted at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ConsultPoint {
    /// The one-or-split triage call of `--plan auto`.
    Triage,
}

impl ConsultPoint {
    /// Every point, for the refusal that lists them.
    pub const ALL: [ConsultPoint; 1] = [ConsultPoint::Triage];

    /// The name used in `--consult` and `run.json`.
    pub fn name(self) -> &'static str {
        match self {
            ConsultPoint::Triage => "triage",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// A refused consult entry.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConsultError {
    #[error("consult entry `{spec}` is not point=route:model")]
    Malformed { spec: String },
    #[error("consult entry `{spec}` names no decision point kGraf consults; known points: {known}")]
    UnknownPoint { spec: String, known: String },
    #[error("the decision point `{point}` is given a decider twice")]
    Twice { point: &'static str },
}

/// One `point=route:model` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsultSpec {
    pub point: ConsultPoint,
    /// `route:model`, as the run's typed-decision route is named.
    pub route: String,
}

impl ConsultSpec {
    /// Parse `point=route:model`. The route is checked against the run's
    /// declared routes where the run is built, not here.
    pub fn parse(spec: &str) -> Result<Self, ConsultError> {
        let malformed = || ConsultError::Malformed {
            spec: spec.to_owned(),
        };
        let (point, route) = spec.split_once('=').ok_or_else(malformed)?;
        let (name, model) = route.split_once(':').ok_or_else(malformed)?;
        if point.trim().is_empty()
            || name.trim().is_empty()
            || model.trim().is_empty()
            || route.contains('=')
        {
            return Err(malformed());
        }
        let point =
            ConsultPoint::parse(point.trim()).ok_or_else(|| ConsultError::UnknownPoint {
                spec: spec.to_owned(),
                known: ConsultPoint::ALL.map(ConsultPoint::name).join(", "),
            })?;
        Ok(Self {
            point,
            route: route.trim().to_owned(),
        })
    }

    /// Parse every entry; a point named twice is refused.
    pub fn parse_all(specs: &[String]) -> Result<Vec<Self>, ConsultError> {
        let mut out: Vec<Self> = Vec::with_capacity(specs.len());
        for spec in specs {
            let parsed = Self::parse(spec)?;
            if out.iter().any(|s| s.point == parsed.point) {
                return Err(ConsultError::Twice {
                    point: parsed.point.name(),
                });
            }
            out.push(parsed);
        }
        Ok(out)
    }
}

/// The triage question: the request and its named files as the state, and a
/// two-option choice. A choice, not a yes/no: the purpose-built checkpoint's
/// card says its yes/no answers can follow the labels instead of the state,
/// and names a two-option choice as the fix.
pub fn triage_question(request: &str, named: &[String]) -> (State, Vec<Question>) {
    let mut body = format!("Request:\n{request}\n");
    if !named.is_empty() {
        body.push_str("\nFiles the request names:\n");
        for file in named {
            body.push_str("- ");
            body.push_str(file);
            body.push('\n');
        }
    }
    // Built directly: two distinct options are inside every bound
    // `Question::choice` checks.
    let question = Question {
        id: TRIAGE_QUESTION.to_owned(),
        prompt: "Can one worker make this change as one contract, or does it need a full \
                 plan that splits it into parts?"
            .to_owned(),
        space: AnswerSpace::Choice {
            options: vec![OPTION_ONE.to_owned(), OPTION_PLAN.to_owned()],
        },
    };
    (State::new("triage request", body), vec![question])
}

/// The deadline of a consult beside a triage call with `triage_ms`.
pub fn consult_deadline(triage_ms: u64) -> Duration {
    Duration::from_millis(triage_ms.min(CONSULT_MAX_MS))
}

/// What one consult returned.
#[derive(Clone, Debug, PartialEq)]
pub enum ConsultOutcome {
    /// The decider answered inside the declared space.
    Answered {
        route: String,
        /// `one worker` was chosen.
        one: bool,
        /// The probability of `one worker`, when the reply gave a distribution.
        p_one: Option<f64>,
        confidence: f64,
        ms: u64,
    },
    /// The call failed; the reason is the error's text.
    Failed { route: String, why: String, ms: u64 },
    /// No answer before the deadline; the call was cancelled.
    TimedOut { route: String, after_ms: u64 },
    /// The run stopped first; the call was cancelled.
    Stopped { route: String, after_ms: u64 },
}

impl ConsultOutcome {
    pub fn route(&self) -> &str {
        match self {
            ConsultOutcome::Answered { route, .. }
            | ConsultOutcome::Failed { route, .. }
            | ConsultOutcome::TimedOut { route, .. }
            | ConsultOutcome::Stopped { route, .. } => route,
        }
    }

    /// The decider's answer as a triage size, when it answered.
    pub fn size(&self) -> Option<AnswerSize> {
        match self {
            ConsultOutcome::Answered { one: true, .. } => Some(AnswerSize::One),
            ConsultOutcome::Answered { one: false, .. } => Some(AnswerSize::Split),
            _ => None,
        }
    }

    /// The failure line a run notice carries, when the consult gave no answer.
    pub fn failure(&self) -> Option<String> {
        let route = self.route();
        match self {
            ConsultOutcome::Answered { .. } => None,
            ConsultOutcome::Failed { why, .. } => Some(format!(
                "the triage decider {route} failed ({why}); the triage call decides"
            )),
            ConsultOutcome::TimedOut { after_ms, .. } => Some(format!(
                "the triage decider {route} gave no answer within {after_ms} ms and was \
                 cancelled; the triage call decides"
            )),
            ConsultOutcome::Stopped { .. } => None,
        }
    }
}

/// Read the triage answer out of the decider's reply.
pub fn read_answer(answers: &[Answer]) -> Result<(bool, Option<f64>, f64), String> {
    match answers {
        [
            Answer::Choice {
                index,
                probabilities,
                confidence,
            },
        ] => Ok((
            *index == 0,
            probabilities.first().copied(),
            confidence.value(),
        )),
        other => Err(format!(
            "expected one choice answer, got {} answers",
            other.len()
        )),
    }
}

/// Ask the run's decider the triage question on `route`, within `deadline`.
/// The call takes a stop signal that is a child of the run's stop; the
/// deadline fires it before the call is dropped, so its ledger row settles
/// cancelled rather than unreconciled.
pub async fn consult_triage(
    kinds: &ModelKindCalls,
    route: &str,
    request: &str,
    named: &[String],
    deadline: Duration,
) -> ConsultOutcome {
    let started = Instant::now();
    let ms = |at: Instant| u64::try_from(at.elapsed().as_millis()).unwrap_or(u64::MAX);
    let (state, questions) = triage_question(request, named);
    let stop = kinds.stop_child();
    let call = kinds.decide_until(Some(route), &state, &questions, stop.clone());
    let timer = {
        let stop = stop.clone();
        async move {
            tokio::time::sleep(deadline).await;
            stop.cancel();
        }
    };
    let route = route.to_owned();
    tokio::select! {
        // Ordered: an answer that is ready wins over a deadline in the same
        // poll, and the deadline is told apart from the run's stop.
        biased;
        result = call => match result {
            Ok(called) => match read_answer(&called.value) {
                Ok((one, p_one, confidence)) => ConsultOutcome::Answered {
                    route,
                    one,
                    p_one,
                    confidence,
                    ms: ms(started),
                },
                Err(why) => ConsultOutcome::Failed { route, why, ms: ms(started) },
            },
            Err(e) => ConsultOutcome::Failed {
                route,
                why: kgraf_secrets::scrub_persist_owned(e.to_string()),
                ms: ms(started),
            },
        },
        () = timer => ConsultOutcome::TimedOut { route, after_ms: ms(started) },
        () = stop.cancelled() => ConsultOutcome::Stopped { route, after_ms: ms(started) },
    }
}

/// How one consult compares with the triage call's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agreement {
    Agreed,
    Disagreed,
    /// The consult gave no answer.
    Failed,
    /// The consult answered but the triage call did not, so nothing to
    /// compare.
    Uncompared,
}

/// Compare a consult with the triage call's answer (`None`: it failed).
pub fn compare(outcome: &ConsultOutcome, triage: Option<AnswerSize>) -> Agreement {
    match (outcome.size(), triage) {
        (None, _) => Agreement::Failed,
        (Some(_), None) => Agreement::Uncompared,
        (Some(a), Some(b)) if a == b => Agreement::Agreed,
        (Some(_), Some(_)) => Agreement::Disagreed,
    }
}

/// The running agreement of one route on one repository: agreed, disagreed,
/// failed. Kept per `route:model`, so a model change starts a new tally.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConsultTally {
    pub agreed: u32,
    pub disagreed: u32,
    pub failed: u32,
}

impl ConsultTally {
    /// Count one consult. An uncompared answer or a stop is not counted.
    pub fn count(&mut self, agreement: Agreement, outcome: &ConsultOutcome) {
        match agreement {
            Agreement::Agreed => self.agreed += 1,
            Agreement::Disagreed => self.disagreed += 1,
            Agreement::Failed if !matches!(outcome, ConsultOutcome::Stopped { .. }) => {
                self.failed += 1;
            }
            Agreement::Failed | Agreement::Uncompared => {}
        }
    }
}

/// The graph meta key of a route's tally.
pub fn tally_key(route: &str) -> String {
    format!("triage/consult/{route}")
}

/// The `consult` trace step's detail.
pub fn detail(
    outcome: &ConsultOutcome,
    triage: Option<AnswerSize>,
    agreement: Agreement,
    tally: &ConsultTally,
) -> String {
    let route = outcome.route();
    let head = match outcome {
        ConsultOutcome::Answered {
            one,
            p_one,
            confidence,
            ms,
            ..
        } => {
            let choice = if *one { OPTION_ONE } else { OPTION_PLAN };
            let p = p_one.map_or_else(|| "no distribution".to_owned(), |p| format!("p {p:.3}"));
            format!("decider {route} chose {choice} ({p}, confidence {confidence:.3}) in {ms} ms")
        }
        ConsultOutcome::Failed { why, ms, .. } => {
            format!("decider {route} failed in {ms} ms: {why}")
        }
        ConsultOutcome::TimedOut { after_ms, .. } => {
            format!("decider {route} gave no answer within {after_ms} ms; cancelled")
        }
        ConsultOutcome::Stopped { after_ms, .. } => {
            format!("decider {route} cancelled after {after_ms} ms: the run stopped")
        }
    };
    let triage = triage.map_or("the triage call failed", |s| match s {
        AnswerSize::One => "the triage call answered one",
        AnswerSize::Split => "the triage call answered split",
    });
    let verdict = match agreement {
        Agreement::Agreed => "agree",
        Agreement::Disagreed => "disagree",
        Agreement::Failed => "no decider answer",
        Agreement::Uncompared => "not compared",
    };
    format!(
        "{head}; {triage}; {verdict}; shadow, not acted on; this repository: {} agreed, {} \
         disagreed, {} failed",
        tally.agreed, tally.disagreed, tally.failed
    )
}

#[cfg(test)]
#[path = "consult_tests.rs"]
mod tests;
