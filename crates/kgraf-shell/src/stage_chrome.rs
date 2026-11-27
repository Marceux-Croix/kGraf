//! The stage chrome's auto-hide (style guide STG-HIDE-1 to STG-HIDE-5): when the
//! controls, the bottom gradient, the timeline and the minimap show or hide, and how
//! far along the 100 ms fade they are.
//!
//! A small state machine over plain inputs, no egui: the stage reads the pointer and
//! the focus, builds an [`Inputs`], and draws with [`StageChrome::shown`].
//!
//! ```text
//!   Shown  --idle 2.6 s, nothing holds it-->  Hidden
//!   Shown  --pointer left the stage, 0.4 s--> Hidden
//!   Shown  --blocked at the deadline-------->  Shown (checked again after 1.2 s)
//!   Hidden --pointer or focus moves in stage-> Shown
//!   any    --view behind live-------------->   Shown (and stays)
//! ```

/// Idle time before the chrome hides.
pub const IDLE_HIDE_S: f64 = 2.6;
/// Re-check delay while the pointer is over the control bar (or a drag or a focus
/// holds the chrome).
pub const RECHECK_S: f64 = 1.2;
/// Delay after the pointer leaves the stage.
pub const LEAVE_HIDE_S: f64 = 0.4;
/// The fade of the controls and the bottom gradient.
pub const FADE_S: f64 = 0.1;
/// How far the timeline drops when hidden, in points.
pub const TIMELINE_DROP: f32 = 40.0;
/// The minimap's distance from the stage bottom when hidden, in points.
pub const MINIMAP_HIDDEN_BOTTOM: f32 = 14.0;

/// What the stage saw this frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Inputs {
    /// Time in seconds, from any steady clock.
    pub now: f64,
    /// The pointer is inside the stage.
    pub pointer_in_stage: bool,
    /// The pointer moved, pressed or scrolled this frame.
    pub pointer_activity: bool,
    /// Focus is on a stage control.
    pub focus_on_control: bool,
    /// A drag is in progress.
    pub dragging: bool,
    /// The pointer is over the control bar.
    pub pointer_over_bar: bool,
    /// The view is at the live edge (no replay is built, so always true today).
    pub at_live_edge: bool,
}

/// Auto-hide state and fade progress.
#[derive(Debug, Clone, PartialEq)]
pub struct StageChrome {
    visible: bool,
    /// When to look at hiding next.
    deadline: Option<f64>,
    was_in_stage: bool,
    was_focused: bool,
    /// Fade progress: 1 fully shown, 0 hidden.
    shown: f32,
    last_now: Option<f64>,
}

impl Default for StageChrome {
    fn default() -> Self {
        Self {
            visible: true,
            deadline: None,
            was_in_stage: false,
            was_focused: false,
            shown: 1.0,
            last_now: None,
        }
    }
}

impl StageChrome {
    /// Whether the chrome is set to show (the fade may still be running).
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Fade progress, 1 fully shown, 0 hidden. Draw with this.
    pub fn shown(&self) -> f32 {
        self.shown
    }

