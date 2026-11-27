//! The search suggestions (style guide CMP-SRCH-3, CMP-SRCH-4): a list under the
//! field that completes what the user typed, with keys to move through it.
//!
//! Options come from the names of the graph's hits: agents, plan items and code
//! symbols. Choosing one puts its name in the field, so the stage lights it. The
//! logic (which options, how the text splits, what each key and Escape does) is plain
//! data; [`show`] draws it.

use egui::{Align2, Color32, Rect, Sense, pos2, vec2};

use crate::search_focus::{Tier, tier};
use crate::theme::{self, Palette};

/// Most options shown.
pub const MAX_OPTIONS: usize = 8;
/// The footer line.
pub const FOOTER: &str = "Up and Down choose, Enter applies, Esc closes";

/// What a suggestion names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Agent,
    Work,
    Code,
}

impl Kind {
    /// The group label.
    pub fn group(self) -> &'static str {
        match self {
            Kind::Agent => "Agents",
            Kind::Work => "Plan items",
            Kind::Code => "Code",
        }
    }

    /// The hint at the option's right.
    pub fn hint(self) -> &'static str {
        match self {
            Kind::Agent => "agent",
            Kind::Work => "plan",
            Kind::Code => "symbol",
        }
    }
}

/// One option.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: Kind,
    pub name: String,
}

/// The options for `query` from the hit `names`, best match first, grouped by kind
/// (the kinds in their fixed order), each name once, at most [`MAX_OPTIONS`]. A name
/// qualifies when it contains the query, or holds its letters in order.
pub fn build(query: &str, names: impl IntoIterator<Item = (Kind, String)>) -> Vec<Suggestion> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let mut keep: Vec<(Tier, Suggestion)> = Vec::new();
    for (kind, name) in names {
        let t = tier(&name, query);
        if t == Tier::Other || keep.iter().any(|(_, s)| s.name == name && s.kind == kind) {
            continue;
        }
        keep.push((t, Suggestion { kind, name }));
    }
    keep.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.kind.cmp(&b.1.kind))
            .then(a.1.name.len().cmp(&b.1.name.len()))
            .then(a.1.name.cmp(&b.1.name))
    });
    keep.truncate(MAX_OPTIONS);
    let mut out: Vec<Suggestion> = keep.into_iter().map(|(_, s)| s).collect();
    // Grouped: the groups in kind order, each keeping its match order.
    out.sort_by_key(|s| s.kind);
    out
}

/// Splits `name` into the part the user typed and the rest to complete: the typed
/// part is the first case-insensitive occurrence of `query`; with none (a letters-in-
/// order match), nothing counts as typed. Returns `(before, typed, after)`.
pub fn split_typed<'a>(name: &'a str, query: &str) -> (&'a str, &'a str, &'a str) {
    let query = query.trim();
    if query.is_empty() {
        return ("", "", name);
    }
    let (lname, lquery) = (name.to_lowercase(), query.to_lowercase());
    // Lowercasing can change byte lengths; only trust the position when it does not.
    match lname.find(&lquery) {
        Some(at) if lname.len() == name.len() && name.is_char_boundary(at) => {
            let end = at + lquery.len();
            if name.is_char_boundary(end) {
                (&name[..at], &name[at..end], &name[end..])
            } else {
                ("", "", name)
            }
        }
        _ => ("", "", name),
    }
}

/// A key that moves through the options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Down,
    Up,
}

/// The step an Escape press takes (CMP-SRCH-4): close the list, then clear the text,
/// then leave the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escape {
    CloseList,
    ClearText,
    LeaveField,
}

/// The step for Escape given whether the list shows and whether the field has text.
pub fn escape(list_showing: bool, text_empty: bool) -> Escape {
    if list_showing {
        Escape::CloseList
    } else if !text_empty {
        Escape::ClearText
    } else {
        Escape::LeaveField
    }
}

/// The list's own state between frames.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct State {
    /// The highlighted option.
    pub selected: Option<usize>,
    /// The query for which Escape closed the list; it stays closed until the text
    /// changes.
    closed_for: Option<String>,
}

impl State {
    /// Whether the list shows for `query` with `count` options and the field focused.
    pub fn showing(&self, query: &str, count: usize, focused: bool) -> bool {
        focused && count > 0 && self.closed_for.as_deref() != Some(query)
    }

