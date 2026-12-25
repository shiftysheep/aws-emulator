// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the organization membership `PutAdminAccount` requires
//! of the account it onboards as a Firewall Manager administrator.
//!
//! RULE: a request member documented to name an account of the caller's
//! organization — `PutAdminAccountRequest$AdminAccount`: "The account must be a
//! member of the organization that was onboarded to Firewall Manager by
//! AssociateAdminAccount" (`smithy_query(query="doc",
//! shape="com.amazonaws.fms#PutAdminAccountRequest", member="AdminAccount")`) —
//! is resolved against the accounts AWS Organizations records as belonging to
//! that organization, and an account the organization does not hold is refused
//! with the modelled `InvalidInputException` naming the member and the account,
//! with nothing written for it; an account the organization DOES hold is
//! onboarded and reported back.
//!
//! Membership is Organizations' own per-account state, so these tests seed it in
//! THAT service's store on the shared engine — the way this service's handlers
//! read it, through the helpers of the parent suite — and drive every assertion
//! over the awsJson1_1 wire.
//!
//! The rows span what the rule generalises over:
//!
//! * the FORM of the account id, over the modelled `AWSAccountId`
//!   (`smithy_query(query="shape", shape="com.amazonaws.fms#AWSAccountId")`:
//!   `^[0-9]+$`, length 1..1024) — the shortest value the constraint admits, a
//!   12-digit id, one a single digit away from a member's, one longer than an
//!   account id ever is, and the longest value the constraint admits — on BOTH
//!   sides of the rule: the accounts the organization holds as well as the ones
//!   it does not;
//! * the Region the request is signed for, which names no account and so decides
//!   nothing;
//! * whether Organizations records an organization for the caller at all: with
//!   none there is no roster for an account to be resolved against, so the write
//!   is answered from this service's own state — the state this test target's
//!   other suites drive.
//!
//! And the admission does not stop at the administrator record: the accounts
//! this store records as the organization's are what `ListMemberAccounts`
//! reports, and together with the roster AWS Organizations holds they are what a
//! discovery request's `MemberAccountIds` is weighed against and what a
//! resource's account field is weighed against when the resource is associated
//! with a resource set — so a refused write leaves the account outside all
//! three, while an account Organizations records as the organization's is inside
//! the latter two whatever this store holds for it
//! ([`an_account_organizations_records_as_a_member_is_served_the_discovery`],
//! [`a_resource_of_an_account_organizations_records_is_associable`]).

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_fms_awsfms_20180101::state;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;
use smithy_server_runtime::MultiServiceRouter;

// The wire harness, the administrator association that onboards the
// organization, the enumeration reader, the administrator write and the
// membership seeding and refusal wording all live in sibling suites of this test
// target, so this one drives the same service through them rather than keeping a
// second copy of any of them.
use crate::admin_account_scopes::put_admin_account;
use crate::admin_accounts_for_organization::list_admins;
use crate::administrator_gated_operations::{associate_admin, error_message};
use crate::management_account_only_calls::{
    non_member_account_refusal, record_member_account, with_organization, OTHER_REGION,
};
use crate::policy_lifecycle::{call, call_in, emulator_with_engine, error_code, ACCOUNT, REGION};

/// The accounts AWS Organizations records as belonging to the organization the
/// caller manages, besides the management account it was created from. They span
/// the forms the modelled `AWSAccountId` admits: two 12-digit ids, the shortest
/// well-formed id, and one longer than an account id ever is.
const MEMBER_ACCOUNTS: [&str; 4] = [
    "222222222222",
    "333333333333",
    "8",
    "123456789012345678901234567890",
];

/// An account the seeded organization holds, used where one row is enough.
const MEMBER_ACCOUNT: &str = MEMBER_ACCOUNTS[0];

/// A 12-digit account id no seeded organization holds, used where one row is
/// enough.
const NON_MEMBER_ACCOUNT: &str = "100000000001";

