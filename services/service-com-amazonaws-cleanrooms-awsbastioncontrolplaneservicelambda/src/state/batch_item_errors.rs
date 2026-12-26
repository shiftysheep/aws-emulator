// SPDX-License-Identifier: CC0-1.0

//! The per-item ERROR ROW of a batched read: what `code` carries when one requested item of
//! a partial-success batch could not be reported.
//!
//! A batched read answers HTTP 200 and splits its answer in two — the items that resolved,
//! and one error row per item that did not. The row's `code` member is a free-form `String`
//! in the model ("an error code for the error"), with neither a vocabulary nor a pattern
//! constraining it, and what this API puts there is the HTTP STATUS the single read of that
//! same item would have been refused with, written in decimal: an item that resolves to
//! nothing carries the status of the `ResourceNotFoundException` that single read answers
//! (`@httpError(404)`), not the symbolic name of the condition.
//!
//! That distinguishes a batch row's code from the failure codes of this service's
//! ASYNCHRONOUS work (`ProtectedQueryError$code`, `ProtectedJobError$code`), whose model
//! documentation lists a symbolic vocabulary (MALFORMED_QUERY, RESOURCE_NOT_FOUND, …) —
//! those stay symbolic, because the model says so. A batch row is a per-request refusal
//! reported inside a 200, so it reports that refusal's status.
//!
//! Every batched read of this service builds its rows through [`batch_item_error_code`], so
//! one client that branches on a batch item's code (retry or ignore a 404 miss, escalate a
//! 500) matches the same vocabulary on each of them.

/// The HTTP status of the refusal an item that resolves to nothing earns: the status the
/// model binds to `ResourceNotFoundException` (`@httpError(404)`), which is what a single
/// read of the missing item answers.
pub const BATCH_ITEM_NOT_FOUND_STATUS: u16 = 404;

/// The `code` of one per-item error row: the HTTP status of that item's failure class, in
/// decimal, as the free-form `String` member the model declares.
pub fn batch_item_error_code(status: u16) -> String {
    status.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The code of a row is the digits of its status and nothing else — no symbolic token,
    /// no punctuation, for every status a batched read can report a row with.
    #[test]
    fn a_batch_item_error_code_is_the_digits_of_its_http_status() {
        // The statuses this service's modelled per-request refusals carry
        // (`AccessDeniedException` 403, `ResourceNotFoundException` 404,
        // `ThrottlingException` 429, `InternalServerException` 500), plus the floor and
        // ceiling of the HTTP status range.
        for (case, status, expected) in [
            ("validation", 400u16, "400"),
            ("access denied", 403, "403"),
            ("not found", BATCH_ITEM_NOT_FOUND_STATUS, "404"),
            ("throttling", 429, "429"),
            ("internal", 500, "500"),
            ("the lowest status", 100, "100"),
            ("the highest status", 599, "599"),
        ] {
            let code = batch_item_error_code(status);
            assert_eq!(
                code, expected,
                "case {case:?}: expected code {expected:?}, got {code:?}"
            );
            assert!(
                code.chars().all(|c| c.is_ascii_digit()),
                "case {case:?}: expected only digits, got {code:?}"
            );
        }
    }
}