    /// Closes the list for `query` (Escape's first step).
    pub fn close(&mut self, query: &str) {
        self.closed_for = Some(query.to_owned());
        self.selected = None;
    }

    /// Moves the highlight; wraps. With none highlighted, Down takes the first and
    /// Up the last.
    pub fn nav(&mut self, nav: Nav, count: usize) {
        if count == 0 {
            self.selected = None;
            return;
        }
        self.selected = Some(match (self.selected, nav) {
            (None, Nav::Down) => 0,
            (None, Nav::Up) => count - 1,
            (Some(i), Nav::Down) => (i + 1) % count,
            (Some(i), Nav::Up) => (i + count - 1) % count,
        });
    }

    /// Forgets a highlight that no longer points at an option, and re-opens the list
    /// once the text moved off the query it was closed for.
    pub fn sync(&mut self, query: &str, count: usize) {
        if self.selected.is_some_and(|i| i >= count) {
            self.selected = None;
        }
        if self.closed_for.as_deref().is_some_and(|q| q != query) {
            self.closed_for = None;
        }
    }
}

/// The list's greatest height for a window `screen_h` high: min(460, 70%).
pub fn max_height(screen_h: f32) -> f32 {
    460.0_f32.min(screen_h * 0.7)
}

/// Draws the list 4 points under `field` and returns the option clicked.
pub fn show(
    ctx: &egui::Context,
    p: &Palette,
    field: Rect,
    query: &str,
    options: &[Suggestion],
    selected: Option<usize>,
) -> Option<usize> {
    let mut clicked = None;
    let max_h = max_height(ctx.content_rect().height());
    egui::Area::new(egui::Id::new("search_suggestions"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(field.left(), field.bottom() + 4.0))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.raised)
                .stroke(egui::Stroke::new(1.0, p.outline))
                .corner_radius(12)
                .inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 16,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.set_width(field.width().max(320.0));
                    egui::ScrollArea::vertical()
                        .max_height(max_h - 24.0 - 30.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let mut last: Option<Kind> = None;
                            for (i, opt) in options.iter().enumerate() {
                                if last != Some(opt.kind) {
                                    last = Some(opt.kind);
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        ui.add_space(16.0);
                                        ui.label(
                                            egui::RichText::new(opt.kind.group())
                                                .font(theme::medium(12.0))
                                                .color(p.text_2),
                                        );
                                    });
                                }
                                if option(ui, p, query, opt, selected == Some(i)) {
                                    clicked = Some(i);
                                }
                            }
                        });
                    // The footer, under a 1 px divider.
                    ui.add_space(4.0);
                    let (line, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().rect_filled(line, 0.0, p.outline);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.label(
                            egui::RichText::new(FOOTER)
                                .font(theme::regular(12.0))
                                .color(p.text_2),
                        );
                    });
                });
        });
    clicked
}

