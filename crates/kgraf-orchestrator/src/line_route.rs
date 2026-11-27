//! Routing of a line the user types while a run is open (decision 0100,
//! section 4), by rule and never by a model.
//!
//! ```text
//!   /note <text>                 -> a note (information; no plan change)
//!   /to <contract> <text>        -> a direct message to that work node
//!   /now <text>                  -> a change, delivered at once, not at a boundary
//!   "can you ...", "please ..."  -> a change, even with a "?"
//!   ends with "?" or opens with an interrogative, no imperative verb
//!                                -> a question (the answer route)
//!   anything else                -> a change
//! ```
//!
//! **Uncertain lines are confirmed, not guessed.** A line is uncertain when
//! these rules give it more than one reading, and only then (three cases, the
//! mechanical ones of the decision):
//!
//! 1. question cues and change cues together, with no modal opener;
//! 2. a box line, while a node is selected, that names the node's contract or
//!    one of its files, or arrives within five seconds of the selection;
//! 3. a verbless line of three words or fewer while a card or question is open.
//!
//! The reader acknowledges every line at once. A confirming channel (the box)
//! holds an uncertain line and shows one card with the two readings, the
//! first preselected. A channel that cannot ask (stdin, unattended) takes the
//! first reading and says so.

/// Where a line was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// The orchestrator box: the line is for the plan.
    Box,
    /// The composer of one work node: the line is for that node.
    NodeComposer,
    /// A terminal or a pipe.
    Stdin,
}

/// The node selected on the graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedNode {
    pub contract: String,
    pub files: Vec<String>,
    /// Milliseconds since the user selected it.
    pub selected_ago_ms: u64,
}

/// What the router knows besides the line.
#[derive(Clone, Debug)]
pub struct LineContext {
    pub channel: Channel,
    pub selected: Option<SelectedNode>,
    /// A confirm card, an ask or a question waits for the user.
    pub card_open: bool,
    /// The plan's contract ids, so a line that names one is a change.
    pub contracts: Vec<String>,
    /// Files of the repository the line may name.
    pub files: Vec<String>,
}

impl LineContext {
    pub fn plain(channel: Channel) -> Self {
        Self {
            channel,
            selected: None,
            card_open: false,
            contracts: Vec::new(),
            files: Vec::new(),
        }
    }
}

/// How long after a selection a box line may be meant for the node.
pub const SELECTION_WINDOW_MS: u64 = 5_000;

/// One reading of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reading {
    /// Ask the answer route.
    Question,
    /// Change the plan.
    Change,
    /// A direct message to a work node.
    ToNode(String),
    /// The answer to the card or question that is open.
    AnswerCard,
}

/// Which rule found a line uncertain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UncertainCase {
    QuestionAndChangeCues,
    SelectedNode,
    ShortWhileCardOpen,
}

impl UncertainCase {
    pub const ALL: [UncertainCase; 3] = [
        Self::QuestionAndChangeCues,
        Self::SelectedNode,
        Self::ShortWhileCardOpen,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::QuestionAndChangeCues => "question_and_change_cues",
            Self::SelectedNode => "selected_node",
            Self::ShortWhileCardOpen => "short_while_card_open",
        }
    }
}

/// What a line is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Routed {
    Question(String),
    Note(String),
    Change {
        text: String,
        /// `/now`: delivered into a running worker at once.
        now: bool,
    },
    Direct {
        contract: String,
        text: String,
        now: bool,
    },
    /// More than one reading: `first` is preselected.
    Uncertain {
        case: UncertainCase,
        text: String,
        first: Reading,
        second: Reading,
    },
    /// Nothing to send.
    Empty,
    /// A command this router does not know, or one missing its argument.
    Refused(String),
}

const MODAL_OPENERS: [&str; 5] = ["can you", "could you", "would you", "will you", "please"];

const INTERROGATIVES: [&str; 13] = [
    "who", "what", "when", "where", "why", "how", "which", "is", "are", "does", "do", "did",
    "should",
];

const IMPERATIVES: [&str; 28] = [
    "add",
    "remove",
    "delete",
    "change",
    "make",
    "rename",
    "fix",
    "use",
    "write",
    "update",
    "drop",
    "move",
    "split",
    "merge",
    "replace",
    "switch",
    "stop",
    "build",
    "create",
    "implement",
    "refactor",
    "set",
    "skip",
    "keep",
    "cancel",
    "revert",
    "install",
    "extract",
];

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| {
                !c.is_alphanumeric() && c != '/' && c != '.' && c != '_' && c != '-'
            })
            .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn opens_with_modal(lower: &str) -> bool {
    MODAL_OPENERS.iter().any(|m| {
        lower
            .strip_prefix(m)
            .is_some_and(|rest| rest.is_empty() || !rest.starts_with(char::is_alphanumeric))
    })
}

