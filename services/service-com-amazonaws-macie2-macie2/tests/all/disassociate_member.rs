// SPDX-License-Identifier: CC0-1.0

//! `DisassociateMember` end to end over the wire: ending the membership between
//! this administrator account and one account it administers.
//!
//! Each case drives the production `MultiServiceRouter` through the harness
//! `macie_session_and_custom_data_identifiers` builds, so what is pinned is the
//! HTTP behaviour and the response BODIES rather than a handler called
//! directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one
//! request:
//!
//! * the id the call addresses an account by is the id of an Amazon Web
//!   Services account, so a value that is not twelve digits is refused 400
//!   `ValidationException` with the constraint clause that form earns — before
//!   any state is consulted, so the same refusal is answered whether or not
//!   Macie is enabled, while a well-formed id reaches the state checks;
//! * a disassociation ENDS the membership and KEEPS the association record:
//!   whatever status the association was in, it is afterwards the status a
//!   membership that has ended carries, the record is still readable by id and
//!   still enumerated by a listing that asks for all accounts, and the default
//!   listing — which reports only current member accounts — drops it;
//! * it reaches exactly the association it addresses: every other association
//!   the region holds, and the same account's association in another region,
//!   stay where they are, a repeated call states the same success and changes
//!   nothing, and `DeleteMember` is still what removes the record.

use smithy_server_runtime::MultiServiceRouter;

use super::macie_session_and_custom_data_identifiers::{
    call_in, emulator, emulator_with_engine, enable_in, error_code, error_message,
    reported_instant,
};
use super::member_relationship_status_filter::seed_association;

/// The region most cases sign for.
const REGION: &str = "us-west-2";

/// A second region, for the case that pins the per-region scope of an
/// association.
const OTHER_REGION: &str = "eu-west-1";

/// The member collection's URI, from `CreateMember`'s and `ListMembers`'s
/// `@http` bindings.
const MEMBERS_URI: &str = "/members";

/// The member an account id's form is reported at, and the expression a clause
/// about that form quotes: an account id is exactly twelve decimal digits.
///
/// Written out here rather than read from the crate, so this expectation can
/// fail.
const ACCOUNT_ID_MEMBER: &str = "accountId";
const ACCOUNT_ID_PATTERN: &str = "[0-9]{12}";

/// How the service refuses a call about an account it holds no association for.
const NOT_AN_ASSOCIATED_MEMBER_MESSAGE: &str =
    "The request is rejected because the given account ID is not an associated member of \
     the current account.";

/// How the service refuses a call made before Macie is enabled in the region.
const MACIE_NOT_ENABLED_MESSAGE: &str = "Macie is not enabled";

/// The `RelationshipStatus` an association carries once its membership has
/// ended. An entry of the modelled `RelationshipStatus` enum
/// (`smithy_query(query="shape",shape="RelationshipStatus")`).
const REMOVED_RELATIONSHIP_STATUS: &str = "Removed";

/// AWS's constraint-violation sentence for an id that does not carry an account
/// id's form, quoting the value as sent.
fn pattern_refusal(id: &str) -> String {
    format!(
        "1 validation error detected: Value '{id}' at '{ACCOUNT_ID_MEMBER}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {ACCOUNT_ID_PATTERN}"
    )
}

/// The ids that are NOT an account id, varying along length, the characters a
/// digit is not, and where in the value they sit. Every one of them is refused
/// for its FORM, whatever the state behind the call.
const NOT_ACCOUNT_IDS: [(&str, &str); 7] = [
    ("ten digits", "1234567890"),
    ("eleven digits", "11112222333"),
    ("thirteen digits", "1111222233334"),
    ("a trailing letter", "11112222333x"),
    ("a leading letter", "x11112222333"),
    ("a hyphenated id", "1111-2222-333"),
    ("a word", "not-an-account"),
];

