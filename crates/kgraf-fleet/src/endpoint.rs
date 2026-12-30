//! The URL a route's adapter connects to, with the catalog's placeholders
//! filled from the route's settings.

use crate::{Entry, FleetError, Wire, limit_key};

/// The URL a route's calls go to: the catalog URL (moved by its variable for
/// a local route), with `{region}`, `{project}` and `{resource}` filled from
/// the route's settings through `lookup`. For Azure the URL carries the
/// deployment after `#`; the host and port are what a connection uses.
///
/// # Errors
///
/// The [`FleetError`] when the settings that fill a placeholder cannot be
/// read (no AWS region, no Azure resource, no Vertex project).
pub fn connect_endpoint(
    entry: &Entry,
    lookup: impl Fn(&str) -> Option<String>,
    model: &str,
) -> Result<String, FleetError> {
    if entry.wire == Wire::BedrockConverse && entry.base_url.contains("{region}") {
        let region = kgraf_provider_bedrock::credentials::resolve_region(&lookup).map_err(|e| {
            FleetError::CredentialUnusable {
                id: entry.id.to_owned(),
                reason: e.to_string(),
            }
        })?;
        return Ok(entry.base_url.replace("{region}", &region));
    }
    limit_key(entry, lookup, model)
}

#[cfg(test)]
#[path = "endpoint_tests.rs"]
mod tests;
