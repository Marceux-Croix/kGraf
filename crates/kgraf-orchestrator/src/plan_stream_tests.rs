//! The streamed plan reader ([`crate::plan_stream`]): each closed element of
//! `contracts` comes out once, whatever the chunking, and nothing that is not
//! closed comes out.

use crate::plan_stream::{PlanStream, PlanStreamError};

fn contract(id: &str, extra: &str) -> String {
    format!(
        r#"{{"id":"{id}","instruction":"do {id} {{ with ] braces }}","acceptance":"{id} passes","writes":[{{"path":"src/{id}.rs"}}]{extra}}}"#
    )
}

fn plan(n: usize) -> String {
    let items: Vec<String> = (1..=n)
        .map(|i| contract(&format!("c{i}"), r#","depends_on":[],"slices":["a","b"]"#))
        .collect();
    format!(r#"{{"contracts":[{}]}}"#, items.join(","))
}

fn ids(specs: &[crate::plan::ContractSpec]) -> Vec<&str> {
    specs.iter().map(|s| s.id.as_str()).collect()
}

/// Whatever the chunk size, the elements that come out are the elements
/// that the whole-answer parse gives, in order, and each only once.
#[test]
fn every_chunking_yields_the_same_contracts_as_the_whole_parse() {
    let text = plan(4);
    let whole = crate::plan::parse_plan(&text).expect("whole parse");
    for size in [1, 2, 3, 5, 7, 16, 64, text.len()] {
        let mut stream = PlanStream::new();
        let mut got = Vec::new();
        for chunk in text.as_bytes().chunks(size) {
            got.extend(stream.push(chunk).expect("push"));
        }
        got.extend(stream.finish().expect("finish"));
        assert_eq!(got, whole, "chunk size {size}");
    }
}

/// An element is yielded when its `}` arrives, not before: with the third
/// contract unfinished only two come out.
#[test]
fn an_unfinished_element_is_not_yielded() {
    let text = plan(3);
    let cut = text.rfind("\"acceptance\"").expect("third acceptance");
    let mut stream = PlanStream::new();
    let mut got = Vec::new();
    for chunk in text.as_bytes()[..cut].chunks(5) {
        got.extend(stream.push(chunk).expect("push"));
    }
    assert_eq!(ids(&got), ["c1", "c2"]);
    // Closing braces inside strings did not close anything: the open
    // element is still held.
    assert!(stream.buffered() > 0);
}

/// The first contract comes out before the rest of the answer is fed.
#[test]
fn the_first_contract_is_yielded_before_the_answer_ends() {
    let text = plan(3);
    let first_end = text.find("},{").expect("end of the first") + 1;
    let mut stream = PlanStream::new();
    let got = stream.push(&text.as_bytes()[..first_end]).expect("push");
    assert_eq!(ids(&got), ["c1"]);
}

/// A fence and a sentence before the object, and a fence after it, are not
/// part of the answer.
#[test]
fn text_around_the_object_is_skipped() {
    let text = format!("Here is the plan:\n```json\n{}\n```\nDone.", plan(2));
    let mut stream = PlanStream::new();
    let mut got = stream.push(text.as_bytes()).expect("push");
    got.extend(stream.finish().expect("finish"));
    assert_eq!(ids(&got), ["c1", "c2"]);
}

/// Bytes that were read are dropped: the buffer holds at most the open
/// element and the unread tail, however long the answer is.
#[test]
fn consumed_bytes_are_trimmed() {
    let text = plan(40);
    let one = contract("c10", r#","depends_on":[],"slices":["a","b"]"#).len();
    let mut stream = PlanStream::new();
    let mut peak = 0;
    let mut count = 0;
    for chunk in text.as_bytes().chunks(11) {
        count += stream.push(chunk).expect("push").len();
        peak = peak.max(stream.buffered());
    }
    count += stream.finish().expect("finish").len();
    assert_eq!(count, 40);
    assert!(
        peak < 2 * one,
        "the buffer peaked at {peak} bytes for elements of about {one}"
    );
    assert!(stream.buffered() < 2, "nothing is held after the end");
}

/// The final call passes `is_ending`: an answer cut off inside a value is an
/// error there, and a plan that ends exactly is not.
#[test]
fn the_final_call_judges_the_end() {
    let text = plan(2);
    let mut whole = PlanStream::new();
    whole.push(text.as_bytes()).expect("push");
    assert!(
        whole
            .finish()
            .expect("a complete answer ends cleanly")
            .is_empty()
    );

    let cut = &text.as_bytes()[..text.len() - 3];
    let mut truncated = PlanStream::new();
    let got = truncated.push(cut).expect("the prefix is fine so far");
    assert_eq!(ids(&got), ["c1"]);
    let err = truncated.finish().expect_err("cut off");
    assert!(matches!(err, PlanStreamError::Syntax { .. }), "{err}");
}

/// A literal at the very end of the input is read only at the final call.
#[test]
fn a_trailing_value_is_read_at_the_final_call() {
    let mut stream = PlanStream::new();
    stream.push(br#"{"contracts":[],"note":12"#).expect("push");
    // The number may continue, so the parser waits; the end settles it, and
    // the object is then unclosed.
    assert!(stream.finish().is_err());
}

/// Input that is not JSON fails loud, once; the reader then yields nothing.
#[test]
fn malformed_input_is_an_error() {
    let mut stream = PlanStream::new();
    let err = stream
        .push(br#"{"contracts": [ {"id": "c1",, } ]}"#)
        .expect_err("two commas");
    assert!(matches!(err, PlanStreamError::Syntax { .. }), "{err}");
    assert!(stream.push(b"{}").expect("after an error").is_empty());
    assert!(stream.finish().expect("after an error").is_empty());
}

/// An element that parses as JSON but is not a contract is an error naming
/// its index, and the contracts before it were already yielded.
#[test]
fn an_element_that_is_not_a_contract_is_an_error() {
    let text = format!(r#"{{"contracts":[{},{{"id":"c2"}}]}}"#, contract("c1", ""));
    let mut stream = PlanStream::new();
    let err = stream.push(text.as_bytes()).expect_err("not a contract");
    assert!(
        matches!(err, PlanStreamError::Element { index: 1, .. }),
        "{err}"
    );
}

/// A root that is not an object is refused.
#[test]
fn an_array_root_is_refused() {
    let mut stream = PlanStream::new();
    // The reader starts at the first `{`, so a bare array of objects is a
    // sequence of roots, not contracts: nothing comes out.
    let got = stream.push(br#"[{"id":"c1"}]"#).expect("push");
    assert!(got.is_empty());
}

/// Keys other than `contracts`, and arrays inside them, are not contracts.
#[test]
fn other_keys_are_not_read_as_contracts() {
    let text = format!(
        r#"{{"notes":[{{"id":"x"}}],"contracts":[{}],"after":[{{"id":"y"}}]}}"#,
        contract("c1", "")
    );
    let mut stream = PlanStream::new();
    let mut got = stream.push(text.as_bytes()).expect("push");
    got.extend(stream.finish().expect("finish"));
    assert_eq!(ids(&got), ["c1"]);
}

/// A multi-byte character split across two chunks does not break the
/// element.
#[test]
fn a_character_split_across_chunks_is_kept() {
    let text = format!(
        r#"{{"contracts":[{}]}}"#,
        contract("c1", "").replace("braces", "br\u{e4}ces \u{1f600}")
    );
    let bytes = text.as_bytes();
    for at in 1..bytes.len() {
        let mut stream = PlanStream::new();
        let mut got = stream.push(&bytes[..at]).expect("first half");
        got.extend(stream.push(&bytes[at..]).expect("second half"));
        got.extend(stream.finish().expect("finish"));
        assert_eq!(ids(&got), ["c1"], "split at {at}");
        assert!(got[0].instruction.contains("\u{1f600}"));
    }
}

/// A delta answer read for its `add` key: each added contract comes out as
/// the whole delta parse holds it, at every chunking; the specs inside
/// `change` ops and a `contracts` key are not added contracts.
#[test]
fn a_delta_answer_yields_its_added_contracts() {
    let text = format!(
        r#"{{"kind":"delta","change":[{{"id":"c9","spec":{},"why":"w"}}],"add":[{},{}],"contracts":[{}]}}"#,
        contract("c9", ""),
        contract("c1", ""),
        contract("c2", r#","depends_on":["c1"]"#),
        contract("c3", ""),
    );
    let crate::delta::DeltaAnswer::Delta { add, .. } =
        crate::delta::parse_delta(&text).expect("whole parse")
    else {
        panic!("a delta");
    };
    assert_eq!(ids(&add), ["c1", "c2"]);
    for size in [1, 2, 5, 9, 64, text.len()] {
        let mut stream = PlanStream::for_key("add");
        let mut got = Vec::new();
        for chunk in text.as_bytes().chunks(size) {
            got.extend(stream.push(chunk).expect("push"));
        }
        got.extend(stream.finish().expect("finish"));
        assert_eq!(got, add, "chunk size {size}");
    }
    let mut plan = PlanStream::new();
    let got = plan.push(text.as_bytes()).expect("push");
    assert_eq!(ids(&got), ["c3"], "the plan reader reads only `contracts`");
}
