//! What an agent's context holds, as its node and transcript panel say it.
//!
//! This module holds the figures and words them. The shell fills it from the
//! ledger rows of one agent and the agent's transcript record, and only from
//! those (`kgraf-shell/src/agent_context.rs`).
//!
//! **What is exact, and why.** No tokenizer runs here and no count is guessed
//! from characters. Each request's input size is the provider's own usage
//! figure, stored in the ledger. Three things follow exactly from those
//! figures:
//!
//! - the opening context, the first request's input: system prompt,
//!   instruction and changes, and graph slices, together;
//! - the growth between two requests: what was appended after the earlier
//!   request (the model's own output that was kept, tool results, injected
//!   messages), together;
//! - the output the provider reported, including reasoning where it reported
//!   it.
//!
//! The provider does not split those groups, so the parts inside a group are
//! shown as "not measured" (STG-NUM-1 style: say what is unknown). A part that
//! can be counted from the transcript, such as the number of slices given or of
//! tool results, is shown as that count, never as tokens.

use crate::call_trace::grouped;

/// Reasoning tokens over the agent's requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasoningTokens {
    /// The provider reported them on every request.
    Reported(u64),
    /// At least one request returned reasoning text without a count; the
    /// reasoning tokens are inside the text output and the split is unknown.
    NotReported,
}

/// How many graph slices the agent was given, from its transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SliceCount {
    pub given: usize,
    pub left_out: usize,
}

/// The context of one agent, from its settled requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextBreakdown {
    /// Settled requests the figures cover.
    pub requests: u32,
    /// Requests in flight or with no usage yet: not in the figures.
    pub pending: u32,
    /// Input tokens of the first request.
    pub opening: u64,
    /// Input tokens of the latest request: the context as last sent.
    pub now: u64,
    /// The largest input of any request.
    pub peak: u64,
    /// Tokens added between requests, summed over the rises.
    pub added: u64,
    /// Tokens removed between requests (the context was cut or compacted),
    /// summed over the falls.
    pub removed: u64,
    /// Output tokens over the requests, as reported.
    pub output: u64,
    pub reasoning: ReasoningTokens,
    pub slices: Option<SliceCount>,
    /// Tool results in the transcript.
    pub tool_results: u64,
}

impl ContextBreakdown {
    /// The words for each part: a count where one is exact, else "not measured".
    fn parts(&self) -> Vec<(&'static str, String)> {
        let slices = match self.slices {
            Some(s) if s.left_out > 0 => format!(
                "{} given, {} left out, tokens not measured",
                s.given, s.left_out
            ),
            Some(s) => format!("{} given, tokens not measured", s.given),
            None => "not measured".to_owned(),
        };
        let reasoning = match self.reasoning {
            ReasoningTokens::Reported(n) => {
                format!("{} produced, kept in context not measured", grouped(n))
            }
            ReasoningTokens::NotReported => "not reported by the provider".to_owned(),
        };
        vec![
            ("system prompt", "not measured".to_owned()),
            ("instruction and changes", "not measured".to_owned()),
            ("graph slices", slices),
            (
                "tool results",
                format!("{} so far, tokens not measured", self.tool_results),
            ),
            ("reasoning", reasoning),
            ("subagent results", "not measured".to_owned()),
        ]
    }

    /// One line for the node's card.
    pub fn summary(&self) -> String {
        format!(
            "context: {} tokens now, peak {}, {} request{}",
            grouped(self.now),
            grouped(self.peak),
            self.requests,
            if self.requests == 1 { "" } else { "s" }
        )
    }

    /// The card text: the exact totals, then each named part.
    pub fn card_text(&self) -> String {
        let mut out = self.summary();
        out.push_str(&format!(
            "\n  opening (system prompt, instruction and changes, graph slices together): {}",
            grouped(self.opening)
        ));
        out.push_str(&format!(
            "\n  added since (kept output, tool results, messages together): {}",
            grouped(self.added)
        ));
        if self.removed > 0 {
            out.push_str(&format!(
                "\n  removed by compaction or cuts: {}",
                grouped(self.removed)
            ));
        }
        out.push_str(&format!("\n  output reported: {}", grouped(self.output)));
        for (name, words) in self.parts() {
            out.push_str(&format!("\n  {name}: {words}"));
        }
        if self.pending > 0 {
            out.push_str(&format!(
                "\n  {} request{} not settled yet, not in these figures",
                self.pending,
                if self.pending == 1 { "" } else { "s" }
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ContextBreakdown {
        ContextBreakdown {
            requests: 3,
            pending: 0,
            opening: 8_200,
            now: 12_345,
            peak: 12_345,
            added: 4_145,
            removed: 0,
            output: 900,
            reasoning: ReasoningTokens::Reported(640),
            slices: Some(SliceCount {
                given: 3,
                left_out: 1,
            }),
            tool_results: 2,
        }
    }

    #[test]
    fn the_card_gives_exact_totals_and_names_every_part() {
        let t = sample().card_text();
        assert!(t.starts_with("context: 12,345 tokens now, peak 12,345, 3 requests"));
        assert!(t.contains("graph slices together): 8,200"));
        assert!(t.contains("messages together): 4,145"));
        for part in [
            "system prompt: not measured",
            "instruction and changes: not measured",
            "graph slices: 3 given, 1 left out, tokens not measured",
            "tool results: 2 so far, tokens not measured",
            "reasoning: 640 produced",
            "subagent results: not measured",
        ] {
            assert!(t.contains(part), "{part} missing in {t}");
        }
    }

    #[test]
    fn unreported_reasoning_is_not_a_zero() {
        let mut b = sample();
        b.reasoning = ReasoningTokens::NotReported;
        assert!(b.card_text().contains("reasoning: not reported"));
    }

    #[test]
    fn a_pending_request_is_named_and_a_cut_is_shown() {
        let mut b = sample();
        b.pending = 1;
        b.removed = 700;
        let t = b.card_text();
        assert!(t.contains("1 request not settled yet"));
        assert!(t.contains("removed by compaction or cuts: 700"));
    }
}
