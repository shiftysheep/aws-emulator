// SPDX-License-Identifier: CC0-1.0

//! How a `PermissionsBoundary` a request carries is RESOLVED, and what the operation
//! carrying it is refused with when that value bounds nothing.
//!
//! "The ARN of the managed policy that is used to set the permissions boundary"
//! (`CreateUser$PermissionsBoundary`, `CreateRole$PermissionsBoundary`) is a REFERENCE to a
//! policy of the account: a boundary "defines the maximum permissions that identity-based
//! policies can grant to an entity", which is a question asked of that policy's document
//! every time the entity is authorized — so an identity may carry only a boundary the
//! account can resolve to a managed policy. The rule is stated once, here, because every
//! operation that sets a boundary applies it: the two creates that carry one (`CreateUser`,
//! `CreateRole`) and the two puts that set one on a held identity
//! (`PutUserPermissionsBoundary`, `PutRolePermissionsBoundary`).
//!
//! The member is a managed policy's ARN, so its FORM is not this module's own question: it is
//! the one every operation taking such an ARN shares
//! ([`policy_arn_form_refusal`](super::policy_arn_form_refusal)), worded the way the members
//! naming a policy to act ON are
//! ([`PolicyArnWording::NamesTheValue`](super::PolicyArnWording::NamesTheValue)). What is left
//! here is the RESOLUTION — whether the account holds a policy under the ARN — and the
//! sentence a boundary that resolves to none is refused with.

use super::ComAmazonawsIamAwsidentitymanagementv20100508State as IamState;
use super::{PolicyArnWording, policy_arn_form_refusal};

/// How an operation setting a boundary refuses a value whose FORM is wrong for the member,
/// or `None` when the value reads as a managed policy's ARN.
///
/// The shared decision, worded the way the members naming a policy to ACT ON are: an
/// identifier past the length IAM publishes for a policy, a value that is no ARN at all, and
/// an ARN naming another service or another resource type are each a form the member cannot
/// take, and this member is read exactly as a `PolicyArn` is — so the same value cannot be
/// refused one way by an attach and another way by a boundary.
///
/// WHICH reading rejected the value decides the CLASS the refusal is answered under, as it
/// does for every other member naming a managed policy
/// ([`PolicyArnFormRefusal::answered`](super::PolicyArnFormRefusal::answered)): a value IAM's
/// ARN parser cannot read at all is the query protocol's service-common validation fault,
/// while an ARN that READS and merely names another service or another resource type reached
/// IAM's own reading of the member and failed it, which is the modelled "invalid or
/// out-of-range value … supplied for an input parameter" of the operation that was called —
/// the code the recorded refusal of such a boundary carries. Only the SENTENCE is this
/// family's own ([`PolicyArnWording::NamesTheValue`](super::PolicyArnWording::NamesTheValue)),
/// which names the value whichever reading rejected it.
pub fn permissions_boundary_form_refusal<E>(
    permissions_boundary: &str,
    invalid_input: impl FnOnce(String) -> E,
) -> Option<crate::scaffolded::Scaffolded<E>> {
    policy_arn_form_refusal(permissions_boundary, PolicyArnWording::NamesTheValue)
        .map(|refusal| refusal.answered(invalid_input))
}

/// Whether the account resolves `permissions_boundary` to a managed policy it can read — the
/// ONE resolution every `PolicyArn` of this service is resolved by
/// ([`IamState::managed_policy_exists`]): the account's own store for a policy it created,
/// AWS's catalog for one in AWS's namespace.
///
/// A READ: the store is only consulted. A value this answers `false` for bounds nothing, so
/// the operation carrying it refuses with the boundary family's own sentence
/// ([`boundary_scope_not_attachable`](super::boundary_scope_not_attachable)) and the modelled
/// absence, whether a create carried the boundary or a put set it.
pub fn permissions_boundary_resolves(store: &IamState, permissions_boundary: &str) -> bool {
    store.managed_policy_exists(permissions_boundary)
}
