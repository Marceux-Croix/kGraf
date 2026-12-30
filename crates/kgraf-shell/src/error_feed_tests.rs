//! Tests for `error_feed`: each in-app surface records once per appearance,
//! with a collecting sink and a temp folder (never the real app data folder).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use kgraf_diag::DiagEvent;

use super::{ErrorFeed, codes};
use crate::adapter::{AdapterFacts, RenderPath};
use crate::app::{AppParts, MeasureOptions, RenderStatus, SettingsStore, ShellApp};
use crate::metrics::FrameClock;
use crate::orchestrator_box::{BoxModel, Line};
use crate::projects::{Failure, Workspace};
use crate::settings::Settings;
use crate::surface::DropCounters;

type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn feed() -> (ErrorFeed, Seen) {
    let seen: Seen = Arc::default();
    let sink = seen.clone();
    let feed = ErrorFeed::with_sink(Arc::new(move |e| {
        if let DiagEvent::Error {
            code,
            component,
            context,
        } = e
        {
            assert_eq!(component, "kgraf-shell");
            sink.lock().unwrap().push((code, context));
        }
    }));
    (feed, seen)
}

fn codes_seen(seen: &Seen) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .map(|(c, _)| c.clone())
        .collect()
}

fn failure(key: &str, words: &str) -> Failure {
    Failure {
        key: key.into(),
        words: words.into(),
        dismissable: true,
    }
}

#[test]
fn a_notice_is_recorded_once_while_it_stays_and_again_when_set_again() {
    let (mut feed, seen) = feed();
    let first = ("close refused".to_owned(), Instant::now());
    feed.notice(Some(&first), None);
    feed.notice(Some(&first), None);
    assert_eq!(codes_seen(&seen), [codes::NOTICE]);
    // The same words set again are a new appearance (a new Instant).
    let again = (first.0.clone(), first.1 + std::time::Duration::from_secs(1));
    feed.notice(Some(&again), None);
    assert_eq!(codes_seen(&seen), [codes::NOTICE, codes::NOTICE]);
}

#[test]
fn a_failure_card_is_recorded_once_and_again_after_it_leaves_and_returns() {
    let (mut feed, seen) = feed();
    let root = Path::new("/work/proj");
    let cards = [failure("run:1", "run 1 failed")];
    feed.failure_cards(root, &cards);
    feed.failure_cards(root, &cards);
    assert_eq!(codes_seen(&seen), [codes::FAILURE_CARD]);
    feed.failure_cards(root, &[]);
    feed.failure_cards(root, &cards);
    assert_eq!(codes_seen(&seen).len(), 2, "back after it left");
    // Another project's card with the same key is its own card.
    feed.failure_cards(Path::new("/work/other"), &cards);
    assert_eq!(codes_seen(&seen).len(), 3);
}

#[test]
fn settings_schedule_and_update_errors_record_on_the_rising_edge_only() {
    let (mut feed, seen) = feed();
    feed.settings_error(Some("disk full"));
    feed.settings_error(Some("disk full"));
    feed.settings_error(None);
    feed.settings_error(Some("disk full"));
    feed.schedule_error(Path::new("/p"), Some("claims unreadable"));
    feed.schedule_error(Path::new("/p"), Some("claims unreadable"));
    feed.update_failed(Some("offline"));
    feed.update_failed(Some("offline"));
    assert_eq!(
        codes_seen(&seen),
        [
            codes::SETTINGS_NOT_SAVED,
            codes::SETTINGS_NOT_SAVED,
            codes::SCHEDULE,
            codes::UPDATE_FAILED
        ]
    );
}

#[test]
fn a_text_under_the_project_is_recorded_relative_and_never_with_the_root() {
    let (feed, seen) = feed();
    let root = PathBuf::from("/work/proj");
    feed.record(
        codes::NOTICE,
        "cannot read /work/proj/src/lib.rs",
        Some(&root),
    );
    let text = seen.lock().unwrap()[0].1.clone();
    assert!(!text.contains("/work/proj"), "{text}");
    assert!(text.contains("src/lib.rs"), "{text}");
}

#[test]
fn only_error_lines_leave_the_box_and_each_leaves_once() {
    let mut model = BoxModel::default();
    model.say(Line::Notice("fine".into()));
    model.say(Line::Error("run did not start".into()));
    model.say(Line::Orchestrator("hello".into()));
    assert_eq!(model.take_errors(), ["run did not start"]);
    assert!(model.take_errors().is_empty());
}

fn headless_app(dir: &Path) -> ShellApp {
    let settings = Settings::default();
    ShellApp::new(AppParts {
        store: SettingsStore::new(dir.join("settings.json"), settings.clone()),
        settings,
        render: RenderStatus {
            facts: AdapterFacts {
                name: "test".into(),
                driver: String::new(),
                driver_info: String::new(),
                backend: "test".into(),
                device_kind: crate::adapter::DeviceKind::Cpu,
                surface_compatible: true,
            },
            path: RenderPath::Hardware,
        },
        tray: None,
        clock: FrameClock::new(Instant::now()),
        drops: Arc::new(DropCounters::default()),
        measure: MeasureOptions::default(),
        workspace: Workspace::default(),
        opener: None,
        screenshot: None,
        machine_gate: kgraf_orchestrator::MachineGate::new(kgraf_core::ParallelismLimits::derive(
            1, 1, 1,
        )),
        capacity: None,
        update: None,
        permissions: None,
    })
}

#[test]
fn the_app_feeds_the_notice_and_the_settings_error_it_shows() {
    let dir = tempfile::tempdir().expect("dir");
    let mut app = headless_app(dir.path());
    let (feed, seen) = feed();
    app.chrome.errors = feed;
    app.feed_errors();
    assert!(
        codes_seen(&seen).is_empty(),
        "nothing on screen, nothing recorded"
    );
    app.chrome.notice = Some(("new project not started: no folder".into(), Instant::now()));
    app.store.last_error = Some("settings file is read-only".into());
    app.feed_errors();
    app.feed_errors();
    assert_eq!(
        codes_seen(&seen),
        [codes::NOTICE, codes::SETTINGS_NOT_SAVED],
        "each once, though two passes ran"
    );
}
