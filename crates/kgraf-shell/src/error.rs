//! Library errors. The binary wraps these in `anyhow` at its boundary.

use crate::adapter::AdapterPolicy;

#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    /// No adapter satisfies the policy. Raised instead of letting the toolkit pick a
    /// default or panic deep in surface creation.
    #[error(
        "no usable GPU or software adapter under policy {policy:?}; adapters seen: {seen}. \
         {hint}"
    )]
    NoAdapter {
        policy: AdapterPolicy,
        seen: String,
        hint: &'static str,
    },

    #[error(
        "compaction point {percent}% is outside the allowed range {min}% to {max}%",
        min = crate::settings::COMPACTION_MIN_PERCENT,
        max = crate::settings::COMPACTION_MAX_PERCENT
    )]
    CompactionOutOfRange { percent: i64 },

    #[error("{what} {value} is outside the allowed range 1 to {max}")]
    CapOutOfRange {
        what: &'static str,
        value: i64,
        max: usize,
    },

    #[error("invalid settings file: {0}")]
    Config(String),

    #[error("invalid icon image: {0}")]
    Icon(String),

    #[error("tray icon could not be created: {0}")]
    Tray(String),

    #[error("the window or renderer failed to start: {0}")]
    Window(String),

    /// The project's state could not be moved from its former name
    /// (`.haustoria`, decision 0062), or both names exist.
    #[error("the project's state directory: {0:#}")]
    StateMigration(#[source] Box<kgraf_host::Error>),

    #[error("settings file {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        source: std::io::Error,
    },
}

// One code per variant, no catch-all arm: a new variant must get a code to build.
kgraf_diag::impl_diag_code!(ShellError, "kgraf-shell", {
    NoAdapter => "KG-0901",
    Config => "KG-0902",
    CompactionOutOfRange => "KG-0903",
    CapOutOfRange => "KG-0904",
    Icon => "KG-0905",
    Tray => "KG-0906",
    Window => "KG-0907",
    StateMigration => "KG-0908",
    Io => "KG-0909",
});

#[cfg(test)]
mod diag_code_tests {
    use super::*;
    use kgraf_diag::DiagCode;

    /// Every variant has its own code, and each is a kgraf-shell glossary entry.
    #[test]
    fn every_shell_error_variant_has_its_own_glossary_code() {
        assert_eq!(
            kgraf_diag::unlisted_codes(ShellError::DIAG_CODES, "kgraf-shell"),
            Vec::<String>::new()
        );
        let mut seen = std::collections::HashSet::new();
        for code in ShellError::DIAG_CODES {
            assert!(seen.insert(*code), "{code} is used by two variants");
        }
        assert_eq!(ShellError::Icon("x".into()).diag_code(), "KG-0905");
        assert_eq!(
            ShellError::CompactionOutOfRange { percent: 1 }.diag_code(),
            "KG-0903"
        );
        assert_eq!(ShellError::Tray("x".into()).diag_component(), "kgraf-shell");
    }
}