/// Well-formed `AWSAccountId` values that no seeded organization holds, spanning
/// the same forms: the shortest value the constraint admits, a 12-digit id, an id
/// one digit away from a member's, and the longest value the constraint admits.
fn non_member_accounts() -> Vec<String> {
    vec![
        "9".to_string(),
        NON_MEMBER_ACCOUNT.to_string(),
        "222222222221".to_string(),
        "7".repeat(1024),
    ]
}

/// An `AdminScope` granting management of every account, so an accepted write is
/// observable in what `GetAdminScope` reports back.
fn full_scope() -> Value {
    json!({ "AccountScope": { "AllAccountsEnabled": true } })
}

/// Record an organization the CALLER manages in AWS Organizations, with
/// [`MEMBER_ACCOUNTS`] as its member accounts, and report its whole roster: the
/// management account the organization was created from plus those members.
fn seed_organization(engine: &Arc<engine::InMemoryEngine>) -> Vec<String> {
    with_organization(engine, |store| {
        store.clear_membership();
        store.create_organization(organizations::DEFAULT_FEATURE_SET);
    });
    let mut roster = vec![ACCOUNT.to_string()];
    for account in MEMBER_ACCOUNTS {
        record_member_account(engine, account);
        roster.push(account.to_string());
    }
    roster.sort();
    roster
}

/// The administrator accounts `ListAdminAccountsForOrganization` reports, sorted.
async fn onboarded_administrators(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
) -> Vec<String> {
    let (status, code, reported, next) = list_admins(router, &json!({}), region).await;
    assert_eq!(
        (status, code.as_str()),
        (200, ""),
        "case {case:?}: the management account's enumeration must be served, got {status} / \
         {code:?}"
    );
    assert!(
        next.is_none(),
        "case {case:?}: the administrators of these rows fit one page, got a NextToken"
    );
    let mut accounts: Vec<String> = reported.into_iter().map(|(account, ..)| account).collect();
    accounts.sort();
    accounts
}

/// The accounts `ListMemberAccounts` reports as the organization's, walked page
/// by page so the set does not depend on the page bound.
async fn reported_member_accounts(router: &MultiServiceRouter, case: &str) -> BTreeSet<String> {
    let mut accounts = BTreeSet::new();
    let mut request = json!({ "MaxResults": 2 });
    loop {
        let (status, body) = call(router, "ListMemberAccounts", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListMemberAccounts must answer 200, got {status} with {body}"
        );
        for account in body["MemberAccounts"].as_array().cloned().unwrap_or_default() {
            accounts.insert(account.as_str().unwrap_or_default().to_string());
        }
        match body["NextToken"].as_str() {
            Some(token) => request = json!({ "MaxResults": 2, "NextToken": token }),
            None => break,
        }
    }
    accounts
}

