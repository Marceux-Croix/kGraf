//! Settings > Providers: the routes the user declares, one list with add, edit
//! and remove.
//!
//! A route is a provider, a model and a model kind. It holds no key: the row
//! shows the environment variable the provider's key is read from and whether
//! it is set, so the key itself never reaches the settings file. A project
//! with no `.kgraf/run.json` runs on these routes (`kgraf_host::user_routes`).
//!
//! The list edits [`crate::settings::Settings::routes`] in place; the settings
//! store saves it and the app shares it with each project's run factory. The
//! editing state ([`RouteDraft`]) is pure, so the add, edit and remove rules
//! are tested without a window.
//!
//! Style: rows and notes follow CMP-SET-1 and CMP-SET-6, helper and error text
//! CMP-FLD-4, the one filled button of a group CMP-BTN-1, labels are verbs
//! (CMP-BTN-4).

use egui::{RichText, Ui};
use kgraf_host::user_routes::{UserRoute, UserRoutes};

use crate::chrome;
use crate::settings_rows;
use crate::theme::{self, Palette};

/// The add and edit form's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RouteDraft {
    /// The list index being edited; `None` adds a route.
    pub editing: Option<usize>,
    pub provider: String,
    pub model: String,
    pub kind: String,
    /// Why the last Add or Save was refused.
    pub error: Option<String>,
}

impl RouteDraft {
    /// Start editing route `index` of `routes`.
    pub fn edit(&mut self, routes: &[UserRoute], index: usize) {
        if let Some(r) = routes.get(index) {
            *self = Self {
                editing: Some(index),
                provider: r.provider.clone(),
                model: r.model.clone(),
                kind: r.kind.clone(),
                error: None,
            };
        }
    }

    /// Leave the form empty, adding again.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Add the drafted route, or replace the one being edited. A route that
    /// the catalog cannot serve, or that repeats another, is refused with the
    /// reason, and the list stays as it was.
    pub fn commit(&mut self, routes: &mut UserRoutes) -> Result<(), String> {
        let kind = if self.kind.trim().is_empty() {
            kgraf_core::ModelKind::GENERATIVE.as_str()
        } else {
            self.kind.as_str()
        };
        let route = UserRoute::new(&self.provider, &self.model, kind);
        let outcome = route.validate().map_err(|e| e.to_string()).and_then(|()| {
            let repeats = routes
                .iter()
                .enumerate()
                .any(|(i, r)| Some(i) != self.editing && *r == route);
            if repeats {
                Err(format!("route {} is already in the list", route.label()))
            } else {
                Ok(())
            }
        });
        if let Err(e) = outcome {
            self.error = Some(e.clone());
            return Err(e);
        }
        match self.editing.filter(|i| *i < routes.len()) {
            Some(i) => routes[i] = route,
            None => routes.push(route),
        }
        self.clear();
        Ok(())
    }

    /// Remove route `index`, and keep the form pointing at the same route.
    pub fn remove(&mut self, routes: &mut UserRoutes, index: usize) {
        if index >= routes.len() {
            return;
        }
        routes.remove(index);
        match self.editing {
            Some(i) if i == index => self.clear(),
            Some(i) if i > index => self.editing = Some(i - 1),
            _ => {}
        }
    }
}

/// The state of a provider's key, for the row under a route.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum KeyState {
    /// The provider takes no credential.
    NotNeeded,
    /// The variable is set (its value is never read into the display).
    Set(String),
    Missing(String),
}

pub(crate) fn key_state(route: &UserRoute, lookup: impl Fn(&str) -> Option<String>) -> KeyState {
    match route.key_variable() {
        None => KeyState::NotNeeded,
        Some(var) if lookup(&var).is_some_and(|v| !v.trim().is_empty()) => KeyState::Set(var),
        Some(var) => KeyState::Missing(var),
    }
}

