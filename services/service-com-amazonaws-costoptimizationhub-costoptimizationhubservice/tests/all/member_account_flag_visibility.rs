// SPDX-License-Identifier: CC0-1.0

//! Which callers `ListEnrollmentStatuses` reports `includeMemberAccounts` to,
//! driven end-to-end over the wire (`awsJson1_0`) through the same
//! multi-service router the emulator boots.
//!
//! The rule under test: `includeMemberAccounts` answers for the enrollment of
//! the ORGANIZATION's member accounts
//! (`smithy_query(query="doc", shape="ListEnrollmentStatusesResponse",
//! member="includeMemberAccounts")`: "The enrollment status of all member
//! accounts in the organization if the account is the management account or
//! delegated administrator"), so it is reported to a caller that HAS the
//! organization's view of those accounts alone — the same fact this service
//! admits or refuses an organization-scoped read on — and the response to every
//! other caller leaves the member out.
//!
//! The rows span what the rule generalises over: the caller's role in the
//! organization the store records (none recorded at all, which is the state
//! every client of a freshly booted emulator meets; an organization ANOTHER
//! account manages; and the caller managing it), crossed with every value the
//! flag is stored at — asked for, declined, the request that omits it, and the
//! record of an account that never called the write — and with each form of the
//! read that is served to that caller.

use serde_json::{json, Value};
use service_com_amazonaws_costoptimizationhub_costoptimizationhubservice as cost_optimization_hub;
use smithy_server_runtime::MultiServiceRouter;

use crate::cost_optimization_hub::{
    call, error_code, listed, ok, organization_view_denial_for, router_with_store, Store,
    OTHER_MANAGEMENT_ACCOUNT,
};

/// The statuses `UpdateEnrollmentStatus` accepts on the wire, read from the
/// service rather than copied here (`state::ENROLLMENT_STATUS_WIRE_VALUES`).
use cost_optimization_hub::state::ENROLLMENT_STATUS_WIRE_VALUES;

/// How the caller stands in the organization the store records, as the store's
/// own `organization_management_account_id` expresses it.
fn roles() -> Vec<(&'static str, Option<String>)> {
    vec![
        ("no organization recorded", None),
        (
            "the organization is another account's",
            Some(OTHER_MANAGEMENT_ACCOUNT.to_string()),
        ),
        (
            "the caller manages the organization",
            Some(engine::emulator_account_id().to_string()),
        ),
    ]
}

/// Record the caller's role in the store behind a router.
fn record_role(store: &Store, management: Option<String>) {
    store.lock().organization_management_account_id = management;
}

/// The reads served to EVERY caller — the ones whose scope reaches no further
/// than the caller's own account, so none of them is refused whatever the
/// caller's role is.
fn own_account_reads() -> Vec<(&'static str, Value)> {
    vec![
        ("includeOrganizationInfo omitted", json!({})),
        (
            "includeOrganizationInfo false",
            json!({"includeOrganizationInfo": false}),
        ),
        (
            "accountId naming the caller",
            json!({"accountId": engine::emulator_account_id()}),
        ),
        (
            "maxResults beside the caller's own account",
            json!({"includeOrganizationInfo": false, "maxResults": 1}),
        ),
    ]
}

/// The member as a response carries it: `Some(flag)` where it is reported,
/// `None` where the response leaves it out.
fn reported(payload: &Value) -> Option<bool> {
    payload["includeMemberAccounts"].as_bool()
}

/// Every caller is reported the member exactly when it has the organization's
/// view of the member accounts the member is about — whatever the flag is
/// stored at, and in every form of the read served to it.
#[tokio::test]
async fn the_member_account_flag_is_reported_to_the_organizations_management_account_alone() {
    // (the flag as the write asks for it, the value it stores)
    let writes: [(Option<bool>, bool); 3] = [(Some(true), true), (Some(false), false), (None, false)];

    for (role, management) in roles() {
        let manages = management.as_deref() == Some(engine::emulator_account_id());
        for status in ENROLLMENT_STATUS_WIRE_VALUES {
            for (asked, stored) in writes {
                let case = format!("{role}, status {status}, includeMemberAccounts {asked:?}");
                let (router, store) = router_with_store();
                record_role(&store, management.clone());

                let mut request = json!({"status": status});
                if let Some(asked) = asked {
                    request["includeMemberAccounts"] = json!(asked);
                }
                ok(&router, "UpdateEnrollmentStatus", &request).await;

                for (form, read) in own_account_reads() {
                    let payload = ok(&router, "ListEnrollmentStatuses", &read).await;
                    let expected = manages.then_some(stored);
                    assert_eq!(
                        reported(&payload),
                        expected,
                        "case {case}, read {form}: expected includeMemberAccounts \
                         {expected:?}, got {payload}"
                    );
                }
            }
        }
    }
}

