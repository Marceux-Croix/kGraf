//! The live activity card's rows (decision 0063): the graph change log's newest
//! events, newest first, each routing back to the node it touched.
//!
//! The card follows 0063 exactly:
//! - Its rows are change-log events and nothing else
//!   ([`kgraf_graph::EventTail::newest_of`] reads the log's own rows, of the tables
//!   in [`SHOWN`]). It adds no event source and stores no state.
//! - A row is a time, who (the agent, or the indexer), and one line of text.
//! - There are no counts, no status filters, no grouping and no actions. Rows are in
//!   time order only.
//! - Selecting a row selects its node ([`route`]). A row whose event names no node
//!   the graph draws is shown without a link; that is a gap in the trigger's
//!   payload, not something the card papers over.
//!
//! A thread per shown project tails the log ([`ActivityWatch`]): it reads the
//! watermark every [`POLL`] and the newest [`ROWS`] rows only when it moved, so an
//! idle project costs one indexed `MAX(seq)` read per poll and no UI frame.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use kgraf_galaxy::ProjectModel;
use kgraf_graph::snapshot::{ProjectIndex, open_existing};
use kgraf_graph::{Change, ChangeFault, ChangeOp, EventTail};

/// How often the watch reads the log's watermark.
pub const POLL: Duration = Duration::from_millis(500);
/// Rows the card holds: bounded like the text surface, so a first index's tens of
/// thousands of rows cost the card what a hundred do.
pub const ROWS: usize = 100;

/// What an event touched, for the route back to the graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A code node, by graph id.
    Node(String),
    /// An agent (a lease holder).
    Agent(String),
    /// A work node or a plan key.
    Work(String),
    /// A file, by repository path.
    Path(String),
    /// Nothing the graph draws.
    None,
}

/// One row of the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityRow {
    pub seq: i64,
    /// Milliseconds since the epoch (the change log's own time).
    pub ts_ms: i64,
    /// The agent, or `indexer` or `plan` for events no agent made.
    pub who: String,
    /// One line.
    pub text: String,
    pub target: Target,
}

/// The run a plan-mirror row belongs to (decision 0100, section 2): the rows the
/// orchestrator writes for each run's contracts, ids `run:<run>` and
/// `run:<run>/item/<contract>`. They are data, not events a person follows: the
/// card shows one summary row for a run of them.
fn mirror_run(c: &Change) -> Option<String> {
    let id = match c.table.as_str() {
        "work_nodes" => c.row_id.as_str(),
        "work_deps" => field(c, "src")?,
        _ => return None,
    };
    let rest = id.strip_prefix("run:")?;
    Some(
        rest.split_once("/item/")
            .map_or(rest, |(run, _)| run)
            .to_owned(),
    )
}

fn summary(run: &str, rows: usize) -> String {
    format!(
        "the plan of run {run} changed: {rows} row{}",
        if rows == 1 { "" } else { "s" }
    )
}

/// The card's rows for a page of changes, newest first: a plan-mirror row never
/// stands alone. The consecutive mirror rows of one run (one save of its record)
/// are one row, "the plan of run R changed: N rows", routed to the run's root
/// node; every other change is its own row ([`describe`]).
pub fn rows_of(changes: &[Change]) -> Vec<ActivityRow> {
    let mut out: Vec<ActivityRow> = Vec::new();
    let mut open: Option<(String, usize)> = None;
    for c in changes {
        match mirror_run(c) {
            Some(run) => match &mut open {
                Some((r, n)) if *r == run => {
                    *n += 1;
                    if let Some(last) = out.last_mut() {
                        last.text = summary(&run, *n);
                    }
                }
                _ => {
                    open = Some((run.clone(), 1));
                    out.push(ActivityRow {
                        seq: c.seq,
                        ts_ms: c.ts,
                        who: "plan".to_owned(),
                        text: summary(&run, 1),
                        target: Target::Work(format!("run:{run}")),
                    });
                }
            },
            None => {
                open = None;
                out.push(describe(c));
            }
        }
    }
    out
}

fn field<'a>(c: &'a Change, key: &str) -> Option<&'a str> {
    c.payload.as_ref()?.get(key)?.as_str()
}

fn verb(
    op: ChangeOp,
    insert: &'static str,
    update: &'static str,
    delete: &'static str,
) -> &'static str {
    match op {
        ChangeOp::Insert => insert,
        ChangeOp::Update => update,
        ChangeOp::Delete => delete,
    }
}

