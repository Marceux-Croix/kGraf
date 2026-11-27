//! The contracts of a plan, read while the plan still streams.
//!
//! The planner answers with one JSON object, `{"contracts": [ {...}, ... ]}`.
//! [`PlanStream`] takes the answer's bytes as they arrive and yields each
//! element of the `contracts` array once its closing brace has been read, so
//! the run can start the first independent contract before the answer ends.
//! A delta answer (`{"kind":"delta","add":[ {...} ], ...}`) is read the same
//! way with [`PlanStream::for_key`] and the key `add`: an added contract has
//! a plan contract's fields.
//!
//! ```text
//!   bytes --push--> LowLevelJsonParser events
//!        depth 1  key "contracts"  --StartArray-->  in the array
//!        depth 2  StartObject  --> remember where the element starts
//!        depth 2  EndObject    --> serde_json::from_slice(element) --> yielded
//!   everything before the element's start, and after its end, is dropped
//! ```
//!
//! The parser is `json-event-parser`'s low-level reader, which keeps no
//! buffer of its own: this module owns the bytes, so it can hand one element
//! to `serde_json` and drop everything the parser has read. The answer
//! kGraf finally uses is still parsed whole by [`crate::plan::parse_plan`];
//! this reader only gives an early look at elements that are already closed,
//! and an element it yields is the one the whole parse yields.
//!
//! Text before the first `{` (a code fence, a sentence) is skipped; text after
//! the root object closes is ignored. A byte stream that is not JSON, or an
//! element that is not a contract, is an error: the caller stops using the
//! stream and says why, and the whole answer is judged as before.

use json_event_parser::{JsonEvent, LowLevelJsonParser};

use crate::plan::ContractSpec;

/// Why the stream could not be read any further.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanStreamError {
    /// The bytes are not JSON (or end early, at the final call).
    #[error("the plan is not valid JSON at byte {offset}: {message}")]
    Syntax { offset: u64, message: String },
    /// An element of the contracts array closed but is not a contract.
    #[error("element {index} of `{key}` is not a contract: {message}")]
    Element {
        key: &'static str,
        index: usize,
        message: String,
    },
    /// The root of the answer is not an object.
    #[error("the answer's root is not a JSON object")]
    Root,
}

/// Incremental reader of the `contracts` array of a plan answer.
pub struct PlanStream {
    parser: LowLevelJsonParser,
    /// Unread bytes, then the element being read: everything from the start
    /// of the open element, or from the parser's cursor when none is open.
    buf: Vec<u8>,
    /// Bytes of `buf` the parser has consumed.
    cursor: usize,
    /// Start of the open element in `buf`.
    element: Option<usize>,
    /// Absolute offset of `buf[0]`, for error positions.
    base: u64,
    /// The first `{` has been seen, so bytes are fed to the parser.
    started: bool,
    depth: usize,
    /// The key just read at depth 1.
    key: Option<String>,
    /// The root key whose array holds the contracts.
    array_key: &'static str,
    in_contracts: bool,
    /// The root object closed: nothing after it is read.
    root_done: bool,
    emitted: usize,
    failed: bool,
}

impl Default for PlanStream {
    fn default() -> Self {
        Self::new()
    }
}

impl PlanStream {
    /// A reader of a plan's `contracts` array.
    pub fn new() -> Self {
        Self::for_key("contracts")
    }

    /// A reader of the contracts in the root array named `array_key`.
    pub fn for_key(array_key: &'static str) -> Self {
        Self {
            parser: LowLevelJsonParser::new(),
            buf: Vec::new(),
            cursor: 0,
            element: None,
            base: 0,
            started: false,
            depth: 0,
            key: None,
            array_key,
            in_contracts: false,
            root_done: false,
            emitted: 0,
            failed: false,
        }
    }

    /// Bytes held now: the unread tail and any open element. Bounded by the
    /// largest single contract, not by the answer.
    #[cfg(test)]
    pub fn buffered(&self) -> usize {
        self.buf.len()
    }