/// An imperative verb opens the line or opens a clause of it.
fn has_imperative(ws: &[String]) -> bool {
    let is_verb = |w: &str| IMPERATIVES.contains(&w);
    let mut clause_start = true;
    for w in ws {
        if clause_start && is_verb(w) {
            return true;
        }
        clause_start = matches!(
            w.as_str(),
            "and" | "then" | "also" | "not" | "just" | "instead" | "now"
        );
    }
    false
}

fn question_cues(lower: &str, ws: &[String]) -> bool {
    lower.trim_end().ends_with('?')
        || ws
            .first()
            .is_some_and(|w| INTERROGATIVES.contains(&w.as_str()))
}

fn names_contract_or_file(ws: &[String], ctx: &LineContext) -> bool {
    ws.iter().any(|w| {
        ctx.contracts.iter().any(|c| c.to_lowercase() == *w)
            || ctx.files.iter().any(|f| f.to_lowercase() == *w)
            || looks_like_file(w)
    })
}

/// `name.ext` with a short alphabetic extension, or a path with a slash and an
/// extension: a token that names a file even when the plan does not list it.
fn looks_like_file(w: &str) -> bool {
    let Some((stem, ext)) = w.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && (1..=5).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic())
}

fn names_selected(ws: &[String], node: &SelectedNode) -> bool {
    ws.iter().any(|w| {
        node.contract.to_lowercase() == *w || node.files.iter().any(|f| f.to_lowercase() == *w)
    })
}

/// Route one line.
pub fn route(line: &str, ctx: &LineContext) -> Routed {
    let line = line.trim();
    if line.is_empty() {
        return Routed::Empty;
    }
    // `//x` sends `/x` as text, the box's escape.
    let escaped;
    let line = if let Some(rest) = line.strip_prefix("//") {
        escaped = format!("/{rest}");
        return route_text(&escaped, ctx, false);
    } else {
        line
    };
    if let Some(rest) = command(line, "note") {
        return if rest.is_empty() {
            Routed::Refused("/note needs the text of the note".to_owned())
        } else {
            Routed::Note(rest.to_owned())
        };
    }
    if let Some(rest) = command(line, "to") {
        let (contract, text) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let text = text.trim();
        if contract.is_empty() || text.is_empty() {
            return Routed::Refused("/to needs a contract and the text for it".to_owned());
        }
        let (text, now) = strip_now(text);
        return Routed::Direct {
            contract: contract.to_owned(),
            text: text.to_owned(),
            now,
        };
    }
    if let Some(rest) = command(line, "now") {
        return if rest.is_empty() {
            Routed::Refused("/now needs the text of the change".to_owned())
        } else {
            route_text(rest, ctx, true)
        };
    }
    if line.starts_with('/') {
        return Routed::Refused(format!("`{line}` is not a command"));
    }
    route_text(line, ctx, false)
}

fn command<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = line.strip_prefix('/')?.strip_prefix(name)?;
    (rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim())
}

fn strip_now(text: &str) -> (&str, bool) {
    match command(text, "now") {
        Some(rest) => (rest, true),
        None => (text, false),
    }
}

