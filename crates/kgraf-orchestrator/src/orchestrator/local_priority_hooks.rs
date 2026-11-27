//! The loop's side of interactive priority on a shared local server
//! (decision 0100, section 3; the mechanism is `local_priority.rs`, the
//! wrapped providers are `local_priority_provider.rs`).
//!
//! The loop does two things: it keeps the measured overlap slowdown current,
//! which is what turns the mechanism on, and it says at the run's end what the
//! mechanism did or why it was off. Never silent.

use super::*;

/// How often the slowdown is read again from the ledger, by the run's clock.
const REFRESH_MS: i64 = 5_000;

impl RunLoop {
    /// Read the planner route's lone and overlapped call times when due, and
    /// give the ratio to the state machine. Called once per loop turn.
    pub(super) fn local_priority_tick(&mut self) {
        let Some(shared) = self.config.local_priority.clone() else {
            return;
        };
        let now = self.now();
        if now < self.local_priority_next_ms {
            return;
        }
        self.local_priority_next_ms = now + REFRESH_MS;
        let route = self.config.plan_stream_route.clone();
        let ratio = crate::local_priority_ratio::read_slowdown(&self.s.ledger, &route);
        shared.set_slowdown(ratio);
    }

    /// The run's report line for the mechanism: why it was off, or the
    /// slot-time it used against its cap. `None` when the setting is off.
    pub(super) fn local_priority_notice(&self) -> Option<String> {
        let shared = self.config.local_priority.as_ref()?;
        let u = shared.usage();
        let used = u.total_held_slot_ms + u.total_reserved_slot_ms > 0;
        Some(match shared.off_reason() {
            Some(why) if !used => why.to_string(),
            _ => format!(
                "interactive priority on the local server: rounds held {} s, reserved slot {} s \
                 in the run; {} s of {} s used in the last 10 minutes",
                u.total_held_slot_ms / 1000,
                u.total_reserved_slot_ms / 1000,
                (u.held_slot_ms + u.reserved_slot_ms) / 1000,
                u.cap_slot_ms / 1000,
            ),
        })
    }
}
