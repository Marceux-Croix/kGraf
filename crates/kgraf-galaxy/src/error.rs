//! Library errors for the galaxy renderer.

/// Everything the renderer can refuse.
#[derive(Debug, thiserror::Error)]
pub enum GalaxyError {
    /// The scene violates its contract (bad index, non-finite value).
    #[error("invalid scene: {0}")]
    InvalidScene(String),
    /// The render target size is zero or beyond the device limit.
    #[error("invalid render target size {width}x{height} (device max {max})")]
    InvalidTarget { width: u32, height: u32, max: u32 },
    /// The scene needs a GPU buffer or draw beyond the device's limit. The graph is
    /// not drawn partially; the caller shows this instead.
    #[error("scene too large for the GPU: {what} needs {bytes} (device limit {max})")]
    SceneTooLarge {
        what: &'static str,
        bytes: u64,
        max: u64,
    },
    /// Reading a rendered frame back failed.
    #[error("frame readback failed: {0}")]
    Readback(String),
}

kgraf_diag::impl_diag_code!(GalaxyError, "kgraf-galaxy", {
    InvalidScene => "KG-1902",
    InvalidTarget => "KG-1903",
    SceneTooLarge => "KG-1901",
    Readback => "KG-1904",
});

#[cfg(test)]
mod diag_code_tests_galaxy_error {
    use super::*;

    /// Every code the enum names is a glossary entry of this crate.
    #[test]
    fn every_galaxy_error_code_is_a_glossary_entry_of_kgraf_galaxy() {
        assert_eq!(
            kgraf_diag::unlisted_codes(GalaxyError::DIAG_CODES, "kgraf-galaxy"),
            Vec::<String>::new()
        );
    }
}
