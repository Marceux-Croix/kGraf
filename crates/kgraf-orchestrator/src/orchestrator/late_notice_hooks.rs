//! The run loop's side of [`crate::late_notices::LateNotices`]: each posted
//! sentence is said as a session notice (trace, report, and the notice sink
//! when one is set) on the loop's next turn, and what is still open is said
//! when the run ends.

use super::RunLoop;

impl RunLoop {
    /// Say the late notices that arrived since the last turn.
    pub(super) fn drain_late_notices(&mut self) {
        let Some(late) = self.late_notices.clone() else {
            return;
        };
        for sentence in late.take_arrived() {
            self.session_notice("", "", sentence);
        }
    }

    /// The run ends: say what arrived and, for each notice still expected,
    /// the sentence its owner gave for an unfinished check.
    pub(super) fn close_late_notices(&mut self) {
        let Some(late) = self.late_notices.take() else {
            return;
        };
        for sentence in late.close() {
            self.session_notice("", "", sentence);
        }
    }
}
