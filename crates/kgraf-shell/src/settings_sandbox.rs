//! Settings > Permissions > Sandbox: how strongly this machine's sandbox
//! confines a worker, as the backend reports it.
//!
//! Nothing here decides a strength. [`SandboxView::from_report`] turns what
//! [`kgraf_sandbox::platform_isolation`] returns into the lines to draw, and
//! [`draw`] paints those lines. A backend that cannot report a strength gives
//! the "unavailable" view with the reason; no path ends in a healthy look
//! unless the backend says every area is confined and names no gap.
//!
//! Style: one status-list row (CMP-SET-7): an 8 px dot, the name in 500 14/20,
//! the state in 500 12/18, the detail in 12/18 `--text-2`. The dot and the
//! state are the neutral color when every area is confined and `--danger` otherwise, both from
//! the color vision mode's palette.
//! This is configuration information, not work state (decision 0017).

use egui::{RichText, Ui, vec2};
use kgraf_sandbox::{Backend, IsolationStrength, ReadConfinement, SandboxError};

use crate::settings_rows;
use crate::theme::{self, Palette};

/// The warning shown for a Windows backend. DNS lookups leave the machine
/// there, so a command that must stay offline can still send data out in a
/// name query.
pub(crate) const WINDOWS_DNS_WARNING: &str = "DNS lookups are not confined on Windows: the \
    sandbox does not stop a worker's name lookups, so a command can send data out in the name \
    of a DNS query.";

/// The overall state of the sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Every area the backend reports is confined and it names no gap.
    Confined,
    /// At least one area is not confined, or the backend names a gap.
    Partial,
    /// The backend could not report a strength.
    Unavailable,
}

impl State {
    fn text(self) -> &'static str {
        match self {
            State::Confined => "Confined",
            State::Partial => "Partial",
            State::Unavailable => "Unavailable",
        }
    }
}

/// What to draw for the sandbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SandboxView {
    pub state: State,
    /// The backend's name, or "No sandbox backend".
    pub name: String,
    /// One line per area, each saying confined or not.
    pub areas: Vec<String>,
    /// What the backend says it does not stop; or why it cannot report.
    pub detail: String,
    /// A warning drawn in the danger color, if any.
    pub warning: Option<&'static str>,
}

fn backend_name(b: Backend) -> &'static str {
    match b {
        Backend::MacosSeatbelt => "macOS Seatbelt",
        Backend::LinuxLandlock => "Linux Landlock",
        Backend::WindowsRestrictedToken => "Windows restricted token",
        Backend::WindowsSandboxUser => "Windows sandbox user",
    }
}

fn area(on: bool, name: &str) -> String {
    if on {
        format!("{name}: confined")
    } else {
        format!("{name}: not confined")
    }
}

impl SandboxView {
    /// The view of a backend's reported strength.
    pub fn from_strength(s: &IsolationStrength) -> Self {
        let reads = match s.reads {
            ReadConfinement::AllowList => "Reads: only system and workspace paths".to_owned(),
            ReadConfinement::CredentialDenyList => {
                "Reads: confined only by a deny list of credential stores; other files stay \
                 readable"
                    .to_owned()
            }
            ReadConfinement::Unconfined => "Reads: not confined".to_owned(),
        };
        let areas = vec![
            area(s.writes_confined, "Writes outside the workspace"),
            reads,
            area(s.unix_sockets_confined, "Unix sockets"),
            area(s.network_deniable, "Network"),
            area(s.gitlink_protected, "Git link"),
        ];
        let all = s.writes_confined
            && s.reads == ReadConfinement::AllowList
            && s.unix_sockets_confined
            && s.network_deniable
            && s.gitlink_protected;
        let state = if all && s.gaps.trim().is_empty() {
            State::Confined
        } else {
            State::Partial
        };
        let windows = matches!(
            s.backend,
            Backend::WindowsRestrictedToken | Backend::WindowsSandboxUser
        );
        Self {
            state,
            name: backend_name(s.backend).to_owned(),
            areas,
            detail: if s.gaps.trim().is_empty() {
                String::new()
            } else {
                format!("Not stopped: {}", s.gaps)
            },
            warning: windows.then_some(WINDOWS_DNS_WARNING),
        }
    }

    /// The view of what the backend returned. A refusal is shown with its
    /// reason and never as a confined sandbox.
    pub fn from_report(report: &Result<IsolationStrength, SandboxError>) -> Self {
        match report {
            Ok(s) => Self::from_strength(s),
            Err(e) => Self {
                state: State::Unavailable,
                name: "No sandbox backend".to_owned(),
                areas: Vec::new(),
                detail: format!("This machine's sandbox did not report a strength: {e}"),
                warning: None,
            },
        }
    }

    /// The view for this machine, read from the backend now.
    pub fn current() -> Self {
        Self::from_report(&kgraf_sandbox::platform_isolation())
    }

    /// Every string the view draws, in order.
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        let mut t = vec![self.name.clone(), self.state.text().to_owned()];
        t.extend(self.areas.iter().cloned());
        t.push(self.detail.clone());
        t.extend(self.warning.map(str::to_owned));
        t
    }
}

/// The dot and state word color: neutral when confined, danger otherwise.
pub(crate) fn state_color(p: &Palette, state: State) -> egui::Color32 {
    if state == State::Confined {
        p.indicator(crate::theme::Indicator::Neutral)
    } else {
        p.danger
    }
}

/// Draw the sandbox section.
pub(crate) fn draw(ui: &mut Ui, p: &Palette, view: &SandboxView) {
    settings_rows::heading(ui, p, "Sandbox");
    settings_rows::description(
        ui,
        p,
        "How strongly this machine's sandbox confines a worker, as the sandbox reports it.",
    );
    ui.add_space(6.0);
    // Neutral for a confined sandbox, danger otherwise: both from the vision mode's palette,
    // and the state word beside the dot carries the meaning too (COL-9).
    let color = state_color(p, view.state);
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, color);
        settings_rows::label(ui, p, &view.name);
        ui.label(
            RichText::new(view.state.text())
                .font(theme::medium(12.0))
                .color(color),
        );
    });
    for line in &view.areas {
        settings_rows::indented(ui, |ui| settings_rows::helper(ui, p, line));
    }
    if !view.detail.is_empty() {
        settings_rows::indented(ui, |ui| settings_rows::helper(ui, p, &view.detail));
    }
    if let Some(w) = view.warning {
        ui.add_space(6.0);
        settings_rows::error(ui, p, w);
    }
}

#[cfg(test)]
#[path = "settings_sandbox_tests.rs"]
mod tests;
