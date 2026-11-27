//! The stage's timeline scrubber (style guide STG-TL-1 to STG-TL-3, STG-TL-6,
//! STG-TL-7): the bar, its knob, and its keys.
//!
//! The scrubber is a placeholder at the live edge: replay (a view of the graph at a
//! past time) is not built, so the view always stays live. A click or a drag
//! anywhere, and End or Right, keep it live. Going back (Left, Home) is refused with
//! a line that says why.

use egui::{Rect, Sense, Ui, pos2, vec2};

use crate::layout::gradient_h;
use crate::theme;

/// Why the view cannot leave the live edge.
pub const NOT_BUILT: &str = "Run history. Going back in time is not built yet (decision \
                             0063 leaves it open), so the view stays live.";

/// What a key on the scrubber asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// One event back.
    Back,
    /// One event forward.
    Forward,
    /// To the start.
    Start,
    /// To live.
    Live,
}

/// The step a key stands for (STG-TL-6), if any.
pub fn step_for(key: egui::Key) -> Option<Step> {
    match key {
        egui::Key::ArrowLeft => Some(Step::Back),
        egui::Key::ArrowRight => Some(Step::Forward),
        egui::Key::Home => Some(Step::Start),
        egui::Key::End => Some(Step::Live),
        _ => None,
    }
}

/// The line to say for `step` while no history exists: the view is live, so moving
/// back or to the start is refused, and moving forward or to live needs no words.
pub fn refusal(step: Step) -> Option<&'static str> {
    match step {
        Step::Back | Step::Start => Some(NOT_BUILT),
        Step::Forward | Step::Live => None,
    }
}

/// What the scrubber saw this frame.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Outcome {
    /// A line to say (a refused step back), once.
    pub refused: Option<&'static str>,
    /// The scrubber holds keyboard focus.
    pub focused: bool,
}

/// The widget id of the scrubber.
pub fn id() -> egui::Id {
    egui::Id::new("stage_scrubber")
}

/// Draws the scrubber in the top of `bar` (moved down `drop` points while the chrome
/// is hidden, STG-HIDE-4) and handles its pointer and keys. `shown` is the chrome's
/// fade progress: the knob scales with it (it is at scale 0 when hidden).
pub fn show(ui: &mut Ui, bar: Rect, drop: f32, shown: f32) -> Outcome {
    let track = Rect::from_min_max(
        pos2(bar.left(), bar.top() + 7.0 + drop),
        pos2(bar.right(), bar.top() + 10.0 + drop),
    );
    let hit = track.expand2(vec2(0.0, 6.0));
    let resp = ui.interact(hit, id(), Sense::click_and_drag());
    let hot = resp.hovered() || resp.dragged() || resp.has_focus();
    // STG-TL-1: 3 px at rest, 5 px on hover, drag or focus.
    let track = if hot {
        track.expand2(vec2(0.0, 1.0))
    } else {
        track
    };
    let sem = theme::stage_semantic_live(ui.ctx());
    let progress = crate::vision_cues::progress_gradient(&sem);
    let stop = track.left() + track.width() * progress.stop;
    ui.painter().rect_filled(
        Rect::from_min_max(track.min, pos2(stop, track.bottom())),
        egui::CornerRadius {
            nw: 2,
            sw: 2,
            ne: 0,
            se: 0,
        },
        progress.from,
    );
    gradient_h(
        ui.painter(),
        Rect::from_min_max(pos2(stop, track.top()), track.max),
        progress.from,
        progress.to,
    );
    // STG-TL-3: the knob is at scale 0 at rest and 1 on hover, drag or focus.
    if hot {
        ui.painter().circle_filled(
            pos2(track.right(), track.center().y),
            6.5 * shown.clamp(0.0, 1.0),
            progress.from,
        );
    }
    // STG-TL-6: a slider with its value attributes. The range is the run's whole
    // history, and the view is at its live end.
    resp.widget_info(|| egui::WidgetInfo::slider(true, 1.0, "Run history, live"));

    let mut out = Outcome {
        refused: None,
        focused: resp.has_focus(),
    };
    if resp.has_focus() {
        for key in [
            egui::Key::ArrowLeft,
            egui::Key::ArrowRight,
            egui::Key::Home,
            egui::Key::End,
        ] {
            if ui.input(|i| i.key_pressed(key))
                && let Some(line) = step_for(key).and_then(refusal)
            {
                out.refused = Some(line);
            }
        }
    }
    resp.on_hover_text(NOT_BUILT);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    #[test]
    fn keys_map_to_steps_and_only_going_back_is_refused() {
        assert_eq!(step_for(egui::Key::ArrowLeft), Some(Step::Back));
        assert_eq!(step_for(egui::Key::ArrowRight), Some(Step::Forward));
        assert_eq!(step_for(egui::Key::Home), Some(Step::Start));
        assert_eq!(step_for(egui::Key::End), Some(Step::Live));
        assert_eq!(step_for(egui::Key::A), None);
        assert!(refusal(Step::Back).is_some() && refusal(Step::Start).is_some());
        assert!(refusal(Step::Forward).is_none() && refusal(Step::Live).is_none());
    }

    /// Runs `show` in a harness, with the scrubber focused when `focus`, and returns
    /// every refusal said over the frames after the keys.
    fn run(keys: &[egui::Key], focus: bool) -> Vec<&'static str> {
        let said = std::cell::RefCell::new(Vec::new());
        let mut harness = Harness::new_ui(|ui| {
            theme::ensure(ui.ctx());
            let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 48.0));
            let out = show(ui, bar, 0.0, 1.0);
            said.borrow_mut().extend(out.refused);
        });
        harness.run();
        if focus {
            harness.ctx.memory_mut(|m| m.request_focus(id()));
            harness.run();
        }
        said.borrow_mut().clear();
        for key in keys {
            harness.key_press(*key);
            harness.run();
        }
        drop(harness);
        said.into_inner()
    }

    /// STG-TL-6: with focus, Left and Home are refused with the reason; Right and End
    /// keep the view live; with no focus a key does nothing.
    #[test]
    fn the_timeline_keys_act_only_with_focus() {
        use egui::Key::*;
        assert_eq!(run(&[ArrowLeft], true), vec![NOT_BUILT]);
        assert_eq!(run(&[Home], true), vec![NOT_BUILT]);
        assert!(run(&[ArrowRight, End], true).is_empty());
        assert!(run(&[ArrowLeft, Home], false).is_empty());
    }

    /// STG-TL-6: the timeline has role slider with value attributes.
    #[test]
    fn the_timeline_is_a_slider_with_a_value() {
        let harness = Harness::new_ui(|ui| {
            theme::ensure(ui.ctx());
            let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 48.0));
            show(ui, bar, 0.0, 1.0);
        });
        let node = harness.get_by_role(egui::accesskit::Role::Slider);
        assert_eq!(node.accesskit_node().numeric_value(), Some(1.0));
    }
}