/// One change as a row. Pure.
pub fn describe(c: &Change) -> ActivityRow {
    let (who, text, target) = match c.table.as_str() {
        "files" => {
            let path = field(c, "path").unwrap_or(&c.row_id).to_owned();
            let v = verb(c.op, "indexed", "reindexed", "removed");
            (
                "indexer".to_owned(),
                format!("{v} {path}"),
                Target::Path(path),
            )
        }
        "nodes" => {
            let kind = field(c, "kind").unwrap_or("node");
            let name = field(c, "qualified_name").unwrap_or(&c.row_id);
            let v = verb(c.op, "added", "changed", "removed");
            let target = if c.op == ChangeOp::Delete {
                Target::None
            } else {
                Target::Node(c.row_id.clone())
            };
            ("indexer".to_owned(), format!("{v} {kind} {name}"), target)
        }
        "layout" => (
            "indexer".to_owned(),
            "moved in the layout".to_owned(),
            Target::Node(c.row_id.clone()),
        ),
        "edges" => {
            let kind = field(c, "kind").unwrap_or("an");
            let v = verb(c.op, "added", "changed", "removed");
            let target = field(c, "src").map_or(Target::None, |s| Target::Node(s.to_owned()));
            ("indexer".to_owned(), format!("{v} {kind} edge"), target)
        }
        "leases" => {
            let agent = field(c, "agent_id").unwrap_or("an agent").to_owned();
            let v = verb(c.op, "took a lease on", "renewed its lease on", "released");
            (
                agent.clone(),
                format!("{v} {}", c.row_id),
                Target::Agent(agent),
            )
        }
        "node_leases" => {
            let agent = field(c, "agent_id").unwrap_or("an agent").to_owned();
            let v = verb(c.op, "took a lease on", "renewed its lease on", "released");
            (agent, format!("{v} a node"), Target::Node(c.row_id.clone()))
        }
        "work_nodes" => {
            let kind = field(c, "kind").unwrap_or("work");
            let title = field(c, "title").unwrap_or(&c.row_id);
            let v = verb(c.op, "planned", "changed", "removed");
            (
                "plan".to_owned(),
                format!("{v} {kind} {title}"),
                Target::Work(c.row_id.clone()),
            )
        }
        "work_deps" => {
            let src = field(c, "src").unwrap_or("?");
            let dst = field(c, "dst").unwrap_or("?");
            (
                "plan".to_owned(),
                format!("{src} waits on {dst}"),
                Target::Work(src.to_owned()),
            )
        }
        "work_schedules" => {
            let node = field(c, "node_id").unwrap_or("?").to_owned();
            let v = verb(c.op, "scheduled", "rescheduled", "unscheduled");
            ("plan".to_owned(), format!("{v} {node}"), Target::Work(node))
        }
        "work_schedule_history" => {
            let node = field(c, "node_id").unwrap_or("?").to_owned();
            let event = field(c, "event").unwrap_or("event");
            let run = field(c, "run_id")
                .map(|r| format!(" (run {r})"))
                .unwrap_or_default();
            (
                "scheduler".to_owned(),
                format!("{event} on {node}{run}"),
                Target::Work(node),
            )
        }
        "work_presumed" => {
            // Decision 0064: a node presumed from the roadmap; an update records
            // that its source stopped listing it or that real work adopted it.
            let node = c.row_id.clone();
            let name = presumed_name(&node);
            let text = match c.op {
                ChangeOp::Insert => format!("lists {name}"),
                ChangeOp::Update => match field(c, "adopted_by") {
                    Some(by) => format!("{name} adopted by {by}"),
                    None => format!("{name} no longer listed in its source"),
                },
                ChangeOp::Delete => format!("removed {name}"),
            };
            ("roadmap".to_owned(), text, Target::Work(node))
        }
        other => (
            "graph".to_owned(),
            format!("{} {other} {}", c.op.as_str(), c.row_id),
            Target::None,
        ),
    };
    ActivityRow {
        seq: c.seq,
        ts_ms: c.ts,
        who,
        text,
        target,
    }
}