/// One option row: at least 32 points high, 400 16/24 text with the typed part at
/// weight 400 and the rest bold 700, and the kind hint at the right in 12 point
/// `--text-2`. Returns whether it was clicked.
fn option(ui: &mut egui::Ui, p: &Palette, query: &str, s: &Suggestion, selected: bool) -> bool {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    if selected || resp.hovered() {
        ui.painter().rect_filled(rect, 0.0, p.chip_hover);
    }
    let (before, typed, after) = split_typed(&s.name, query);
    let mut job = egui::text::LayoutJob::default();
    for (text, font) in [
        (before, theme::bold(16.0)),
        (typed, theme::regular(16.0)),
        (after, theme::bold(16.0)),
    ] {
        if !text.is_empty() {
            job.append(text, 0.0, egui::TextFormat::simple(font, p.text));
        }
    }
    // A name with no typed part is all bold: the whole of it completes the query.
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left() + 16.0, rect.center().y - galley.size().y * 0.5),
        galley,
        p.text,
    );
    ui.painter().text(
        pos2(rect.right() - 16.0, rect.center().y),
        Align2::RIGHT_CENTER,
        s.kind.hint(),
        theme::regular(12.0),
        p.text_2,
    );
    let label = s.name.clone();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
    let _ = Color32::TRANSPARENT;
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(kind: Kind, name: &str) -> (Kind, String) {
        (kind, name.to_owned())
    }

    #[test]
    fn options_are_grouped_ranked_and_deduplicated() {
        let hits = vec![
            n(Kind::Code, "parse_query_text"),
            n(Kind::Agent, "parser"),
            n(Kind::Code, "parse"),
            n(Kind::Code, "parse"),
            n(Kind::Work, "write the parser"),
            n(Kind::Code, "unrelated"),
        ];
        let out = build("pars", hits);
        let names: Vec<&str> = out.iter().map(|s| s.name.as_str()).collect();
        // Agents, plan items, then code; prefix matches before substring ones; no
        // duplicate, no non-match.
        assert_eq!(
            names,
            ["parser", "write the parser", "parse", "parse_query_text"]
        );
        assert!(build("", vec![n(Kind::Code, "a")]).is_empty());
    }

    #[test]
    fn at_most_eight_options() {
        let hits: Vec<_> = (0..30)
            .map(|i| n(Kind::Code, &format!("item{i}")))
            .collect();
        assert_eq!(build("item", hits).len(), MAX_OPTIONS);
    }

    #[test]
    fn the_typed_part_is_split_from_the_completion() {
        assert_eq!(split_typed("parser", "pars"), ("", "pars", "er"));
        assert_eq!(
            split_typed("Write Parser", "parser"),
            ("Write ", "Parser", "")
        );
        assert_eq!(split_typed("abc", "xyz"), ("", "", "abc"));
        assert_eq!(split_typed("abc", ""), ("", "", "abc"));
    }

    #[test]
    fn down_and_up_wrap_and_start_at_the_ends() {
        let mut s = State::default();
        s.nav(Nav::Down, 3);
        assert_eq!(s.selected, Some(0));
        s.nav(Nav::Up, 3);
        assert_eq!(s.selected, Some(2), "Up from the first wraps");
        s.nav(Nav::Down, 3);
        assert_eq!(s.selected, Some(0), "Down from the last wraps");
        let mut fresh = State::default();
        fresh.nav(Nav::Up, 3);
        assert_eq!(fresh.selected, Some(2));
        fresh.nav(Nav::Down, 0);
        assert_eq!(fresh.selected, None);
    }

    /// CMP-SRCH-4: each Escape does the next step.
    #[test]
    fn escape_closes_the_list_then_clears_the_text_then_leaves() {
        assert_eq!(escape(true, false), Escape::CloseList);
        assert_eq!(escape(false, false), Escape::ClearText);
        assert_eq!(escape(false, true), Escape::LeaveField);

        // The list stays closed for the same text, and comes back when it changes.
        let mut s = State::default();
        assert!(s.showing("par", 3, true));
        s.close("par");
        assert!(!s.showing("par", 3, true));
        s.sync("par", 3);
        assert!(!s.showing("par", 3, true));
        s.sync("pars", 3);
        assert!(s.showing("pars", 3, true));
        assert!(!s.showing("pars", 3, false), "no list without focus");
        assert!(!s.showing("pars", 0, true), "no list without options");
    }

    #[test]
    fn the_list_height_is_460_or_seventy_percent() {
        assert_eq!(max_height(1000.0), 460.0);
        assert_eq!(max_height(500.0), 350.0);
    }

    /// Drawn: every option and group label is a widget, and a click returns its index.
    #[test]
    fn the_list_is_drawn_and_a_click_picks_an_option() {
        use egui_kittest::kittest::Queryable;
        let options = build(
            "pars",
            vec![n(Kind::Agent, "parser"), n(Kind::Code, "parse_text")],
        );
        let picked = std::cell::Cell::new(None);
        let mut h = egui_kittest::Harness::builder()
            .with_size(vec2(600.0, 500.0))
            .build_ui(|ui| {
                if !theme::ensure(ui.ctx()) {
                    return;
                }
                let field = Rect::from_min_size(pos2(20.0, 10.0), vec2(400.0, 40.0));
                if let Some(i) = show(ui.ctx(), &Palette::dark(), field, "pars", &options, Some(0))
                {
                    picked.set(Some(i));
                }
            });
        h.run();
        h.run();
        h.get_by_label("Agents");
        h.get_by_label("Code");
        h.get_by_label("parse_text").click();
        h.run();
        assert_eq!(picked.get(), Some(1));
    }
}
