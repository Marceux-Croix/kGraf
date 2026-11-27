//! The work-card marks of the galaxy, as shapes: a plan card with its progress bar, a
//! waiting card at half opacity, and the head of the waits-on arrow (STG-DRAW-5,
//! STG-DRAW-6). Each mark's size, border and color live here once. The galaxy's overlay
//! and the shell's legend both take their shapes from these functions, so the legend
//! cannot drift from what the graph shows. Every color comes from the [`Palette`].
//!
//! Each function returns shapes at a given top-left origin and paints nothing itself,
//! so a test reads the shapes without a window.

use egui::epaint::RectShape;
use egui::{Color32, CornerRadius, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

use crate::palette::Palette;

/// A plan card: width and height in points at legend scale.
pub const PLAN_CARD_SIZE: [f32; 2] = [24.0, 14.0];
/// A waiting card: narrower, to leave room for the arrow beside it.
pub const WAITING_CARD_SIZE: [f32; 2] = [15.0, 14.0];
/// A card's corner radius.
pub const CARD_CORNER: f32 = 3.0;
/// A card's border width.
pub const CARD_BORDER: f32 = 1.0;
/// A card's border is white at this alpha over the card (STG-DRAW-5).
pub const CARD_BORDER_WHITE: f32 = 0.34;
/// A waiting card is drawn at this opacity: fill and border (STG-DRAW-5).
pub const WAITING_OPACITY: f32 = 0.5;
/// A waiting card's border: white at this alpha, half of a plain card's.
pub const WAITING_BORDER_WHITE: f32 = CARD_BORDER_WHITE * WAITING_OPACITY;
/// The progress bar's height, and its inset from the card's bottom edge.
pub const BAR_HEIGHT: f32 = 2.5;
pub const BAR_INSET: f32 = 3.0;
/// The bar's track: white at this alpha.
pub const BAR_TRACK_WHITE: f32 = 0.22;
/// The arrow's stem width (STG-DRAW-6: thin).
pub const ARROW_STROKE: f32 = 1.0;
/// The arrow's stem length, and the head's length and half height.
pub const ARROW_STEM: f32 = 6.0;
pub const ARROW_HEAD_LENGTH: f32 = 4.5;
pub const ARROW_HEAD_HALF_HEIGHT: f32 = 2.7;

use crate::palette::to_color32 as color32;

fn card_shape(rect: Rect, fill: Color32, border: Color32) -> Shape {
    Shape::Rect(RectShape::new(
        rect,
        CornerRadius::same(CARD_CORNER as u8),
        fill,
        Stroke::new(CARD_BORDER, border),
        StrokeKind::Inside,
    ))
}

/// White at `alpha` over the card's fill, as an opaque color.
fn white_over_card(p: &Palette, alpha: f32) -> Color32 {
    let c = p.card.map(|v| v * (1.0 - alpha) + alpha);
    color32(c)
}

/// A plan card at `origin` (its top-left) with a progress bar `fraction` full (0..=1),
/// filled with `progress`, the progress color.
pub fn plan_card(p: &Palette, origin: Pos2, fraction: f32, progress: Color32) -> Vec<Shape> {
    let card = Rect::from_min_size(origin, vec2(PLAN_CARD_SIZE[0], PLAN_CARD_SIZE[1]));
    let track = Rect::from_min_size(
        Pos2::new(card.left() + 0.5, card.bottom() - BAR_INSET),
        vec2(card.width() - 1.0, BAR_HEIGHT),
    );
    let fill = Rect::from_min_size(
        track.min,
        vec2(track.width() * fraction.clamp(0.0, 1.0), BAR_HEIGHT),
    );
    vec![
        card_shape(card, color32(p.card), white_over_card(p, CARD_BORDER_WHITE)),
        Shape::rect_filled(
            track,
            CornerRadius::ZERO,
            Color32::WHITE.gamma_multiply(BAR_TRACK_WHITE),
        ),
        Shape::rect_filled(fill, CornerRadius::ZERO, progress),
    ]
}

/// A waiting card at `origin`: the card at half opacity, so it reads as not yet started.
pub fn waiting_card(p: &Palette, origin: Pos2) -> Vec<Shape> {
    let card = Rect::from_min_size(origin, vec2(WAITING_CARD_SIZE[0], WAITING_CARD_SIZE[1]));
    vec![card_shape(
        card,
        color32(p.card).gamma_multiply(WAITING_OPACITY),
        white_over_card(p, WAITING_BORDER_WHITE).gamma_multiply(WAITING_OPACITY),
    )]
}

/// The three points of the waits-on arrow's head, tip last, for a stem that ends at
/// `tail` (the head's base center) pointing right.
pub fn arrow_head_points(tail: Pos2) -> [Pos2; 3] {
    [
        Pos2::new(tail.x, tail.y - ARROW_HEAD_HALF_HEIGHT),
        Pos2::new(tail.x, tail.y + ARROW_HEAD_HALF_HEIGHT),
        Pos2::new(tail.x + ARROW_HEAD_LENGTH, tail.y),
    ]
}

/// A waits-on arrow from `from` to the right: a thin stem and a head, in the palette's
/// relation color (STG-DRAW-6).
pub fn waits_on_arrow(p: &Palette, from: Pos2) -> Vec<Shape> {
    let color = color32(p.relation_arrow);
    let tail = Pos2::new(from.x + ARROW_STEM, from.y);
    let [a, b, tip] = arrow_head_points(tail);
    vec![
        Shape::line_segment([from, tail], Stroke::new(ARROW_STROKE, color)),
        Shape::convex_polygon(vec![a, tip, b], color, Stroke::NONE),
    ]
}

/// The waits-on arrow's head with its tip at `tip`, turned to point along `dir` (any
/// nonzero length). Same size as [`arrow_head_points`], so a head on the graph and the
/// legend's head differ only by rotation. A zero `dir` points right.
pub fn arrow_head_toward(tip: Pos2, dir: egui::Vec2) -> [Pos2; 3] {
    let d = if dir.length() > f32::EPSILON {
        dir.normalized()
    } else {
        vec2(1.0, 0.0)
    };
    let n = vec2(-d.y, d.x);
    let base = tip - d * ARROW_HEAD_LENGTH;
    [
        base - n * ARROW_HEAD_HALF_HEIGHT,
        base + n * ARROW_HEAD_HALF_HEIGHT,
        tip,
    ]
}

/// The head of a waits-on edge on the graph: one filled triangle in the relation color
/// (STG-DRAW-6), tip at `tip`, pointing along `dir`.
pub fn waits_on_head(p: &Palette, tip: Pos2, dir: egui::Vec2) -> Shape {
    let [a, b, t] = arrow_head_toward(tip, dir);
    Shape::convex_polygon(vec![a, t, b], color32(p.relation_arrow), Stroke::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kgraf_core::palette::{STAGE, Semantic, Surface, Vision};

    fn palette() -> Palette {
        Palette::from_semantic(
            &Semantic::for_surface(Surface::Stage, Vision::default()),
            &STAGE,
        )
    }

    fn rect_of(s: &Shape) -> &RectShape {
        match s {
            Shape::Rect(r) => r,
            other => panic!("not a rect: {other:?}"),
        }
    }

    #[test]
    fn a_plan_card_has_a_card_a_track_and_a_fill_in_the_given_progress_color() {
        let p = palette();
        let violet = Color32::from_rgb(0x8B, 0x5C, 0xF6);
        let shapes = plan_card(&p, Pos2::ZERO, 0.5, violet);
        assert_eq!(shapes.len(), 3);
        assert_eq!(rect_of(&shapes[0]).fill, color32(p.card));
        assert_eq!(rect_of(&shapes[2]).fill, violet);
        let (track, fill) = (rect_of(&shapes[1]).rect, rect_of(&shapes[2]).rect);
        assert!((fill.width() - track.width() * 0.5).abs() < 1e-4);
        assert_eq!(fill.min, track.min);
        assert!(track.max.x <= PLAN_CARD_SIZE[0]);
    }

    #[test]
    fn progress_is_clamped_to_the_track() {
        let p = palette();
        let full = plan_card(&p, Pos2::ZERO, 7.0, Color32::RED);
        assert_eq!(rect_of(&full[2]).rect, rect_of(&full[1]).rect);
        let none = plan_card(&p, Pos2::ZERO, -1.0, Color32::RED);
        assert_eq!(rect_of(&none[2]).rect.width(), 0.0);
    }

    #[test]
    fn a_waiting_card_is_the_plan_card_fill_at_half_opacity() {
        let p = palette();
        let w = waiting_card(&p, Pos2::ZERO);
        assert_eq!(w.len(), 1);
        let fill = rect_of(&w[0]).fill;
        assert_eq!(fill, color32(p.card).gamma_multiply(WAITING_OPACITY));
        assert_ne!(fill, color32(p.card), "dimmer than a plan card");
        assert_eq!(WAITING_OPACITY, 0.5);
    }

    #[test]
    fn the_arrow_takes_the_palette_relation_color_and_its_head_points_right() {
        let p = palette();
        let shapes = waits_on_arrow(&p, Pos2::new(10.0, 20.0));
        let want = color32(p.relation_arrow);
        match (&shapes[0], &shapes[1]) {
            (Shape::LineSegment { stroke, .. }, Shape::Path(path)) => {
                assert_eq!(stroke.color, want);
                assert_eq!(path.fill, want);
            }
            other => panic!("unexpected shapes: {other:?}"),
        }
        let [a, b, tip] = arrow_head_points(Pos2::new(16.0, 20.0));
        assert!(tip.x > a.x && a.x == b.x && tip.y == 20.0);
        assert!((b.y - a.y - 2.0 * ARROW_HEAD_HALF_HEIGHT).abs() < 1e-4);
    }

    #[test]
    fn marks_follow_the_palette() {
        let mut p = palette();
        let before = plan_card(&p, Pos2::ZERO, 0.0, Color32::RED);
        p.card = [1.0, 0.0, 0.0];
        let after = plan_card(&p, Pos2::ZERO, 0.0, Color32::RED);
        assert_ne!(rect_of(&before[0]).fill, rect_of(&after[0]).fill);
    }
}
