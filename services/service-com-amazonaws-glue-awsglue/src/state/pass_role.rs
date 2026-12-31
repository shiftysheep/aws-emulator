// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may HAND GLUE an IAM role — the authorization pass a write that
//! configures a resource of this service with a caller-supplied `Role` makes before it stores
//! one.
//!
//! A request that writes a resource running AS a role asks Glue to act as that role later, which
//! is the action [`PASS_ROLE_ACTION`] performed on the ROLE rather than anything this service
//! publishes: "to pass a role to a service, a user must have permission to pass the role to the
//! service" (IAM User Guide, *granting a user permissions to pass a role to an AWS service*), and
//! the Glue developer guide states the same requirement for a job's `Role`. So a caller that may
//! make the call but holds no `iam:PassRole` for the role its request names is refused and
//! nothing of that request is stored — without which any caller that may write a job could have
//! Glue run it as any role of the account, however much more privileged than the caller itself.
//!
//! Three pieces, each already held in exactly one place:
//!
//! 1. **who** — [`super::identity_authorization::caller`], the SAME principal resolution every
//!    other gate of this service takes, so one credential speaks for one principal whatever it
//!    asks for, and the same documents decide;
//! 2. **what the role is** — [`super::glue_role_reference`], this crate's one reading of the form
//!    a `Role` takes ("the name or Amazon Resource Name (ARN) of the IAM role"), so the resource
//!    the decision is taken on is the role's own ARN whether the request named it or its name;
//! 3. **the decision** — [`::service_common::iam_authorization`], the tree's one evaluation of
//!    policy documents against `(action, resource, condition context)`, read through
//!    [`super::identity_authorization::refusal_reason`] so an explicit `Deny`, IAM's default deny
//!    and a permissions boundary are weighed exactly as they are for this service's own actions.
//!
//! The condition context carries [`PASSED_TO_SERVICE_KEY`], whose value is the service principal
//! the role is handed TO ([`super::GLUE_SERVICE_PRINCIPAL`]) — the key IAM publishes for this
//! action, so a grant written against it decides this hand-over and withholds the same role being
//! handed to another service.
//!
//! A role's own trust policy says who may ASSUME it, which is a different question answered where
//! it already is ([`super::glue_role_is_unassumable`]); this gate takes nothing of it, and asks
//! nothing about whether the account holds the role at all — IAM decides a hand-over from the
//! caller's documents, so a caller holding no grant reads the same refusal whether or not that
//! role exists.
//!
//! The callers this gate does not bound are the ones
//! [`super::identity_authorization`] names, for the reasons it gives: the account's own published
//! credential, a principal carrying an attachment whose document this emulator cannot read, a
//! principal this account holds no record of, and an engine carrying no IAM store.

use ::service_common::iam_authorization as iam;

use super::*;

/// The IAM action a caller performs by handing a role to a service: `iam:PassRole`, in IAM's own
/// action namespace rather than this service's ([`IAM_ACTION_PREFIX`]), because the resource it is
/// performed on is the ROLE.
pub const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is being handed to — the one AWS publishes for
/// this action, so an account can scope a grant to the services it means a role to be usable by.
pub const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The condition keys a hand-over DECLARES it models: the service the role goes to is known in
/// full, which is what lets a clause written with IAM's `IfExists` suffix, or a negated clause, be
/// answered. A key outside this set leaves its statement undecided, which never grants and never
/// weakens a deny.
const PASS_ROLE_CONDITION_KEYS: [&str; 1] = [PASSED_TO_SERVICE_KEY];