/// An account that never wrote its enrollment is reported no flag either: the
/// store holds no member-account preference for it, so there is nothing to
/// report even where the caller manages the organization.
#[tokio::test]
async fn an_account_that_never_enrolled_is_reported_no_flag() {
    for (role, management) in roles() {
        let (router, store) = router_with_store();
        record_role(&store, management);

        for (form, read) in own_account_reads() {
            let payload = ok(&router, "ListEnrollmentStatuses", &read).await;
            assert_eq!(
                reported(&payload),
                None,
                "case {role}, read {form}: expected no includeMemberAccounts before any \
                 write, got {payload}"
            );
            // The record itself is still reported: it is the FLAG that is
            // absent, not the account's enrollment status.
            let answered = listed(&payload);
            assert_eq!(
                answered,
                vec![(
                    engine::emulator_account_id().to_string(),
                    "Inactive".to_string()
                )],
                "case {role}, read {form}: expected the caller's own record, got \
                 {answered:?} in {payload}"
            );
        }
    }
}

/// The gate is on what the read REPORTS, not on what the write stored: a caller
/// that is not the management account still has its flag recorded, and the same
/// read reports it once the store records that caller as managing the
/// organization.
#[tokio::test]
async fn the_stored_flag_survives_a_read_that_does_not_report_it() {
    for asked in [true, false] {
        let case = format!("includeMemberAccounts {asked}");
        let (router, store) = router_with_store();
        record_role(&store, Some(OTHER_MANAGEMENT_ACCOUNT.to_string()));

        ok(
            &router,
            "UpdateEnrollmentStatus",
            &json!({"status": "Active", "includeMemberAccounts": asked}),
        )
        .await;
        let payload = ok(
            &router,
            "ListEnrollmentStatuses",
            &json!({"includeOrganizationInfo": false}),
        )
        .await;
        assert_eq!(
            reported(&payload),
            None,
            "case {case}: expected the member left out for a member account, got {payload}"
        );

        // The same store, the same record, the caller now managing the
        // organization the member is about.
        record_role(&store, Some(engine::emulator_account_id().to_string()));
        let payload = ok(
            &router,
            "ListEnrollmentStatuses",
            &json!({"includeOrganizationInfo": false}),
        )
        .await;
        assert_eq!(
            reported(&payload),
            Some(asked),
            "case {case}: expected the stored flag reported to the management account, \
             got {payload}"
        );
    }
}

/// One answer never both reports the member accounts are included and refuses
/// the caller their view: the caller the organization read is refused to is the
/// caller the member is left out for, and the caller reported the member is the
/// one the organization read is served to.
#[tokio::test]
async fn the_member_is_reported_to_exactly_the_caller_the_organization_view_is_served_to() {
    for (role, management) in roles() {
        let manages = management.as_deref() == Some(engine::emulator_account_id());
        let (router, store) = router_with_store();
        record_role(&store, management);

        ok(
            &router,
            "UpdateEnrollmentStatus",
            &json!({"status": "Active", "includeMemberAccounts": true}),
        )
        .await;

        let served = organization_view_served(&router, role).await;
        assert_eq!(
            served, manages,
            "case {role}: expected the organization view served {manages}, got {served}"
        );

        let payload = ok(
            &router,
            "ListEnrollmentStatuses",
            &json!({"includeOrganizationInfo": false}),
        )
        .await;
        assert_eq!(
            reported(&payload),
            manages.then_some(true),
            "case {role}: expected the member reported to exactly the caller the \
             organization view is served to, got {payload}"
        );
    }
}

/// Whether the organization view of the enrollment statuses is served to this
/// caller: served, or refused with the service's one wording of that refusal.
async fn organization_view_served(router: &MultiServiceRouter, case: &str) -> bool {
    let (status, payload) = call(
        router,
        "ListEnrollmentStatuses",
        &json!({"includeOrganizationInfo": true}),
    )
    .await;
    if status == 200 {
        return true;
    }
    assert_eq!(
        status, 403,
        "case {case}: expected the organization view served or refused 403, got {status} \
         with {payload}"
    );
    let code = error_code(&payload);
    assert_eq!(
        code, "AccessDeniedException",
        "case {case}: expected AccessDeniedException, got {code:?} in {payload}"
    );
    let expected = organization_view_denial_for("ListEnrollmentStatuses");
    assert_eq!(
        payload["message"].as_str(),
        Some(expected.as_str()),
        "case {case}: expected the service's organization-view refusal, got {payload}"
    );
    false
}
