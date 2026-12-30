//! The in-app errors that reach the diagnostics file.
//!
//! The window shows an error in six places: the line at the top of the stage,
//! the pinned failure cards, the orchestrator box's error lines, the settings
//! dialog's "not saved" line, the scheduler's error summary, and the update
//! failure on the bell. Each is turned into one `kgraf_diag` error record, once
//! per appearance, with the text put through the same scrubbing as every other
//! record (`kgraf_diag::scrub::scrub_text`: paths hashed or made project
//! relative, secrets masked). The text shown in the window is never changed.
//!
//! The feed watches state once per wake (`ShellApp::feed_errors`) instead of
//! hooking each of the roughly seventy places that set an error: a new error
//! line or notice reaches the file without its author knowing this module
//! exists, and a text that stays on screen is not recorded again.
//!
//! The sink is a closure so a test can point it at a writer on a temp folder;
//! the app uses `kgraf_diag::record`, the process writer `main` initializes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use kgraf_diag::DiagEvent;

use crate::app::ShellApp;
use crate::projects::Failure;

/// Glossary codes of the in-app surfaces (`kgraf-diag/src/glossary.rs`).
pub mod codes {
    pub const NOTICE: &str = "KG-0910";
    pub const FAILURE_CARD: &str = "KG-0911";
    pub const SETTINGS_NOT_SAVED: &str = "KG-0912";
    pub const SCHEDULE: &str = "KG-0913";
    pub const UPDATE_FAILED: &str = "KG-0914";
    pub const BOX_ERROR: &str = "KG-0915";
}

/// Where a record goes.
pub type Sink = Arc<dyn Fn(DiagEvent) + Send + Sync>;

/// Remembers what is on screen so each appearance is recorded once.
pub struct ErrorFeed {
    sink: Sink,
    /// The `Instant` of the notice last seen: a notice set again has a new one.
    notice_at: Option<Instant>,
    /// Failure cards already recorded, by project and card key.
    cards: HashSet<(PathBuf, String)>,
    settings: Option<String>,
    schedule: HashMap<PathBuf, String>,
    update: Option<String>,
}

impl Default for ErrorFeed {
    fn default() -> Self {
        Self::with_sink(Arc::new(kgraf_diag::record))
    }
}

impl std::fmt::Debug for ErrorFeed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ErrorFeed").finish_non_exhaustive()
    }
}

/// True once per change of `now`: when it is `Some` and differs from the last
/// value seen. `None` clears the memory, so the same text later records again.
fn rising(seen: &mut Option<String>, now: Option<&str>) -> bool {
    match now {
        Some(text) if seen.as_deref() != Some(text) => {
            *seen = Some(text.to_owned());
            true
        }
        Some(_) => false,
        None => {
            *seen = None;
            false
        }
    }
}

impl ErrorFeed {
    pub fn with_sink(sink: Sink) -> Self {
        Self {
            sink,
            notice_at: None,
            cards: HashSet::new(),
            settings: None,
            schedule: HashMap::new(),
            update: None,
        }
    }

    /// Records one error line. `project` scrubs a path under it to a relative
    /// one; any other path is hashed.
    pub fn record(&self, code: &str, text: &str, project: Option<&Path>) {
        let context = kgraf_diag::scrub::scrub_text(text, project);
        (self.sink)(DiagEvent::error(code, "kgraf-shell", context));
    }

    /// The line at the top of the stage, once per time it is set.
    pub fn notice(&mut self, notice: Option<&(String, Instant)>, project: Option<&Path>) {
        match notice {
            Some((text, at)) if self.notice_at != Some(*at) => {
                self.notice_at = Some(*at);
                self.record(codes::NOTICE, text, project);
            }
            Some(_) => {}
            None => self.notice_at = None,
        }
    }

    /// Failure cards shown for `project`, once per card key. A card that
    /// leaves (acknowledged, fixed) is forgotten, so it records again if the
    /// same failure comes back.
    pub fn failure_cards(&mut self, project: &Path, failures: &[Failure]) {
        let live: HashSet<&str> = failures.iter().map(|f| f.key.as_str()).collect();
        self.cards
            .retain(|(root, key)| root != project || live.contains(key.as_str()));
        for f in failures {
            if self.cards.insert((project.to_owned(), f.key.clone())) {
                self.record(codes::FAILURE_CARD, &f.words, Some(project));
            }
        }
    }

    /// The settings dialog's "not saved" error.
    pub fn settings_error(&mut self, error: Option<&str>) {
        if rising(&mut self.settings, error)
            && let Some(e) = error
        {
            self.record(codes::SETTINGS_NOT_SAVED, e, None);
        }
    }

    /// A project's scheduler error summary.
    pub fn schedule_error(&mut self, project: &Path, error: Option<&str>) {
        let mut seen = self.schedule.remove(project);
        if rising(&mut seen, error)
            && let Some(e) = error
        {
            self.record(codes::SCHEDULE, e, Some(project));
        }
        if let Some(s) = seen {
            self.schedule.insert(project.to_owned(), s);
        }
    }

    /// The update failure on the bell.
    pub fn update_failed(&mut self, message: Option<&str>) {
        if rising(&mut self.update, message)
            && let Some(m) = message
        {
            self.record(codes::UPDATE_FAILED, m, None);
        }
    }
}

impl ShellApp {
    /// Records every in-app error now on screen that the file has not seen.
    /// Runs once per wake, shown or not, from `logic_pass`.
    pub(crate) fn feed_errors(&mut self) {
        let active = self.workspace.active().map(|p| p.root.clone());
        self.chrome
            .errors
            .notice(self.chrome.notice.as_ref(), active.as_deref());
        self.chrome
            .errors
            .settings_error(self.store.last_error.as_deref());
        let update = match self.update_state() {
            Some(crate::update_bg::UpdateState::Failed(m)) => Some(m),
            _ => None,
        };
        self.chrome.errors.update_failed(update.as_deref());
        for proj in self.workspace.projects_mut() {
            let root = proj.root.clone();
            self.chrome.errors.failure_cards(&root, &proj.failures());
            let sched = proj
                .scheduler
                .as_ref()
                .and_then(|s| s.board().snapshot().error().map(str::to_owned));
            self.chrome.errors.schedule_error(&root, sched.as_deref());
            if let Some(i) = proj.interaction.as_mut() {
                for line in i.box_model.take_errors() {
                    self.chrome
                        .errors
                        .record(codes::BOX_ERROR, &line, Some(&root));
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "error_feed_tests.rs"]
mod tests;