    /// Advances one frame. Returns when the next look is needed (seconds from
    /// `inputs.now`), if a timer or a fade is running, so the caller can ask for a
    /// repaint then and the idle window costs no frames.
    pub fn update(&mut self, inputs: Inputs, reduce_motion: bool) -> Option<f64> {
        let now = inputs.now;
        let dt = self.last_now.map_or(0.0, |t| (now - t).max(0.0));
        self.last_now = Some(now);

        // STG-HIDE-1: pointer or focus moving inside the stage shows the chrome.
        let focus_moved_in = inputs.focus_on_control && !self.was_focused;
        let activity = (inputs.pointer_in_stage && inputs.pointer_activity) || focus_moved_in;
        let left = self.was_in_stage && !inputs.pointer_in_stage;
        self.was_in_stage = inputs.pointer_in_stage;
        self.was_focused = inputs.focus_on_control;

        if !inputs.at_live_edge {
            // STG-HIDE-5.
            self.visible = true;
            self.deadline = None;
        } else if activity {
            self.visible = true;
            self.deadline = Some(now + IDLE_HIDE_S);
        } else if left {
            // STG-HIDE-3.
            self.deadline = Some(now + LEAVE_HIDE_S);
        } else if self.visible && self.deadline.is_none() {
            // Shown with no timer (the first frame, a drag that ended): start one.
            self.deadline = Some(now + IDLE_HIDE_S);
        }

        if let Some(at) = self.deadline
            && now >= at
            && inputs.at_live_edge
        {
            // STG-HIDE-2: only when nothing holds it.
            let held = inputs.dragging || inputs.focus_on_control || inputs.pointer_over_bar;
            if held {
                self.deadline = Some(now + RECHECK_S);
            } else {
                self.visible = false;
                self.deadline = None;
            }
        }

        // STG-HIDE-4: a 100 ms fade; MOT-2 makes it instant.
        let target = if self.visible { 1.0 } else { 0.0 };
        if reduce_motion || FADE_S <= 0.0 {
            self.shown = target;
        } else {
            let step = (dt / FADE_S) as f32;
            self.shown = if target > self.shown {
                (self.shown + step).min(target)
            } else {
                (self.shown - step).max(target)
            };
        }

        let fading = (self.shown - target).abs() > f32::EPSILON;
        let timer = self.deadline.map(|at| (at - now).max(0.0));
        match (fading, timer) {
            (true, _) => Some(0.0),
            (false, t) => t,
        }
    }
}

/// The timeline's downward offset for fade progress `shown` (STG-HIDE-4).
pub fn timeline_offset(shown: f32) -> f32 {
    TIMELINE_DROP * (1.0 - shown.clamp(0.0, 1.0))
}