    /// The contracts that `chunk` completed, in order. After an error, every
    /// call returns no contracts.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<ContractSpec>, PlanStreamError> {
        self.feed(chunk, false)
    }

    /// The end of the answer: the parser reads what is left with
    /// `is_ending` set, so a cut-off answer is an error and a number or
    /// literal at the very end is read.
    pub fn finish(&mut self) -> Result<Vec<ContractSpec>, PlanStreamError> {
        self.feed(&[], true)
    }

    fn feed(
        &mut self,
        chunk: &[u8],
        is_ending: bool,
    ) -> Result<Vec<ContractSpec>, PlanStreamError> {
        let mut out = Vec::new();
        if self.failed || self.root_done {
            return Ok(out);
        }
        let chunk = if self.started {
            chunk
        } else {
            match chunk.iter().position(|b| *b == b'{') {
                Some(at) => {
                    self.started = true;
                    self.base += at as u64;
                    &chunk[at..]
                }
                None => {
                    self.base += chunk.len() as u64;
                    &[]
                }
            }
        };
        self.buf.extend_from_slice(chunk);
        loop {
            if self.buf.len() == self.cursor && !is_ending {
                break;
            }
            let (consumed, event) = {
                let result = self.parser.parse_next(&self.buf[self.cursor..], is_ending);
                let consumed = result.consumed_bytes;
                match result.event {
                    None => (consumed, None),
                    Some(Ok(event)) => (consumed, Some(Ok(own(event)))),
                    Some(Err(e)) => (consumed, Some(Err(e.message().to_owned()))),
                }
            };
            self.cursor += consumed;
            let Some(event) = event else {
                // No event: the parser needs more bytes (or, ending, has none
                // left). What it consumed (blanks) is dropped below.
                if consumed == 0 {
                    break;
                }
                continue;
            };
            let event = match event {
                Ok(event) => event,
                Err(message) => {
                    self.failed = true;
                    return Err(PlanStreamError::Syntax {
                        offset: self.base + self.cursor as u64,
                        message,
                    });
                }
            };
            if let Some(spec) = self.apply(event)? {
                out.push(spec);
            }
            if self.root_done {
                break;
            }
        }
        self.trim();
        Ok(out)
    }

    /// Drops the bytes nothing needs again: all that the parser has read,
    /// except an open element, which is kept whole.
    fn trim(&mut self) {
        if self.root_done {
            self.base += self.buf.len() as u64;
            self.buf.clear();
            self.cursor = 0;
            self.element = None;
            return;
        }
        let keep_from = self.element.unwrap_or(self.cursor);
        if keep_from > 0 {
            self.buf.drain(..keep_from);
            self.base += keep_from as u64;
            self.cursor -= keep_from;
            if let Some(e) = self.element.as_mut() {
                *e -= keep_from;
            }
        }
    }

    fn apply(&mut self, event: Owned) -> Result<Option<ContractSpec>, PlanStreamError> {
        match event {
            Owned::Key(k) => {
                if self.depth == 1 {
                    self.key = Some(k);
                }
            }
            Owned::StartObject => {
                if self.depth == 0 {
                    // The root.
                } else if self.depth == 2 && self.in_contracts && self.element.is_none() {
                    // The parser has consumed this `{`: it is the last byte read.
                    self.element = Some(self.cursor - 1);
                }
                self.depth += 1;
            }
            Owned::StartArray => {
                if self.depth == 0 {
                    self.failed = true;
                    return Err(PlanStreamError::Root);
                }
                if self.depth == 1 && self.key.as_deref() == Some(self.array_key) {
                    self.in_contracts = true;
                }
                self.depth += 1;
            }
            Owned::EndArray => {
                self.depth = self.depth.saturating_sub(1);
                if self.depth == 1 {
                    self.in_contracts = false;
                    self.key = None;
                }
            }
            Owned::EndObject => {
                self.depth = self.depth.saturating_sub(1);
                if self.depth == 2
                    && self.in_contracts
                    && let Some(start) = self.element.take()
                {
                    let bytes = &self.buf[start..self.cursor];
                    let index = self.emitted;
                    return match serde_json::from_slice::<ContractSpec>(bytes) {
                        Ok(spec) => {
                            self.emitted += 1;
                            Ok(Some(spec))
                        }
                        Err(e) => {
                            self.failed = true;
                            Err(PlanStreamError::Element {
                                key: self.array_key,
                                index,
                                message: e.to_string(),
                            })
                        }
                    };
                }
                if self.depth == 0 {
                    self.root_done = true;
                } else if self.depth == 1 {
                    self.key = None;
                }
            }
            Owned::Value => {
                if self.depth == 0 {
                    self.failed = true;
                    return Err(PlanStreamError::Root);
                }
                if self.depth == 1 {
                    self.key = None;
                }
            }
        }
        Ok(None)
    }
}

/// The part of an event this reader uses, owned so the parser's borrow of the
/// buffer ends before the buffer is touched.
enum Owned {
    Key(String),
    StartObject,
    EndObject,
    StartArray,
    EndArray,
    /// A string, number, boolean or null.
    Value,
}

fn own(event: JsonEvent<'_>) -> Owned {
    match event {
        JsonEvent::ObjectKey(k) => Owned::Key(k.into_owned()),
        JsonEvent::StartObject => Owned::StartObject,
        JsonEvent::EndObject => Owned::EndObject,
        JsonEvent::StartArray => Owned::StartArray,
        JsonEvent::EndArray => Owned::EndArray,
        JsonEvent::String(_) | JsonEvent::Number(_) | JsonEvent::Boolean(_) | JsonEvent::Null => {
            Owned::Value
        }
    }
}
