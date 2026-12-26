// SPDX-License-Identifier: CC0-1.0

//! How large a key policy document a request may carry: KMS's key-policy quota, and
//! WHICH characters of the document are measured against it.
//!
//! # The rule
//!
//! The quota bounds the document's CONTENT, not the whitespace laid out around it: the
//! `Policy` member's modelled pattern (`^[\u0009\u000A\u000D\u0020-\u00FF]+$`,
//! `smithy_query(query="shape",shape="PolicyType")`) admits tab, line feed, carriage
//! return and space precisely so a document may be written out in any layout, and a
//! document that only differs from an accepted one by that layout is the same document —
//! it is canonicalized to one rendering before it is stored
//! ([`super::attached_key_policy`]). So a valid document padded with whitespace up to the
//! member's own `@length` maximum is still within the quota, while content past it is not.
//!
//! One measurement for every operation that accepts a key policy — `CreateKey`,
//! `PutKeyPolicy` and `ReplicateKey` — so no two of them bound a document differently or
//! word the refusal differently.
//!
//! One concern of [`super`]'s store, in its own file: everything here is reached as
//! `crate::state::…`, because the parent re-exports it.

use super::*;

/// The characters of a key policy document that are LAYOUT rather than content: the three
/// control characters and the space the `Policy` member's modelled pattern admits (see the
/// module docs). Every other character the pattern admits is content.
const POLICY_LAYOUT_BYTES: [u8; 4] = *b"\t\n\r ";

/// How many bytes of `policy` the key-policy quota measures: its content, which is the
/// document without the layout characters above.
///
/// Counted over the document the REQUEST carried rather than over the canonical rendering
/// the key stores ([`super::attached_key_policy`]): that rendering lays a document out
/// with a layout of its own, so measuring it would charge a caller for whitespace this
/// service wrote, and a document that is no JSON policy at all — refused for its shape,
/// not for its size — still has to be measured without one.
#[must_use]
pub fn measured_key_policy_bytes(policy: &str) -> usize {
    policy
        .bytes()
        .filter(|byte| !POLICY_LAYOUT_BYTES.contains(byte))
        .count()
}

/// Why `policy` is past KMS's key-policy quota ([`MAX_KEY_POLICY_BYTES`]), or `None` when
/// it is within it.
///
/// The sentence is KMS's own for this refusal: entirely fixed text but for the bound and
/// the size of the document the REQUEST carried, which is the one thing about the request
/// it reports — measured the way the quota measures it.
#[must_use]
pub fn key_policy_quota_refusal(policy: &str) -> Option<String> {
    let measured = measured_key_policy_bytes(policy);
    (measured > MAX_KEY_POLICY_BYTES).then(|| {
        format!(
            "Keys support only policies up to {MAX_KEY_POLICY_BYTES} characters long in this \
             region. The supplied policy was {measured} characters long."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quota measures a document's content: layout characters do not count toward it,
    /// so a document padded with them is within the quota while content past it is not.
    #[test]
    fn the_quota_measures_content_rather_than_layout() {
        // (case, document, the bytes the quota measures, whether it is refused)
        let content = "{}".to_string();
        let cases: [(&str, String, usize, bool); 7] = [
            ("the smallest document", content.clone(), 2, false),
            (
                "padded with spaces to the member's own maximum",
                format!("{content}{}", " ".repeat(131_070)),
                2,
                false,
            ),
            (
                "padded with every layout character",
                format!("\t\r\n {content}\n\t  \r"),
                2,
                false,
            ),
            (
                "content at the quota",
                "A".repeat(MAX_KEY_POLICY_BYTES),
                MAX_KEY_POLICY_BYTES,
                false,
            ),
            (
                "content one byte past the quota",
                "A".repeat(MAX_KEY_POLICY_BYTES + 1),
                MAX_KEY_POLICY_BYTES + 1,
                true,
            ),
            (
                "content past the quota, laid out",
                format!("{}\n{}", "A".repeat(MAX_KEY_POLICY_BYTES), "A".repeat(8)),
                MAX_KEY_POLICY_BYTES + 8,
                true,
            ),
            (
                "content at the quota with layout past it",
                format!("{}{}", "A".repeat(MAX_KEY_POLICY_BYTES), " ".repeat(4_096)),
                MAX_KEY_POLICY_BYTES,
                false,
            ),
        ];

        for (case, policy, measured, refused) in cases {
            let counted = measured_key_policy_bytes(&policy);
            assert_eq!(
                counted, measured,
                "case {case:?}: expected {measured} measured bytes, got {counted}"
            );
            let refusal = key_policy_quota_refusal(&policy);
            assert_eq!(
                refusal.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                assert_eq!(
                    message,
                    format!(
                        "Keys support only policies up to {MAX_KEY_POLICY_BYTES} characters \
                         long in this region. The supplied policy was {counted} characters \
                         long."
                    ),
                    "case {case:?}: the sentence must name the bound and what was carried"
                );
            }
        }
    }
}