/// Disassociate `account` in `region`, as a caller addresses the call:
/// `DisassociateMember` binds the account's id to the `{id}` label of
/// `POST /members/disassociate/{id}` and models no body.
async fn disassociate(
    router: &MultiServiceRouter,
    region: &str,
    account: &str,
) -> (u16, serde_json::Value) {
    call_in(
        router,
        region,
        "POST",
        &format!("{MEMBERS_URI}/disassociate/{account}"),
        "",
    )
    .await
}

/// Read the association of `account` in `region`.
async fn read(
    router: &MultiServiceRouter,
    region: &str,
    account: &str,
) -> (u16, serde_json::Value) {
    call_in(router, region, "GET", &format!("{MEMBERS_URI}/{account}"), "").await
}

/// Associate `account` in `region` through `CreateMember`, the call that opens
/// an association.
async fn create(router: &MultiServiceRouter, region: &str, account: &str) -> (u16, serde_json::Value) {
    let body = serde_json::json!({
        "account": { "accountId": account, "email": format!("{account}@example.com") }
    });
    call_in(router, region, "POST", MEMBERS_URI, &body.to_string()).await
}

/// The accounts a listing of `region` reports, in account-id order.
/// `only_associated` is sent only when named, so the `None` row is the default
/// view a caller gets with no such parameter.
async fn listed_accounts(
    router: &MultiServiceRouter,
    region: &str,
    only_associated: Option<&str>,
    case: &str,
) -> Vec<String> {
    let mut uri = format!("{MEMBERS_URI}?maxResults=25");
    if let Some(value) = only_associated {
        uri.push_str(&format!("&onlyAssociated={value}"));
    }
    let (status, page) = call_in(router, region, "GET", &uri, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListMembers must answer 200, got {status} with {page:?}"
    );
    assert!(
        page["nextToken"].is_null(),
        "case {case:?}: every association of this case fits one page, got {page:?}"
    );
    let mut accounts: Vec<String> = page["members"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["accountId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    accounts.sort();
    accounts
}

/// Whether a reply carries no document of its own: `DisassociateMemberResponse`
/// models no members, so an accepted call answers an empty body or an empty
/// object and nothing else.
fn is_empty_document(reply: &serde_json::Value) -> bool {
    reply.is_null() || reply.as_object().is_some_and(|members| members.is_empty())
}

/// Require that `reply` is the refusal `expected_code` with `expected_message`
/// at `expected_status`, naming the case and the reply itself.
fn assert_refusal(
    case: &str,
    (status, reply): &(u16, serde_json::Value),
    expected_status: u16,
    expected_code: &str,
    expected_message: &str,
) {
    assert_eq!(
        *status, expected_status,
        "case {case:?}: expected HTTP {expected_status}, got {status} with {reply:?}"
    );
    assert_eq!(
        error_code(reply),
        expected_code,
        "case {case:?}: expected the modelled {expected_code}, got {reply:?}"
    );
    assert_eq!(
        error_message(reply),
        expected_message,
        "case {case:?}: expected {expected_message:?}, got {reply:?}"
    );
}

/// The id a call addresses an account by is read as an account id BEFORE any
/// state is consulted: every value that is not twelve digits earns the clause
/// that form states, with Macie off and with Macie on alike, while a well-formed
/// id reaches the state checks — the session first, then the association.
#[tokio::test]
async fn the_addressed_id_is_read_as_an_account_id_before_any_state() {
    let router = emulator();

    // Macie is NOT enabled in this region yet, so a call that reached the state
    // would be refused for the session rather than for the id's form.
    for (case, id) in NOT_ACCOUNT_IDS {
        let case = format!("{case}, Macie off");
        let answered = disassociate(&router, REGION, id).await;
        assert_refusal(&case, &answered, 400, "ValidationException", &pattern_refusal(id));
    }

    let well_formed = "111122223333";
    let answered = disassociate(&router, REGION, well_formed).await;
    assert_refusal(
        "twelve digits, Macie off",
        &answered,
        403,
        "AccessDeniedException",
        MACIE_NOT_ENABLED_MESSAGE,
    );

    enable_in(&router, REGION, "{}").await;

    // With Macie enabled, the form of the id is read exactly as before: the
    // check is about the request, not about what the region holds.
    for (case, id) in NOT_ACCOUNT_IDS {
        let case = format!("{case}, Macie on");
        let answered = disassociate(&router, REGION, id).await;
        assert_refusal(&case, &answered, 400, "ValidationException", &pattern_refusal(id));
    }

    // A well-formed id this administrator holds no association for names an
    // account that is none of this account's business.
    let answered = disassociate(&router, REGION, well_formed).await;
    assert_refusal(
        "twelve digits, no association",
        &answered,
        400,
        "ValidationException",
        NOT_AN_ASSOCIATED_MEMBER_MESSAGE,
    );
}

/// A disassociation ends the membership and keeps the record, whatever status
/// the association was in: the rows are the statuses an association reaches,
/// taken from the modelled `RelationshipStatus` catalog, each disassociated out
/// of a registry that holds the rest.
#[tokio::test]
async fn a_disassociation_ends_the_membership_and_keeps_the_association() {
    let (router, engine) = emulator_with_engine();
    enable_in(&router, REGION, "{}").await;

    // Entries of the modelled `RelationshipStatus` enum
    // (`smithy_query(query="shape",shape="RelationshipStatus")`): the three a
    // live membership carries, one the administrator merely has a record under,
    // and the two a membership that has already ended carries — so the rows
    // span both sides of the change this call makes.
    let statuses = [
        "Enabled",
        "Paused",
        "Invited",
        "Created",
        "Removed",
        "Resigned",
    ];
    let accounts: Vec<String> = (0..statuses.len())
        .map(|index| format!("6666{index:08}"))
        .collect();
    for (status, account) in statuses.iter().zip(&accounts) {
        seed_association(&engine, REGION, account, status);
    }

    for (status, account) in statuses.iter().zip(&accounts) {
        let case = format!("an association in {status}");
        let (status_code, before) = read(&router, REGION, account).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: the association must be readable first, got {status_code} \
             with {before:?}"
        );
        let before_updated = reported_instant(&case, "updatedAt", &before);

        let (status_code, reply) = disassociate(&router, REGION, account).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: DisassociateMember must answer 200, got {status_code} \
             with {reply:?}"
        );
        assert!(
            is_empty_document(&reply),
            "case {case:?}: the call reports no document of its own, got {reply:?}"
        );

        let (status_code, after) = read(&router, REGION, account).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: the association record is KEPT, got {status_code} with {after:?}"
        );
        assert_eq!(
            after["relationshipStatus"].as_str(),
            Some(REMOVED_RELATIONSHIP_STATUS),
            "case {case:?}: the membership has ended, got {after:?}"
        );
        // Everything else the record reports is the association it was: only
        // the status of the relationship changed.
        for member in [
            "accountId",
            "email",
            "arn",
            "administratorAccountId",
            "masterAccountId",
            "invitedAt",
        ] {
            assert_eq!(
                after[member], before[member],
                "case {case:?}: {member} must be the association's own, got {after:?}"
            );
        }
        let after_updated = reported_instant(&case, "updatedAt", &after);
        if *status == REMOVED_RELATIONSHIP_STATUS {
            assert_eq!(
                after_updated, before_updated,
                "case {case:?}: a call that changed no status leaves updatedAt where it \
                 was, got {after_updated} after {before_updated}"
            );
        } else {
            assert!(
                after_updated >= before_updated,
                "case {case:?}: the status changed, so updatedAt is at least the instant \
                 it carried, got {after_updated} after {before_updated}"
            );
        }
    }

    // None of the accounts is a current member any more, while the view that
    // asks for all accounts still enumerates every record.
    let mut expected = accounts.clone();
    expected.sort();
    let all = listed_accounts(&router, REGION, Some("false"), "after every disassociation").await;
    assert_eq!(
        all, expected,
        "case \"after every disassociation\": every association is still held, got {all:?}"
    );
    for (view, only_associated) in [("default", None), ("onlyAssociated=true", Some("true"))] {
        let current = listed_accounts(&router, REGION, only_associated, view).await;
        assert_eq!(
            current,
            Vec::<String>::new(),
            "case {view:?}: no account is a current member any more, got {current:?}"
        );
    }
}