/// An account AWS Organizations does not record as belonging to the caller's
/// organization is refused the administrator write with the modelled
/// `InvalidInputException` — whatever the form of the account id, whichever
/// Region the request is signed for, and however often it is repeated — and
/// nothing is written for it: it is no administrator, the enumeration reports
/// only the administrator the organization really holds, and the organization's
/// accounts do not include it.
#[tokio::test]
async fn an_account_outside_the_organization_is_refused_the_administrator_write() {
    for account in non_member_accounts() {
        for region in [REGION, OTHER_REGION] {
            let (router, engine) = emulator_with_engine();
            let roster = seed_organization(&engine);
            assert!(
                !roster.contains(&account),
                "case {account} in {region}: the case is only about anything while the \
                 organization does not hold the account, but its roster is {roster:?}"
            );
            // The organization is onboarded to Firewall Manager by its
            // management account, which is the caller: the documented
            // precondition is membership of the organization that onboarding
            // established.
            associate_admin(&router).await;

            // Twice: a refusal is not a one-shot that a repeat turns into an
            // answer.
            for round in 1..=2 {
                let (status, body) = call_in(
                    &router,
                    "PutAdminAccount",
                    &json!({ "AdminAccount": account, "AdminScope": full_scope() }),
                    region,
                )
                .await;
                let code = error_code(&body);
                assert_eq!(
                    (status, code.as_str()),
                    (400, "InvalidInputException"),
                    "case {account} in {region}, call {round}: expected the modelled \
                     InvalidInputException, got {status} / {code:?} with {body}"
                );
                let message = error_message(&body);
                assert_eq!(
                    message,
                    non_member_account_refusal("AdminAccount", &account),
                    "case {account} in {region}, call {round}: expected the refusal to name the \
                     member and the account, got {message:?}"
                );
            }

            let (status, body) = call_in(
                &router,
                "GetAdminScope",
                &json!({ "AdminAccount": account }),
                region,
            )
            .await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "ResourceNotFoundException"),
                "case {account} in {region}: a refused write must have onboarded no \
                 administrator, but GetAdminScope answers {status} / {code:?} with {body}"
            );
            let reported = onboarded_administrators(&router, region, &account).await;
            assert_eq!(
                reported,
                vec![ACCOUNT.to_string()],
                "case {account} in {region}: the organization must hold only the default \
                 administrator, got {reported:?}"
            );
            let members = reported_member_accounts(&router, &account).await;
            assert!(
                !members.contains(&account),
                "case {account} in {region}: a refused write must leave the account outside the \
                 organization's accounts, got {members:?}"
            );
        }
    }
}

/// The other side of the same rule: every account AWS Organizations DOES record
/// as belonging to the caller's organization is onboarded, read back through
/// `GetAdminScope` with the scope the write sent, reported by the enumeration in
/// either Region, and reported as one of the organization's accounts.
#[tokio::test]
async fn every_account_the_organization_holds_is_onboarded_and_read_back() {
    let (router, engine) = emulator_with_engine();
    let roster = seed_organization(&engine);
    associate_admin(&router).await;

    let mut expected = vec![ACCOUNT.to_string()];
    for account in roster.iter().filter(|account| *account != ACCOUNT) {
        put_admin_account(
            &router,
            "an account the organization holds",
            account,
            Some(&full_scope()),
        )
        .await;
        expected.push(account.clone());

        let (status, body) =
            call(&router, "GetAdminScope", &json!({ "AdminAccount": account })).await;
        assert_eq!(
            status, 200,
            "case {account}: the onboarded administrator must be reported back, got {status} \
             with {body}"
        );
        assert_eq!(
            body["AdminScope"]["AccountScope"]["AllAccountsEnabled"].as_bool(),
            Some(true),
            "case {account}: expected the scope the write persisted, got {body}"
        );
    }
    expected.sort();

    for region in [REGION, OTHER_REGION] {
        let reported = onboarded_administrators(&router, region, "every administrator").await;
        assert_eq!(
            reported, expected,
            "region {region}: the enumeration must report every administrator the accepted \
             writes onboarded, got {reported:?}"
        );
    }

    let members = reported_member_accounts(&router, "every administrator").await;
    for account in &expected {
        assert!(
            members.contains(account),
            "case {account}: an onboarded administrator is one of the organization's accounts, \
             got {members:?}"
        );
    }
}

