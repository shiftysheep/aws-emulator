// SPDX-License-Identifier: CC0-1.0

//! Which source-revision overrides a START may state, read off the pipeline's own
//! declaration.
//!
//! `StartPipelineExecution$sourceRevisions` lets a caller state the revision one source
//! action runs on instead of the one that source holds. The revision TYPES are the
//! providers' own (`SourceRevisionOverride$revisionType`), and a provider may gate an
//! override behind an opt-in its action's configuration has to declare: the Amazon S3
//! source provider publishes `AllowOverrideForS3ObjectKey`, "Whether S3 Object Key can be
//! overridden during StartPipelineExecution" ([`super::BUILT_IN_ACTION_TYPES`], the action
//! type's own configuration properties), so overriding that action's object KEY is
//! something the pipeline's owner has to have allowed.
//!
//! So an override is admitted only where the declaration permits that revision type for the
//! action it names, and the check is made on the DECLARATION before any execution record is
//! minted: a refused start leaves the pipeline's executions exactly as they were.

use super::*;

/// The configuration key an Amazon S3 source action declares to allow a start to override
/// the object key it reads.
///
/// The property the action type PUBLISHES ([`super::BUILT_IN_ACTION_TYPES`]: "Whether S3
/// Object Key can be overridden during StartPipelineExecution"), so the declaration is read
/// for the same key a caller sees in the catalog.
pub const CONFIG_ALLOW_OVERRIDE_FOR_S3_OBJECT_KEY: &str = "AllowOverrideForS3ObjectKey";

/// What an Amazon S3 source action that has not allowed an object-key override states when
/// a start tries to override its key.
///
/// The provider's own sentence: the fixed text names the action kind and the requirement it
/// refused, and the only value from the request is the action the override named.
pub fn s3_object_key_override_refused_message(action_name: &str) -> String {
    format!("S3 Source Action ({action_name}) cannot override Object Key")
}

/// The refusal `overrides` earn against `declaration`, or `None` when the declaration
/// permits every one of them.
///
/// Each override is judged against the ACTION it names: an override of a type the action's
/// provider gates is admitted only where that action's configuration declares the opt-in.
/// An override naming an action the declaration does not declare, or one whose type is not
/// gated, is nothing this gate decides — the revision resolution and the action's own run
/// answer for those — so it passes here.
pub fn override_refusal(
    declaration: &crate::ops::types::PipelineDeclaration,
    overrides: &[crate::ops::types::SourceRevisionOverride],
) -> Option<String> {
    overrides.iter().find_map(|source_override| {
        // Only the object-KEY override is gated: the S3 provider publishes an opt-in for
        // that one revision type and for no other, and no other provider of this catalog
        // publishes one at all.
        if source_override.revision_type != execution::SOURCE_REVISION_TYPE_S3_OBJECT_KEY {
            return None;
        }
        let declared = declaration
            .stages
            .iter()
            .flat_map(|stage| stage.actions.iter())
            .find(|action| action.name == source_override.action_name)?;
        if declared.action_type_id.category != driver::CATEGORY_SOURCE
            || declared.action_type_id.provider != driver::PROVIDER_S3
        {
            return None;
        }
        // The configuration value is the string "true" or "false" on the wire, read the
        // same way every other boolean configuration key of this service is read.
        let allowed = declared
            .configuration
            .as_ref()
            .and_then(|configuration| configuration.get(CONFIG_ALLOW_OVERRIDE_FOR_S3_OBJECT_KEY))
            .is_some_and(|value| value.eq_ignore_ascii_case("true"));
        (!allowed).then(|| s3_object_key_override_refused_message(&source_override.action_name))
    })
}