/// The readable end of a presumed node's id: `next/order-refunds` from
/// `presumed/roadmap/ROADMAP.md/item/next/order-refunds`, and the document's
/// own name for its root node.
fn presumed_name(id: &str) -> &str {
    ["/item/", "/component/"]
        .iter()
        .find_map(|kind| id.split_once(kind).map(|(_, name)| name))
        .or_else(|| id.splitn(3, '/').nth(2))
        .unwrap_or(id)
}

/// The events the card shows: what agents, the plan and the
/// scheduler did, and files coming and going. Index churn (layout moves, edges,
/// node inserts and deletes, file updates) and lease renewals are left out, in
/// SQL, before the row limit, so they never fill the tail.
pub const SHOWN: [(&str, &[ChangeOp]); 8] = [
    ("leases", &[ChangeOp::Insert, ChangeOp::Delete]),
    ("node_leases", &[ChangeOp::Insert, ChangeOp::Delete]),
    ("work_nodes", &[]),
    ("work_deps", &[]),
    ("work_schedules", &[]),
    ("work_schedule_history", &[]),
    ("work_presumed", &[]),
    ("files", &[ChangeOp::Insert, ChangeOp::Delete]),
];

/// Each row's slot on the graph, computed once per set of rows and model
/// generation (not per frame: a file row would otherwise scan every code node).
pub fn routes(rows: &[ActivityRow], model: &ProjectModel) -> Vec<Option<u32>> {
    let mut by_path: Option<std::collections::HashMap<&str, u32>> = None;
    rows.iter()
        .map(|r| match &r.target {
            Target::Path(path) => by_path
                .get_or_insert_with(|| {
                    let mut m = std::collections::HashMap::new();
                    for (slot, _, p, _, _) in model.code_nodes() {
                        m.entry(p).or_insert(slot);
                    }
                    m
                })
                .get(path.as_str())
                .copied(),
            _ => route(r, model),
        })
        .collect()
}

/// The slot a row selects on the graph, if the graph draws what it touched.
pub fn route(row: &ActivityRow, model: &ProjectModel) -> Option<u32> {
    match &row.target {
        Target::Node(id) => model.slot_of(id),
        Target::Agent(agent) => model.agent_slot(agent),
        Target::Work(key) => model
            .task_slot(key)
            .or_else(|| {
                model
                    .plan_nodes()
                    .find(|(n, _)| n.key == *key || n.key.strip_prefix("work:") == Some(key))
                    .map(|(_, slot)| slot)
            })
            .or_else(|| model.slot_of(key)),
        // The file's first code node: a file is drawn through its symbols.
        Target::Path(path) => model
            .code_nodes()
            .find(|(_, _, p, _, _)| *p == path)
            .map(|(slot, ..)| slot),
        Target::None => None,
    }
}

/// What the watch reports.
#[derive(Debug, Clone)]
pub enum ActivityUpdate {
    /// The newest rows, newest first.
    Rows(Arc<Vec<ActivityRow>>),
    /// The log cannot be read (no index yet, another schema, a read error),
    /// said until it can.
    Unavailable(String),
}

/// A thread tailing one project's change log for the card. Dropping it stops and
/// joins the thread.
pub struct ActivityWatch {
    rx: Receiver<ActivityUpdate>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for ActivityWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActivityWatch").finish_non_exhaustive()
    }
}

impl Drop for ActivityWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            t.thread().unpark();
            let _ = t.join();
        }
    }
}

impl ActivityWatch {
    /// Tails `root`'s change log every `poll`; `wake` runs after each update.
    pub fn spawn(
        root: PathBuf,
        poll: Duration,
        wake: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("activity-watch".into())
            .spawn(move || {
                // Two keys: the log's watermark gates the query (an idle log
                // costs one `MAX(seq)` read), and the newest shown row gates the
                // update (a reindex moves the watermark but shows nothing new, and
                // wakes no frame).
                let mut last: Option<Result<i64, String>> = None;
                let mut watermark: Option<i64> = None;
                let mut store = None;
                let mut faults = Vec::new();
                while !flag.load(Ordering::SeqCst) {
                    let now = read(&root, &mut store, &mut watermark, &mut faults);
                    let update = match (&last, now) {
                        (_, Ok(None)) => None,
                        (Some(Ok(a)), Ok(Some((b, _)))) if *a == b => None,
                        (Some(Err(a)), Err(b)) if *a == b => None,
                        (_, Ok(Some((k, rows)))) => {
                            Some((Ok(k), ActivityUpdate::Rows(Arc::new(rows))))
                        }
                        (_, Err(e)) => Some((Err(e.clone()), ActivityUpdate::Unavailable(e))),
                    };
                    if let Some((key, update)) = update {
                        last = Some(key);
                        if tx.send(update).is_err() {
                            return;
                        }
                        wake();
                    }
                    std::thread::park_timeout(poll);
                }
            })?;
        Ok(Self {
            rx,
            stop,
            thread: Some(thread),
        })
    }

