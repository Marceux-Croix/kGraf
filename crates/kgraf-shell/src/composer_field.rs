//! The message field (style guide CMP-FLD-2, CMP-FLD-3): a text area that grows
//! from 24 to 120 points high, then scrolls. Enter sends, Shift+Enter adds a line, and
//! nothing is sent while an input method editor (IME) is composing text.

use egui::{Event, ImeEvent, Key, KeyboardShortcut, Modifiers, Response, Ui, vec2};

use crate::theme::{self, Palette};

/// The least height of the field.
pub const MIN_H: f32 = 24.0;
/// The most height; past it the text scrolls.
pub const MAX_H: f32 = 120.0;
/// The placeholder ends with the keys (CMP-FLD-2).
pub const KEYS_HINT: &str = "Enter sends, Shift+Enter adds a line";

/// What the input events of one frame ask of the field's Enter key.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Enter {
    /// A plain Enter outside a composition: send.
    pub send: bool,
}

/// Reads this frame's `events` for a plain Enter, and removes the ones that send so
/// the text area does not also take them. `composing` is the IME state kept between
/// frames: a pre-edit with text starts it, a commit or an empty pre-edit ends it. An
/// Enter that arrives while it is on belongs to the IME (it accepts a candidate) and
/// is left alone. Shift+Enter is left to the text area, which adds the line.
pub fn take_enter(composing: &mut bool, events: &mut Vec<Event>) -> Enter {
    let mut enter = Enter::default();
    events.retain(|event| match event {
        Event::Ime(ImeEvent::Preedit { text, .. }) => {
            *composing = !text.is_empty();
            true
        }
        Event::Ime(ImeEvent::Commit(_)) => {
            *composing = false;
            true
        }
        Event::Key {
            key: Key::Enter,
            pressed,
            modifiers,
            ..
        } if !*composing && !modifiers.shift && !modifiers.command && !modifiers.alt => {
            if *pressed {
                enter.send = true;
            }
            false
        }
        _ => true,
    });
    enter
}

/// What the field did this frame.
pub struct Outcome {
    pub response: Response,
    /// The visible area of the field: at most [`MAX_H`] high. The caller draws its
    /// underline under it.
    pub rect: egui::Rect,
    /// Enter was pressed with the field focused, outside an IME composition.
    pub send: bool,
}

