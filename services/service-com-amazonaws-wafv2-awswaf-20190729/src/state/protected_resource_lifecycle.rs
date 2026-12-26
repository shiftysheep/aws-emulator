// SPDX-License-Identifier: CC0-1.0

//! What becomes of the web ACL in front of a protected resource once the service that
//! OWNS that resource no longer holds it.
//!
//! # The rule
//!
//! An association is a binding between a web ACL and ONE protected resource, keyed by
//! that resource's own ARN ([`ComAmazonawsWafv2Awswaf20190729State::web_acl_associations`]).
//! A protected resource belongs to another service, and WAF only ever puts a web ACL in
//! front of one that service HOLDS (`crate::service::protected_resources`), so a resource
//! that service deletes carries no binding any more: the association goes with the
//! resource. Every reader of the binding then agrees — `ListResourcesForWebACL` stops
//! listing the gone resource, `GetWebACLForResource` reports no web ACL for its ARN, and
//! `DeleteWebACL` is no longer blocked by a resource that does not exist — which is what
//! keeps WAF from protecting something nobody holds.
//!
//! # Who calls it
//!
//! The service that owns the resource, from the operation that deletes it, because only
//! that service knows the resource is gone. It is given the shared engine and the
//! resource's own ARN — the very ARN `AssociateWebACL` bound — and it locks THIS
//! service's store alone, so an owning service calls it with no lock of its own held and
//! the two stores are never held at the same time.

use super::*;

/// Drop the web ACL binding on `resource_arn`, for the service that owns that resource
/// and has just deleted it.
///
/// Answers the ARN of the web ACL that was in front of the resource, and `None` when the
/// resource carried no binding — or when this service is not mounted in the process at
/// all, in which case there is no association store to drop anything from.
///
/// Idempotent: a resource whose binding is already gone is nothing to drop, so deleting
/// a resource twice, or deleting one that nothing protected, changes nothing.
pub fn forget_protected_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    resource_arn: &str,
) -> Option<String> {
    let state = service_state(engine)?;
    let mut store = state.lock();
    let association = store.web_acl_associations.remove(resource_arn)?;
    Some(association.web_acl_arn)
}
