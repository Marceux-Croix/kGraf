# Schedule golden fixtures

These files were produced by the scheduling code when it ran on chrono 0.4.45 and
chrono-tz 0.10.4 (IANA tzdb 2025b), before the move to jiff. They are the record of
what that code computed, and the tests in this folder require the jiff code to give
the same results. Do not regenerate them from the current code: that would only
compare the code with itself.

| File | Rows | Content |
|------|------|---------|
| `recurrence_golden.tsv` | 20,400 | zone, cron pattern, `next` (strictly after) or `prev` (at or before), input instant, result instant (`secs.nanos` since the Unix epoch) |
| `zone_names.tsv` | 47 | zone name, `ACCEPT` or `REFUSE` by `parse_time_zone` |
| `instant_strings.tsv` | 24 | an instant string as stored in a definition, and the instant chrono read (`secs`, `nanos`) or `REFUSE` |
| `definitions.tsv` | 5 | a stored `ScheduleDefinition` JSON, its one-shot instant and its `created_at` (`MIN` for the default) |

Recurrence inputs: seven zones (America/New_York, Europe/London, Europe/Dublin,
Australia/Lord_Howe, Asia/Kolkata, America/Sao_Paulo, UTC) times twelve patterns
(daily, times inside DST gaps and folds, half-hourly, every 15 minutes, hourly,
weekly, last day of the month, 29 February, the 31st, a time with seconds). For each
zone, the days of its 2026 and 2027 DST changes, four month ends and 28 and 29
February 2028; on each day, instants from 12 hours before midnight UTC to 36 hours
after, 293 minutes apart, every fifth one with 0.123456789 s added; plus a chain of
60 consecutive occurrences from 30 hours before the first day.

Tests: `recurrence_golden.rs` (recurrence and zone names), `stored_compat.rs`
(stored strings and definitions). Known differences are asserted in those tests:
the zone names `Factory` and `Etc/Unknown` are refused (jiff's database has them,
chrono-tz did not), the string `2026-01-01T00:00Z` (no seconds) is now read, and
instants past jiff's range read as `Timestamp::MIN` or `Timestamp::MAX`.