    /// The newest update, if one arrived; older ones are superseded.
    pub fn latest(&self) -> Option<ActivityUpdate> {
        self.rx.try_iter().last()
    }
}

/// The log's watermark and, when asked, its newest rows. The store is kept open
/// between polls and reopened after an error.
fn read(
    root: &Path,
    store: &mut Option<kgraf_graph::GraphStore>,
    watermark: &mut Option<i64>,
    faults: &mut Vec<ChangeFault>,
) -> Result<Option<(i64, Vec<ActivityRow>)>, String> {
    if store.is_none() {
        *watermark = None;
        faults.clear();
        *store = match open_existing(root).map_err(|e| e.to_string())? {
            ProjectIndex::Ready(s) => Some(s),
            ProjectIndex::Missing { db_path } => {
                return Err(format!("no index at {}", db_path.display()));
            }
            ProjectIndex::OtherSchema {
                found, expected, ..
            } => {
                return Err(format!(
                    "the index has schema {found:?}; this build reads {expected}"
                ));
            }
        };
    }
    let Some(s) = store.as_ref() else {
        return Err("the index is not open".to_owned());
    };
    let result = s
        .change_watermark()
        .and_then(|w| {
            if *watermark == Some(w) {
                return Ok(None);
            }
            let scanned = watermark.replace(w).unwrap_or(0);
            let page = EventTail::newest_of_page(s, ROWS, &SHOWN)?;
            // The filtered read never returns a row with an op this build does
            // not know, so those rows are read separately, once each, and kept.
            add_new_faults(faults, EventTail::unknown_ops_since(s, scanned)?);
            let mut seen: std::collections::HashSet<i64> = faults.iter().map(|f| f.seq).collect();
            // Payload faults come with the shown rows; a row seen again on a later
            // poll is not listed twice.
            let mut all: Vec<&ChangeFault> = faults.iter().collect();
            all.extend(page.faults.iter().filter(|f| seen.insert(f.seq)));
            all.sort_by_key(|f| std::cmp::Reverse(f.seq));
            all.truncate(ROWS);
            let key = page
                .changes
                .first()
                .map_or(0, |c| c.seq)
                .max(all.first().map_or(0, |f| f.seq));
            let mut lines: Vec<ActivityRow> = rows_of(&page.changes);
            // A row that could not be read whole is shown, not dropped quietly.
            lines.extend(all.into_iter().map(fault_row));
            lines.sort_by_key(|r| std::cmp::Reverse(r.seq));
            Ok(Some((key, lines)))
        })
        .map_err(|e| e.to_string());
    if result.is_err() {
        *store = None;
    }
    result
}

/// Keep each faulty row once. The scan has no upper bound, so a row written
/// between the watermark read and the scan is found again by the next poll.
fn add_new_faults(faults: &mut Vec<ChangeFault>, found: Vec<ChangeFault>) {
    let mut seen: std::collections::HashSet<i64> = faults.iter().map(|f| f.seq).collect();
    faults.extend(found.into_iter().filter(|f| seen.insert(f.seq)));
}

/// The card's line for a change-log row that could not be read whole.
fn fault_row(f: &ChangeFault) -> ActivityRow {
    ActivityRow {
        seq: f.seq,
        ts_ms: f.ts,
        who: "indexer".to_owned(),
        text: format!(
            "unreadable change-log row {} ({}): {}",
            f.seq, f.table, f.reason
        ),
        target: Target::None,
    }
}

/// `HH:MM:SS` in local time.
pub fn clock(ts_ms: i64) -> String {
    clock_in(ts_ms, &jiff::tz::TimeZone::system())
}

