// SPDX-License-Identifier: CC0-1.0

//! The member path a refusal names for a member the request left OUT, read back against the
//! MODEL (`service_common::member_path`).
//!
//! Two layers build a member path and they do not build it alike. The walk over a value that
//! was read names every member it passes, union variants included. A member the model REQUIRES
//! that the request left out, though, is found while the request is being READ, and the path is
//! assembled as that failure travels back out, each enclosing member prepending itself — and a
//! union prepends nothing, because the read of its one variant is not entered through a member
//! of its own. A required member absent under a variant is therefore reported at a path that
//! descends from a union straight into what the variant targets: a path the request's shape does
//! not have, which a client cannot map back onto its own payload.
//!
//! The reading is the shared one rather than a rule stated here: every segment of a reported
//! path is matched against this model's shape graph from an operation's input inwards, and a
//! union crossed without a segment of its own contributes the variant that makes the REST of the
//! path resolve. Nothing is keyed to an operation, a member or a submitted value, so it holds
//! for every union of every operation's input at whatever depth; a path the graph already reads,
//! or reads more than one way, is answered unchanged.

use std::sync::LazyLock;

/// This service's own Smithy model, as its WIRE FACTS: the shape graph a member path is read
/// back against.
///
/// Embedded from the copy this crate's build script writes out of that file, carried as one
/// DEFLATE stream and inflated on the first read rather than held expanded in this binary's
/// read-only data — the entries that are prose for a human reader of the API, and the ones that
/// are test material for a code generator, have no reader here.
static MODEL_JSON: smithy_model_embed::CompressedModel =
    smithy_model_embed::CompressedModel::new(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/com-amazonaws-bedrock-amazonbedrockcontrolplaneservice.json.deflate"
    )));

/// The shape graph of [`MODEL_JSON`], built once and asked per refusal.
static MODELLED_PATHS: LazyLock<::service_common::member_path::ModelledPaths> =
    LazyLock::new(|| {
        ::service_common::member_path::ModelledPaths::from_model(MODEL_JSON.as_str())
    });

/// `reported` as the model traverses it: the same path with any union variant the traversal
/// crossed named, and `reported` itself where the graph reads it already or reads it two ways.
///
/// `absent` says the refusal is about a member the request left OUT, which is what tells the
/// reading apart where the graph reads one path several ways: such a refusal is always a
/// traversal to a member the model REQUIRES, since a member the request may omit is never
/// reported missing.
#[must_use]
pub(crate) fn modelled_path(reported: &str, absent: bool) -> String {
    if absent {
        MODELLED_PATHS.modelled_required(reported)
    } else {
        MODELLED_PATHS.modelled(reported)
    }
}

/// The names of every operation this service's model declares, read off the SAME embedded
/// model the path reading above is taken from.
///
/// Test-only, and here rather than beside its one caller because this module is the one that
/// holds the model: what keeps a table of this service's operations from drifting out of step
/// with the model is comparing the two, and the model is the only place the whole set is
/// written down.
#[cfg(test)]
pub(crate) fn modelled_operation_names() -> Vec<String> {
    let model: ::serde_json::Value =
        ::serde_json::from_str(MODEL_JSON.as_str()).expect("the embedded model reads as JSON");
    model["shapes"]
        .as_object()
        .map(|shapes| {
            shapes
                .iter()
                .filter(|(_, shape)| shape["type"] == "operation")
                .filter_map(|(shape_id, _)| shape_id.rsplit('#').next().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{modelled_operation_names, modelled_path};

    /// The model declares the operations this service serves, so the reading above finds them.
    #[test]
    fn the_embedded_model_names_this_services_operations() {
        let named = modelled_operation_names();
        assert!(
            named.iter().any(|name| name == "GetAutomatedReasoningPolicy"),
            "the model names this service's operations, got {} of them",
            named.len()
        );
    }

    /// The union this service's build-workflow start reads its content out of
    /// (`AutomatedReasoningPolicyWorkflowTypeContent`) carries two variants whose targets declare
    /// a `@required` member, so a path reported under either names the content's own member
    /// without the variant — and the reading puts exactly the variant that makes the rest of the
    /// path resolve, and whose member the model requires, back in. The rows differ along which
    /// variant the model has to supply, along a path that needs none, and along one no reading
    /// admits.
    #[test]
    fn a_reported_path_is_read_back_against_the_model() {
        let rows: [(&str, &str, &str); 5] = [
            (
                "a required member under the iterative refinement variant",
                "sourceContent.workflowContent.documents",
                "sourceContent.workflowContent.iterativeRefinementContent.documents",
            ),
            (
                "a required member under the policy repair variant",
                "sourceContent.workflowContent.annotations",
                "sourceContent.workflowContent.policyRepairAssets.annotations",
            ),
            (
                "a path that already names the variant",
                "sourceContent.workflowContent.iterativeRefinementContent.documents",
                "sourceContent.workflowContent.iterativeRefinementContent.documents",
            ),
            (
                "a path that crosses no union",
                "guardrailIdentifier",
                "guardrailIdentifier",
            ),
            (
                "a path no reading of the model admits",
                "sourceContent.workflowContent.notAMemberOfAnything",
                "sourceContent.workflowContent.notAMemberOfAnything",
            ),
        ];

        for (case, reported, expected) in rows {
            let modelled = modelled_path(reported, true);
            assert_eq!(
                modelled, expected,
                "case {case:?}: expected the path {expected:?}, got {modelled:?}"
            );
        }
    }
}
