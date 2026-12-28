// SPDX-License-Identifier: CC0-1.0

//! The custom-terminology input file this operation reads, under THIS resource's
//! own bounds.
//!
//! The reading itself — the language each column declares, the entries the rows
//! hold, the rows the service could not use and the warnings about them, in each
//! of the three formats `TerminologyDataFormat` declares — is the one this
//! service has ([`crate::state::input_files`]), shared with the parallel data
//! resource built from a file of the same shape. What belongs to the custom
//! terminology alone are the QUOTAS its file is held to, which is what this
//! module states.

use super::*;

/// Parse the uploaded file in the format the request declared, under this
/// resource's own quotas: at most [`MAX_TERMS_PER_TERMINOLOGY`] terms ("A
/// terminology list can contain a maximum of 256 terms"), each cell no longer
/// than the text one `Term` can carry ([`MAX_TERM_TEXT_CHARS`]) — a longer one
/// could never be reported back as an applied term, so its row is counted as
/// skipped rather than stored.
pub(super) fn parse_terminology(
    file: &[u8],
    format: &str,
) -> Result<crate::state::input_files::ParsedRows, String> {
    crate::state::input_files::parse_rows(
        file,
        format,
        crate::state::input_files::Limits {
            max_rows: MAX_TERMS_PER_TERMINOLOGY,
            max_cell_chars: MAX_TERM_TEXT_CHARS,
        },
    )
}
