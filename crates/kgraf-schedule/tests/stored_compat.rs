//! Stored schedule definitions written by the former chrono implementation load
//! under jiff as the same instants (fixtures `instant_strings.tsv` and
//! `definitions.tsv`, see `fixtures/README.md`), and what jiff writes stays in a
//! form the former implementation read.

use jiff::Timestamp;
use kgraf_schedule::{DefinitionKind, ScheduleDefinition};

/// The instant chrono read, as jiff holds it. chrono kept a leap second as a
/// nanosecond count of 1e9 or more; in whole time that is the next second.
fn expected(secs: &str, nanos: &str) -> Timestamp {
    let secs: i64 = secs.parse().expect("secs");
    let nanos: i64 = nanos.parse().expect("nanos");
    let (secs, nanos) = (secs + nanos / 1_000_000_000, nanos % 1_000_000_000);
    // Outside jiff's range (years -9999 to 9999) the instant reads as the bound.
    if secs < Timestamp::MIN.as_second() {
        return Timestamp::MIN;
    }
    if secs > Timestamp::MAX.as_second() {
        return Timestamp::MAX;
    }
    Timestamp::new(secs, i32::try_from(nanos).expect("nanos")).expect("in range")
}

/// Reads one instant string through the definition's own deserializer.
fn read_through_definition(s: &str) -> Result<Timestamp, serde_json::Error> {
    let json = format!(
        r#"{{"id":"x","instruction":"i","zone":"UTC","kind":{{"OneShot":{{"at":{s:?}}}}},"created_at":{s:?}}}"#
    );
    let def: ScheduleDefinition = serde_json::from_str(&json)?;
    let DefinitionKind::OneShot { at } = def.kind else {
        panic!("one-shot");
    };
    assert_eq!(at, def.created_at);
    Ok(at)
}

#[test]
fn every_instant_string_chrono_read_reads_as_the_same_instant() {
    let table = include_str!("fixtures/instant_strings.tsv");
    let mut accepted = 0;
    let mut newly_accepted = Vec::new();
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        match cols[..] {
            [s, "REFUSE"] => {
                // Accepting more than chrono did is harmless (chrono never wrote these
                // forms), but it is recorded so the difference is known.
                if let Ok(t) = read_through_definition(s) {
                    newly_accepted.push(format!("{s} -> {t}"));
                }
            }
            [s, secs, nanos] => {
                let got = read_through_definition(s)
                    .unwrap_or_else(|e| panic!("{s:?} was read by chrono, refused now: {e}"));
                assert_eq!(got, expected(secs, nanos), "{s:?}");
                accepted += 1;
            }
            _ => panic!("malformed row {line:?}"),
        }
    }
    assert_eq!(accepted, 21);
    assert_eq!(
        newly_accepted,
        vec!["2026-01-01T00:00Z -> 2026-01-01T00:00:00Z".to_string()],
        "the set of strings read now but refused by chrono changed"
    );
}

#[test]
fn every_definition_chrono_wrote_loads_as_the_same_schedule() {
    let table = include_str!("fixtures/definitions.tsv");
    let mut rows = 0;
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [json, at_secs, at_nanos, created_secs, created_nanos] = cols[..] else {
            panic!("malformed row {line:?}");
        };
        let def: ScheduleDefinition = serde_json::from_str(json).expect("loads");
        match (&def.kind, at_secs) {
            (DefinitionKind::Recurring { .. }, "-") => {}
            (DefinitionKind::OneShot { at }, _) => {
                assert_eq!(*at, expected(at_secs, at_nanos), "{json}");
            }
            _ => panic!("kind differs: {json}"),
        }
        if created_secs == "MIN" {
            assert_eq!(def.created_at, Timestamp::MIN, "{json}");
        } else {
            assert_eq!(
                def.created_at,
                expected(created_secs, created_nanos),
                "{json}"
            );
        }
        def.to_schedule().expect("builds its schedule");

        // Written back: the same values, in a form the older code read.
        let written = serde_json::to_string(&def).expect("encode");
        let again: ScheduleDefinition = serde_json::from_str(&written).expect("decode");
        assert_eq!(again, def);
        let value: serde_json::Value = serde_json::from_str(&written).expect("json");
        assert!(chrono_readable(
            value["created_at"].as_str().expect("string")
        ));
        if let Some(at) = value["kind"]["OneShot"]["at"].as_str() {
            assert!(chrono_readable(at), "{at:?}");
        }
        rows += 1;
    }
    assert_eq!(rows, 5);
}

/// Whether `s` has a form the former chrono implementation read, per the fixture:
/// `YYYY-MM-DDTHH:MM:SS`, an optional fraction of 1 to 9 digits, then `Z`; or
/// chrono's own earliest-instant string.
fn chrono_readable(s: &str) -> bool {
    if s == "-262143-01-01T00:00:00Z" {
        return true;
    }
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    if b.len() < 20 || !s.ends_with('Z') {
        return false;
    }
    let shape = digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19);
    let rest = &s[19..s.len() - 1];
    let fraction_ok = rest.is_empty()
        || (rest.starts_with('.')
            && (2..=10).contains(&rest.len())
            && rest[1..].bytes().all(|c| c.is_ascii_digit()));
    shape && fraction_ok
}

#[test]
fn instants_jiff_writes_are_in_the_form_chrono_read() {
    let samples = [
        Timestamp::new(1_767_225_600, 0).unwrap(),
        Timestamp::new(1_767_225_600, 120_000_000).unwrap(),
        Timestamp::new(1_767_225_600, 123_456_789).unwrap(),
        Timestamp::new(0, 0).unwrap(),
        Timestamp::MAX,
        Timestamp::MIN,
    ];
    for t in samples {
        let def = ScheduleDefinition {
            id: "x".into(),
            instruction: "i".into(),
            zone: "UTC".into(),
            kind: DefinitionKind::OneShot { at: t },
            missed_run_policy: Default::default(),
            enabled: true,
            created_at: t,
        };
        let json = serde_json::to_value(&def).unwrap();
        let s = json["created_at"].as_str().unwrap();
        assert!(chrono_readable(s), "{s:?}");
        let back: ScheduleDefinition = serde_json::from_value(json).unwrap();
        assert_eq!(back.created_at, t);
    }
}
