//! The keyboard fold: `f` folds the selected node when it is expanded and expands it
//! when it is folded, the same rule as a second click on it ([`crate::fold::on_click`]).
//! The selected node is the focused one: the graph has no other focus. Like every
//! single-key shortcut it does not fire while the user types in a field or holds a
//! modifier (INT-4).

use crate::fold::{self, Fold, Toggle};

/// The key that folds and unfolds the selected node.
pub const KEY: egui::Key = egui::Key::F;

/// Whether the fold key was pressed this frame by a user who is not typing.
pub fn pressed(ctx: &egui::Context) -> bool {
    !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(KEY) && i.modifiers.is_none())
}

/// What the key does to `selected`: expand it when it hides children, fold it when it is
/// expanded, nothing for a leaf or without a selection.
pub fn toggle_for(fold: &Fold, selected: Option<u32>) -> Option<Toggle> {
    fold::on_click(fold, selected, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold::{Hierarchy, auto_expand, resolve};

    fn fold_of(open: bool) -> Fold {
        let mut h = Hierarchy::default();
        h.set(0, None, 0);
        h.set(1, Some(0), 1);
        h.set(2, Some(0), 2);
        let auto = auto_expand(&h, |_| true, if open { 10 } else { 1 });
        resolve(&h, |_| true, &auto, &Default::default())
    }

    #[test]
    fn the_key_expands_a_folded_node_folds_an_expanded_one_and_ignores_a_leaf() {
        assert_eq!(
            toggle_for(&fold_of(false), Some(0)),
            Some(Toggle::Expand(0))
        );
        assert_eq!(
            toggle_for(&fold_of(true), Some(0)),
            Some(Toggle::Collapse(0))
        );
        assert_eq!(toggle_for(&fold_of(true), Some(1)), None, "a leaf");
        assert_eq!(toggle_for(&fold_of(true), None), None, "no selection");
    }
}
