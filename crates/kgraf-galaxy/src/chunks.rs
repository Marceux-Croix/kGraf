//! A project view's fold state (decision 0068): the automatic cut, the user's
//! expansions, and the glue between the model's hierarchy, the galaxy and a click.
//!
//! Everything is kept by [`ProjectModel::fold_key`] (a graph id or a proxy key), not by
//! slot, so it survives a reload that renumbers every slot: the user's expansions, and
//! the last automatic cut, which the next cut starts from (hysteresis, see
//! [`crate::fold::auto_expand_from`]). They live as long as the project view, as the
//! camera does, and they are saved with the project's view state across restarts
//! ([`crate::fold_store`], written by the project view; the last automatic cut is not).
//!
//! A refresh with nothing new (the same hierarchy generation and the same user choices)
//! does nothing: a change batch that only moves or restyles code costs no refold.

use std::collections::{HashMap, HashSet};

use crate::fold::{self, Badge, Carrier, Fold, Toggle, VISIBLE_BUDGET};
use crate::galaxy::Galaxy;
use crate::project::ProjectModel;
use crate::view::Click;
use crate::work_layout;

/// The fold of one project view.
#[derive(Debug, Clone)]
pub struct Chunks {
    budget: usize,
    /// The user's choices by fold key: expanded (`true`) or folded (`false`).
    overrides: HashMap<String, bool>,
    overrides_version: u64,
    /// The last automatic cut, by fold key of each expanded node.
    last_cut: HashSet<String>,
    /// What the last refresh was computed from: hierarchy generation, overrides version.
    applied: Option<(u64, u64)>,
    /// Counts the refreshes that changed the fold, so a cache of what is derived from
    /// it (the rerouted edges) knows when to rebuild.
    epoch: u64,
    /// A user choice was made since the last [`Self::take_unsaved`].
    unsaved: bool,
    fold: Fold,
}

impl Default for Chunks {
    fn default() -> Self {
        Self::new(VISIBLE_BUDGET)
    }
}

