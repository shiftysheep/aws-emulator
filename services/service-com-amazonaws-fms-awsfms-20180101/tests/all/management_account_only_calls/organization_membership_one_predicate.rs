// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests that every request member documented to name an account of
//! the caller's organization is decided by ONE predicate.
//!
//! RULE: a request member documented to name an account of the caller's
//! organization resolves that account against the accounts the organization is
//! known to hold, and an account outside them is refused with the modelled
//! `InvalidInputException` naming the member and the account — the same
//! membership test, the same stance on an unknown membership and the same
//! wording, whichever member of whichever operation carries the account.
//!
//! The members the service's model documents that way — each quoted from the
//! model (`smithy_query(query="doc",
//! shape="com.amazonaws.fms#AssociateAdminAccountRequest", member="AdminAccount")`
//! and the same query for
//! `com.amazonaws.fms#PutAdminAccountRequest$AdminAccount` and
//! `com.amazonaws.fms#ListDiscoveredResourcesRequest$MemberAccountIds`) — are
//! [`MEMBERS`], and each row of the table below is driven through EVERY one of
//! them, so the three cannot answer a membership question differently.
//!
//! The rows span what the rule generalises over:
//!
//! * the MEMBER, and so the operation carrying it: one that writes the
//!   organization's default administrator, one that writes a delegated
//!   administrator and one that reports an inventory — a write, a write and a
//!   read;
//! * which SIDE of the rule the account falls on: accounts AWS Organizations
//!   records as belonging to the caller's organization, and accounts no record
//!   holds;
//! * whether AWS Organizations records an organization for the caller AT ALL:
//!   with none there is no roster for an account to be resolved against, so the
//!   members that read that roster refuse nothing and the call is answered from
//!   this service's own state;
//! * the FORM of the account id, over the modelled `AWSAccountId`
//!   (`smithy_query(query="shape", shape="com.amazonaws.fms#AWSAccountId")`:
//!   `^[0-9]+$`, length 1..1024) — the shortest value the constraint admits,
//!   12-digit ids, an id one digit away from a member's, and the longest value
//!   the constraint admits — on both sides of the rule;
//! * the Region the request is signed for, which names no account and so decides
//!   nothing.
//!
//! Membership is AWS Organizations' own per-account state, so these tests seed it
//! in THAT service's store on the shared engine, the way this service's handlers
//! read it, through the helpers of the parent suite.

use serde_json::{json, Value};
use service_com_amazonaws_fms_awsfms_20180101::state;
use service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;
use smithy_server_runtime::MultiServiceRouter;

// The wire harness, the administrator association that onboards the
// organization, the membership seeding and the refusal wording all live in
// sibling suites of this test target, so this one drives the same service
// through them rather than keeping a second copy of any of them.
use crate::administrator_gated_operations::{associate_admin, error_message};
use crate::management_account_only_calls::{
    non_member_account_refusal, record_member_account, with_organization, OTHER_REGION,
};
use crate::policy_lifecycle::{call_in, emulator_with_engine, error_code, REGION};

/// One request member documented to name an account of the caller's
/// organization: the operation that carries it, and the member's own name as the
/// refusal names it.
struct Member {
    operation: &'static str,
    member: &'static str,
}

/// Every member of this service's API documented to name an account of the
/// caller's organization.
const MEMBERS: [Member; 3] = [
    // "This account must be a member account of the organization in
    // Organizations whose resources you want to protect".
    Member {
        operation: "AssociateAdminAccount",
        member: "AdminAccount",
    },
    // "The account must be a member of the organization that was onboarded to
    // Firewall Manager by AssociateAdminAccount".
    Member {
        operation: "PutAdminAccount",
        member: "AdminAccount",
    },
    // "The account must be a member of your organization".
    Member {
        operation: "ListDiscoveredResources",
        member: "MemberAccountIds",
    },
];

/// The accounts every member above is driven with, each with whether the
/// organization seeded by [`emulator_for`] holds it.
///
/// They span the forms the modelled `AWSAccountId` admits: the shortest value
/// its constraints allow, 12-digit ids, an id a single digit away from one the
/// organization holds, and the longest value its constraints allow — on both
/// sides of the rule.
fn accounts() -> Vec<(String, bool)> {
    vec![
        ("444444444444".to_string(), true),
        ("7".to_string(), true),
        ("444444444443".to_string(), false),
        ("100000000001".to_string(), false),
        ("9".to_string(), false),
        ("8".repeat(1024), false),
    ]
}

