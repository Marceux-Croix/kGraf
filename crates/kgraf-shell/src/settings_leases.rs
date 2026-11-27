//! The lease measurements as read-only rows of the Settings Runs tab.
//!
//! Decision 0022 makes serialization a measured cost that must be visible. Settings
//! is configuration and diagnostics only (decision 0017), so these are figures about
//! how past runs shared files, not a place to act on work.

use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::Ui;

use crate::lease_stats::{LeaseStats, ProjectLeases, describe};
use crate::settings_rows;
use crate::theme::Palette;

/// What the section says for each project, one line each: the project's folder
/// name, then its figures or why it has none.
pub fn lines(found: &[ProjectLeases]) -> Vec<String> {
    found
        .iter()
        .map(|p| match &p.result {
            Ok(m) => format!("{}: {}", name(&p.root), describe(m)),
            Err(why) => format!("{}: not read ({why})", name(&p.root)),
        })
        .collect()
}

fn name(root: &Path) -> String {
    root.file_name().map_or_else(
        || root.display().to_string(),
        |n| n.to_string_lossy().into(),
    )
}

/// Polls the background read and draws the section.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    stats: &mut LeaseStats,
    roots: impl FnOnce() -> Vec<PathBuf>,
) {
    stats.poll(Instant::now(), roots);
    settings_rows::heading(ui, p, "Lease measurements");
    settings_rows::helper(
        ui,
        p,
        "Over every file grant in each open project's index: the paths agents held one \
         after another, and the share of those waits whose declared line ranges did not \
         overlap.",
    );
    let rows = lines(stats.latest());
    if rows.is_empty() {
        settings_rows::helper(
            ui,
            p,
            if stats.is_running() {
                "Reading."
            } else {
                "No project open."
            },
        );
    }
    for row in rows {
        settings_rows::helper(ui, p, &row);
    }
    if stats.is_running() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_graph::LeaseMeasurements;

    #[test]
    fn each_project_gets_a_line_naming_its_folder() {
        let found = vec![
            ProjectLeases {
                root: PathBuf::from("/work/alpha"),
                result: Ok(LeaseMeasurements {
                    serialized_paths: 3,
                    known_handoffs: 4,
                    needless_wait_fraction: Some(0.25),
                }),
            },
            ProjectLeases {
                root: PathBuf::from("/work/beta"),
                result: Err("no index at x".into()),
            },
        ];
        let got = lines(&found);
        assert_eq!(got.len(), 2);
        assert!(got[0].starts_with("alpha: 3 path(s)"), "{}", got[0]);
        assert!(got[0].contains("25% of 4 handoff(s)"), "{}", got[0]);
        assert_eq!(got[1], "beta: not read (no index at x)");
    }
}
