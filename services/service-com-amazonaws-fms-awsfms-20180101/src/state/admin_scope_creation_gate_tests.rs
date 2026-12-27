// SPDX-License-Identifier: CC0-1.0

//! Tests for the agreement between what the administrative scope in force lets
//! the caller CREATE and what that same scope REPORTS about the resource once it
//! is stored.
//!
//! The rule, asserted over a table rather than one request: a create is refused
//! exactly when the resource it would mint is one the governing scope reports
//! out of its administrative scope — the status whose own documentation is "the
//! administrator can view … but they can't edit or delete" — because an
//! `AdminScope` says what its administrator may do with a resource before the
//! resource exists as much as after (`RegionScope` names the Regions it "can
//! perform actions in", `PolicyTypeScope` the policy types it "can create and
//! manage"). So the store can never come to hold a resource its own creator may
//! neither edit nor delete, whichever kind of resource and whichever grant the
//! scope withholds.
//!
//! Both kinds of resource whose status an administrative scope decides are
//! covered — a resource set, whose status follows the Region scope alone, and a
//! policy, whose status follows the Region scope and the policy-type scope — and
//! the policy rows span the model's whole `SecurityServiceType` catalog
//! ([`crate::ops::types::SECURITY_SERVICE_TYPE_VALUES`]) rather than a chosen
//! type.
//!
//! These assert the STORE rule the handlers answer from; what a client sees on
//! the wire is the crate's own end-to-end suites
//! (`tests/all/resource_set_mutation_admin_scope.rs`,
//! `tests/all/policy_mutation_admin_scope.rs`).

use super::*;
use crate::ops::types::SecurityServicePolicyData;

/// The Regions the rule is asserted over: the two the crate's suites otherwise
/// use, plus two that no scope row below lists, so the table generalises over
/// Regions rather than over the ones the scopes happen to name.
const REGIONS: &[&str] = &["us-east-1", "eu-central-1", "ap-south-1", "us-gov-west-1"];

/// One row of the administrative-scope table: the scope the calling account
/// holds, and which Regions and policy types that scope covers, each stated from
/// the member's own documented reading.
struct ScopeCase {
    name: &'static str,
    scope: AdminScope,
    manages_region: fn(&str) -> bool,
    manages_policy_type: fn(&str) -> bool,
}

/// An `AdminScope` carrying the Region and policy-type scopes under test, with
/// the account scope a delegated administrator holds beside them.
fn admin_scope(
    region_scope: Option<RegionScope>,
    policy_type_scope: Option<PolicyTypeScope>,
) -> AdminScope {
    AdminScope {
        account_scope: Some(AccountScope {
            all_accounts_enabled: true,
            ..Default::default()
        }),
        organizational_unit_scope: None,
        region_scope,
        policy_type_scope,
    }
}

/// The scopes the rule is asserted over: the all-enabled and the listed form of
/// each member, each member absent, and a listed form that lists nothing.
fn scope_cases() -> Vec<ScopeCase> {
    vec![
        ScopeCase {
            name: "all-regions-and-all-policy-types",
            scope: admin_scope(
                Some(RegionScope {
                    all_regions_enabled: true,
                    ..Default::default()
                }),
                Some(PolicyTypeScope {
                    all_policy_types_enabled: true,
                    ..Default::default()
                }),
            ),
            manages_region: |_| true,
            // "Allows the specified Firewall Manager administrator to manage all
            // Firewall Manager policy types, except for third-party policy
            // types" (`PolicyTypeScope$AllPolicyTypesEnabled`).
            manages_policy_type: |policy_type| {
                policy_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL
            },
        },
        ScopeCase {
            name: "two-listed-regions-and-all-policy-types",
            scope: admin_scope(
                Some(RegionScope {
                    regions: Some(vec!["us-east-1".to_string(), "eu-central-1".to_string()]),
                    ..Default::default()
                }),
                Some(PolicyTypeScope {
                    all_policy_types_enabled: true,
                    ..Default::default()
                }),
            ),
            manages_region: |region| region == "us-east-1" || region == "eu-central-1",
            manages_policy_type: |policy_type| {
                policy_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL
            },
        },
        ScopeCase {
            name: "one-listed-region-and-one-listed-policy-type",
            scope: admin_scope(
                Some(RegionScope {
                    regions: Some(vec!["ap-south-1".to_string()]),
                    ..Default::default()
                }),
                Some(PolicyTypeScope {
                    policy_types: Some(vec!["WAFV2".to_string()]),
                    ..Default::default()
                }),
            ),
            manages_region: |region| region == "ap-south-1",
            manages_policy_type: |policy_type| policy_type == "WAFV2",
        },
        ScopeCase {
            name: "no-region-scope",
            scope: admin_scope(
                None,
                Some(PolicyTypeScope {
                    all_policy_types_enabled: true,
                    ..Default::default()
                }),
            ),
            // A scope that configures no `RegionScope` has been granted no
            // Region, so it covers none.
            manages_region: |_| false,
            manages_policy_type: |policy_type| {
                policy_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL
            },
        },
        ScopeCase {
            name: "a-region-scope-listing-nothing",
            scope: admin_scope(
                Some(RegionScope {
                    regions: Some(Vec::new()),
                    ..Default::default()
                }),
                Some(PolicyTypeScope {
                    all_policy_types_enabled: true,
                    ..Default::default()
                }),
            ),
            manages_region: |_| false,
            manages_policy_type: |policy_type| {
                policy_type != SECURITY_SERVICE_THIRD_PARTY_FIREWALL
            },
        },
        ScopeCase {
            name: "all-regions-and-no-policy-type-scope",
            scope: admin_scope(
                Some(RegionScope {
                    all_regions_enabled: true,
                    ..Default::default()
                }),
                None,
            ),
            manages_region: |_| true,
            // A scope that configures no `PolicyTypeScope` has been granted no
            // policy type, so it manages none.
            manages_policy_type: |_| false,
        },
    ]
}