/// The membership states the rows are driven in: an organization the caller
/// MANAGES, whose whole account roster AWS Organizations holds, and no
/// organization at all, where Organizations holds no roster for an account to be
/// resolved against.
const MANAGED_ORGANIZATION: &str = "an organization the caller manages";
const NO_ORGANIZATION: &str = "no organization at all";

/// A fresh emulator in the membership state `membership`, whose Firewall Manager
/// administration is what `operation` needs to reach its membership decision at
/// all: the two operations that administer or report the organization's Firewall
/// Manager state need it onboarded, while `AssociateAdminAccount` is the call
/// that onboards it and so runs with the administrator slot still free.
async fn emulator_for(operation: &str, membership: &str) -> MultiServiceRouter {
    let (router, engine) = emulator_with_engine();
    with_organization(&engine, |store| {
        store.clear_membership();
        if membership == MANAGED_ORGANIZATION {
            store.create_organization(organizations::DEFAULT_FEATURE_SET);
        }
    });
    if membership == MANAGED_ORGANIZATION {
        for (account, held) in accounts() {
            if held {
                record_member_account(&engine, &account);
            }
        }
    }
    if operation != "AssociateAdminAccount" {
        associate_admin(&router).await;
    }
    router
}

/// Drive the one member `row` carries with `account`, signed for `region`, on an
/// emulator seeded for it, and report `(http status, parsed body)`.
async fn decide(row: &Member, account: &str, region: &str, membership: &str) -> (u16, Value) {
    let router = emulator_for(row.operation, membership).await;
    let payload = match row.operation {
        "AssociateAdminAccount" | "PutAdminAccount" => json!({ "AdminAccount": account }),
        "ListDiscoveredResources" => json!({
            "MemberAccountIds": [account],
            "ResourceType": state::RESOURCE_TYPE_EC2_INSTANCE,
        }),
        other => panic!("no payload is defined for {other}"),
    };
    call_in(&router, row.operation, &payload, region).await
}

/// Every member documented to name an account of the caller's organization takes
/// the SAME decision over the SAME membership: each account the organization
/// holds is served by all three, and each account it does not hold is refused by
/// all three with the modelled `InvalidInputException` naming that member and
/// that account.
#[tokio::test]
async fn every_member_naming_an_organization_account_is_decided_the_same_way() {
    for (account, held) in accounts() {
        for region in [REGION, OTHER_REGION] {
            for row in &MEMBERS {
                let case = format!("{}${} / {account} in {region}", row.operation, row.member);
                let (status, body) = decide(row, &account, region, MANAGED_ORGANIZATION).await;
                if held {
                    assert_eq!(
                        (status, body.get("__type")),
                        (200, None),
                        "case {case}: an account the organization holds must be served, got \
                         {status} with {body}"
                    );
                } else {
                    let code = error_code(&body);
                    assert_eq!(
                        (status, code.as_str()),
                        (400, "InvalidInputException"),
                        "case {case}: an account the organization does not hold must be refused \
                         with the modelled InvalidInputException, got {status} / {code:?} with \
                         {body}"
                    );
                    let message = error_message(&body);
                    assert_eq!(
                        message,
                        non_member_account_refusal(row.member, &account),
                        "case {case}: expected the one wording this service gives the class, got \
                         {message:?}"
                    );
                }
            }
        }
    }
}

/// The third stance of the same decision: where AWS Organizations records no
/// organization for the caller there is no roster for an account to be resolved
/// against, so a member that reads THAT roster refuses nothing and the call is
/// answered from this service's own state — whatever account it names.
///
/// `ListDiscoveredResources` is not among these rows: the membership it is
/// weighed against is the roster TOGETHER WITH what this service itself records,
/// which is known whatever Organizations holds, so that member has no unknown
/// membership to answer for.
#[tokio::test]
async fn with_no_organization_recorded_the_members_reading_the_roster_refuse_nothing() {
    let rows = MEMBERS
        .iter()
        .filter(|row| row.operation != "ListDiscoveredResources");
    for row in rows {
        for (account, _) in accounts() {
            let case = format!("{}${} / {account}", row.operation, row.member);
            let (status, body) = decide(row, &account, REGION, NO_ORGANIZATION).await;
            assert_eq!(
                (status, body.get("__type")),
                (200, None),
                "case {case}: with no organization recorded there is no roster to resolve an \
                 account against, so nothing is refused, got {status} with {body}"
            );
        }
    }
}