/// Draw the routes list and its form. Returns whether the list changed.
pub(crate) fn routes_ui(
    ui: &mut Ui,
    p: &Palette,
    routes: &mut UserRoutes,
    draft: &mut RouteDraft,
) -> bool {
    let before = routes.clone();
    settings_rows::heading(ui, p, "Routes");
    settings_rows::note(
        ui,
        p,
        "A project with no .kgraf/run.json runs on these routes; a run.json replaces them. \
         A key is never kept here: each provider reads its key from the environment \
         variable shown under its route.",
    );
    ui.add_space(8.0);
    if routes.is_empty() {
        settings_rows::description(ui, p, "No routes yet. Add one below.");
    }
    let mut edit = None;
    let mut remove = None;
    for (i, route) in routes.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                settings_rows::label(ui, p, &format!("{}:{}", route.provider, route.model));
                settings_rows::helper(ui, p, &format!("Kind: {}", route.kind));
                match key_state(route, kgraf_core::legacy::env_var) {
                    KeyState::NotNeeded => {
                        settings_rows::helper(ui, p, "Local, unpriced. No key needed.")
                    }
                    KeyState::Set(var) => {
                        settings_rows::helper(ui, p, &format!("Key: {var} is set"))
                    }
                    KeyState::Missing(var) => {
                        settings_rows::error(ui, p, &format!("Key: {var} is not set"))
                    }
                }
                if let Err(e) = route.validate() {
                    settings_rows::error(ui, p, &e.to_string());
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if chrome::text_button(ui, p.danger, "Remove").clicked() {
                    remove = Some(i);
                }
                if chrome::tonal_button(ui, p, "Edit").clicked() {
                    edit = Some(i);
                }
            });
        });
        settings_rows::divider(ui, p);
    }
    if let Some(i) = remove {
        draft.remove(routes, i);
    }
    if let Some(i) = edit {
        draft.edit(routes, i);
    }
    form_ui(ui, p, routes, draft);
    *routes != before
}

fn form_ui(ui: &mut Ui, p: &Palette, routes: &mut UserRoutes, draft: &mut RouteDraft) {
    let title = if draft.editing.is_some() {
        "Edit route"
    } else {
        "New route"
    };
    ui.label(RichText::new(title).font(theme::medium(14.0)).color(p.text));
    ui.add_space(4.0);
    // A typed provider with a short list of the catalog ids that match it,
    // not a drop-down: a click on a drop-down item inside the modal closes
    // the settings dialog.
    ui.add(
        egui::TextEdit::singleline(&mut draft.provider)
            .hint_text("Provider id, such as ollama")
            .desired_width(ui.available_width().min(360.0)),
    );
    let typed = draft.provider.trim().to_ascii_lowercase();
    if kgraf_fleet::entry(&typed).is_err() {
        let matches: Vec<&str> = kgraf_fleet::CATALOG
            .iter()
            .map(|e| e.id)
            .filter(|id| id.contains(typed.as_str()))
            .take(6)
            .collect();
        for id in matches {
            if ui.selectable_label(false, id).clicked() {
                draft.provider = id.to_owned();
            }
        }
    }
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::singleline(&mut draft.model)
            .hint_text("Model, as the provider names it")
            .desired_width(ui.available_width().min(360.0)),
    );
    ui.add_space(4.0);
    let kinds = kgraf_fleet::entry(draft.provider.trim())
        .map(kgraf_fleet::kinds_served)
        .unwrap_or_else(|_| vec![kgraf_core::ModelKind::GENERATIVE]);
    if draft.kind.is_empty() {
        draft.kind = kgraf_core::ModelKind::GENERATIVE.as_str().to_owned();
    }
    ui.horizontal(|ui| {
        settings_rows::helper(ui, p, "Kind");
        for kind in kinds {
            ui.selectable_value(&mut draft.kind, kind.as_str().to_owned(), kind.as_str());
        }
    });
    if let Some(e) = &draft.error {
        settings_rows::error(ui, p, e);
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let verb = if draft.editing.is_some() {
            "Save route"
        } else {
            "Add route"
        };
        if chrome::filled_button(ui, p, verb).clicked() {
            // A refusal is shown under the form, not dropped.
            let _ = draft.commit(routes);
        }
        if draft.editing.is_some() && chrome::tonal_button(ui, p, "Cancel").clicked() {
            draft.clear();
        }
    });
}

impl crate::app::ShellApp {
    /// The routes editor, above the active project's routes.
    pub(crate) fn settings_routes(&mut self, ui: &mut Ui, p: &Palette) {
        let id = ui.id().with("route-draft");
        let mut draft = ui
            .data_mut(|d| d.get_temp::<RouteDraft>(id))
            .unwrap_or_default();
        routes_ui(ui, p, &mut self.settings.routes, &mut draft);
        ui.data_mut(|d| d.insert_temp(id, draft));
        settings_rows::divider(ui, p);
    }
}

#[cfg(test)]
#[path = "settings_routes_tests.rs"]
mod tests;