/// A store in which the calling account holds `scope` as a delegated
/// administrator, in the phase `status` — only `ONBOARDING_COMPLETE` puts a
/// recorded scope in force ([`ComAmazonawsFmsAwsfms20180101State::governing_admin_scope`]).
///
/// The record is written with no pending transition, so nothing here waits on a
/// clock: the phase under test is the one the record already carries.
fn store_with(
    scope: AdminScope,
    status: &str,
    now: SystemTime,
) -> ComAmazonawsFmsAwsfms20180101State {
    let account_id = ::engine::emulator_account_id().to_string();
    let mut store = ComAmazonawsFmsAwsfms20180101State::default();
    store.organization_admins.insert(
        account_id.clone(),
        OrganizationAdminRecord {
            account_id,
            admin_scope: scope,
            status: status.to_string(),
            settles_to: None,
            settles_at: None,
            onboarded_at: now,
            updated_at: now,
        },
    );
    store
}

/// A stored resource set living in `region`, which is the only thing about it
/// the status derivation reads.
fn resource_set_record(region: &str) -> ResourceSetRecord {
    ResourceSetRecord {
        id: "Abc123".to_string(),
        arn: resource_set_arn(region, "Abc123"),
        region: region.to_string(),
        update_token: "token".to_string(),
        resource_set: ResourceSet {
            name: "set".to_string(),
            resource_type_list: vec!["AWS::EC2::VPC".to_string()],
            ..Default::default()
        },
        tags: Vec::new(),
        resources: BTreeSet::new(),
        created_at: SystemTime::UNIX_EPOCH,
        updated_at: SystemTime::UNIX_EPOCH,
    }
}

/// A stored policy of `security_service_type` living in `region`, which are the
/// only two things about it the status derivation reads.
fn policy_record(security_service_type: &str, region: &str) -> PolicyRecord {
    PolicyRecord {
        policy_id: "00000000-0000-0000-0000-000000000000".to_string(),
        policy_arn: policy_arn(region, "00000000-0000-0000-0000-000000000000"),
        region: region.to_string(),
        update_token: "token".to_string(),
        policy: Policy {
            policy_name: "policy".to_string(),
            security_service_policy_data: SecurityServicePolicyData {
                r#type: security_service_type.to_string(),
                ..Default::default()
            },
            ..Default::default()
        },
        tags: Vec::new(),
        created_at: SystemTime::UNIX_EPOCH,
        updated_at: SystemTime::UNIX_EPOCH,
    }
}

