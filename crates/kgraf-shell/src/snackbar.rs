//! The snackbar (style guide CMP-SNK-1 to CMP-SNK-4): one short message at the bottom
//! left that states what just happened and may offer one action, usually Undo.
//!
//! One at a time: a new message replaces the old one at once. It stays 5 s, pauses
//! while the pointer is over it, and closes 2 s after the pointer leaves. It is a
//! polite live region, so a screen reader announces it without interrupting.
//!
//! ```text
//!   Hidden --show--> Open(5 s) --pointer over--> Held --pointer leaves--> Open(2 s)
//!   Open --deadline--> Hidden        Open/Held --show--> Open(5 s), new message
//!   Open/Held --action clicked--> Hidden (the action is handed to the caller)
//! ```

use egui::{Align2, Color32, Rect, Sense, pos2, vec2};

use crate::theme::{self, Palette};

/// How long a message stays.
pub const STAY_S: f64 = 5.0;
/// How long it stays after the pointer leaves.
pub const LINGER_S: f64 = 2.0;

/// What an action does when clicked: owned data the caller turns into the undo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Undo {
    /// Bring back an acknowledged failure card of the project at `root`.
    Dismissal {
        root: std::path::PathBuf,
        key: String,
    },
}

/// The one action a snackbar may carry (CMP-SNK-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    pub label: &'static str,
    pub undo: Undo,
}

#[derive(Debug, Clone, PartialEq)]
struct Message {
    text: String,
    action: Option<Action>,
    /// When it closes; `None` while the pointer holds it.
    closes_at: Option<f64>,
}

/// The snackbar's state.
#[derive(Debug, Default)]
pub struct Snackbar {
    current: Option<Message>,
}

impl Snackbar {
    /// Shows `text` (with `action`) now, replacing any message (CMP-SNK-3).
    pub fn show(&mut self, now: f64, text: impl Into<String>, action: Option<Action>) {
        self.current = Some(Message {
            text: text.into(),
            action,
            closes_at: Some(now + STAY_S),
        });
    }

    /// The text showing, if any.
    pub fn text(&self) -> Option<&str> {
        self.current.as_ref().map(|m| m.text.as_str())
    }

    /// Whether a message is showing.
    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Advances the clock: the pointer over the bar holds it (CMP-SNK-4), leaving
    /// restarts a 2 s timer, and the deadline closes it. Returns when to look again,
    /// in seconds from `now`, while a timer runs.
    pub fn tick(&mut self, now: f64, hovered: bool) -> Option<f64> {
        let m = self.current.as_mut()?;
        match (hovered, m.closes_at) {
            (true, _) => m.closes_at = None,
            (false, None) => m.closes_at = Some(now + LINGER_S),
            (false, Some(_)) => {}
        }
        match m.closes_at {
            Some(at) if now >= at => {
                self.current = None;
                None
            }
            Some(at) => Some(at - now),
            None => None,
        }
    }

    /// Takes the action, closing the snackbar (the action was clicked).
    fn take_action(&mut self) -> Option<Undo> {
        self.current.take().and_then(|m| m.action).map(|a| a.undo)
    }
}

/// Width bounds of the bar for a window `screen_w` wide (CMP-SNK-1).
pub fn width_range(screen_w: f32) -> (f32, f32) {
    let max = 560.0_f32.min(screen_w - 32.0);
    (288.0_f32.min(max), max)
}

