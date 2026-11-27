//! The routes a user declares in the desktop's Settings, and the run
//! configuration a project takes from them when it has no `.kgraf/run.json`.
//!
//! A route here is a catalog provider, a model, and a model kind (open: any
//! registered kind, decision 0089). It holds no key. The credential of a
//! provider is read from its environment variable at run start, as it is for
//! every route; [`UserRoute::key_variable`] names that variable so the
//! Settings surface can show it. A route that is unknown to the catalog, does
//! not serve its kind, or has no credential raises when the run is built.
//!
//! A `run.json` in the project outranks these routes entirely: the file is the
//! whole configuration, never merged with the settings.

use crate::config::RunConfig;
use crate::error::{Error, Result};
use std::path::Path;

/// One route as Settings stores it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserRoute {
    /// The catalog route id (`kgraf providers`).
    pub provider: String,
    /// The model on that route.
    pub model: String,
    /// The model kind's registered name; `generative` when the file leaves it out.
    #[serde(default = "generative_name")]
    pub kind: String,
}

fn generative_name() -> String {
    kgraf_core::ModelKind::GENERATIVE.as_str().to_owned()
}

impl UserRoute {
    pub fn new(provider: &str, model: &str, kind: &str) -> Self {
        Self {
            provider: provider.trim().to_owned(),
            model: model.trim().to_owned(),
            kind: kind.trim().to_owned(),
        }
    }

    /// Check the route against the catalog: the provider exists, the model is
    /// named, the kind is registered and served by the provider.
    pub fn validate(&self) -> Result<()> {
        let invalid = |why: String| Error::Invalid(format!("route {}: {why}", self.label()));
        if self.model.is_empty() || self.model.chars().any(char::is_whitespace) {
            return Err(invalid("the model is empty or holds a space".into()));
        }
        let entry = kgraf_fleet::entry(&self.provider).map_err(|e| invalid(e.to_string()))?;
        let kind = kgraf_core::ModelKind::parse(&self.kind).map_err(|e| invalid(e.to_string()))?;
        if !kgraf_fleet::serves(entry, kind) {
            let served = kgraf_fleet::kinds_served(entry)
                .iter()
                .map(|k| k.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(invalid(format!(
                "`{}` does not serve the {kind} kind (it serves: {served})",
                self.provider
            )));
        }
        Ok(())
    }

    /// `provider:model`, with the kind prefix a non-generative kind takes.
    pub fn spec(&self) -> String {
        match self.kind.as_str() {
            "generative" | "" => format!("{}:{}", self.provider, self.model),
            kind => format!("{kind}={}:{}", self.provider, self.model),
        }
    }

    /// A short name for messages and the Settings list.
    pub fn label(&self) -> String {
        format!("{}:{} ({})", self.provider, self.model, self.kind)
    }

    /// The environment variable the provider's key is read from, or `None`
    /// for a provider that takes no credential or is not in the catalog.
    pub fn key_variable(&self) -> Option<String> {
        let entry = kgraf_fleet::entry(&self.provider).ok()?;
        entry
            .requires_credential
            .then(|| kgraf_fleet::credential_env_var(entry))
    }
}

/// The routes the user declared, in the order they were added.
pub type UserRoutes = Vec<UserRoute>;

/// Check every route, and refuse a repeat.
pub fn validate(routes: &[UserRoute]) -> Result<()> {
    for (i, route) in routes.iter().enumerate() {
        route.validate()?;
        if routes[..i].contains(route) {
            return Err(Error::Invalid(format!(
                "route {} is declared twice in Settings",
                route.label()
            )));
        }
    }
    Ok(())
}

/// Why a project has no settings-built configuration.
pub const NO_ROUTES: &str = "no routes: add a route in Settings > Providers, or write \
                             .kgraf/run.json";

/// The run configuration for a project with no `run.json`: generative routes
/// become the workers, the others `model_routes`. Raises when no generative
/// route is declared, or any route is invalid. Everything else takes the
/// command's defaults, then `user` the way a loaded file would.
pub fn run_config(
    root: &Path,
    routes: &[UserRoute],
    prices: &Path,
    user: &crate::limits::UserLimits,
) -> Result<RunConfig> {
    validate(routes)?;
    let (workers, others): (Vec<&UserRoute>, Vec<&UserRoute>) = routes
        .iter()
        .partition(|r| r.kind == kgraf_core::ModelKind::GENERATIVE.as_str());
    if workers.is_empty() {
        return Err(Error::Invalid(if routes.is_empty() {
            NO_ROUTES.to_owned()
        } else {
            "Settings declares no generative route: workers and the orchestrator need one".into()
        }));
    }
    let mut config = RunConfig::new(root, workers.iter().map(|r| r.spec()).collect(), prices);
    config.model_routes = others.iter().map(|r| r.spec()).collect();
    // An empty file text: every key counts as unset, so each setting applies.
    config.apply_user_limits(user, "{}");
    Ok(config)
}

#[cfg(test)]
#[path = "user_routes_tests.rs"]
mod tests;
