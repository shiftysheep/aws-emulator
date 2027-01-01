// SPDX-License-Identifier: CC0-1.0

//! What an `InstanceArn` that resolves to no instance of this account earns on the
//! permission-set / account-assignment / ABAC surface, and on the instance update: an
//! AUTHORIZATION refusal.
//!
//! IAM Identity Center authorizes a call against the instance its `InstanceArn` names
//! before it looks up anything else the request names, and an ARN this account holds no
//! instance under is authorized against nothing — so the answer is the operation's modelled
//! `AccessDeniedException`, worded the way a denied action is worded, rather than a report
//! that some resource is missing. A client branches on the error code: a permission fault
//! is terminal, where a missing resource is routinely treated as "create it and retry".
//!
//! Split out of `crate::state` so one concern lives in one file; every name here is
//! re-exported from `crate::state`, which is the path handlers and tests use.
//!
//! The sentence is built HERE for every operation of that surface, so one condition reads
//! ONE way whichever operation the client called, and its variable parts are the caller's
//! and the request's own values: the principal the request's credential speaks for (this
//! tree's single definition of it, which is the identity `sts:GetCallerIdentity` reports),
//! the operation's `sso:` action name, and the `InstanceArn` the request named.

/// The IAM action name of `operation`: the `sso:` service prefix and the operation's own
/// name, which is how IAM Identity Center's actions are spelled.
fn sso_action(operation: &str) -> String {
    format!("sso:{operation}")
}

/// The operations whose refusal names the RESOURCE the action was evaluated against — the
/// long form of the sentence, which adds the clause explaining that nothing allows the
/// action on it.
///
/// SOURCE: this service's recorded refusals. Whether IAM evaluates an action against a
/// resource is the service's own authorization data — nothing in the Smithy model carries
/// it — so the actions AWS words with that clause are named here, and an action absent from
/// this list is refused with the short form, which names the caller and the action alone.
///
/// Sorted, so a reader can find an action and a new one has an obvious place.
const ACTIONS_DENIED_ON_THE_RESOURCE: &[&str] = &[
    "AttachManagedPolicyToPermissionSet",
    "CreateAccountAssignment",
    "DeleteInlinePolicyFromPermissionSet",
    "DescribePermissionSet",
    "DetachManagedPolicyFromPermissionSet",
    "ListAccountsForProvisionedPermissionSet",
    "ListManagedPoliciesInPermissionSet",
    "UpdateInstance",
];

/// The refusal `operation` answers an `InstanceArn` this account holds no instance for
/// with, as the message of the modelled `AccessDeniedException`.
///
/// Built from the caller and the request: the principal the call was made by, the action
/// `operation` is authorized by, and the ARN that resolved to nothing — never a value of
/// this emulator's own.
#[must_use]
pub fn instance_access_denied_message(operation: &str, instance_arn: &str) -> String {
    let principal = ::service_common::caller_principal::ambient_user_arn();
    let action = sso_action(operation);
    if ACTIONS_DENIED_ON_THE_RESOURCE.contains(&operation) {
        format!(
            "User: {principal} is not authorized to perform: {action} on resource: \
             {instance_arn} because the resource does not exist in this Region, no \
             resource-based policies allow access, or a resource-based policy explicitly \
             denies access because no resource-based policy allows the {action} action"
        )
    } else {
        format!("User: {principal} is not authorized to perform: {action}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pattern-valid `InstanceArn` no instance is held under, and a second one whose id
    /// uses the rest of the charset the model's `InstanceArn` pattern admits
    /// (`(sso)?ins-[a-zA-Z0-9-.]{16}`), so the sentence is asserted over more than one ARN.
    const ARNS: &[&str] = &[
        "arn:aws:sso:::instance/ssoins-0123456789abcdef",
        "arn:aws:sso:::instance/ssoins-A-9.bCdEf0123456",
    ];

    /// The two forms, over operations of each kind the surface serves — a write, a read, an
    /// enumeration — including operations no recorded refusal names, which take the short
    /// form.
    const OPERATIONS: &[(&str, bool)] = &[
        ("AttachManagedPolicyToPermissionSet", true),
        ("CreateAccountAssignment", true),
        ("DescribePermissionSet", true),
        ("ListManagedPoliciesInPermissionSet", true),
        ("ListAccountsForProvisionedPermissionSet", true),
        ("UpdateInstance", true),
        ("AttachCustomerManagedPolicyReferenceToPermissionSet", false),
        ("PutPermissionsBoundaryToPermissionSet", false),
        ("ListAccountAssignmentDeletionStatus", false),
        ("UpdatePermissionSet", false),
        ("CreatePermissionSet", false),
        ("ListPermissionSets", false),
    ];

    /// The message is the caller's principal, the `sso:` action and — for the actions AWS
    /// evaluates against a resource — the ARN the request named, in the fixed text of each
    /// form.
    #[test]
    fn the_refusal_states_the_form_its_action_is_refused_with() {
        let principal = ::service_common::caller_principal::ambient_user_arn();
        for (operation, on_resource) in OPERATIONS {
            for arn in ARNS {
                let case = format!("{operation} on {arn}");
                let actual = instance_access_denied_message(operation, arn);
                let expected = if *on_resource {
                    format!(
                        "User: {principal} is not authorized to perform: sso:{operation} on \
                         resource: {arn} because the resource does not exist in this Region, \
                         no resource-based policies allow access, or a resource-based policy \
                         explicitly denies access because no resource-based policy allows \
                         the sso:{operation} action"
                    )
                } else {
                    format!(
                        "User: {principal} is not authorized to perform: sso:{operation}"
                    )
                };
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
            }
        }
    }

    /// The short form names no resource at all: a caller cannot read an instance ARN out of
    /// a refusal AWS words without one.
    #[test]
    fn the_short_form_names_no_resource() {
        for arn in ARNS {
            let actual = instance_access_denied_message("UpdatePermissionSet", arn);
            assert!(
                !actual.contains(arn),
                "case {arn:?}: the short form names no resource, got {actual:?}"
            );
        }
    }
}