/// The minimap's distance from the stage bottom for fade progress `shown`: `shown_bottom`
/// when shown, 14 points when hidden (STG-HIDE-4).
pub fn minimap_bottom(shown: f32, shown_bottom: f32) -> f32 {
    let s = shown.clamp(0.0, 1.0);
    MINIMAP_HIDDEN_BOTTOM + (shown_bottom - MINIMAP_HIDDEN_BOTTOM) * s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(now: f64) -> Inputs {
        Inputs {
            now,
            pointer_in_stage: true,
            at_live_edge: true,
            ..Inputs::default()
        }
    }

    fn moving(now: f64) -> Inputs {
        Inputs {
            pointer_activity: true,
            ..at(now)
        }
    }

    /// Runs frames from `from` to `to` at 20 Hz with `inputs`, returning the chrome.
    fn run(c: &mut StageChrome, from: f64, to: f64, inputs: Inputs) {
        let mut t = from;
        while t <= to + 1e-9 {
            c.update(Inputs { now: t, ..inputs }, false);
            t += 0.05;
        }
    }

    #[test]
    fn hides_after_2_6_s_idle_and_not_before() {
        let mut c = StageChrome::default();
        c.update(moving(0.0), false);
        run(&mut c, 0.05, 2.5, at(0.0));
        assert!(c.is_visible(), "still shown at 2.5 s");
        run(&mut c, 2.55, 2.7, at(0.0));
        assert!(!c.is_visible(), "hidden by 2.7 s");
    }

    #[test]
    fn pointer_movement_or_a_focus_move_shows_it_again() {
        let mut c = StageChrome::default();
        c.update(moving(0.0), false);
        run(&mut c, 0.05, 3.0, at(0.0));
        assert!(!c.is_visible());
        c.update(moving(3.1), false);
        assert!(c.is_visible());
        run(&mut c, 3.15, 6.0, at(0.0));
        assert!(!c.is_visible());
        let focused = Inputs {
            focus_on_control: true,
            ..at(6.1)
        };
        c.update(focused, false);
        assert!(c.is_visible(), "focus moving onto a control shows it");
    }

    #[test]
    fn the_control_bar_a_drag_and_focus_hold_it_and_it_is_checked_again_after_1_2_s() {
        for held in [
            Inputs {
                pointer_over_bar: true,
                ..at(0.0)
            },
            Inputs {
                dragging: true,
                ..at(0.0)
            },
        ] {
            let mut c = StageChrome::default();
            c.update(moving(0.0), false);
            run(&mut c, 0.05, 10.0, held);
            assert!(c.is_visible(), "held: {held:?}");
            // Released: it hides within the 1.2 s re-check.
            run(&mut c, 10.05, 11.3, at(0.0));
            assert!(!c.is_visible(), "released: {held:?}");
        }
        // Focus on a control holds it for as long as the focus stays.
        let mut c = StageChrome::default();
        let focused = Inputs {
            focus_on_control: true,
            ..at(0.0)
        };
        c.update(focused, false);
        run(&mut c, 0.05, 10.0, focused);
        assert!(c.is_visible());
    }

    #[test]
    fn leaving_the_stage_hides_after_0_4_s() {
        let mut c = StageChrome::default();
        c.update(moving(0.0), false);
        let out = Inputs {
            pointer_in_stage: false,
            ..at(0.5)
        };
        c.update(out, false);
        assert!(c.is_visible());
        run(&mut c, 0.55, 0.85, Inputs { ..out });
        assert!(c.is_visible(), "0.35 s after leaving");
        run(&mut c, 0.9, 1.0, out);
        assert!(!c.is_visible(), "0.45 s after leaving");
    }

    #[test]
    fn behind_live_the_chrome_stays_even_after_leaving_and_idling() {
        let mut c = StageChrome::default();
        let behind = |now: f64| Inputs {
            at_live_edge: false,
            pointer_in_stage: false,
            ..at(now)
        };
        run(&mut c, 0.0, 30.0, behind(0.0));
        assert!(c.is_visible());
    }

    #[test]
    fn the_fade_takes_100_ms_and_reduced_motion_takes_none() {
        let mut c = StageChrome::default();
        c.update(moving(0.0), false);
        c.update(at(2.58), false);
        assert_eq!(c.shown(), 1.0, "not yet idle long enough");
        c.update(at(2.61), false);
        assert!(!c.is_visible());
        assert!((c.shown() - 0.7).abs() < 0.01, "30 ms into the fade");
        c.update(at(2.66), false);
        assert!((c.shown() - 0.2).abs() < 0.01, "80 ms into the fade");
        c.update(at(2.7), false);
        assert_eq!(c.shown(), 0.0);
        // Show: half a fade after 50 ms, full after 100 ms.
        c.update(moving(2.7), false);
        assert_eq!(c.shown(), 0.0, "the fade starts from where it was");
        c.update(at(2.75), false);
        assert!((c.shown() - 0.5).abs() < 0.01, "{}", c.shown());
        c.update(at(2.8), false);
        assert_eq!(c.shown(), 1.0);

        let mut r = StageChrome::default();
        r.update(moving(0.0), true);
        for i in 1..=60 {
            r.update(at(f64::from(i) * 0.05), true);
        }
        assert!(!r.is_visible());
        assert_eq!(r.shown(), 0.0, "no fade under reduced motion");
    }

    #[test]
    fn hidden_geometry_matches_the_rule() {
        assert_eq!(timeline_offset(1.0), 0.0);
        assert_eq!(timeline_offset(0.0), 40.0);
        assert_eq!(minimap_bottom(1.0, 66.0), 66.0);
        assert_eq!(minimap_bottom(0.0, 66.0), 14.0);
    }

    #[test]
    fn a_timer_asks_for_a_repaint_and_an_idle_hidden_chrome_asks_for_none() {
        let mut c = StageChrome::default();
        let wait = c.update(moving(0.0), false).expect("a timer runs");
        assert!((wait - IDLE_HIDE_S).abs() < 1e-9);
        run(&mut c, 0.05, 3.0, at(0.0));
        assert_eq!(c.update(at(3.1), false), None, "settled and hidden");
    }
}
