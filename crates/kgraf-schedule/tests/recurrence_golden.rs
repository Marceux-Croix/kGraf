//! The recurrence golden table: next and previous occurrences that the former
//! chrono and chrono-tz implementation computed (fixture `recurrence_golden.tsv`,
//! see `fixtures/README.md`). The jiff implementation must give the same instant,
//! to the nanosecond, for every row: same firing times across DST gaps and folds,
//! month ends and leap days.

use std::collections::HashMap;

use jiff::Timestamp;
use kgraf_schedule::RecurrenceRule;

const TABLE: &str = include_str!("fixtures/recurrence_golden.tsv");

fn instant(field: &str) -> Timestamp {
    let (secs, nanos) = field.split_once('.').expect("secs.nanos");
    Timestamp::new(secs.parse().expect("secs"), nanos.parse().expect("nanos")).expect("in range")
}

#[test]
fn every_golden_row_gives_the_same_instant() {
    let mut rules: HashMap<(String, String), RecurrenceRule> = HashMap::new();
    let mut rows = 0;
    let mut mismatches = Vec::new();
    for line in TABLE
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let cols: Vec<&str> = line.split('\t').collect();
        let [zone, pattern, direction, input, expected] = cols[..] else {
            panic!("malformed row: {line:?}");
        };
        let rule = rules
            .entry((zone.to_string(), pattern.to_string()))
            .or_insert_with(|| RecurrenceRule::new(pattern, zone).expect("rule builds"));
        let input = instant(input);
        let got = match direction {
            "next" => rule.next_after(input),
            "prev" => rule.previous_at_or_before(input),
            other => panic!("unknown direction {other:?}"),
        };
        let got = got.map(|t| format!("{}.{:09}", t.as_second(), t.subsec_nanosecond()));
        let got = got.unwrap_or_else(|_| "ERR".to_string());
        if got != expected {
            mismatches.push(format!("{line} -> got {got}"));
        }
        rows += 1;
    }
    assert_eq!(rows, 20_400, "the fixture row count changed");
    assert!(
        mismatches.is_empty(),
        "{} of {rows} rows differ, first ones:\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(20)].join("\n")
    );
}

#[test]
fn every_golden_zone_name_is_accepted_or_refused_as_before() {
    let table = include_str!("fixtures/zone_names.tsv");
    let mut differ = Vec::new();
    let mut rows = 0;
    for line in table.lines().filter(|l| !l.starts_with('#')) {
        let (name, verdict) = line.rsplit_once('\t').expect("name\\tverdict");
        let got = if kgraf_schedule::parse_time_zone(name).is_ok() {
            "ACCEPT"
        } else {
            "REFUSE"
        };
        if got != verdict {
            differ.push(format!("{name:?}: was {verdict}, now {got}"));
        }
        rows += 1;
    }
    assert_eq!(rows, 47);
    assert!(
        differ.is_empty(),
        "zone names differ:\n{}",
        differ.join("\n")
    );
}