/// Draws the snackbar at the bottom left of the window and runs its clock. Returns
/// the undo when its action was clicked.
pub fn show(ctx: &egui::Context, p: &Palette, bar: &mut Snackbar) -> Option<Undo> {
    let now = ctx.input(|i| i.time);
    let (text, action) = {
        let m = bar.current.as_ref()?;
        (m.text.clone(), m.action.clone())
    };
    let screen = ctx.content_rect();
    let (min_w, max_w) = width_range(screen.width());
    let mut clicked = false;
    let mut hovered = false;
    egui::Area::new(egui::Id::new("snackbar"))
        .order(egui::Order::Foreground)
        .anchor(Align2::LEFT_BOTTOM, vec2(16.0, -16.0))
        .show(ctx, |ui| {
            let action_w = action.as_ref().map_or(0.0, |a| {
                ui.painter()
                    .layout_no_wrap(a.label.to_owned(), theme::medium(14.0), p.primary_inv)
                    .size()
                    .x
                    + 24.0
            });
            // Text margin 8 12 8 16; the action sits at the right.
            let text_w = (max_w - 16.0 - 12.0 - action_w).max(40.0);
            let galley =
                ui.painter()
                    .layout(text.clone(), theme::regular(14.0), p.text_inv, text_w);
            let w = (galley.size().x + 16.0 + 12.0 + action_w).clamp(min_w, max_w);
            let h = (galley.size().y + 16.0).max(48.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            ui.painter().rect_filled(rect, 8.0, p.inverted);
            ui.painter().galley(
                pos2(rect.left() + 16.0, rect.center().y - galley.size().y * 0.5),
                galley,
                p.text_inv,
            );
            hovered = resp.hovered();
            if let Some(a) = &action {
                let r = Rect::from_min_max(
                    pos2(rect.right() - action_w - 4.0, rect.top() + 6.0),
                    pos2(rect.right() - 4.0, rect.bottom() - 6.0),
                );
                let b = ui.interact(r, ui.id().with("snackbar_action"), Sense::click());
                if b.hovered() {
                    ui.painter()
                        .rect_filled(r, 4.0, Color32::from_black_alpha(20));
                }
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    a.label,
                    theme::medium(14.0),
                    p.primary_inv,
                );
                let label = a.label;
                b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
                clicked = b.clicked();
                hovered |= b.hovered();
            }
            // A polite live region: announced without interrupting.
            ui.ctx().accesskit_node_builder(resp.id, |node| {
                node.set_role(egui::accesskit::Role::Status);
                node.set_live(egui::accesskit::Live::Polite);
                node.set_label(text.clone());
            });
        });
    if clicked {
        return bar.take_action();
    }
    if let Some(wait) = bar.tick(now, hovered) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait.max(0.016)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn undo() -> Action {
        Action {
            label: "Undo",
            undo: Undo::Dismissal {
                root: "/p".into(),
                key: "k".into(),
            },
        }
    }

    #[test]
    fn a_message_stays_five_seconds_then_closes() {
        let mut s = Snackbar::default();
        s.show(10.0, "Saved", None);
        let wait = s.tick(14.9, false).expect("a timer runs");
        assert!((wait - 0.1).abs() < 1e-9, "{wait}");
        assert!(s.is_open());
        assert_eq!(s.tick(15.0, false), None);
        assert!(!s.is_open());
    }

    #[test]
    fn the_pointer_pauses_it_and_leaving_closes_it_two_seconds_later() {
        let mut s = Snackbar::default();
        s.show(0.0, "Saved", None);
        // Hovered across the 5 s deadline: still open.
        assert_eq!(s.tick(4.0, true), None);
        assert_eq!(s.tick(30.0, true), None);
        assert!(s.is_open());
        // The pointer leaves at 30 s: 2 s to go.
        let wait = s.tick(30.0, false).expect("a timer");
        assert!((wait - LINGER_S).abs() < 1e-9);
        s.tick(31.9, false);
        assert!(s.is_open());
        s.tick(32.0, false);
        assert!(!s.is_open());
    }

    #[test]
    fn a_new_message_replaces_the_old_one_at_once() {
        let mut s = Snackbar::default();
        s.show(0.0, "First", Some(undo()));
        s.show(1.0, "Second", None);
        assert_eq!(s.text(), Some("Second"));
        assert!(s.take_action().is_none(), "the old action is gone");
        s.show(2.0, "Third", Some(undo()));
        // The replaced message's timer does not close the new one.
        s.tick(5.5, false);
        assert!(s.is_open());
    }

    #[test]
    fn width_bounds_follow_the_window() {
        assert_eq!(width_range(1200.0), (288.0, 560.0));
        assert_eq!(width_range(400.0), (288.0, 368.0));
        let (min, max) = width_range(300.0);
        assert!(min <= max && max == 268.0);
    }

    fn render(bar: std::rc::Rc<std::cell::RefCell<Snackbar>>) -> egui_kittest::Harness<'static> {
        egui_kittest::Harness::builder()
            .with_size(vec2(800.0, 400.0))
            .build_ui(move |ui| {
                if !theme::ensure(ui.ctx()) {
                    return;
                }
                let p = Palette::dark();
                if let Some(u) = show(ui.ctx(), &p, &mut bar.borrow_mut()) {
                    ui_note(u);
                }
            })
    }

    thread_local! {
        static UNDONE: std::cell::RefCell<Vec<Undo>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn ui_note(u: Undo) {
        UNDONE.with(|v| v.borrow_mut().push(u));
    }

    /// Drawn: it announces itself as a polite live region and its action, when
    /// clicked, closes it and hands back the undo.
    #[test]
    fn the_bar_is_a_polite_status_and_its_action_returns_the_undo() {
        use egui_kittest::kittest::{NodeT, Queryable};
        UNDONE.with(|v| v.borrow_mut().clear());
        let bar = std::rc::Rc::new(std::cell::RefCell::new(Snackbar::default()));
        bar.borrow_mut()
            .show(0.0, "Failure acknowledged", Some(undo()));
        let mut h = render(bar.clone());
        h.run();
        h.run();
        let status = h.get_by_role(egui::accesskit::Role::Status);
        assert_eq!(
            status.accesskit_node().live(),
            egui::accesskit::Live::Polite
        );
        h.get_by_label("Undo").click();
        h.run();
        h.run();
        assert!(!bar.borrow().is_open(), "clicking the action closes it");
        UNDONE.with(|v| assert_eq!(v.borrow().len(), 1));
    }
}