/// A disassociation reaches EXACTLY the association it addresses: every other
/// association the region holds and the same account's association in another
/// region stay where they are, a repeated call states the same success and
/// changes nothing, and `DeleteMember` is still what removes the record.
#[tokio::test]
async fn a_disassociation_reaches_only_the_association_it_addresses() {
    let (router, engine) = emulator_with_engine();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    // The addressed account is associated through the call that opens an
    // association, so this case drives the create path too.
    let addressed = "111122223333";
    let (status, reply) = create(&router, REGION, addressed).await;
    assert_eq!(
        status, 200,
        "case \"associate the account to disassociate\": expected 200, got {status} \
         with {reply:?}"
    );

    // A bystander in the same region, and the SAME account in another region.
    let bystander = "222233334444";
    seed_association(&engine, REGION, bystander, "Enabled");
    seed_association(&engine, OTHER_REGION, addressed, "Enabled");

    let (status, reply) = disassociate(&router, REGION, addressed).await;
    assert_eq!(
        status, 200,
        "case \"the addressed association\": expected 200, got {status} with {reply:?}"
    );

    let (status, record) = read(&router, REGION, addressed).await;
    assert_eq!(
        status, 200,
        "case \"the addressed association\": the record is kept, got {status} with {record:?}"
    );
    assert_eq!(
        record["relationshipStatus"].as_str(),
        Some(REMOVED_RELATIONSHIP_STATUS),
        "case \"the addressed association\": the membership has ended, got {record:?}"
    );
    let stamped = reported_instant("the addressed association", "updatedAt", &record);

    for (case, region, account) in [
        ("another association of the same region", REGION, bystander),
        (
            "the same account in another region",
            OTHER_REGION,
            addressed,
        ),
    ] {
        let (status, record) = read(&router, region, account).await;
        assert_eq!(
            status, 200,
            "case {case:?}: it must still be readable, got {status} with {record:?}"
        );
        assert_eq!(
            record["relationshipStatus"].as_str(),
            Some("Enabled"),
            "case {case:?}: its membership is untouched, got {record:?}"
        );
    }

    // A repeated call states the same success, and the association it already
    // left behind is unchanged by it.
    let (status, reply) = disassociate(&router, REGION, addressed).await;
    assert_eq!(
        status, 200,
        "case \"a repeated disassociation\": expected 200, got {status} with {reply:?}"
    );
    assert!(
        is_empty_document(&reply),
        "case \"a repeated disassociation\": the call reports no document of its own, \
         got {reply:?}"
    );
    let (status, record) = read(&router, REGION, addressed).await;
    assert_eq!(
        status, 200,
        "case \"a repeated disassociation\": the record is kept, got {status} with {record:?}"
    );
    assert_eq!(
        record["relationshipStatus"].as_str(),
        Some(REMOVED_RELATIONSHIP_STATUS),
        "case \"a repeated disassociation\": the status is unchanged, got {record:?}"
    );
    assert_eq!(
        reported_instant("a repeated disassociation", "updatedAt", &record),
        stamped,
        "case \"a repeated disassociation\": nothing changed, so updatedAt is where the \
         first call left it, got {record:?}"
    );

    // The record is still an association until the call that deletes one is
    // made, which is the difference between the two operations.
    let (status, reply) = call_in(
        &router,
        REGION,
        "DELETE",
        &format!("{MEMBERS_URI}/{addressed}"),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"delete after disassociating\": expected 200, got {status} with {reply:?}"
    );
    let answered = read(&router, REGION, addressed).await;
    assert_refusal(
        "delete after disassociating",
        &answered,
        400,
        "ValidationException",
        NOT_AN_ASSOCIATED_MEMBER_MESSAGE,
    );
}
