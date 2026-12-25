// SPDX-License-Identifier: CC0-1.0

//! Which kind of AppConfig resource an extension association's `ResourceIdentifier`
//! ADDRESSES, and the refusal that names that kind when no such resource is there.
//!
//! One concern, in one file: `ResourceIdentifier` is "the ARN of an application,
//! configuration profile, or environment"
//! (`smithy_query(query="doc",shape="CreateExtensionAssociationRequest",member="ResourceIdentifier")`),
//! so the identifier a caller sends CARRIES the kind of resource it addresses. The reading
//! of that kind and the sentence an identifier resolving to nothing earns belong together —
//! the ARN itself travelled in the request, so naming the kind is the only thing the
//! refusal adds.
//!
//! Being an ARN at all is the member's SHAPE rather than a question about state
//! ([`is_resource_arn`] and [`not_a_valid_arn`]): a value that is no ARN addresses no
//! resource to look up, so it is refused on the input — before any resource this request
//! names is resolved — rather than reported as something missing.

use super::*;

/// The kind of resource the `ResourceIdentifier` `identifier` ADDRESSES, as a
/// [`not_found_message`] names it, or `None` when the identifier addresses no resource kind
/// an extension association binds.
///
/// The kinds an association binds are the three the member documents, each spelled with the
/// token that kind's own refusals already carry ([`KIND_APPLICATION`] and its siblings), so
/// the kind is named the same way whichever operation has it as the subject. Which SEGMENT
/// of the path is the unresolvable one does not change the subject: the resource addressed
/// by an environment ARN is the environment, whether the application or the environment
/// segment is the one nothing answers to — the same reading
/// [`configuration_profile_not_found_exception`] states for an operation addressing a
/// profile by path ids.
///
/// `None` is every other identifier, and keeps the generic subject: an ARN whose resource
/// portion names a kind no association binds (a deployment, a deployment strategy, an
/// extension) addresses a resource that is not looked up here at all, and so states no kind
/// to name.
pub fn association_resource_kind(identifier: &str) -> Option<&'static str> {
    match parse_resource_arn(identifier)? {
        TaggedResource::Application { .. } => Some(KIND_APPLICATION),
        TaggedResource::Environment { .. } => Some(KIND_ENVIRONMENT),
        TaggedResource::ConfigurationProfile { .. } => Some(KIND_CONFIGURATION_PROFILE),
        _ => None,
    }
}

/// `Message` for a `ResourceIdentifier` that addresses no resource an extension association
/// can be bound to.
///
/// The subject is the kind that identifier addresses ([`association_resource_kind`]), the
/// identifier is echoed as the request sent it under the [`ARN_LABEL`] label, and the
/// account the lookup was scoped to is reported — so a caller that creates-if-absent learns
/// WHICH resource on the path it has to create.
pub fn association_resource_not_found(identifier: &str) -> String {
    not_found_message(
        association_resource_kind(identifier).unwrap_or(KIND_RESOURCE),
        &[(ARN_LABEL, identifier)],
        AccountClause::Reported,
        NOT_FOUND_FULL_STOP,
    )
}

/// Whether `identifier` is an Amazon Resource Name at all.
///
/// Read through the ONE parse of a caller-supplied ARN this tree shares
/// ([`::service_common::arn::parse`]), so what counts as an ARN here is what counts as one
/// everywhere: all six colon-separated fields present, the first literally `arn`, and the
/// partition, the vendor and the resource non-empty, with the region and the account allowed
/// to be empty as a partition-global or account-less resource writes them. WHICH resource an
/// ARN addresses is a separate question, asked of the store afterwards
/// ([`ComAmazonawsAppconfigAmazonappconfigState::resolve_association_resource`]): a value
/// that is not an ARN addresses none to ask about.
pub fn is_resource_arn(identifier: &str) -> bool {
    ::service_common::arn::parse(identifier).is_some()
}

/// `Message` for a member the model documents as an ARN whose submitted value is not one.
///
/// The sentence names the MEMBER, which is the whole of what the caller has to correct: the
/// value travelled in the request, and no resource was looked up, so there is nothing about
/// this service's state to report. `member` is the member name as the model spells it.
pub fn not_a_valid_arn(member: &str) -> String {
    format!("Supplied {member} is not a valid ARN.")
}
