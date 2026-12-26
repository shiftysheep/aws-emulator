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
    /// The policy document, as the caller wrote it.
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
    /// that re-sends what it already wrote keeps the revision it last read.
    pub fn put_resource_policy(&mut self, policy: String) -> String {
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
