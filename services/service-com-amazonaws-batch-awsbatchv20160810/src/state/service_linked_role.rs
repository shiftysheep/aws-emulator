// SPDX-License-Identifier: CC0-1.0

//! The role AWS Batch ASSUMES for a compute environment it manages, and where it comes from
//! when the request names none.
//!
//! # The rule
//!
//! `ComputeEnvironmentDetail$serviceRole` is "the service role that's associated with the
//! compute environment that allows Batch to make calls to Amazon Web Services API operations
//! on your behalf", and `CreateComputeEnvironmentRequest$serviceRole` states where it comes
//! from when the create carries none: "if your account already created the Batch
//! service-linked role, that role is used by default for your compute environment unless you
//! specify a different role here. If the Batch service-linked role doesn't exist in your
//! account, and no role is specified here, the service attempts to create the Batch
//! service-linked role in your account. This automatic service-linked role creation only
//! applies to MANAGED compute environments. For UNMANAGED compute environments, you must
//! explicitly specify a serviceRole."
//!
//! So a MANAGED environment ALWAYS has a service role — the caller's where the request names
//! one, this account's Batch service-linked role otherwise — and the substitution is made
//! once, where the environment is created, so every later read of it reports the same role
//! and no read has to invent one. An environment of any OTHER type has no fallback to make,
//! so a create that names no role for one describes an environment with nothing to assume and
//! is refused ([`missing_service_role_detail`]).
//!
//! # The role is IAM's, so its name and path are IAM's
//!
//! A service-linked role is an IAM resource: it is filed under the reserved path
//! `/aws-service-role/<service principal>/` and carries the name that service publishes. Both
//! come from the emulated IAM service's OWN catalog of published service-linked roles here,
//! so the ARN this service reports for the role and the one IAM answers a read of that role
//! with are one string — a client that takes `serviceRole` off a described environment and
//! asks IAM about it finds the role, rather than an ARN only this crate believes in.
//!
//! The role's own name ([`SERVICE_LINKED_ROLE_NAME`]) is the fallback for a catalog that does
//! not carry this service's principal; the name itself is the one this model names, in
//! `UpdateComputeEnvironment`'s own documentation of an infrastructure update ("the
//! AWSServiceRoleForBatch service-linked role must exist in your account").

use super::*;

// The IAM service's state, for the catalog that resolves a service principal to the role
// name and path IAM publishes for it. Reached exactly as this crate's authorization gate
// reaches that store's policy documents: one source of truth per fact, held by the service
// that owns it.
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

/// The service principal AWS Batch's service-linked role is linked to: this service's own
/// endpoint prefix under `amazonaws.com` ([`ARN_SERVICE`], `OPERATIONS.md`), which is also
/// the principal IAM's catalog lists the role under.
pub const SERVICE_PRINCIPAL: &str = "batch.amazonaws.com";

/// The name AWS Batch publishes for its service-linked role, as this model's own
/// `UpdateComputeEnvironment` documentation names it ("the AWSServiceRoleForBatch
/// service-linked role").
pub const SERVICE_LINKED_ROLE_NAME: &str = "AWSServiceRoleForBatch";

/// The ARN of this account's Batch service-linked role:
/// `arn:aws:iam::<account>:role/aws-service-role/batch.amazonaws.com/AWSServiceRoleForBatch`.
///
/// The role is an IAM resource, so the ARN names IAM rather than this service, and IAM is
/// global: it carries NO Region, whichever Region the caller signed for. One role is kept per
/// account and reused, so every environment that falls back to it reports the same ARN.
pub fn service_linked_role_arn() -> String {
    let role_name = iam_store::published_service_linked_role_name(SERVICE_PRINCIPAL)
        .unwrap_or(SERVICE_LINKED_ROLE_NAME);
    iam_store::role_arn(
        &iam_store::service_linked_role_path(SERVICE_PRINCIPAL),
        role_name,
    )
}

/// Whether a compute environment of this `ce_type`, created with this `requested` service
/// role, FALLS BACK to this account's Batch service-linked role.
///
/// The one reading of the documented fallback: it applies where the request names no role at
/// all — a BLANK value names none either, the same reading `RegisterJobDefinition` makes of a
/// Fargate job's `executionRoleArn` — and only to a [`CE_TYPE_MANAGED`] environment, since
/// "this automatic service-linked role creation only applies to MANAGED compute environments".
/// Both the role an environment is created with ([`created_service_role`]) and the create's
/// duty to ESTABLISH that role ([`ensure_service_linked_role`]) are decided by it.
pub fn falls_back_to_the_service_linked_role(ce_type: &str, requested: Option<&str>) -> bool {
    requested
        .filter(|role| !role.trim().is_empty())
        .is_none()
        && ce_type == CE_TYPE_MANAGED
}

