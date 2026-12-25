// SPDX-License-Identifier: CC0-1.0

//! The configuration merge a deployment carries for a component: the JSON document the
//! service PARSES at create time, and the document it stores.
//!
//! `ComponentConfigurationUpdate$merge` is "a serialized JSON string that contains the
//! configuration object to merge to target devices"
//! (`smithy_query(query="doc",shape="ComponentConfigurationUpdate",member="merge")`), so the
//! value is a document and not opaque text: the service reads it when the deployment is
//! created, which has two consequences for every merge a request carries.
//!
//! * A document that is not well-formed JSON is not a configuration at all, so the request
//!   is refused — before anything is recorded — naming the component whose merge could not
//!   be read ([`invalid_merge`]).
//! * What is STORED is the service's own serialization of the document it parsed, not the
//!   caller's bytes: every reader of the deployment reports that serialization, so the
//!   insignificant whitespace a client wrote is not part of what it reads back
//!   ([`compact_merge`]). This is the same rule this service already applies to the other
//!   document a caller submits — a component recipe, whose stored bytes are the service's
//!   rendering of the parsed document rather than the submitted ones
//!   (`crate::state::parse_recipe`).
//!
//! Any JSON value is a merge, not objects alone: the member is typed as a document, so an
//! array, a number, a string, a boolean and `null` are each read and stored the same way.
//!
//! The parse and the rendering are the workspace's shared ORDERED JSON document
//! (`service_common::ordered_json::Document`): the maintained parser reads the text and the
//! maintained serializer writes it back — the compact separators, the string escapes and the
//! number spelling are that one's — with each object's members kept in the order the
//! document declared them, which `serde_json`'s own `Value` (a sorted map) would not. A
//! document is re-serialized here, never reordered, and no second reading of JSON arrives
//! with it.
//!
//! Both dimensions a caller chooses are bounded before anything here allocates: the text's
//! LENGTH by the member's own modelled `@length` maximum, which the framework's constraint
//! walk applies ahead of the handler
//! (`smithy_query(query="shape",shape="ComponentConfigurationUpdate")`), and its NESTING by
//! the recursion limit that parser's deserializer enforces, which refuses a document deeper
//! than that limit instead of descending into it.

use std::collections::BTreeMap;

use ::service_common::ordered_json::Document;

use super::ValidationException;
use crate::ops::types::{ComponentConfigurationUpdate, ComponentDeploymentSpecification};

/// `merge` re-serialized as this service stores it: the document it parses to, written
/// compactly with each object's members in the order the document declares them, or `None`
/// when the text is not a well-formed JSON document.
pub fn compact_merge(merge: &str) -> Option<String> {
    Document::read(merge).ok().map(|document| document.compact())
}

/// The component deployment specifications to STORE for a request that carried
/// `submitted`, or the name of the first component whose configuration merge could not be
/// read as JSON.
///
/// Every specification is carried over unchanged except its configuration merge, which is
/// stored as [`compact_merge`] writes it. The offending component is named in the order the
/// stored map is keyed in — the one every reader of this service reports the components in
/// — so a request carrying two unreadable merges names the same one on every attempt.
pub fn stored_components<'spec, I>(
    submitted: I,
) -> Result<BTreeMap<String, ComponentDeploymentSpecification>, String>
where
    I: IntoIterator<Item = (&'spec String, &'spec ComponentDeploymentSpecification)>,
{
    let ordered: BTreeMap<String, ComponentDeploymentSpecification> = submitted
        .into_iter()
        .map(|(name, spec)| (name.clone(), spec.clone()))
        .collect();
    let mut stored = BTreeMap::new();
    for (name, mut spec) in ordered {
        if let Some(update) = spec.configuration_update.as_ref() {
            if let Some(merge) = update.merge.as_deref() {
                let Some(compacted) = compact_merge(merge) else {
                    return Err(name);
                };
                spec.configuration_update = Some(ComponentConfigurationUpdate {
                    merge: Some(compacted),
                    reset: update.reset.clone(),
                });
            }
        }
        stored.insert(name, spec);
    }
    Ok(stored)
}

