//! [`DiagCode`]: the trait an error type implements to name its own glossary
//! entry, so a caller recording it never has to guess or hand-map a variant
//! to a code: a variant left to hand-mapping never reaches its specific
//! glossary entry.
//!
//! This trait lives here, not on `ErrorSpec` or in a crate any error type
//! already depends on, specifically so implementing it never creates a
//! dependency cycle: `kgraf-diag` depends on nothing in this workspace except
//! `kgraf-core`, so any crate (`kgraf-graph`, `kgraf-provider`,
//! `kgraf-sandbox`, `kgraf-host`, `kgraf-orchestrator`, and so on) can depend
//! on `kgraf-diag` and implement `DiagCode` on its own error enum without
//! `kgraf-diag` ever needing to know those crates exist.

/// An error type that can name its own diagnostics code. Implemented on a
/// crate's `thiserror` enum, next to the enum itself (see `crates/kgraf-graph
/// /src/error.rs` for the pattern): one match arm per variant that has its
/// own entry in `glossary::GLOSSARY`, falling back to that crate's `KG-xx99`
/// catch-all (`glossary::catch_all_for`) for anything not yet promoted to a
/// specific code.
pub trait DiagCode {
    /// The stable `KG-nnnn` code for this error value.
    fn diag_code(&self) -> &'static str;

    /// The crate or component name this error belongs to, matching
    /// `ErrorSpec::crate_name` in the glossary (for example `"kgraf-graph"`).
    fn diag_component(&self) -> &'static str;
}

/// Implements [`DiagCode`] on an error enum with one glossary code per
/// variant, and nothing else: no catch-all arm, so adding a variant to the enum
/// without a code stops the build. Also defines `DIAG_CODES`, the list of the
/// codes it names, built from the same table as the match so the two cannot
/// drift; a test per crate passes it to [`unlisted_codes`].
///
/// ```ignore
/// kgraf_diag::impl_diag_code!(GalaxyError, "kgraf-galaxy", {
///     InvalidScene => "KG-1902",
///     Readback => "KG-1904",
/// });
/// ```
///
/// `Variant { .. }` matches a unit, tuple or struct variant alike.
#[macro_export]
macro_rules! impl_diag_code {
    ($ty:ty, $component:literal, { $($variant:ident => $code:literal),+ $(,)? }) => {
        impl $crate::DiagCode for $ty {
            fn diag_code(&self) -> &'static str {
                match self {
                    $( Self::$variant { .. } => $code, )+
                }
            }

            fn diag_component(&self) -> &'static str {
                $component
            }
        }

        impl $ty {
            /// Every glossary code this type's `DiagCode` impl can return.
            #[doc(hidden)]
            pub const DIAG_CODES: &'static [&'static str] = &[$($code),+];
        }
    };
}

/// The codes in `codes` that are not a glossary entry of `crate_name`; empty
/// when every one is. For a per-crate test of an `impl_diag_code!` list.
pub fn unlisted_codes(codes: &[&str], crate_name: &str) -> Vec<String> {
    codes
        .iter()
        .filter(|code| {
            !crate::glossary::GLOSSARY
                .iter()
                .any(|e| e.code == **code && e.crate_name == crate_name)
        })
        .map(|c| (*c).to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::DiagCode;

    #[derive(Debug)]
    enum Macroed {
        Unit,
        Tuple(()),
        Fields { _x: u8 },
    }

    crate::impl_diag_code!(Macroed, "kgraf-graph", {
        Unit => "KG-0201",
        Tuple => "KG-0202",
        Fields => "KG-0203",
    });

    #[test]
    fn the_macro_maps_every_variant_kind_and_lists_its_codes() {
        assert_eq!(Macroed::Unit.diag_code(), "KG-0201");
        assert_eq!(Macroed::Tuple(()).diag_code(), "KG-0202");
        assert_eq!(Macroed::Fields { _x: 0 }.diag_code(), "KG-0203");
        assert_eq!(Macroed::Unit.diag_component(), "kgraf-graph");
        assert!(super::unlisted_codes(Macroed::DIAG_CODES, "kgraf-graph").is_empty());
    }

    #[test]
    fn unlisted_codes_names_a_code_missing_from_the_glossary_or_the_crate() {
        assert_eq!(
            super::unlisted_codes(&["KG-0201", "KG-7777"], "kgraf-graph"),
            vec!["KG-7777".to_owned()]
        );
        assert_eq!(
            super::unlisted_codes(&["KG-0201"], "kgraf-shell"),
            vec!["KG-0201".to_owned()]
        );
    }

    #[derive(Debug)]
    enum Fake {
        Known,
        Other,
    }

    impl DiagCode for Fake {
        fn diag_code(&self) -> &'static str {
            match self {
                Fake::Known => "KG-0201",
                Fake::Other => crate::glossary::catch_all_for("kgraf-graph").code,
            }
        }

        fn diag_component(&self) -> &'static str {
            "kgraf-graph"
        }
    }

    #[test]
    fn a_named_variant_and_the_catch_all_both_resolve() {
        assert_eq!(Fake::Known.diag_code(), "KG-0201");
        assert_eq!(Fake::Other.diag_code(), "KG-0299");
    }
}