/// The admission the rule guards is not only the administrator record: the
/// accounts this store records as the organization's are the ones
/// `ListMemberAccounts` reports, the ones a discovery request may name, and the
/// ones a resource may be associated from — so the account a refused write named
/// is outside all three, while the account the organization holds is inside all
/// three.
#[tokio::test]
async fn a_refused_write_leaves_the_account_outside_every_organization_surface() {
    let (router, engine) = emulator_with_engine();
    seed_organization(&engine);
    associate_admin(&router).await;

    put_admin_account(
        &router,
        "an account the organization holds",
        MEMBER_ACCOUNT,
        Some(&full_scope()),
    )
    .await;

    let (status, body) = call(
        &router,
        "PutAdminAccount",
        &json!({ "AdminAccount": NON_MEMBER_ACCOUNT }),
    )
    .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidInputException"),
        "the write naming an account outside the organization must be refused, got {status} / \
         {code:?} with {body}"
    );

    // A resource set whose type list admits the ARNs below, so the batch
    // association decides on the account field and not on the resource type.
    let (status, created) = call(
        &router,
        "PutResourceSet",
        &json!({
            "ResourceSet": {
                "Name": "fms-put-admin-membership",
                "ResourceTypeList": [state::RESOURCE_TYPE_EC2_INSTANCE],
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup PutResourceSet must answer 200, got {status} with {created}"
    );
    let resource_set = created["ResourceSet"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("PutResourceSet must mint an Id, got {created}"))
        .to_string();

    let members = reported_member_accounts(&router, "the onboarded administrator").await;
    assert!(
        members.contains(MEMBER_ACCOUNT) && !members.contains(NON_MEMBER_ACCOUNT),
        "the organization's accounts must hold the onboarded administrator and not the account \
         the refused write named, got {members:?}"
    );

    for (case, account, outside) in [
        ("an account the organization holds", MEMBER_ACCOUNT, false),
        (
            "the account the refused write named",
            NON_MEMBER_ACCOUNT,
            true,
        ),
    ] {
        let (status, body) = call(
            &router,
            "ListDiscoveredResources",
            &json!({
                "MemberAccountIds": [account],
                "ResourceType": state::RESOURCE_TYPE_EC2_INSTANCE,
            }),
        )
        .await;
        if outside {
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidInputException"),
                "case {case:?}: an account outside the organization must be refused the \
                 discovery, got {status} / {code:?} with {body}"
            );
            assert_eq!(
                error_message(&body),
                non_member_account_refusal("MemberAccountIds", account),
                "case {case:?}: expected the membership refusal, got {body}"
            );
        } else {
            assert_eq!(
                (status, &body["Items"]),
                (200, &json!([])),
                "case {case:?}: a member account that owns nothing is an empty page, got \
                 {status} with {body}"
            );
        }

        let uri = format!("arn:aws:ec2:{REGION}:{account}:instance/i-0123456789abcdef0");
        let (status, body) = call(
            &router,
            "BatchAssociateResource",
            &json!({ "ResourceSetIdentifier": resource_set, "Items": [uri] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchAssociateResource must answer 200, got {status} with {body}"
        );
        let reason = body["FailedItems"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .find(|item| item["URI"].as_str() == Some(uri.as_str()))
            .and_then(|item| item["Reason"].as_str().map(str::to_string));
        let expected = outside.then(|| "NOT_VALID_ACCOUNT_ID".to_string());
        assert_eq!(
            reason, expected,
            "case {case:?}: a resource's account is weighed against the same organization, got \
             {reason:?} in {body}"
        );
    }
}

/// One `ListDiscoveredResources` call for `account`, signed for `region`.
async fn discover(router: &MultiServiceRouter, account: &str, region: &str) -> (u16, Value) {
    call_in(
        router,
        "ListDiscoveredResources",
        &json!({
            "MemberAccountIds": [account],
            "ResourceType": state::RESOURCE_TYPE_EC2_INSTANCE,
        }),
        region,
    )
    .await
}

/// A resource set whose `ResourceTypeList` admits the instance ARNs the
/// association rows below carry, so a failed item is reported against the
/// account field and not against the resource type.
async fn resource_set_for_instances(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = call(
        router,
        "PutResourceSet",
        &json!({
            "ResourceSet": {
                "Name": name,
                "ResourceTypeList": [state::RESOURCE_TYPE_EC2_INSTANCE],
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup PutResourceSet must answer 200, got {status} with {created}"
    );
    created["ResourceSet"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("PutResourceSet must mint an Id, got {created}"))
        .to_string()
}

/// The `FailedItemReason` `operation` reports for `uri`, or `None` when it
/// reported no failure for it.
async fn failure_reason(
    router: &MultiServiceRouter,
    operation: &str,
    resource_set: &str,
    uri: &str,
) -> Option<String> {
    let (status, body) = call(
        router,
        operation,
        &json!({ "ResourceSetIdentifier": resource_set, "Items": [uri] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "{operation} must answer 200, got {status} with {body}"
    );
    body["FailedItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .find(|item| item["URI"].as_str() == Some(uri))
        .and_then(|item| item["Reason"].as_str().map(str::to_string))
}

/// Assert that Organizations records every account of [`MEMBER_ACCOUNTS`] as
/// belonging to the caller's organization while this service records none of
/// them — the state both rules below are about.
async fn assert_recorded_only_by_organizations(router: &MultiServiceRouter, roster: &[String]) {
    let recorded = reported_member_accounts(router, "the seeded organization").await;
    for account in MEMBER_ACCOUNTS {
        assert!(
            roster.contains(&account.to_string()) && !recorded.contains(account),
            "case {account}: this case is only about anything while AWS Organizations records \
             the account and this service records nothing for it, got the roster {roster:?} and \
             the accounts this service reports {recorded:?}"
        );
    }
}

/// RULE: membership of the caller's organization is AWS Organizations' own
/// state, so a request member documented to name an account of that organization
/// — here `ListDiscoveredResourcesRequest$MemberAccountIds`, "The account must be
/// a member of your organization" (`smithy_query(query="doc",
/// shape="com.amazonaws.fms#ListDiscoveredResourcesRequest",
/// member="MemberAccountIds")`) — is SERVED for every account Organizations
/// records as belonging to it, however little Firewall Manager has been told
/// about that account, and refused with the modelled `InvalidInputException` only
/// for an account neither Organizations nor this service records as the
/// organization's.
///
/// The accepted rows are Organizations members this store holds nothing for: no
/// administrator record, no policy scope map naming them and no resource of their
/// own ([`assert_recorded_only_by_organizations`]), so each is served the EMPTY
/// page a member account that owns nothing answers with. They span the forms the
/// modelled `AWSAccountId` admits (`smithy_query(query="shape",
/// shape="com.amazonaws.fms#AWSAccountId")`: `^[0-9]+$`, length 1..1024) and the
/// Region the request is signed for, which names no account and so decides
/// nothing; the refused rows span the same forms on the other side of the rule.
#[tokio::test]
async fn an_account_organizations_records_as_a_member_is_served_the_discovery() {
    let (router, engine) = emulator_with_engine();
    let roster = seed_organization(&engine);
    associate_admin(&router).await;
    assert_recorded_only_by_organizations(&router, &roster).await;

    for account in MEMBER_ACCOUNTS {
        for region in [REGION, OTHER_REGION] {
            let (status, body) = discover(&router, account, region).await;
            assert_eq!(
                (status, &body["Items"]),
                (200, &json!([])),
                "case {account} in {region}: an account the organization holds that owns nothing \
                 must be served an empty page, got {status} with {body}"
            );
            assert!(
                body["NextToken"].is_null(),
                "case {account} in {region}: an empty page carries no NextToken, got {body}"
            );
        }
    }

    for account in non_member_accounts() {
        let (status, body) = discover(&router, &account, REGION).await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidInputException"),
            "case {account}: an account no organization holds must be refused the discovery, got \
             {status} / {code:?} with {body}"
        );
        assert_eq!(
            error_message(&body),
            non_member_account_refusal("MemberAccountIds", &account),
            "case {account}: expected the membership refusal, got {body}"
        );
        assert!(
            body["Items"].is_null() && body["NextToken"].is_null(),
            "case {account}: a refused call must report nothing, got {body}"
        );
    }
}

/// The same membership on the other surface that weighs an account against it: a
/// resource is associable with a resource set only from an account of the
/// organization, so a resource whose ARN names an account AWS Organizations
/// records as belonging to it is taken, and one naming an account neither roster
/// holds is reported `NOT_VALID_ACCOUNT_ID` — the two surfaces reading ONE
/// membership, as the suite doc states.
#[tokio::test]
async fn a_resource_of_an_account_organizations_records_is_associable() {
    let (router, engine) = emulator_with_engine();
    let roster = seed_organization(&engine);
    associate_admin(&router).await;
    assert_recorded_only_by_organizations(&router, &roster).await;

    let resource_set = resource_set_for_instances(&router, "fms-organizations-roster").await;
    let rows = MEMBER_ACCOUNTS
        .iter()
        .map(|account| ((*account).to_string(), false))
        .chain(
            non_member_accounts()
                .into_iter()
                .map(|account| (account, true)),
        );
    for (account, outside) in rows {
        let uri = format!("arn:aws:ec2:{REGION}:{account}:instance/i-0123456789abcdef0");
        let expected = outside.then(|| "NOT_VALID_ACCOUNT_ID".to_string());
        for operation in ["BatchAssociateResource", "BatchDisassociateResource"] {
            let reason = failure_reason(&router, operation, &resource_set, &uri).await;
            assert_eq!(
                reason, expected,
                "case {account} on {operation}: a resource's account is weighed against the \
                 accounts the organization holds, expected {expected:?}, got {reason:?}"
            );
        }
    }
}

/// The control on the other membership state: while AWS Organizations records no
/// organization for the caller there is no roster to resolve an account against,
/// so a discovery request is answered from this service's own records — the
/// administrator this service onboarded is served, and an account it records
/// nothing for is refused.
#[tokio::test]
async fn with_no_organization_recorded_the_discovery_is_answered_from_firewall_manager_state() {
    let (router, engine) = emulator_with_engine();
    with_organization(&engine, |store| store.clear_membership());
    associate_admin(&router).await;

    // The accounts this service itself records as the organization's: the
    // administrator the association made, and one its own write onboarded.
    put_admin_account(
        &router,
        "no organization recorded",
        MEMBER_ACCOUNT,
        Some(&full_scope()),
    )
    .await;
    for account in [ACCOUNT, MEMBER_ACCOUNT] {
        let (status, body) = discover(&router, account, REGION).await;
        assert_eq!(
            (status, &body["Items"]),
            (200, &json!([])),
            "case {account}: an account this service records as the organization's must be \
             served, got {status} with {body}"
        );
    }

    for account in non_member_accounts() {
        let (status, body) = discover(&router, &account, REGION).await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidInputException"),
            "case {account}: with no organization recorded an account this service records \
             nothing for must be refused, got {status} / {code:?} with {body}"
        );
        assert_eq!(
            error_message(&body),
            non_member_account_refusal("MemberAccountIds", &account),
            "case {account}: expected the membership refusal, got {body}"
        );
    }
}

/// The control on the other membership state: while AWS Organizations records no
/// organization for the caller there is no roster to resolve an account against,
/// so the write is answered from this service's own state — the state the other
/// suites of this test target drive — and the account it onboards is read back.
#[tokio::test]
async fn with_no_organization_recorded_the_write_is_answered_from_firewall_manager_state() {
    for account in non_member_accounts() {
        let (router, engine) = emulator_with_engine();
        with_organization(&engine, |store| store.clear_membership());
        associate_admin(&router).await;

        put_admin_account(
            &router,
            "no organization recorded",
            &account,
            Some(&full_scope()),
        )
        .await;

        let (status, body) =
            call(&router, "GetAdminScope", &json!({ "AdminAccount": account })).await;
        assert_eq!(
            (
                status,
                body["AdminScope"]["AccountScope"]["AllAccountsEnabled"].as_bool()
            ),
            (200, Some(true)),
            "case {account}: with no organization recorded the write must be answered from this \
             service's state and read back, got {status} with {body}"
        );
    }
}