/// What a request naming a component whose configuration merge is not a JSON document is
/// refused with: the modelled `ValidationException` (HTTP 400) stating where in the request
/// the document could not be read — the `components` map and the key that component sits
/// under.
pub fn invalid_merge(component_name: &str) -> ValidationException {
    ValidationException {
        message: format!("{MERGE_PARSE_FAILURE_PREFIX}{component_name}"),
        reason: None,
        fields: None,
    }
}

/// The fixed half of [`invalid_merge`]'s sentence: the position in the request is stated as
/// the path to the member whose document could not be read, and the component's own key
/// closes it.
const MERGE_PARSE_FAILURE_PREFIX: &str = "Error at components/";

#[cfg(test)]
mod tests {
    //! The rendering rule on its own, over the JSON value classes a merge can be: what a
    //! document is stored as, and which text is no document at all. The end-to-end half —
    //! that `CreateDeployment` refuses the second and reads the first back compacted — is in
    //! `tests/all/component_publish_and_deploy.rs`.

    use super::*;

    /// RULE: an accepted merge is stored as the compact serialization of the document it
    /// parses to — no insignificant whitespace, no space after `:` or `,` — with the same
    /// parsed value and each object's members in the order the document declared them.
    #[test]
    fn a_merge_is_stored_as_the_compact_serialization_of_its_document() {
        // (case, submitted, stored)
        let rows: [(&str, &str, &str); 10] = [
            ("an object", "{\"mode\":  \"POLL\"}", "{\"mode\":\"POLL\"}"),
            (
                "an array of mixed values",
                " [ \"x\" , 2 , { \"k\" : true } ] ",
                "[\"x\",2,{\"k\":true}]",
            ),
            ("a number", " 42 ", "42"),
            ("a fractional number", "1.50", "1.5"),
            ("a string", "  \"text\"  ", "\"text\""),
            ("a boolean", " true ", "true"),
            ("the null document", " null ", "null"),
            ("an empty object", "{\n}\n", "{}"),
            ("an empty array", "[\n  \n]", "[]"),
            (
                "a nested document whose members are not in sorted order",
                "{\"z\": {\"b\": [1, 2], \"a\": null}, \"m\": \"last\"}",
                "{\"z\":{\"b\":[1,2],\"a\":null},\"m\":\"last\"}",
            ),
        ];

        for (case, submitted, expected) in rows {
            let actual = compact_merge(submitted);
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: text that is not a well-formed JSON document is no configuration at all, so it
    /// is not stored under any rendering.
    #[test]
    fn text_that_is_not_a_json_document_is_refused() {
        // Each row is a document a JSON parser cannot read: a truncated one, a fragment, and
        // the forms a laxer document language would admit.
        let rows: [(&str, &str); 8] = [
            (
                "an object missing its closing brace",
                "{\"interval\": \"15\", \"verbose\": true",
            ),
            ("an array missing its closing bracket", "[1, 2"),
            ("a trailing comma", "{\"a\": 1,}"),
            ("single-quoted text", "{'a': 1}"),
            ("an unquoted member name", "{a: 1}"),
            ("a bare word", "POLL"),
            ("the empty document", ""),
            ("two documents in one string", "{} {}"),
        ];

        for (case, submitted) in rows {
            let actual = compact_merge(submitted);
            assert!(
                actual.is_none(),
                "case {case:?}: expected no stored document, got {actual:?}"
            );
        }
    }

    /// RULE: the refusal names the component whose merge could not be read, as the path to
    /// the member it sat at in the request.
    #[test]
    fn the_refusal_names_the_offending_component() {
        for name in ["com.example.Probe", "aws.greengrass.Nucleus", "a"] {
            let refusal = invalid_merge(name);
            let expected = format!("Error at components/{name}");
            assert_eq!(
                refusal.message, expected,
                "case {name:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert!(
                refusal.reason.is_none() && refusal.fields.is_none(),
                "case {name:?}: the refusal is one sentence and names no field, got {refusal:?}"
            );
        }
    }
}
