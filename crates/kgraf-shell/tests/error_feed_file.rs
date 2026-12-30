//! An in-app error reaches a real diagnostics file in a temp folder, scrubbed.
//! Its own test binary: it sets `KGRAF_DIAG_PATH` so the install key for path
//! hashing is created next to the temp file, never in the real app data
//! folder.

use std::sync::Arc;
use std::time::Instant;

use kgraf_diag::{DiagEvent, DiagWriter};
use kgraf_shell::error_feed::{ErrorFeed, codes};
use kgraf_shell::orchestrator_box::{BoxModel, Line};

#[test]
fn shell_errors_reach_the_file_with_paths_hashed_and_secrets_masked() {
    let dir = tempfile::tempdir().expect("dir");
    let file = dir.path().join("diagnostics.jsonl");
    // SAFETY: this binary has one test, so nothing else reads the environment
    // while it is set.
    unsafe {
        std::env::set_var(kgraf_diag::PATH_ENV, &file);
        std::env::remove_var(kgraf_diag::DISABLE_ENV);
    }
    let writer = Arc::new(DiagWriter::start(
        file.clone(),
        kgraf_diag::DEFAULT_CAP_BYTES,
    ));
    let sink = writer.clone();
    let mut feed = ErrorFeed::with_sink(Arc::new(move |e| sink.record(e)));

    let project = dir.path().join("proj");
    let inside = project.join("src").join("lib.rs");
    // A notice naming a path outside the project and a credentialed URL.
    let notice = (
        "settings not saved: /srv/zelda/kgraf/settings.json via \
         https://user:hunter2secret@example.com/x"
            .to_owned(),
        Instant::now(),
    );
    feed.notice(Some(&notice), Some(&project));
    // An orchestrator box error line naming a file inside the project.
    let mut model = BoxModel::default();
    model.say(Line::Error(format!("could not read {}", inside.display())));
    for line in model.take_errors() {
        feed.record(codes::BOX_ERROR, &line, Some(&project));
    }
    writer.flush_for_test();

    let records = kgraf_diag::store::read_all(&file).expect("the file reads back");
    let errors: Vec<(String, String, String)> = records
        .into_iter()
        .filter_map(|r| match r.event {
            DiagEvent::Error {
                code,
                component,
                context,
            } => Some((code, component, context)),
            _ => None,
        })
        .collect();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert_eq!(errors[0].0, codes::NOTICE);
    assert_eq!(errors[1].0, codes::BOX_ERROR);
    assert!(errors.iter().all(|e| e.1 == "kgraf-shell"));

    let first = &errors[0].2;
    assert!(!first.contains("zelda"), "account name leaked: {first}");
    assert!(!first.contains("hunter2secret"), "secret leaked: {first}");
    assert!(
        first.contains("h:"),
        "outside path should be hashed: {first}"
    );

    let second = &errors[1].2;
    assert!(
        !second.contains(project.to_str().expect("utf8 path")),
        "project root leaked: {second}"
    );
    assert!(second.contains("lib.rs"), "{second}");

    // Both codes are glossary entries of the shell.
    for (code, ..) in &errors {
        assert!(
            kgraf_diag::GLOSSARY
                .iter()
                .any(|e| e.code == code && e.crate_name == "kgraf-shell"),
            "{code} is not a kgraf-shell glossary code"
        );
    }
    // Hashing created its key in the temp folder, not in the app data folder.
    assert!(dir.path().join("diagnostics.key").exists());
}