/// Shows the field with `hint` as its placeholder (`--text-2`, ending with the keys).
/// `id_salt` names it. The field is `width` wide with no frame: the caller draws its
/// underline from `response.rect`.
pub fn show(
    ui: &mut Ui,
    p: &Palette,
    id_salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
) -> Outcome {
    let id = ui.make_persistent_id(("composer_field", id_salt));
    let composing_key = id.with("ime");
    let mut composing: bool = ui
        .ctx()
        .data(|d| d.get_temp(composing_key))
        .unwrap_or(false);
    // Only a focused field takes Enter; the events are read before the text area
    // draws, so its own handling does not see the ones that send.
    let focused = ui.memory(|m| m.has_focus(id));
    let enter = if focused {
        ui.input_mut(|i| take_enter(&mut composing, &mut i.events))
    } else {
        // Keep the IME state current even while unfocused.
        ui.input(|i| {
            for e in &i.events {
                if let Event::Ime(ime) = e {
                    match ime {
                        ImeEvent::Preedit { text: t, .. } => composing = !t.is_empty(),
                        ImeEvent::Commit(_) => composing = false,
                        _ => {}
                    }
                }
            }
        });
        Enter::default()
    };
    ui.ctx()
        .data_mut(|d| d.insert_temp(composing_key, composing));

    let placeholder = format!("{hint}. {KEYS_HINT}");
    // Grows with its text up to MAX_H, then the area scrolls.
    let scroll = egui::ScrollArea::vertical()
        .id_salt((id_salt, "scroll"))
        .max_height(MAX_H)
        .auto_shrink([true, true])
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(text)
                    .id(id)
                    .hint_text(egui::RichText::new(placeholder).color(p.text_2))
                    .font(theme::regular(14.0))
                    .frame(egui::Frame::NONE)
                    .desired_rows(1)
                    .min_size(vec2(width, MIN_H))
                    .desired_width(width)
                    // Shift+Enter adds the line; plain Enter is the caller's send.
                    .return_key(Some(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))),
            )
        });
    // The visible height is the content's, between the least and the most.
    let height = scroll.content_size.y.clamp(MIN_H, MAX_H);
    let rect = egui::Rect::from_min_size(scroll.inner_rect.min, vec2(width, height));
    Outcome {
        response: scroll.inner,
        rect,
        send: enter.send,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn enter(shift: bool) -> Event {
        Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                shift,
                ..Modifiers::NONE
            },
        }
    }

    fn pre(text: &str) -> Event {
        Event::Ime(ImeEvent::Preedit {
            text: text.to_owned(),
            active_range_chars: None,
        })
    }

    #[test]
    fn plain_enter_sends_and_is_taken_shift_enter_is_left_to_the_field() {
        let mut composing = false;
        let mut events = vec![enter(false)];
        assert!(take_enter(&mut composing, &mut events).send);
        assert!(events.is_empty(), "the area must not see the sending Enter");
        let mut events = vec![enter(true)];
        assert!(!take_enter(&mut composing, &mut events).send);
        assert_eq!(events.len(), 1, "Shift+Enter stays for the new line");
    }

    #[test]
    fn nothing_is_sent_while_the_ime_composes() {
        let mut composing = false;
        let mut events = vec![pre("ni"), enter(false)];
        assert!(!take_enter(&mut composing, &mut events).send);
        assert!(composing);
        assert_eq!(events.len(), 2, "the IME keeps its Enter");
        // The commit ends it; the next Enter sends.
        let mut events = vec![Event::Ime(ImeEvent::Commit("你".into())), enter(false)];
        assert!(take_enter(&mut composing, &mut events).send);
        assert!(!composing);
        // An emptied pre-edit ends it too.
        let mut events = vec![pre("a")];
        take_enter(&mut composing, &mut events);
        let mut events = vec![pre(""), enter(false)];
        assert!(take_enter(&mut composing, &mut events).send);
    }

    type State = (String, usize, f32);

    fn harness(text: &str) -> Harness<'static, State> {
        let mut h = Harness::builder()
            .with_size(vec2(400.0, 400.0))
            .build_ui_state(
                |ui, (text, sent, height): &mut State| {
                    if !theme::ensure(ui.ctx()) {
                        return;
                    }
                    let out = show(ui, &Palette::dark(), "t", text, "Say something", 300.0);
                    if out.send {
                        *sent += 1;
                    }
                    let _ = &out;
                    *height = ui.min_rect().height();
                },
                (text.to_owned(), 0, 0.0),
            );
        h.run();
        h.run();
        h
    }

    /// CMP-FLD-3 in the drawn field: Enter sends and adds no line; Shift+Enter adds a
    /// line and sends nothing.
    #[test]
    fn enter_sends_and_shift_enter_adds_a_line() {
        let mut h = harness("hello");
        // The field's own id is derived from the ui id, so focus it by clicking.
        h.get_by_role(egui::accesskit::Role::MultilineTextInput)
            .focus();
        h.run();
        h.key_press(Key::Enter);
        h.run();
        assert_eq!(h.state().1, 1, "sent once");
        assert_eq!(h.state().0, "hello", "Enter added no newline");
        h.key_press_modifiers(Modifiers::SHIFT, Key::Enter);
        h.run();
        assert_eq!(h.state().1, 1, "Shift+Enter does not send");
        assert_eq!(h.state().0, "hello\n", "Shift+Enter adds a line");
    }

    /// CMP-FLD-2: the field grows from 24 to 120 points, then stops.
    #[test]
    fn the_field_grows_with_its_text_and_stops_at_120() {
        let one = harness("a").state().2;
        assert!(
            (MIN_H..40.0).contains(&one),
            "one line is about {MIN_H}: {one}"
        );
        let three = harness("a\nb\nc").state().2;
        assert!(three > one, "three lines are taller: {three} vs {one}");
        let many = harness(&"line\n".repeat(40)).state().2;
        assert!(many <= MAX_H + 1.0, "capped at {MAX_H}: {many}");
        assert!(many >= three);
    }
}
