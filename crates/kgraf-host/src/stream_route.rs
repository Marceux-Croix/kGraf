//! Whether the planner route may stream: the recorded streamed exchange
//! covers a route id at its catalog endpoint, so a route moved to another
//! server is not covered.

/// Whether a streamed exchange covers `route` as it will be called: one is
/// recorded for the route, and no `KGRAF_<ROUTE>_BASE_URL` value (read
/// through `lookup`) moves it to a server the record does not cover.
pub(crate) fn streamable(route: &str, lookup: impl Fn(&str) -> Option<String>) -> bool {
    if !kgraf_provider::streamed_exchange_recorded(route) {
        return false;
    }
    match kgraf_fleet::entry(route) {
        Ok(entry) => lookup(&kgraf_fleet::base_url_env_var(entry)).is_none(),
        // Not in the catalog: no endpoint the record could cover.
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_route_at_its_catalog_endpoint_streams() {
        assert!(streamable("ollama", |_| None));
    }

    #[test]
    fn a_recorded_route_moved_by_the_environment_does_not_stream() {
        assert!(!streamable("ollama", |k| {
            (k == "KGRAF_OLLAMA_BASE_URL").then(|| "http://127.0.0.1:9/v1".to_owned())
        }));
    }

    #[test]
    fn an_unrecorded_route_does_not_stream() {
        assert!(!streamable("mine", |_| None));
    }
}
