//! The routes whose streamed calls were exchanged with the real service.
//!
//! A buffered call and a streamed call take different paths through an
//! adapter (the usage chunk, the end-of-stream marker, partial tool calls).
//! A route is read as streaming-safe for the planner only where a streamed
//! exchange with the real service is recorded, as `docs/MODEL-SUPPORT.md`
//! lists in its "Streamed calls" table. The table and [`RECORDED`] must
//! agree; a test reads the document.

/// Routes with a recorded live streamed exchange. A route is added here
/// only together with its row in the document's "Streamed calls" table.
pub const RECORDED: &[&str] = &["anthropic", "ollama"];

/// Whether a streamed exchange with the real service is recorded for `route`.
pub fn streamed_exchange_recorded(route: &str) -> bool {
    RECORDED.contains(&route)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The route ids in the document's "Streamed calls" table.
    fn documented() -> Vec<String> {
        let doc = include_str!("../../../docs/MODEL-SUPPORT.md");
        let mut in_section = false;
        let mut ids = Vec::new();
        for line in doc.lines() {
            if let Some(title) = line.strip_prefix("## ") {
                in_section = title.trim() == "Streamed calls";
                continue;
            }
            if !in_section {
                continue;
            }
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if cells.len() >= 3 && cells[1].starts_with('`') {
                ids.push(cells[1].trim_matches('`').to_owned());
            }
        }
        ids
    }

    #[test]
    fn the_code_list_and_the_document_table_agree() {
        let mut doc = documented();
        doc.sort();
        let mut code: Vec<String> = RECORDED.iter().map(|s| (*s).to_owned()).collect();
        code.sort();
        assert!(!doc.is_empty(), "the Streamed calls table was not found");
        assert_eq!(doc, code);
    }

    #[test]
    fn only_recorded_routes_count() {
        assert!(streamed_exchange_recorded("anthropic"));
        assert!(streamed_exchange_recorded("ollama"));
        assert!(!streamed_exchange_recorded("deepseek"));
        assert!(!streamed_exchange_recorded(""));
    }
}
