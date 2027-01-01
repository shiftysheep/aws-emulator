// SPDX-License-Identifier: CC0-1.0

//! The service-linked role an Auto Scaling group calls other Amazon Web Services under.
//!
//! "The Amazon Resource Name (ARN) of the service-linked role that the Auto Scaling group
//! uses to call other Amazon Web Services service on your behalf. By default, Amazon EC2
//! Auto Scaling uses a service-linked role named `AWSServiceRoleForAutoScaling`, which it
//! creates if it does not exist" (`CreateAutoScalingGroupType$ServiceLinkedRoleARN`): a
//! group is BOUND to a role when it is created, whether the request named one or not, so
//! the role in force is a value this service decides at create time and every read of the
//! group reports — never an absent member.
//!
//! The ARN is built from IAM's OWN spelling of a service-linked role — the path IAM
//! reserves for one, followed by the service principal and the role name IAM publishes for
//! that principal — so the role the group names is the role IAM itself reports under that
//! name rather than a second spelling of it.

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

/// The service principal Amazon EC2 Auto Scaling acts under, which the role a group is
/// bound to by default is linked to.
pub const SERVICE_PRINCIPAL: &str = "autoscaling.amazonaws.com";

/// The name of that role, as this service's own model publishes it: "a service-linked role
/// named `AWSServiceRoleForAutoScaling`" (`CreateAutoScalingGroupType$ServiceLinkedRoleARN`).
///
/// Only the fallback: the name is looked up in IAM's own catalog of published
/// service-linked role names first, so the two cannot disagree.
pub const DEFAULT_ROLE_NAME: &str = "AWSServiceRoleForAutoScaling";

/// The ARN of the service-linked role a group is bound to when the request that created it
/// named none.
///
/// A pure function of the account and the principal: the role AWS publishes for this service
/// under the path IAM reserves for one. The role itself is ESTABLISHED by the create that
/// falls back to it ([`ensure_default_role`]) — "which it creates if it does not exist".
pub fn default_arn() -> String {
    let role_name =
        iam::published_service_linked_role_name(SERVICE_PRINCIPAL).unwrap_or(DEFAULT_ROLE_NAME);
    iam::role_arn(&iam::service_linked_role_path(SERVICE_PRINCIPAL), role_name)
}

/// The role a group is bound to for a request that named `requested`: the one it named,
/// or the account's default service-linked role ([`default_arn`]) when it named none.
pub fn bound_arn(requested: Option<String>) -> String {
    requested.unwrap_or_else(default_arn)
}

/// Establish this service's service-linked role in the account's IAM, unless the account
/// already holds a role under that name.
///
/// "By default, Amazon EC2 Auto Scaling uses a service-linked role named
/// `AWSServiceRoleForAutoScaling`, which it CREATES IF IT DOES NOT EXIST"
/// (`CreateAutoScalingGroupType$ServiceLinkedRoleARN`): a service-linked role exists in an
/// account only once its service has created it there, so the create that binds a group to
/// that role is what brings it into existence — otherwise the group would report the ARN of a
/// role IAM holds nothing under.
///
/// Filed through IAM's OWN create of a service-linked role (`iam::insert_service_linked_role`,
/// what that service's `CreateServiceLinkedRole` calls), so the record is the one that
/// operation would have written: the reserved path of the principal, the trust policy that
/// lets it assume the role, and the policy the service controls it through. A role the account
/// already holds under that name is left exactly as it stands.
///
/// Call it with THIS service's store NOT held: it takes IAM's. It does nothing when the shared
/// engine bears no IAM store, when the account already holds the role, or when the account is
/// at IAM's own role quota, where a create would have been refused too.
pub fn ensure_default_role<Eng: Send + Sync + 'static>(engine: &Eng) {
    let role_name =
        iam::published_service_linked_role_name(SERVICE_PRINCIPAL).unwrap_or(DEFAULT_ROLE_NAME);
    let Some(iam_state) = iam::service_state(engine) else {
        return;
    };
    let mut store = iam_state.lock();
    if store.roles.contains_key(&iam::name_key(role_name))
        || store.roles.len() >= iam::MAX_ROLES_PER_ACCOUNT
    {
        return;
    }
    let role = iam::insert_service_linked_role(&mut store, SERVICE_PRINCIPAL, role_name, None);
    ::tracing::debug!(
        role_arn = %role.arn,
        "the service-linked role this account's groups run under was created"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the role a group runs under by default EXISTS in IAM once a create has fallen
    /// back to it, under the name and path IAM publishes for this service's principal — and a
    /// second create establishes no second role.
    #[test]
    fn the_default_role_is_established_once_in_iams_own_store() {
        let engine = ::engine::InMemoryEngine::new();
        let held = || {
            iam::service_state(&engine)
                .expect("IAM has a store in this engine")
                .lock()
                .roles
                .get(&iam::name_key(DEFAULT_ROLE_NAME))
                .map(|role| (role.arn.clone(), role.path.clone(), role.role_id.clone()))
        };
        assert_eq!(
            held(),
            None,
            "case before any create: expected the account to hold no such role, got {:?}",
            held()
        );

        ensure_default_role(&engine);
        let created = held().expect("the create establishes the role");
        assert_eq!(
            created.0,
            default_arn(),
            "case after the create: expected the ARN a group reports, got {:?}",
            created.0
        );
        assert_eq!(
            created.1,
            iam::service_linked_role_path(SERVICE_PRINCIPAL),
            "case after the create: expected the reserved path, got {:?}",
            created.1
        );

        ensure_default_role(&engine);
        assert_eq!(
            held(),
            Some(created.clone()),
            "case a second create: expected the role established once to be left as it \
             stands, got {:?}",
            held()
        );
    }
}