/// A resource set is refused creation in exactly the Regions in which a stored
/// one would be reported out of the administrative scope in force — so no create
/// can leave behind a set its own creator may neither edit nor delete.
#[test]
fn a_resource_set_is_refused_creation_exactly_where_a_stored_one_is_out_of_scope() {
    let now = SystemTime::UNIX_EPOCH;
    for case in scope_cases() {
        let store = store_with(
            case.scope.clone(),
            ORGANIZATION_STATUS_ONBOARDING_COMPLETE,
            now,
        );
        for region in REGIONS {
            let row = format!("{}/{region}", case.name);
            let refusal = store.resource_set_creation_refusal(region, now);
            let status = store.resource_set_status(&resource_set_record(region), now);
            let out_of_scope = status == RESOURCE_SET_STATUS_OUT_OF_ADMIN_SCOPE;
            assert_eq!(
                refusal.is_some(),
                out_of_scope,
                "case {row:?}: a create must be refused exactly when a stored resource set is \
                 reported {RESOURCE_SET_STATUS_OUT_OF_ADMIN_SCOPE}; the status is {status:?} and \
                 the refusal is {refusal:?}"
            );
            assert_eq!(
                out_of_scope,
                !(case.manages_region)(region),
                "case {row:?}: the Region scope alone decides a resource set's status, got \
                 {status:?}"
            );
            if let Some(refusal) = refusal {
                let message = refusal.message.unwrap_or_default();
                for named in [
                    ::engine::emulator_account_id().to_string(),
                    format!("the Region {region}"),
                ] {
                    assert!(
                        message.contains(&named),
                        "case {row:?}: the refusal must name {named:?}, got {message:?}"
                    );
                }
            }
        }
    }
}

/// The same rule for a policy, over every `SecurityServiceType` the model
/// declares: a policy is refused creation in exactly the (policy type, Region)
/// pairs in which a stored one would be reported out of the scope in force.
#[test]
fn a_policy_is_refused_creation_exactly_where_a_stored_one_is_out_of_scope() {
    let now = SystemTime::UNIX_EPOCH;
    for case in scope_cases() {
        let store = store_with(
            case.scope.clone(),
            ORGANIZATION_STATUS_ONBOARDING_COMPLETE,
            now,
        );
        for security_service_type in crate::ops::types::SECURITY_SERVICE_TYPE_VALUES {
            for region in REGIONS {
                let row = format!("{}/{security_service_type}/{region}", case.name);
                let refusal = store.policy_creation_refusal(security_service_type, region, now);
                let status = store.policy_status(&policy_record(security_service_type, region), now);
                let out_of_scope = status == POLICY_STATUS_OUT_OF_ADMIN_SCOPE;
                assert_eq!(
                    refusal.is_some(),
                    out_of_scope,
                    "case {row:?}: a create must be refused exactly when a stored policy is \
                     reported {POLICY_STATUS_OUT_OF_ADMIN_SCOPE}; the status is {status:?} and the \
                     refusal is {refusal:?}"
                );
                assert_eq!(
                    out_of_scope,
                    !((case.manages_region)(region)
                        && (case.manages_policy_type)(security_service_type)),
                    "case {row:?}: both grants decide a policy's status, got {status:?}"
                );
            }
        }
    }
}

/// A recorded scope that is not IN FORCE gates nothing: while the onboarding it
/// was recorded by is still in flight, the caller administers the organization
/// as its default administrator — a scope nothing narrows — so every resource
/// set and every policy is reported in scope and no create is refused.
#[test]
fn a_scope_that_is_not_in_force_refuses_no_create() {
    let now = SystemTime::UNIX_EPOCH;
    for case in scope_cases() {
        for status in [
            ORGANIZATION_STATUS_ONBOARDING,
            ORGANIZATION_STATUS_OFFBOARDING,
            ORGANIZATION_STATUS_OFFBOARDING_COMPLETE,
        ] {
            let store = store_with(case.scope.clone(), status, now);
            for region in REGIONS {
                let row = format!("{}/{status}/{region}", case.name);
                let refusal = store.resource_set_creation_refusal(region, now);
                assert!(
                    refusal.is_none(),
                    "case {row:?}: a scope that is not in force must refuse no resource set \
                     create, got {refusal:?}"
                );
                assert_eq!(
                    store.resource_set_status(&resource_set_record(region), now),
                    RESOURCE_SET_STATUS_ACTIVE,
                    "case {row:?}: with no scope in force every resource set is in the default \
                     administrator's full scope"
                );
                for security_service_type in crate::ops::types::SECURITY_SERVICE_TYPE_VALUES {
                    let refusal = store.policy_creation_refusal(security_service_type, region, now);
                    assert!(
                        refusal.is_none(),
                        "case {row:?}/{security_service_type}: a scope that is not in force must \
                         refuse no policy create, got {refusal:?}"
                    );
                    assert_eq!(
                        store.policy_status(&policy_record(security_service_type, region), now),
                        POLICY_STATUS_ACTIVE,
                        "case {row:?}/{security_service_type}: with no scope in force every policy \
                         is in the default administrator's full scope"
                    );
                }
            }
        }
    }
}