/// Why IAM refuses this request's caller the hand-over of `role` to Glue, as the sentence an
/// `AccessDeniedException` carries — or `None` when it permits it (and for every caller this gate
/// does not bound, see the module docs).
///
/// `role` is the member as SENT: a role name or a role ARN, read by this crate's one reading of
/// that member ([`glue_role_reference`]). A member carrying no role hands nothing over and is
/// permitted; whether a role EXISTS is not asked here.
///
/// Call it BEFORE the resource is written, so a refused request stores nothing and leaves a
/// stored resource on the role it already had. Resolving the caller materialises the session
/// expiries the clock has already made due, exactly as the identity gate beside it does.
pub fn pass_role_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    role: &str,
) -> Option<String> {
    if role.trim().is_empty() {
        return None;
    }
    let role_arn = glue_role_reference(role).arn;
    let caller = identity_authorization::caller(engine, ctx);
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        GLUE_SERVICE_PRINCIPAL.to_string(),
    )];
    // An identity-based document states no `Principal` element, so the decision rests on the
    // action, the resource and the context; the principal spellings travel with the request
    // because that is what such an element would be matched against.
    let request = iam::Request::new(PASS_ROLE_ACTION, &role_arn, &caller.principals)
        .with_context(&context)
        .with_published_keys(&PASS_ROLE_CONDITION_KEYS);
    let reason = identity_authorization::refusal_reason(&caller, &request, PASS_ROLE_ACTION)?;
    Some(iam::not_authorized_by_identity_policy(
        &caller.arn,
        PASS_ROLE_ACTION,
        &role_arn,
        &reason,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the resource the hand-over is decided on is the ROLE's own ARN, whether the request
    /// named the role by name or by ARN — the one reading this crate holds of that member.
    #[test]
    fn the_resource_decided_on_is_the_roles_own_arn() {
        let account = ::engine::emulator_account_id();
        // (case, the member as sent, the ARN the decision is taken on)
        let rows = [
            (
                "a bare role name",
                "glue-job-role".to_string(),
                format!("arn:aws:iam::{account}:role/glue-job-role"),
            ),
            (
                "the same role named by ARN",
                format!("arn:aws:iam::{account}:role/glue-job-role"),
                format!("arn:aws:iam::{account}:role/glue-job-role"),
            ),
            (
                "a role held under a path",
                format!("arn:aws:iam::{account}:role/service-role/glue-job-role"),
                format!("arn:aws:iam::{account}:role/service-role/glue-job-role"),
            ),
            (
                "a role of another account",
                "arn:aws:iam::111122223333:role/shared".to_string(),
                "arn:aws:iam::111122223333:role/shared".to_string(),
            ),
        ];
        for (case, sent, expected) in rows {
            let actual = glue_role_reference(&sent).arn;
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the hand-over is granted by a statement about `iam:PassRole` on that role, and a
    /// statement conditioned on the service the role is passed to decides it for the service Glue
    /// is and for no other.
    #[test]
    fn a_grant_decides_the_role_and_the_service_it_is_handed_to() {
        let account = ::engine::emulator_account_id();
        let role_arn = format!("arn:aws:iam::{account}:role/glue-job-role");
        let other_role = format!("arn:aws:iam::{account}:role/another-role");
        let context = [(
            PASSED_TO_SERVICE_KEY.to_string(),
            GLUE_SERVICE_PRINCIPAL.to_string(),
        )];
        let statement = |resource: &str, condition: &str| {
            format!(
                r#"{{"Statement":[{{"Effect":"Allow","Action":"{PASS_ROLE_ACTION}",
                   "Resource":"{resource}"{condition}}}]}}"#
            )
        };
        let passed_to = |service: &str| {
            format!(r#","Condition":{{"StringEquals":{{"{PASSED_TO_SERVICE_KEY}":"{service}"}}}}"#)
        };
        // (case, the one document in force, the role handed over, whether it is allowed)
        let rows = [
            (
                "a grant on exactly that role",
                statement(&role_arn, ""),
                role_arn.clone(),
                true,
            ),
            (
                "a grant on this account's roles by a wildcard",
                statement(&format!("arn:aws:iam::{account}:role/*"), ""),
                role_arn.clone(),
                true,
            ),
            (
                "a grant on another role only",
                statement(&other_role, ""),
                role_arn.clone(),
                false,
            ),
            (
                "a grant conditioned on the service the role goes to",
                statement(&role_arn, &passed_to(GLUE_SERVICE_PRINCIPAL)),
                role_arn.clone(),
                true,
            ),
            (
                "a grant conditioned on another service",
                statement(&role_arn, &passed_to("ec2.amazonaws.com")),
                role_arn.clone(),
                false,
            ),
        ];
        for (case, document, role, allowed) in rows {
            let documents = vec![document];
            let request = iam::Request::new(PASS_ROLE_ACTION, &role, &[])
                .with_context(&context)
                .with_published_keys(&PASS_ROLE_CONDITION_KEYS);
            let reached = iam::identity_decision(&documents, &request);
            assert_eq!(
                reached == iam::Decision::Allowed,
                allowed,
                "case {case:?}: expected allowed={allowed} for {PASS_ROLE_ACTION} on {role}, got \
                 {reached:?}"
            );
        }
    }
}
