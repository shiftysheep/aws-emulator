// SPDX-License-Identifier: CC0-1.0

//! The engine's own VALIDATION of an action request: what a request has to carry for the
//! cluster to act on it at all, decided before anything is read or written.
//!
//! Every action the engine takes validates its own request first, and a request that fails
//! that validation is answered the same way whichever action it was: `400`, the engine's
//! `action_request_validation_exception`, and a reason listing EVERY failure the validation
//! found, each numbered from 1 and terminated by a `;` — `Validation Failed: 1: …;2: …;`.
//! Nothing of the request is performed: a write that fails validation stores no document and
//! a read that fails it reports none.
//!
//! This module is the ONE statement of that answer, so the surfaces that validate a request —
//! the document writes and updates, the bulk stream, the multi-get, the snapshot
//! registration — cannot word the same condition differently or state it under different
//! error types.
//!
//! The one bound this module owns is the engine's own ceiling on the LENGTH of a document id
//! ([`MAX_DOCUMENT_ID_BYTES`]): a request addressing a document by an id past it is refused
//! before the write path is reached, so such an id is never stored and never read back.

use super::Refusal;

/// The engine's error type for a request its own validation would not take.
pub(super) const ACTION_REQUEST_VALIDATION_EXCEPTION: &str = "action_request_validation_exception";

/// The most bytes the id of ONE document may run to, which the engine validates every request
/// addressing a document by its id against — the id travels in the cluster state and in every
/// translog entry that names the document, so the engine bounds it rather than the client.
pub(super) const MAX_DOCUMENT_ID_BYTES: usize = 512;

/// The validation failure the id `id` states, or `None` for an id the engine takes: an id is
/// measured in the BYTES it encodes to, not in the characters it is written with, so one
/// written in a multi-byte script is bounded by what it really costs.
pub(super) fn id_failure(id: &str) -> Option<String> {
    let bytes = id.len();
    (bytes > MAX_DOCUMENT_ID_BYTES).then(|| {
        format!(
            "id [{id}] is too long, must be no longer than {MAX_DOCUMENT_ID_BYTES} bytes but \
             was: {bytes}"
        )
    })
}

/// The reason a request whose validation found `failures` is refused with: each failure
/// numbered from 1 and terminated by a `;`, which is how the engine states a validation that
/// found more than one.
pub(super) fn validation_reason(failures: &[String]) -> String {
    let mut stated = String::from("Validation Failed: ");
    for (at, failure) in failures.iter().enumerate() {
        stated.push_str(&format!("{}: {failure};", at.saturating_add(1)));
    }
    stated
}

/// The refusal a request whose validation found `failures` earns.
pub(super) fn validation_refusal(failures: &[String]) -> Refusal {
    Refusal::stated(
        400,
        ACTION_REQUEST_VALIDATION_EXCEPTION,
        &validation_reason(failures),
    )
}

/// The refusal a request addressing the document `id` earns where that id is past the
/// engine's own bound, or `None` where it is within it.
pub(super) fn id_refusal(id: &str) -> Option<Refusal> {
    id_failure(id).map(|failure| validation_refusal(&[failure]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an id is bounded by the BYTES it encodes to — at the bound it is taken, one byte
    /// past it the validation states the bound and the length that was submitted.
    #[test]
    fn an_id_is_bounded_by_the_bytes_it_encodes_to() {
        // (the case, the id, whether the engine takes it)
        let rows: [(&str, String, bool); 6] = [
            ("the empty id", String::new(), true),
            ("one byte", "a".to_string(), true),
            (
                "exactly the bound",
                "a".repeat(MAX_DOCUMENT_ID_BYTES),
                true,
            ),
            (
                "one byte past the bound",
                "a".repeat(MAX_DOCUMENT_ID_BYTES + 1),
                false,
            ),
            (
                // A two-byte character per position: the bound counts the bytes, so half as
                // many characters reach it.
                "a multi-byte id at the bound",
                "é".repeat(MAX_DOCUMENT_ID_BYTES / 2),
                true,
            ),
            (
                "a multi-byte id one character past the bound",
                "é".repeat(MAX_DOCUMENT_ID_BYTES / 2 + 1),
                false,
            ),
        ];
        for (case, id, taken) in rows {
            let failure = id_failure(&id);
            assert_eq!(
                failure.is_none(),
                taken,
                "case {case:?}: expected taken={taken}, got {failure:?}"
            );
            if let Some(failure) = failure {
                let expected = format!(
                    "id [{id}] is too long, must be no longer than {MAX_DOCUMENT_ID_BYTES} \
                     bytes but was: {}",
                    id.len()
                );
                assert_eq!(
                    failure, expected,
                    "case {case:?}: expected {expected:?}, got {failure:?}"
                );
            }
        }
    }

    /// RULE: a validation that found several failures states every one of them, numbered from
    /// 1 and each terminated by a `;`.
    #[test]
    fn every_failure_the_validation_found_is_numbered_in_the_reason() {
        // (the case, the failures, the reason they come to)
        let rows: [(&str, Vec<String>, &str); 3] = [
            ("one failure", vec!["index is missing".to_string()], "Validation Failed: 1: index is missing;"),
            (
                "two failures",
                vec!["index is missing".to_string(), "id is missing".to_string()],
                "Validation Failed: 1: index is missing;2: id is missing;",
            ),
            ("no failure at all", Vec::new(), "Validation Failed: "),
        ];
        for (case, failures, expected) in rows {
            let stated = validation_reason(&failures);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
