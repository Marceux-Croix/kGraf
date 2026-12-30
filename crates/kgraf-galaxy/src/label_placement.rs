//! Where a label may sit (STG-DRAW-9): labels are placed in order of priority, first
//! come first placed. Each label tries its spots in order and takes the first one that
//! covers no label already placed; one that fits nowhere is not drawn.
//!
//! Pure geometry: [`crate::labels::draw`] measures the text and paints the result.

use egui::{Pos2, Rect, Vec2, vec2};

/// Clear space kept between two labels, in points.
const GAP: Vec2 = vec2(4.0, 1.0);

/// A side of the labeled object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Below,
    Right,
    Left,
    Above,
}

/// A task card: below, right, left, then above.
pub const TASK_SPOTS: &[Spot] = &[Spot::Below, Spot::Right, Spot::Left, Spot::Above];
/// An actor: right, left, above, then below.
pub const ACTOR_SPOTS: &[Spot] = &[Spot::Right, Spot::Left, Spot::Above, Spot::Below];
/// A group's name sits under its group and nowhere else (STG-DRAW-10).
pub const GROUP_SPOTS: &[Spot] = &[Spot::Below];
/// A code dot: above, below, then beside it.
pub const CODE_SPOTS: &[Spot] = &[Spot::Above, Spot::Below, Spot::Right, Spot::Left];

/// The labels placed so far, and what they must not cover.
#[derive(Debug, Default)]
pub struct Placed(Vec<Rect>);

impl Placed {
    /// Keeps labels off `rect`: a card, a disk or a notice.
    pub fn block(&mut self, rect: Rect) {
        self.0.push(rect);
    }

    /// The rectangle for a label of `size` beside an object at `at` whose edge is
    /// `clear` points away, or `None` when every spot covers a placed label. With
    /// `always` (a selected or hovered label) the first spot is taken whatever it
    /// covers.
    pub fn place(
        &mut self,
        at: Pos2,
        clear: Vec2,
        size: Vec2,
        spots: &[Spot],
        always: bool,
    ) -> Option<Rect> {
        let first = spots.first()?;
        let free = spots
            .iter()
            .map(|&s| rect_at(at, clear, size, s))
            .find(|r| !self.0.iter().any(|p| p.intersects(r.expand2(GAP))));
        let rect = match free {
            Some(r) => r,
            None if always => rect_at(at, clear, size, *first),
            None => return None,
        };
        self.0.push(rect);
        Some(rect)
    }
}

fn rect_at(at: Pos2, clear: Vec2, size: Vec2, spot: Spot) -> Rect {
    let center = match spot {
        Spot::Below => at + vec2(0.0, clear.y + size.y * 0.5),
        Spot::Above => at - vec2(0.0, clear.y + size.y * 0.5),
        Spot::Right => at + vec2(clear.x + size.x * 0.5, 0.0),
        Spot::Left => at - vec2(clear.x + size.x * 0.5, 0.0),
    };
    Rect::from_center_size(center, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    const CLEAR: Vec2 = vec2(10.0, 10.0);
    const SIZE: Vec2 = vec2(60.0, 12.0);

    #[test]
    fn a_label_takes_the_first_free_spot_in_its_order() {
        let mut placed = Placed::default();
        let at = pos2(100.0, 100.0);
        let a = placed.place(at, CLEAR, SIZE, TASK_SPOTS, false);
        let b = placed.place(at, CLEAR, SIZE, TASK_SPOTS, false);
        assert_eq!(a, Some(rect_at(at, CLEAR, SIZE, Spot::Below)));
        assert_eq!(b, Some(rect_at(at, CLEAR, SIZE, Spot::Right)));
    }

    #[test]
    fn many_labels_on_one_place_never_overlap_and_the_rest_are_dropped() {
        let mut placed = Placed::default();
        let drawn: Vec<Rect> = (0..40)
            .filter_map(|i| {
                let at = pos2(100.0 + i as f32, 100.0 + (i % 7) as f32);
                placed.place(at, CLEAR, SIZE, CODE_SPOTS, false)
            })
            .collect();
        assert!(!drawn.is_empty() && drawn.len() < 40, "{}", drawn.len());
        for (i, a) in drawn.iter().enumerate() {
            for b in &drawn[i + 1..] {
                assert!(!a.intersects(*b), "{a:?} covers {b:?}");
            }
        }
    }

    #[test]
    fn a_label_keeps_off_a_blocked_place() {
        let mut placed = Placed::default();
        let at = pos2(100.0, 100.0);
        placed.block(rect_at(at, CLEAR, SIZE, Spot::Below));
        assert_eq!(
            placed.place(at, CLEAR, SIZE, TASK_SPOTS, false),
            Some(rect_at(at, CLEAR, SIZE, Spot::Right))
        );
    }

    #[test]
    fn a_selected_label_is_drawn_even_where_nothing_is_free() {
        let mut placed = Placed::default();
        let at = pos2(100.0, 100.0);
        assert!(placed.place(at, CLEAR, SIZE, GROUP_SPOTS, false).is_some());
        assert!(placed.place(at, CLEAR, SIZE, GROUP_SPOTS, false).is_none());
        assert!(placed.place(at, CLEAR, SIZE, GROUP_SPOTS, true).is_some());
    }
}
