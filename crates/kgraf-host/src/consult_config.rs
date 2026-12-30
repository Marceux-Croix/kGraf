//! The run's decider consults (`--consult`, `consult` in `run.json`,
//! decision 0102), checked against the run's model routes.
//!
//! Each entry is `point=route:model`. The route must be declared in the same
//! run as a `typed-decision` model route: a consult never declares a route of
//! its own, and a route of another kind is refused rather than rerouted
//! (decision 0089).

use crate::config::ModelRouteSpec;
use crate::error::{Error, Result};
use kgraf_orchestrator::consult::ConsultSpec;

/// Parse `entries` and check each route against `routes`.
pub fn consult_specs(entries: &[String], routes: &[ModelRouteSpec]) -> Result<Vec<ConsultSpec>> {
    let specs = ConsultSpec::parse_all(entries).map_err(|e| Error::Invalid(e.to_string()))?;
    for spec in &specs {
        let declared = routes.iter().find(|r| r.route.to_string() == spec.route);
        match declared {
            Some(r) if r.kind == kgraf_core::ModelKind::TYPED_DECISION => {}
            Some(r) => {
                return Err(Error::Invalid(format!(
                    "consult `{}={}`: the route is declared as {}, and only a typed-decision \
                     route can be consulted",
                    spec.point.name(),
                    spec.route,
                    r.kind
                )));
            }
            None => {
                return Err(Error::Invalid(format!(
                    "consult `{point}={route}`: the run declares no such route; declare it with \
                     --model-route typed-decision={route} (`model_routes` in run.json)",
                    point = spec.point.name(),
                    route = spec.route,
                )));
            }
        }
    }
    Ok(specs)
}

#[cfg(test)]
#[path = "consult_config_tests.rs"]
mod tests;
