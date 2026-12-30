//! Live detection of classical key exchange: when a run opens, one TLS
//! handshake with each hosted route's server, once per host, reports the
//! negotiated protocol version and key exchange group (decision 0103).
//!
//! reqwest does not expose the group its connection negotiated, so the check
//! is a handshake of its own through kgraf-tls, with the same profile the
//! route's client uses. No HTTP request is sent: no API call, no spend.
//!
//! The run never waits for it. [`spawn`] starts one thread per host and
//! returns; each thread posts its notice to the run's
//! [`LateNotices`] when its handshake ends (within [`PROBE_WAIT`]), and the
//! run says it on its next turn. A host still unanswered when the run ends is
//! said then as not checked. Nothing here fails a run.

use std::sync::Arc;
use std::time::Duration;

use kgraf_orchestrator::LateNotices;

use crate::config::RouteSpec;
use crate::tls_notice::{notice_for, unfinished};
use crate::tls_prober::KeyExchangeProber;

/// The longest one handshake may take, connect included.
pub(crate) const PROBE_WAIT: Duration = Duration::from_secs(5);

/// Where a route connects: `Ok(None)` for a route with nothing to check (an
/// in-process provider, a name outside the catalog), `Err` when its address
/// cannot be worked out from its settings.
pub(crate) type EndpointOf<'a> = dyn Fn(&RouteSpec) -> Result<Option<String>, String> + 'a;

/// The catalog endpoint of `route`, through `lookup` for its settings.
pub(crate) fn catalog_endpoint(
    route: &RouteSpec,
    in_process: bool,
    lookup: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<String>, String> {
    if in_process {
        return Ok(None);
    }
    let Ok(entry) = kgraf_fleet::entry(&route.route) else {
        return Ok(None);
    };
    kgraf_fleet::connect_endpoint(entry, lookup, &route.model)
        .map(Some)
        .map_err(|e| e.to_string())
}

/// One host and the routes that reach it.
struct Target {
    host: String,
    port: u16,
    routes: Vec<String>,
}

/// The `https://` hosts of `routes`, each once, sorted; and the sentence for
/// each route whose address could not be worked out. A plain `http://` route
/// (a local server) has no TLS and is skipped.
fn targets(routes: &[RouteSpec], endpoint_of: &EndpointOf<'_>) -> (Vec<Target>, Vec<String>) {
    let mut out: Vec<Target> = Vec::new();
    let mut unresolved = Vec::new();
    for r in routes {
        let url = match endpoint_of(r) {
            Ok(Some(url)) => url,
            Ok(None) => continue,
            Err(why) => {
                unresolved.push(format!(
                    "TLS for route `{}` was not checked: its address could not be worked out \
                     ({why}). The run goes on.",
                    r.route
                ));
                continue;
            }
        };
        let Some((host, port)) = kgraf_tls::https_authority(&url) else {
            continue;
        };
        match out.iter_mut().find(|t| t.host == host && t.port == port) {
            Some(t) if !t.routes.contains(&r.route) => t.routes.push(r.route.clone()),
            Some(_) => {}
            None => out.push(Target {
                host,
                port,
                routes: vec![r.route.clone()],
            }),
        }
    }
    out.sort_by(|a, b| (&a.host, a.port).cmp(&(&b.host, b.port)));
    (out, unresolved)
}

/// Start the check of each host of `routes` beside the run and return at
/// once. Each result is posted to `late` when it arrives; the address
/// failures are posted at once. Returns the number of hosts started.
pub(crate) fn spawn(
    routes: &[RouteSpec],
    endpoint_of: &EndpointOf<'_>,
    prober: Arc<dyn KeyExchangeProber>,
    wait: Duration,
    late: &LateNotices,
) -> usize {
    let (targets, unresolved) = targets(routes, endpoint_of);
    for sentence in unresolved {
        late.post_now(sentence);
    }
    let started = targets.len();
    for t in targets {
        let slot = late.expect(unfinished(&t.host, &t.routes));
        let prober = Arc::clone(&prober);
        // Detached: the handshake ends within `wait` (name resolution is the
        // system's); a result after the run ended is dropped by its slot.
        std::thread::spawn(move || {
            let result = prober.probe(&t.host, t.port, wait);
            let (_, sentence) = notice_for(&t.host, &t.routes, &result);
            slot.post(sentence);
        });
    }
    started
}

#[cfg(test)]
#[path = "tls_check_tests.rs"]
mod tests;
