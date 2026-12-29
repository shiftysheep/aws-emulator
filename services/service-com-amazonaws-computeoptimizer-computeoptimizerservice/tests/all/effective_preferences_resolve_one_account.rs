// SPDX-License-Identifier: CC0-1.0

//! WHICH account's resource `GetEffectiveRecommendationPreferences` resolves preferences for,
//! and what that answer does NOT depend on.
//!
//! The rule under test: a reader whose modelled input carries no `accountIds` — this service's
//! one mechanism for naming another account (`GetEC2InstanceRecommendations$accountIds`, "use
//! this parameter to specify the member account for which you want to return \<resource\>
//! recommendations") — is asked about the caller's OWN account, so a resource ARN whose account
//! field names any other account is refused with the service's cross-account message, while an
//! ARN of the caller's own account is answered with the preferences the store holds for it.
//! `GetEffectiveRecommendationPreferences$resourceArn` is such a reader: its input carries the
//! ARN alone.
//!
//! That rule rests on the REQUEST, not on what AWS Organizations records for the caller. The
//! rows below therefore cross the organization recorded for the caller (none, one member
//! account, several) with the account a `resourceArn` names (the caller's own, each recorded
//! member account, and well-formed ids the organization does not hold) and with both ARN forms
//! the member takes ("Only EC2 instance and Auto Scaling group ARNs are currently supported"):
//! the very emulator that reports its organization's member accounts through
//! `GetEnrollmentStatusesForOrganization` still refuses a member account's resource ARN here,
//! and still answers the caller's own resource out of the record stored for it.
//!
//! Every call goes through the shared wire harness (`tests/all/harness.rs`), i.e. the same
//! `MultiServiceRouter::dispatch` the emulator's front door uses, so what these tests prove is
//! what a client sees. `tests/all/cross_account_resource_arns.rs` pins the same refusal across
//! every reader of this service that takes a resource ARN.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    MemberAccountEnrollment, RESOURCE_TYPE_AUTO_SCALING_GROUP, RESOURCE_TYPE_EC2_INSTANCE,
    SCOPE_ACCOUNT_ID, SCOPE_RESOURCE_ARN,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator_with_engine, error_code, opt_in, put_preference, record_organization, ACCOUNT,
    REGION,
};

/// The refusal a request about another account is answered with: the constant this service's
/// readers record for the condition, which names neither the member nor the account — it states
/// the permission that is missing and how an organization account gets it.
const CROSS_ACCOUNT_MESSAGE: &str = "Invalid permission to access another account. If this \
     is an organization account, request the management account to enable service access.";

/// The `LookBackPeriodPreference` the rows store for the caller's own account, so the answer a
/// resource of that account gets is read out of the store rather than being the value every
/// resource would get anyway. One of the model's own `LookBackPeriodPreference` values, and not
/// the one the service applies when no record sets it ("when this preference isn't specified, we
/// use the default value DAYS_14").
const STORED_PERIOD: &str = "DAYS_93";

/// One organization AWS Organizations records for the caller: the member accounts it holds.
struct OrganizationRow {
    case: &'static str,
    members: &'static [&'static str],
}

/// The organizations the rule must hold over: the standalone account this emulator starts as,
/// a management account of a one-member organization, and one of a larger organization.
const ORGANIZATIONS: [OrganizationRow; 3] = [
    OrganizationRow {
        case: "no organization recorded at all",
        members: &[],
    },
    OrganizationRow {
        case: "an organization holding one member account",
        members: &["200000000001"],
    },
    OrganizationRow {
        case: "an organization holding three member accounts",
        members: &["200000000001", "200000000002", "200000000003"],
    },
];

/// Well-formed 12-digit account ids no row records as a member: the documentation's own example
/// account, an id one digit from the emulator's own, and the extremes of the 12-digit range.
const ACCOUNTS_OUTSIDE_THE_ORGANIZATION: [&str; 4] = [
    "111122223333",
    "123456789012",
    "000000000001",
    "999999999999",
];

/// An EC2 instance ARN of `account_id` — one of the two forms `resourceArn` accepts.
fn instance_arn_of(account_id: &str) -> String {
    format!("arn:aws:ec2:{REGION}:{account_id}:instance/i-0123456789abcdef0")
}

/// An Auto Scaling group ARN of `account_id` — the other accepted form.
fn group_arn_of(account_id: &str) -> String {
    format!(
        "arn:aws:autoscaling:{REGION}:{account_id}:autoScalingGroup:\
         12345678-1234-1234-1234-123456789012:autoScalingGroupName/web-tier"
    )
}

/// The scope a record covering the caller's own INSTANCE is stored at: an account-level record,
/// which covers that account's instances.
fn account_scope(_own_arn: &str) -> Value {
    json!({"name": SCOPE_ACCOUNT_ID, "value": ACCOUNT})
}