fn route_text(text: &str, ctx: &LineContext, now: bool) -> Routed {
    let lower = text.to_lowercase();
    let ws = words(text);
    let modal = opens_with_modal(&lower);
    let question = question_cues(&lower, &ws);
    let imperative = has_imperative(&ws);
    let names = names_contract_or_file(&ws, ctx);
    // A node composer's line is for the node (the channel decides); only the
    // content cases below can make it uncertain.
    if ctx.channel == Channel::NodeComposer
        && let Some(node) = &ctx.selected
    {
        if !modal && question && (imperative || names) {
            return uncertain(
                UncertainCase::QuestionAndChangeCues,
                text,
                Reading::ToNode(node.contract.clone()),
                Reading::Question,
            );
        }
        return Routed::Direct {
            contract: node.contract.clone(),
            text: text.to_owned(),
            now,
        };
    }
    // Case 3: a short verbless line while something waits for an answer.
    if ctx.card_open && ws.len() <= 3 && !imperative && !modal {
        return uncertain(
            UncertainCase::ShortWhileCardOpen,
            text,
            Reading::AnswerCard,
            Reading::Change,
        );
    }
    // Case 2: a box line that may be meant for the node just selected.
    if ctx.channel == Channel::Box
        && let Some(node) = &ctx.selected
        && (names_selected(&ws, node) || node.selected_ago_ms <= SELECTION_WINDOW_MS)
        && !modal
    {
        return uncertain(
            UncertainCase::SelectedNode,
            text,
            Reading::Change,
            Reading::ToNode(node.contract.clone()),
        );
    }
    if modal {
        return Routed::Change {
            text: text.to_owned(),
            now,
        };
    }
    // Case 1: both kinds of cue.
    if question && (imperative || names) {
        let (first, second) = if imperative {
            (Reading::Change, Reading::Question)
        } else {
            (Reading::Question, Reading::Change)
        };
        return uncertain(UncertainCase::QuestionAndChangeCues, text, first, second);
    }
    if question {
        return Routed::Question(text.to_owned());
    }
    Routed::Change {
        text: text.to_owned(),
        now,
    }
}

fn uncertain(case: UncertainCase, text: &str, first: Reading, second: Reading) -> Routed {
    Routed::Uncertain {
        case,
        text: text.to_owned(),
        first,
        second,
    }
}