/// `HH:MM:SS` for `ts_ms` in the zone `tz`; `--:--:--` when out of range.
fn clock_in(ts_ms: i64, tz: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_millisecond(ts_ms).map_or_else(
        |_| "--:--:--".to_owned(),
        |t| {
            t.to_zoned_datetime(tz.clone())
                .strftime("%H:%M:%S")
                .to_string()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats_a_fixed_instant_as_pinned_hms() {
        let utc = &jiff::tz::TimeZone::UTC;
        assert_eq!(clock_in(1_700_000_000_000, utc), "22:13:20");
        assert_eq!(clock_in(0, utc), "00:00:00");
        assert_eq!(clock_in(1_700_000_000_999, utc), "22:13:20");
        let minus5 = jiff::tz::offset(-5).to_time_zone();
        assert_eq!(clock_in(1_700_000_000_000, &minus5), "17:13:20");
        assert_eq!(clock_in(i64::MAX, utc), "--:--:--");
    }

    #[test]
    fn a_roadmap_row_names_the_item_and_not_its_internal_id() {
        assert_eq!(
            presumed_name("presumed/roadmap/ROADMAP.md/item/next/order-refunds"),
            "next/order-refunds"
        );
        assert_eq!(presumed_name("presumed/roadmap/ROADMAP.md"), "ROADMAP.md");
    }

    fn change(table: &str, op: ChangeOp, row: &str, payload: serde_json::Value) -> Change {
        Change {
            seq: 1,
            ts: 0,
            table: table.into(),
            op,
            row_id: row.into(),
            payload: Some(payload),
        }
    }

    #[test]
    fn a_lease_row_names_its_agent_and_routes_to_it() {
        let r = describe(&change(
            "leases",
            ChangeOp::Insert,
            "src/a.rs",
            serde_json::json!({"agent_id": "run/w1@1", "task_id": "run/a"}),
        ));
        assert_eq!(r.who, "run/w1@1");
        assert_eq!(r.text, "took a lease on src/a.rs");
        assert_eq!(r.target, Target::Agent("run/w1@1".into()));
    }

    /// A run's mirror rows are never rows of their own: the consecutive ones of one
    /// run are one summary row routed to the run's root node, and other changes
    /// keep their rows.
    #[test]
    fn a_runs_mirror_rows_are_one_summary_row() {
        let item = |id: &str, seq: i64| {
            let mut c = change(
                "work_nodes",
                ChangeOp::Insert,
                id,
                serde_json::json!({"kind": "item", "title": "do it"}),
            );
            c.seq = seq;
            c
        };
        let dep = {
            let mut c = change(
                "work_deps",
                ChangeOp::Insert,
                "run:r1/item/b->run:r1/item/a",
                serde_json::json!({"src": "run:r1/item/b", "dst": "run:r1/item/a"}),
            );
            c.seq = 7;
            c
        };
        let scheduled = {
            let mut c = change(
                "work_nodes",
                ChangeOp::Insert,
                "plan-1/item/x",
                serde_json::json!({"kind": "item", "title": "x"}),
            );
            c.seq = 6;
            c
        };
        let changes = vec![
            item("run:r1/item/b", 9),
            item("run:r1/item/a", 8),
            dep,
            scheduled,
            item("run:r1", 5),
            item("run:r2/item/z", 4),
        ];
        let rows = rows_of(&changes);
        let texts: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(rows.len(), 4, "{texts:?}");
        assert_eq!(texts[0], "the plan of run r1 changed: 3 rows");
        assert_eq!(rows[0].target, Target::Work("run:r1".into()));
        assert_eq!(rows[0].seq, 9, "the newest row's place");
        assert!(texts[1].contains("planned item x"), "{texts:?}");
        assert_eq!(rows[1].target, Target::Work("plan-1/item/x".into()));
        assert_eq!(texts[2], "the plan of run r1 changed: 1 row");
        assert_eq!(texts[3], "the plan of run r2 changed: 1 row");
    }

    #[test]
    fn a_removed_node_has_no_route() {
        let r = describe(&change(
            "nodes",
            ChangeOp::Delete,
            "n1",
            serde_json::json!({"kind": "function", "qualified_name": "a::b"}),
        ));
        assert_eq!(r.text, "removed function a::b");
        assert_eq!(r.target, Target::None);
    }

    /// An unreadable change-log row reaches the card as a line, through the
    /// same read the watch thread makes. A row with an op this build does not
    /// know is one the filtered read never returns, so it needs its own path.
    #[test]
    fn an_unreadable_change_log_row_is_a_line_on_the_card() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = kgraf_graph::snapshot::graph_db_path(dir.path());
        std::fs::create_dir_all(db.parent().expect("parent")).expect("mkdir");
        let _store = kgraf_graph::GraphStore::open(&db, dir.path()).expect("graph");
        let raw = rusqlite::Connection::open(&db).expect("raw");
        raw.execute(
            "INSERT INTO change_log(table_name, op, row_id, payload)
                 VALUES ('work_nodes', 'upsert', 'w1', NULL),
                        ('work_nodes', 'insert', 'w2', '{not json')",
            [],
        )
        .expect("insert");
        let (mut open, mut watermark, mut faults) = (None, None, Vec::new());
        let (_, rows) = read(dir.path(), &mut open, &mut watermark, &mut faults)
            .expect("read")
            .expect("rows");
        let unreadable = |rows: &[ActivityRow]| {
            rows.iter()
                .filter(|r| r.text.starts_with("unreadable change-log row"))
                .cloned()
                .collect::<Vec<_>>()
        };
        let bad = unreadable(&rows);
        assert_eq!(bad.len(), 2, "{rows:?}");
        assert!(bad.iter().any(|r| r.text.contains("`upsert`")));
        assert!(bad.iter().any(|r| r.text.contains("not JSON")));
        assert!(bad.iter().all(|r| r.ts_ms > 0), "the row's own time");

        // A later poll does not list the dropped row twice, and a new bad row
        // changes the update key so the card redraws.
        let first_key = rows.first().map(|r| r.seq).expect("row");
        raw.execute(
            "INSERT INTO change_log(table_name, op, row_id, payload)
                 VALUES ('work_nodes', 'merge', 'w3', NULL)",
            [],
        )
        .expect("insert");
        let (key, rows) = read(dir.path(), &mut open, &mut watermark, &mut faults)
            .expect("read")
            .expect("rows");
        assert!(key > first_key);
        assert_eq!(unreadable(&rows).len(), 3, "{rows:?}");
    }

    /// A row the scan finds on two polls is listed once.
    #[test]
    fn a_fault_found_twice_is_kept_once() {
        let fault = |seq| ChangeFault {
            seq,
            ts: 1,
            table: "t".into(),
            reason: "r".into(),
            kept: false,
        };
        let mut faults = vec![fault(3)];
        add_new_faults(&mut faults, vec![fault(3), fault(4), fault(4)]);
        let seqs: Vec<i64> = faults.iter().map(|f| f.seq).collect();
        assert_eq!(seqs, vec![3, 4]);
    }

    /// A real mirror write reaches the card through the watch's own read as one
    /// summary row, not a row for each node and edge.
    #[test]
    fn a_mirror_write_is_one_row_on_the_card() {
        use kgraf_graph::{PlanMirror, WorkKind, WorkNode};
        let dir = tempfile::tempdir().expect("tempdir");
        let db = kgraf_graph::snapshot::graph_db_path(dir.path());
        std::fs::create_dir_all(db.parent().expect("parent")).expect("mkdir");
        let store = kgraf_graph::GraphStore::open(&db, dir.path()).expect("graph");
        let node = |id: &str, kind, parent: Option<&str>| WorkNode {
            id: id.into(),
            plan_id: "run:r1".into(),
            kind,
            parent_id: parent.map(str::to_owned),
            title: id.into(),
            body: "{}".into(),
            created_ms: 1,
        };
        store
            .put_plan_mirror(&PlanMirror {
                plan_id: "run:r1".into(),
                nodes: vec![
                    node("run:r1", WorkKind::Plan, None),
                    node("run:r1/item/a", WorkKind::Item, Some("run:r1")),
                    node("run:r1/item/b", WorkKind::Item, Some("run:r1")),
                ],
                deps: vec![("run:r1/item/b".into(), "run:r1/item/a".into())],
                facts: Vec::new(),
                recorded_ms: 1,
                full: true,
            })
            .expect("mirror");
        let (mut open, mut watermark, mut faults) = (None, None, Vec::new());
        let (_, rows) = read(dir.path(), &mut open, &mut watermark, &mut faults)
            .expect("read")
            .expect("rows");
        let plan: Vec<&ActivityRow> = rows.iter().filter(|r| r.who == "plan").collect();
        assert_eq!(plan.len(), 1, "{rows:?}");
        assert_eq!(plan[0].text, "the plan of run r1 changed: 4 rows");
        assert_eq!(plan[0].target, Target::Work("run:r1".into()));
    }
}
