//! Whether two routes name one local model server.
//!
//! Interactive priority is per server, not per route name: two catalog
//! routes that point at the same address share the server's slots.

/// `host:port` of a catalog base URL, lowercased, or `None` for a URL with no
/// scheme.
fn authority(base_url: &str) -> Option<String> {
    let rest = base_url.split_once("://")?.1;
    let end = rest.find('/').unwrap_or(rest.len());
    Some(rest[..end].to_ascii_lowercase())
}

/// Both routes are credential-free catalog routes and their base URLs name
/// the same address; the same route is the same server.
pub(crate) fn same_local_server(a: &str, b: &str) -> bool {
    if a == b {
        return kgraf_fleet::entry(a).is_ok_and(|e| !e.requires_credential);
    }
    match (kgraf_fleet::entry(a), kgraf_fleet::entry(b)) {
        (Ok(x), Ok(y)) if !x.requires_credential && !y.requires_credential => {
            matches!((authority(x.base_url), authority(y.base_url)), (Some(p), Some(q)) if p == q)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_shares_its_own_server_and_routes_at_one_address_share_one() {
        assert!(same_local_server("ollama", "ollama"));
        // The catalog's llama.cpp and TEI entries both name localhost:8080.
        assert!(same_local_server("llama-cpp", "tei"));
        assert!(!same_local_server("ollama", "llama-cpp"));
    }

    #[test]
    fn a_hosted_route_is_never_a_local_server() {
        assert!(!same_local_server("kimi", "kimi"));
        assert!(!same_local_server("ollama", "kimi"));
        assert!(!same_local_server("ollama", "no-such-route"));
    }

    #[test]
    fn the_authority_ignores_the_path_and_the_case() {
        assert_eq!(
            authority("http://LocalHost:8080/v1").as_deref(),
            Some("localhost:8080")
        );
        assert_eq!(authority("localhost"), None);
    }
}