/// The routing of an uncertain line that nobody can confirm: its first reading
/// taken, with what to say about it.
pub fn take_first_reading(routed: Routed) -> (Routed, Option<String>) {
    let Routed::Uncertain {
        case, text, first, ..
    } = routed
    else {
        return (routed, None);
    };
    let reading = match &first {
        Reading::Question => "a question".to_owned(),
        Reading::Change | Reading::AnswerCard => "a change to the plan".to_owned(),
        Reading::ToNode(c) => format!("a message to `{c}`"),
    };
    let notice = format!(
        "the line could be read two ways ({}); nobody was there to confirm, so it was taken as {reading}",
        case.as_str()
    );
    let taken = match first {
        Reading::Question => Routed::Question(text),
        Reading::Change | Reading::AnswerCard => Routed::Change { text, now: false },
        Reading::ToNode(contract) => Routed::Direct {
            contract,
            text,
            now: false,
        },
    };
    (taken, Some(notice))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed() -> LineContext {
        LineContext::plain(Channel::Box)
    }

    fn change(text: &str) -> Routed {
        Routed::Change {
            text: text.to_owned(),
            now: false,
        }
    }

    #[test]
    fn a_plain_statement_is_a_change_and_a_plain_question_is_a_question() {
        assert_eq!(
            route("use postgres for the store", &boxed()),
            change("use postgres for the store")
        );
        assert_eq!(
            route("how far along is the run?", &boxed()),
            Routed::Question("how far along is the run?".to_owned())
        );
        assert_eq!(
            route("what is c3 doing", &boxed()),
            Routed::Question("what is c3 doing".to_owned())
        );
    }

    #[test]
    fn a_modal_request_is_a_change_even_with_a_question_mark() {
        for line in [
            "can you add a retry to the client?",
            "Could you drop the cache?",
            "would you rename it?",
            "will you skip the docs?",
            "please keep the old api?",
        ] {
            assert!(
                matches!(route(line, &boxed()), Routed::Change { .. }),
                "{line}"
            );
        }
        // The opener must be the word: "cannot" is not "can you".
        assert!(matches!(
            route("canyon width?", &boxed()),
            Routed::Question(_)
        ));
    }

    #[test]
    fn note_to_and_now_commands_route_and_a_missing_argument_is_refused() {
        assert_eq!(
            route("/note the db is slow today", &boxed()),
            Routed::Note("the db is slow today".to_owned())
        );
        assert_eq!(
            route("/to c3 use tabs", &boxed()),
            Routed::Direct {
                contract: "c3".into(),
                text: "use tabs".into(),
                now: false
            }
        );
        assert_eq!(
            route("/to c3 /now use tabs", &boxed()),
            Routed::Direct {
                contract: "c3".into(),
                text: "use tabs".into(),
                now: true
            }
        );
        assert_eq!(
            route("/now stop the migration", &boxed()),
            Routed::Change {
                text: "stop the migration".into(),
                now: true
            }
        );
        assert!(matches!(route("/note", &boxed()), Routed::Refused(_)));
        assert!(matches!(route("/to c3", &boxed()), Routed::Refused(_)));
        assert!(matches!(route("/launch", &boxed()), Routed::Refused(_)));
        assert_eq!(route("//note x", &boxed()), change("/note x"));
        assert_eq!(route("   ", &boxed()), Routed::Empty);
    }

    #[test]
    fn question_cues_with_change_cues_are_uncertain_and_the_verb_decides_the_first_reading() {
        let r = route("why not rename the store to db?", &boxed());
        assert_eq!(
            r,
            Routed::Uncertain {
                case: UncertainCase::QuestionAndChangeCues,
                text: "why not rename the store to db?".into(),
                first: Reading::Change,
                second: Reading::Question,
            }
        );
        // A named file, no imperative verb: the question reading leads.
        let r = route("is src/lib.rs too big?", &boxed());
        assert!(matches!(
            r,
            Routed::Uncertain {
                case: UncertainCase::QuestionAndChangeCues,
                first: Reading::Question,
                ..
            }
        ));
        // Question cues alone, or change cues alone, are not uncertain.
        assert!(matches!(
            route("is it done?", &boxed()),
            Routed::Question(_)
        ));
        assert!(matches!(
            route("rename the store to db", &boxed()),
            Routed::Change { .. }
        ));
    }

    fn with_selection(ago_ms: u64) -> LineContext {
        LineContext {
            selected: Some(SelectedNode {
                contract: "c3".into(),
                files: vec!["src/store.rs".into()],
                selected_ago_ms: ago_ms,
            }),
            ..boxed()
        }
    }

    #[test]
    fn a_box_line_naming_the_selected_node_is_uncertain_and_one_that_does_not_is_not() {
        let named = route(
            "tighten src/store.rs error handling",
            &with_selection(60_000),
        );
        assert!(matches!(
            named,
            Routed::Uncertain { case: UncertainCase::SelectedNode, first: Reading::Change, second: Reading::ToNode(ref c), .. } if c == "c3"
        ));
        let by_contract = route("c3 should log less", &with_selection(60_000));
        assert!(matches!(
            by_contract,
            Routed::Uncertain {
                case: UncertainCase::SelectedNode,
                ..
            }
        ));
        let unrelated = route("use postgres for the store", &with_selection(60_000));
        assert_eq!(unrelated, change("use postgres for the store"));
    }

    #[test]
    fn a_box_line_within_five_seconds_of_a_selection_is_uncertain_and_after_it_is_not() {
        assert!(matches!(
            route("use postgres", &with_selection(4_999)),
            Routed::Uncertain {
                case: UncertainCase::SelectedNode,
                ..
            }
        ));
        assert_eq!(
            route("use postgres", &with_selection(5_001)),
            change("use postgres")
        );
    }

    #[test]
    fn a_node_composer_line_is_for_the_node_unless_it_also_reads_as_a_question_to_change() {
        let ctx = LineContext {
            channel: Channel::NodeComposer,
            ..with_selection(0)
        };
        assert_eq!(
            route("use tabs here", &ctx),
            Routed::Direct {
                contract: "c3".into(),
                text: "use tabs here".into(),
                now: false
            }
        );
        assert!(matches!(
            route("why not rename the store?", &ctx),
            Routed::Uncertain {
                case: UncertainCase::QuestionAndChangeCues,
                first: Reading::ToNode(_),
                ..
            }
        ));
    }

    #[test]
    fn a_short_verbless_line_is_uncertain_only_while_a_card_is_open() {
        let open = LineContext {
            card_open: true,
            ..boxed()
        };
        assert!(matches!(
            route("not that one", &open),
            Routed::Uncertain {
                case: UncertainCase::ShortWhileCardOpen,
                first: Reading::AnswerCard,
                ..
            }
        ));
        assert_eq!(route("not that one", &boxed()), change("not that one"));
        // Four words, or a verb, is a change even with a card open.
        assert!(matches!(
            route("not that one either", &open),
            Routed::Change { .. }
        ));
        assert!(matches!(route("use tabs", &open), Routed::Change { .. }));
    }

    #[test]
    fn a_line_nobody_can_confirm_takes_its_first_reading_and_says_so() {
        let routed = route("why not rename the store to db?", &boxed());
        let (taken, notice) = take_first_reading(routed);
        assert!(matches!(taken, Routed::Change { .. }));
        assert!(
            notice
                .expect("a notice")
                .contains("question_and_change_cues")
        );
        let (same, none) = take_first_reading(change("x"));
        assert_eq!(same, change("x"));
        assert!(none.is_none());
    }
}