/// The `serviceRole` a compute environment of this `ce_type` is CREATED with, given the
/// `requested` one.
///
/// The role the request names wins, whatever the type. With none named, a
/// [`CE_TYPE_MANAGED`] environment falls back to this account's Batch service-linked role
/// ([`service_linked_role_arn`]) — the automatic fallback the create documents — and an
/// environment of any other type keeps none, because that fallback "only applies to MANAGED
/// compute environments".
///
/// A `requested` role that is BLANK names no role, so it is read exactly as an absent one
/// ([`falls_back_to_the_service_linked_role`], the one reading of the fallback). One reading
/// for both outcomes the member decides: which role an environment is created with, and
/// whether a create that names none can be made at all ([`missing_service_role_detail`]).
pub fn created_service_role(ce_type: &str, requested: Option<String>) -> Option<String> {
    if falls_back_to_the_service_linked_role(ce_type, requested.as_deref()) {
        return Some(service_linked_role_arn());
    }
    requested.filter(|role| !role.trim().is_empty())
}

/// Establish this account's Batch service-linked role in IAM, unless it exists there already.
///
/// "If the Batch service-linked role doesn't exist in your account, and no role is specified
/// here, the service attempts to create the Batch service-linked role in your account"
/// (`CreateComputeEnvironmentRequest$serviceRole`): the role a created environment falls back
/// to is an IAM resource, so the create that falls back to it is what brings it into existence
/// THERE — a service-linked role exists in an account only once its service has created it.
/// Without this the environment would report the ARN of a role IAM holds nothing under.
///
/// Filed through IAM's OWN create of a service-linked role
/// (`iam_store::insert_service_linked_role`, what that service's `CreateServiceLinkedRole`
/// calls), so the record this create leaves behind is the record that operation would leave:
/// the reserved path of the service principal, the trust policy that lets it assume the role,
/// and the policy the service controls it through. A role IAM already holds under that name is
/// left exactly as it is — the create "attempts to create" the role, it does not replace one,
/// and an account that created it itself keeps its own record.
///
/// Call it with THIS service's store NOT held: it takes IAM's. BEST EFFORT, as every
/// cross-service dependency in this tree is: with no IAM store in the engine there is nothing
/// to establish, and at IAM's own role quota a create would have been refused too, so in both
/// cases the environment's own create stands.
pub fn ensure_service_linked_role<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(iam) = iam_store::service_state(engine) else {
        return;
    };
    let role_name = iam_store::published_service_linked_role_name(SERVICE_PRINCIPAL)
        .unwrap_or(SERVICE_LINKED_ROLE_NAME);
    let mut store = iam.lock();
    if store.roles.contains_key(&iam_store::name_key(role_name))
        || store.roles.len() >= iam_store::MAX_ROLES_PER_ACCOUNT
    {
        return;
    }
    let role = iam_store::insert_service_linked_role(&mut store, SERVICE_PRINCIPAL, role_name, None);
    ::tracing::debug!(
        role_arn = %role.arn,
        "the service-linked role this account's managed compute environments run as was created"
    );
}

/// What `CreateComputeEnvironment` answers when an environment AWS Batch does NOT manage is
/// created without naming the role it is to assume.
///
/// The create's own `serviceRole` documentation states the requirement ("For `UNMANAGED`
/// compute environments, you must explicitly specify a `serviceRole`"), and AWS Batch words the
/// refusal of a request that leaves a required member out as that member followed by
/// "is required." — the wording this service already answers a job queue created with no
/// `computeEnvironmentOrder` with (`COMPUTE_ENVIRONMENT_ORDER_REQUIRED`) and a quota share
/// created with no `capacityLimits` with (`CAPACITY_LIMITS_REQUIRED`). The sentence is a
/// fixed one, so it carries AWS's own spelling of the member, `ServiceRole`.
///
/// The type is not read off the request: by the model's own `CEType` enum
/// (`MANAGED | UNMANAGED`) an environment the service-linked role fallback does not cover is
/// exactly an UNMANAGED one, so the one sentence answers every request that reaches it.
pub const SERVICE_ROLE_REQUIRED_FOR_UNMANAGED: &str = "ServiceRole is required.";

/// `Some(detail)` where a create of a compute environment of this `ce_type` names no
/// `serviceRole` and cannot be made without one.
///
/// The substitution [`created_service_role`] makes is what decides this: an environment that
/// falls back to this account's Batch service-linked role always has a role, and one that does
/// not ([`CE_TYPE_MANAGED`] being the only type the fallback applies to) has none to assume, so
/// the create is refused before any environment is recorded
/// ([`SERVICE_ROLE_REQUIRED_FOR_UNMANAGED`]).
pub fn missing_service_role_detail(ce_type: &str, requested: Option<&str>) -> Option<&'static str> {
    created_service_role(ce_type, requested.map(str::to_string))
        .is_none()
        .then_some(SERVICE_ROLE_REQUIRED_FOR_UNMANAGED)
}