impl Chunks {
    pub fn new(budget: usize) -> Self {
        Self {
            budget,
            overrides: HashMap::new(),
            overrides_version: 0,
            last_cut: HashSet::new(),
            applied: None,
            epoch: 0,
            unsaved: false,
            fold: Fold::default(),
        }
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Changes whenever [`Self::refresh`] recomputes the fold.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The user's choices by fold key (`true` expanded), for the project's saved view
    /// state ([`crate::fold_store`]).
    pub fn overrides(&self) -> &HashMap<String, bool> {
        &self.overrides
    }

    /// Takes the choices a previous run saved. They apply at the next refresh. Not
    /// counted as unsaved: they came from the store.
    pub fn restore(&mut self, choices: HashMap<String, bool>) {
        self.overrides = choices;
        self.overrides_version += 1;
        self.applied = None;
    }

    /// Whether the user chose since the last call, and clears the flag: the caller saves
    /// the choices when this is true.
    pub fn take_unsaved(&mut self) -> bool {
        std::mem::take(&mut self.unsaved)
    }

    /// Saves the user's choices to the project's view state when they changed since
    /// the last save. Returns whether it wrote.
    pub fn save_if_changed(
        &mut self,
        root: &std::path::Path,
    ) -> Result<bool, crate::fold_store::FoldStoreError> {
        if self.take_unsaved() {
            crate::fold_store::save(root, &self.overrides)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// The fold as last applied.
    pub fn fold(&self) -> &Fold {
        &self.fold
    }

    /// Drawn members over the budget, when the user's expansions (or roots beyond the
    /// fan-out, which the hierarchy prevents) drew more than it allows: `(drawn,
    /// budget)`. The view says so; it never hides it.
    pub fn over_budget(&self) -> Option<(usize, usize)> {
        let drawn = self.fold.visible_count();
        (drawn > self.budget).then_some((drawn, self.budget))
    }

    /// Marks the next refresh as a new start: a reload built a new model, whose
    /// hierarchy generation says nothing about the old one. The last cut is kept (by
    /// key), so the view does not reshuffle on a reload.
    pub fn forget_cut(&mut self) {
        self.applied = None;
    }

    /// Recomputes the fold from the model and applies it to `galaxy`, unless nothing it
    /// reads changed. `animate` is off for a load.
    pub fn refresh(&mut self, model: &ProjectModel, galaxy: &mut Galaxy, animate: bool) {
        let h = model.hierarchy();
        let now = (h.generation(), self.overrides_version);
        if self.applied == Some(now) {
            return;
        }
        let scene = galaxy.scene();
        let alive = |s: u32| scene.is_alive(s);
        let mut prev = vec![false; h.len()];
        for key in &self.last_cut {
            if let Some(s) = model.slot_of_fold_key(key)
                && let Some(p) = prev.get_mut(s as usize)
            {
                *p = true;
            }
        }
        let auto = fold::auto_expand_from(h, alive, self.budget, &prev);
        self.last_cut = auto
            .iter()
            .enumerate()
            .filter(|(_, e)| **e)
            .filter_map(|(s, _)| model.fold_key(s as u32))
            .collect();
        let overrides: HashMap<u32, bool> = self
            .overrides
            .iter()
            .filter_map(|(k, v)| model.slot_of_fold_key(k).map(|s| (s, *v)))
            .collect();
        self.fold = fold::resolve(h, alive, &auto, &overrides);
        // Children of expanded work nodes leave their anchors for a ring around the
        // parent; children of folded ones go back. Moved before the fold applies, so a
        // node that appears grows from its carrier to its ring place, and a node that
        // hides folds into its carrier from where it was.
        let items = model.work_items();
        let at = work_layout::place(&items, |s| self.fold.is_expanded(s));
        let mut moves: Vec<(u32, [f32; 3])> = at
            .into_iter()
            .filter(|&(s, p)| scene.is_alive(s) && scene.nodes()[s as usize].position != p)
            .collect();
        moves.sort_unstable_by_key(|m| m.0);
        for (slot, p) in moves {
            // A node already leaving the scene has no place to move to.
            let _ = galaxy.move_node(slot, p);
        }
        galaxy.set_fold(&self.fold, h, animate);
        self.applied = Some(now);
        self.epoch += 1;
    }

    /// Expands or folds one node by the user's hand, then refreshes.
    pub fn toggle(&mut self, model: &ProjectModel, galaxy: &mut Galaxy, toggle: Toggle) {
        let (slot, open) = match toggle {
            Toggle::Expand(s) => (s, true),
            Toggle::Collapse(s) => (s, false),
        };
        if let Some(key) = model.fold_key(slot) {
            self.overrides.insert(key, open);
            self.overrides_version += 1;
            self.unsaved = true;
            self.refresh(model, galaxy, true);
        }
    }

    /// Applies the click rule ([`fold::on_click`]). Returns what it did.
    pub fn click(
        &mut self,
        model: &ProjectModel,
        galaxy: &mut Galaxy,
        click: Click,
    ) -> Option<Toggle> {
        let t = fold::on_click(&self.fold, click.hit, click.was_selected)?;
        self.toggle(model, galaxy, t);
        Some(t)
    }

    /// What carries a notice on `slot` now: the slot when drawn, else its drawn
    /// ancestor when folded, else the CPU-budget group standing for that (style guide
    /// STG-DRAW-8: the count stacks on the nearest visible ancestor). `None` only for a
    /// dead slot.
    pub fn carrier(&self, galaxy: &Galaxy, slot: u32) -> Option<Carrier> {
        if !galaxy.scene().is_alive(slot) {
            return None;
        }
        let s = if galaxy.is_drawn(slot) {
            slot
        } else {
            self.fold.carrier(slot).unwrap_or(slot)
        };
        if galaxy.is_drawn(s) {
            return Some(Carrier::Node(s));
        }
        Some(match galaxy.group_of(s) {
            Some(g) => Carrier::Group(g),
            // Not drawn for another reason (it is vanishing): counted, not drawn.
            None => Carrier::Node(s),
        })
    }

    /// The model's notices stacked on what `galaxy` draws now.
    pub fn badges(&self, model: &ProjectModel, galaxy: &Galaxy) -> Vec<Badge> {
        fold::aggregate(&model.notices(), |s| self.carrier(galaxy, s))
    }
}
