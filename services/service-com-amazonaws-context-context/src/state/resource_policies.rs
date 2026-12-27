// SPDX-License-Identifier: CC0-1.0

//! The resource-based policy an agent context carries.
//!
//! `ResourcePolicyResourceArn`'s doc draws the boundary — "Only agent contexts
//! support resource-based policies" — so a policy is not a record of its own but a
//! part of the agent context it is attached to: it is reached through that resource's
//! ARN, and it disappears when the agent context does.
//!
//! The conditional-write rule every policy operation shares lives here rather than in
//! one operation's file, because `PutResourcePolicy` and `DeleteResourcePolicy` ask
//! the same question of the store and `GetResourcePolicy` hands the caller the answer
//! they compare against.

use super::*;

/// `ResourceType`'s value for a resource-based policy.
pub const RESOURCE_TYPE_RESOURCE_POLICY: &str = "resource-policy";

/// The resource-based policy attached to one agent context: the document, and the
/// opaque revision a conditional write is compared against.
#[derive(Debug, Clone)]
pub struct StoredResourcePolicy {
    /// The policy document in the form the service HOLDS it
    /// ([`canonical_resource_policy`]) rather than in the bytes the caller submitted.
    pub policy: String,
    /// `RevisionId`: "An opaque revision of a resource policy."
    pub revision_id: String,
}

impl StoredAgentContext {
    /// The revision the attached policy currently reads, or `None` while the agent
    /// context carries no policy at all.
    pub fn resource_policy_revision(&self) -> Option<&str> {
        self.resource_policy
            .as_ref()
            .map(|stored| stored.revision_id.as_str())
    }

    /// Attach `policy` to the agent context, and answer the revision the stored policy
    /// reads afterwards.
    ///
    /// `RevisionId`'s doc states the whole rule: "A write that changes the policy
    /// generates a new one. A write of an identical policy keeps the current one" — so
    /// a revision tracks the DOCUMENT rather than the number of calls, and a client
    /// that re-sends what it already wrote — in any spelling of the same document —
    /// keeps the revision it last read.
    pub fn put_resource_policy(&mut self, policy: &str) -> String {
        // `ResourcePolicy` is "a resource-based policy, as an IAM policy JSON document"
        // (`@mediaType("application/json")`), so what is stored is the document the text
        // DENOTES, in the one rendering a policy store holds it in — which is also what
        // makes two submissions of the same policy the same policy below, however each
        // was spelled.
        let policy = canonical_resource_policy(policy);
        match &mut self.resource_policy {
            Some(stored) if stored.policy == policy => stored.revision_id.clone(),
            slot => {
                // The token is the same uuid-backed opaque revision every other
                // revision of this service is minted from; `RevisionId` admits it
                // (printable ASCII, 1 to 255 characters).
                let revision_id = mint_revision_id();
                *slot = Some(StoredResourcePolicy {
                    policy,
                    revision_id: revision_id.clone(),
                });
                revision_id
            }
        }
    }
}

/// One policy document in the form this service holds and reports it: the one rendering
/// a policy store writes an IAM policy document in
/// ([`::service_common::iam_policy_rendering::rendered`]) — the whitespace between the
/// JSON tokens dropped, and an element the policy language types as "String or Array of
/// strings" (a statement's `Action`/`NotAction` and `Resource`/`NotResource`, and the
/// lists inside `Principal`/`NotPrincipal`) written as the bare string when the caller
/// submitted a one-element array holding one string.
///
/// Everything else is the caller's own document and survives: the member order, the
/// statement count, the one-element `Statement` array, and every byte inside a string
/// literal. The rendering is a fixed point, so a caller that writes back the document it
/// read stores the same bytes — and keeps the revision it read.
#[must_use]
pub fn canonical_resource_policy(document: &str) -> String {
    ::service_common::iam_policy_rendering::rendered(document)
}

/// Why a write conditioned on `expected` cannot proceed against the policy whose
/// revision reads `stored`, or `None` when it may.
///
/// `expectedRevisionId`'s doc on both writes: "The revision that you last read. The
/// write succeeds only if it matches the stored revision." So an absent member makes
/// the write unconditional, and any value that is not the stored revision — including
/// one naming a policy that is no longer attached — describes a view of the resource
/// that has since moved on, which is the modelled 409.
pub fn stale_resource_policy_revision(
    resource_arn: &str,
    expected: Option<&str>,
    stored: Option<&str>,
) -> Option<ConflictException> {
    let expected = expected?;
    if stored == Some(expected) {
        return None;
    }
    Some(conflict(
        RESOURCE_TYPE_RESOURCE_POLICY,
        resource_arn,
        format!(
            "The resource policy of {resource_arn} does not have the expected revisionId \
             {expected}."
        ),
    ))
}

/// The modelled 404 for an agent context this account holds that carries no
/// resource-based policy.
///
/// The sentence states that nothing is attached and names the resource the request
/// addressed, which is the only variable part; `resourceId` carries that same ARN and
/// `resourceType` the policy's own kind.
pub fn resource_policy_not_found(resource_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("No resource policy is attached to {resource_arn}"),
        resource_id: Some(resource_arn.to_string()),
        resource_type: Some(RESOURCE_TYPE_RESOURCE_POLICY.to_string()),
    }
}