/// The scope a record covering the caller's own GROUP is stored at: "you cannot create a
/// recommendation preference for an Auto Scaling Group with the Organization or AccountId scope
/// name", so a group's record is the resource-level one its own ARN names.
fn resource_scope(own_arn: &str) -> Value {
    json!({"name": SCOPE_RESOURCE_ARN, "value": own_arn})
}

/// One ARN form the member takes: the resource type it names, the ARN of an account, and the
/// scope a record covering the caller's own resource of that type is stored at.
struct ArnForm {
    case: &'static str,
    resource_type: &'static str,
    arn_of: fn(&str) -> String,
    scope_of: fn(&str) -> Value,
}

/// Both ARN forms the member takes.
const ARN_FORMS: [ArnForm; 2] = [
    ArnForm {
        case: "an EC2 instance ARN",
        resource_type: RESOURCE_TYPE_EC2_INSTANCE,
        arn_of: instance_arn_of,
        scope_of: account_scope,
    },
    ArnForm {
        case: "an Auto Scaling group ARN",
        resource_type: RESOURCE_TYPE_AUTO_SCALING_GROUP,
        arn_of: group_arn_of,
        scope_of: resource_scope,
    },
];

/// Ask for the preferences in force for one resource.
async fn effective(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    call(
        router,
        "GetEffectiveRecommendationPreferences",
        json!({"resourceArn": resource_arn}),
    )
    .await
}

/// The member accounts `GetEnrollmentStatusesForOrganization` reports for the caller, in the
/// order reported — the read that shows WHICH organization this emulator records.
async fn reported_member_accounts(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "GetEnrollmentStatusesForOrganization", json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the recorded organization's statuses are readable, got {status}: {body}"
    );
    body["accountEnrollmentStatuses"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a list of accountEnrollmentStatuses, got {body}")
        })
        .iter()
        .map(|row| row["accountId"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The preferences in force for a resource are resolved for the caller's own account alone: an
/// ARN of that account is answered out of the record stored for it, and an ARN of ANY other
/// account — a member account of the organization this emulator records included — is refused
/// with the service's cross-account message, whatever organization is recorded for the caller.
#[tokio::test]
async fn the_preferences_of_a_resource_are_resolved_for_the_callers_own_account_alone() {
    for row in &ORGANIZATIONS {
        // A fresh emulator per row, carrying exactly the organization the row records: the
        // membership is AWS Organizations' own record, which no operation of this API creates.
        let (router, engine) = emulator_with_engine();
        if !row.members.is_empty() {
            let members: Vec<MemberAccountEnrollment> = row
                .members
                .iter()
                .map(|account_id| MemberAccountEnrollment::new(account_id))
                .collect();
            record_organization(&engine, &members);
        }
        opt_in(&router).await;

        // What the row records is observable through this very emulator: a management account
        // reads one row per member account its organization holds, so nothing asserted below
        // can rest on the service recording no organization.
        if !row.members.is_empty() {
            let reported = reported_member_accounts(&router, row.case).await;
            assert_eq!(
                reported,
                row.members
                    .iter()
                    .map(|account_id| (*account_id).to_string())
                    .collect::<Vec<String>>(),
                "case {:?}: expected the recorded member accounts, got {reported:?}",
                row.case
            );
        }

        for form in &ARN_FORMS {
            // A record covering the caller's OWN resource, so the answer below is the stored
            // one rather than the value every resource would get anyway.
            let own = (form.arn_of)(ACCOUNT);
            put_preference(
                &router,
                &json!({
                    "resourceType": form.resource_type,
                    "scope": (form.scope_of)(&own),
                    "lookBackPeriod": STORED_PERIOD,
                }),
            )
            .await;

            let case = format!("{}: {} of the caller's own account", row.case, form.case);
            let (status, body) = effective(&router, &own).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a resource of the caller's own account is answered, got \
                 {status}: {body}"
            );
            assert_eq!(
                body["lookBackPeriod"],
                json!(STORED_PERIOD),
                "case {case:?}: expected the stored period {STORED_PERIOD} in force, got {body}"
            );

            // Every other account: each member account the row records, and ids its
            // organization does not hold.
            for account_id in row
                .members
                .iter()
                .copied()
                .chain(ACCOUNTS_OUTSIDE_THE_ORGANIZATION)
            {
                let case = format!("{}: {} of {account_id}", row.case, form.case);
                let (status, body) = effective(&router, &(form.arn_of)(account_id)).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: a resource of another account is refused, got {status}: \
                     {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "InvalidParameterValueException",
                    "case {case:?}: expected InvalidParameterValueException, got {body}"
                );
                assert_eq!(
                    body["message"].as_str().unwrap_or_default(),
                    CROSS_ACCOUNT_MESSAGE,
                    "case {case:?}: expected the cross-account refusal, got {body}"
                );
                assert!(
                    body["lookBackPeriod"].is_null(),
                    "case {case:?}: a refused request reports no preference, got {body}"
                );
            }
        }
    }
}
