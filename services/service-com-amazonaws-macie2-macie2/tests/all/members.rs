// SPDX-License-Identifier: CC0-1.0

//! The Macie member plane — associating an account with this administrator
//! account and reading the association back — end to end over the wire.
//!
//! Each case drives the production `MultiServiceRouter` through the harness
//! `macie_session_and_custom_data_identifiers` builds, so what is pinned is the
//! HTTP behaviour and the response BODIES rather than a handler called
//! directly.
//!
//! The rules under test, each asserted over a SET of inputs rather than one
//! request:
//!
//! * `CreateMember` refuses the account the request is made BY — an account
//!   cannot become its own member — with 400 `ValidationException`, and accepts
//!   every other account id, so the table below is the same call with the id
//!   varied;
//! * a refused create stores nothing, and an accepted one PERSISTS every
//!   member of the request, so `GetMember` reports the stored association:
//!   the account id and email as sent, the administrator account, the
//!   relationship status the association starts in, and no invitation instant
//!   until one is sent;
//! * `GetMember` refuses an account this administrator holds no association
//!   for, whatever the id looks like;
//! * an association belongs to the region the create was signed for, and both
//!   operations need a Macie session in that region;
//! * `ListMembers` asked for all accounts enumerates exactly the associations a
//!   region holds, paging by `maxResults` and resuming from its own
//!   `nextToken`, while its default view reports only current member accounts
//!   (which is `member_relationship_status_filter`'s rule);
//! * `DeleteMember` drops exactly the association it addresses, leaving every
//!   other association — and the same account's association in another region —
//!   where it is, and states its postcondition, the region holding no
//!   association for that account, whether or not a record was there to drop;
//! * associating an account that is already a member states that one
//!   association again rather than doubling it;
//! * sending a membership invitation (`CreateInvitations`) moves the
//!   associations it was sent for and delivers the invitation the region's
//!   endpoint receives, which `GetInvitationsCount` sizes; an account the
//!   current account holds no association for is reported rather than invited,
//!   and the send needs a Macie session in the region while the count does not;
//! * `ListInvitations` enumerates exactly the invitations one region's endpoint
//!   received, reporting each one with the members the service holds for it,
//!   paging by `maxResults` and refusing a `nextToken` it did not issue — and,
//!   like the count, answering whatever session the region carries.

use std::collections::BTreeMap;

use smithy_server_runtime::MultiServiceRouter;

use super::macie_session_and_custom_data_identifiers::{
    call_in, emulator, enable_in, error_code, error_message,
};

/// The region most cases sign for; it must reach every minted ARN.
const REGION: &str = "us-west-2";

/// A second region, for the cases that pin the per-region scope of an
/// association.
const OTHER_REGION: &str = "eu-west-1";

/// The member collection's URI, from `CreateMember`'s `@http` binding.
const MEMBERS_URI: &str = "/members";

/// The `RelationshipStatus` an association carries once it has been created and
/// before any membership invitation is sent. An entry of the modelled
/// `RelationshipStatus` enum (`smithy_query(query="shape",shape="RelationshipStatus")`).
const CREATED_RELATIONSHIP_STATUS: &str = "Created";

/// How the service refuses an attempt to associate the caller's own account.
/// The whole sentence is fixed text, so it is spelled out here rather than
/// built from the request.
const SELF_MEMBERSHIP_MESSAGE: &str =
    "The request is rejected because an account cannot become a member of itself.";

/// How the service refuses a read of an account it holds no association for.
const NOT_AN_ASSOCIATED_MEMBER_MESSAGE: &str =
    "The request is rejected because the given account ID is not an associated member of \
     the current account.";

/// The account every emulated request is signed for, which is the
/// administrator account of every association.
fn own_account() -> String {
    ::engine::emulator_account_id().to_string()
}

/// Associate `account` in `region`, with the request body a caller sends.
async fn create(
    router: &MultiServiceRouter,
    region: &str,
    account: &str,
    email: &str,
    tags: Option<&BTreeMap<String, String>>,
) -> (u16, serde_json::Value) {
    let mut body = serde_json::json!({
        "account": { "accountId": account, "email": email }
    });
    if let Some(tags) = tags {
        body["tags"] = serde_json::json!(tags);
    }
    call_in(router, region, "POST", MEMBERS_URI, &body.to_string()).await
}

/// Delete the association of `account` in `region`.
async fn delete(
    router: &MultiServiceRouter,
    region: &str,
    account: &str,
) -> (u16, serde_json::Value) {
    call_in(
        router,
        region,
        "DELETE",
        &format!("{MEMBERS_URI}/{account}"),
        "",
    )
    .await
}

/// The accounts `region` holds an association for, asked for as ALL accounts —
/// which is the whole enumeration of what the region holds — in account-id
/// order.
async fn associated_accounts(
    router: &MultiServiceRouter,
    region: &str,
    case: &str,
) -> Vec<String> {
    let (status, page) = call_in(
        router,
        region,
        "GET",
        &format!("{MEMBERS_URI}?onlyAssociated=false&maxResults=25"),
        "",
    )
    .await;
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

/// Read the association of `account` in `region`.
async fn read(
    router: &MultiServiceRouter,
    region: &str,
    account: &str,
) -> (u16, serde_json::Value) {
    call_in(
        router,
        region,
        "GET",
        &format!("{MEMBERS_URI}/{account}"),
        "",
    )
    .await
}

/// The ARN an association of `account` in `region` carries, built the way every
/// Macie ARN is: the service, the region the call addressed, the emulator
/// account and the resource.
fn expected_arn(region: &str, account: &str) -> String {
    format!(
        "arn:aws:macie2:{region}:{}:member/{account}",
        ::engine::emulator_account_id()
    )
}

/// The create is refused for exactly one account id — the caller's own — and
/// accepted for every other, and a refused create stores nothing: the read
/// that follows it finds no association.
#[tokio::test]
async fn a_create_refuses_the_callers_own_account_and_accepts_any_other() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    let own = own_account();
    // The rows vary along the one thing the rule is stated over: the account id
    // the request names. Two of them differ from the caller's own in a single
    // digit, at each end, so what is asserted is the comparison and not a
    // resemblance.
    let bumped_first: String = own
        .chars()
        .enumerate()
        .map(|(index, digit)| if index == 0 { '9' } else { digit })
        .collect();
    let last_index = own.chars().count().saturating_sub(1);
    let bumped_last: String = own
        .chars()
        .enumerate()
        .map(|(index, digit)| if index == last_index { '7' } else { digit })
        .collect();
    let rows: Vec<(&str, String)> = vec![
        ("the caller's own account", own.clone()),
        ("another twelve-digit account", "111122223333".to_string()),
        ("a third twelve-digit account", "210987654321".to_string()),
        ("the caller's id with its first digit changed", bumped_first),
        ("the caller's id with its last digit changed", bumped_last),
    ];

    for (case, account) in rows {
        let must_refuse = account == own;
        let (status, reply) = create(
            &router,
            REGION,
            &account,
            &format!("{account}@example.com"),
            None,
        )
        .await;

        if must_refuse {
            assert_eq!(
                status, 400,
                "case {case:?}: an account cannot become a member of itself, \
                 got {status} with {reply:?}"
            );
            assert_eq!(
                error_code(&reply),
                "ValidationException",
                "case {case:?}: the refusal must be the modelled ValidationException, \
                 got {reply:?}"
            );
            assert_eq!(
                error_message(&reply),
                SELF_MEMBERSHIP_MESSAGE,
                "case {case:?}: expected {SELF_MEMBERSHIP_MESSAGE:?}, got {reply:?}"
            );

            // The refused call stored nothing, so there is no association to
            // read for that account.
            let (read_status, read_reply) = read(&router, REGION, &account).await;
            assert_eq!(
                read_status, 400,
                "case {case:?}: a refused create must leave no association, \
                 got {read_status} with {read_reply:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: an account other than the caller's is associated, \
                 got {status} with {reply:?}"
            );
            assert_eq!(
                reply["arn"].as_str(),
                Some(expected_arn(REGION, &account).as_str()),
                "case {case:?}: the ARN names the region and the account, got {reply:?}"
            );
        }
    }
}

/// One row of the create-and-read-back table: the case name, the account to
/// associate, the email the request carries for it, and the tags it names
/// (`None` when the request names no tags at all).
struct StoredRow {
    case: &'static str,
    account: &'static str,
    email: &'static str,
    tags: Option<BTreeMap<String, String>>,
}

/// An accepted create PERSISTS every member of the request, so the read reports
/// the stored association. The rows vary the email and the tag map, including
/// the forms where the request names no tags at all and where it names an empty
/// map — both of which leave the read reporting no tags.
#[tokio::test]
async fn a_created_association_is_read_back_exactly_as_stored() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    let one_tag: BTreeMap<String, String> = [("team".to_string(), "security".to_string())]
        .into_iter()
        .collect();
    let several_tags: BTreeMap<String, String> = [
        ("cost-centre".to_string(), "4711".to_string()),
        ("owner".to_string(), "platform".to_string()),
        ("tier".to_string(), "gold".to_string()),
    ]
    .into_iter()
    .collect();

    let rows: Vec<StoredRow> = vec![
        StoredRow {
            case: "no tags member",
            account: "111122223333",
            email: "a@example.com",
            tags: None,
        },
        StoredRow {
            case: "an empty tag map",
            account: "222233334444",
            email: "b@example.net",
            tags: Some(BTreeMap::new()),
        },
        StoredRow {
            case: "one tag",
            account: "333344445555",
            email: "c+macie@example.org",
            tags: Some(one_tag),
        },
        StoredRow {
            case: "several tags",
            account: "444455556666",
            email: "d@subdomain.example.com",
            tags: Some(several_tags),
        },
    ];

    for StoredRow {
        case,
        account,
        email,
        tags,
    } in rows
    {
        let (status, reply) = create(&router, REGION, account, email, tags.as_ref()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateMember must answer 200, got {status} with {reply:?}"
        );

        let (read_status, record) = read(&router, REGION, account).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: the association must be readable, got {read_status} with {record:?}"
        );
        assert_eq!(
            record["accountId"].as_str(),
            Some(account),
            "case {case:?}: the account id is echoed, got {record:?}"
        );
        assert_eq!(
            record["email"].as_str(),
            Some(email),
            "case {case:?}: the email is echoed, got {record:?}"
        );
        assert_eq!(
            record["arn"].as_str(),
            Some(expected_arn(REGION, account).as_str()),
            "case {case:?}: the stored ARN is reported, got {record:?}"
        );
        assert_eq!(
            record["administratorAccountId"].as_str(),
            Some(own_account().as_str()),
            "case {case:?}: the administrator is the account the create was made by, \
             got {record:?}"
        );
        assert_eq!(
            record["masterAccountId"], record["administratorAccountId"],
            "case {case:?}: the deprecated member carries the administrator account, \
             got {record:?}"
        );
        assert_eq!(
            record["relationshipStatus"].as_str(),
            Some(CREATED_RELATIONSHIP_STATUS),
            "case {case:?}: a created association starts in the status the service \
             assigns it, got {record:?}"
        );
        assert!(
            record["invitedAt"].is_null(),
            "case {case:?}: no membership invitation has been sent, so there is no \
             instant to report, got {record:?}"
        );
        assert!(
            record["updatedAt"]
                .as_str()
                .is_some_and(|instant| !instant.is_empty()),
            "case {case:?}: the instant the relationship last changed must be reported, \
             got {record:?}"
        );

        let reported: BTreeMap<String, String> = record["tags"]
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(key, value)| {
                        (key.clone(), value.as_str().unwrap_or_default().to_string())
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected = tags.unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {case:?}: the tags stored must be the tags reported, got {record:?}"
        );
    }
}

/// A read of an account this administrator holds no association for is refused
/// with the modelled `ValidationException` and the service's sentence, whatever
/// account the id names. The rows span the ids a caller sends: another account,
/// the caller's own (which can never be a member), an id of twelve digits no
/// account of this store uses, and an account associated only in another
/// region. An id that is not an account id at all never reaches this refusal:
/// its FORM is read first and refuses the request (`src/service`'s request-line
/// suite).
#[tokio::test]
async fn reading_an_account_that_is_not_an_associated_member_is_refused() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    let elsewhere = "555566667777";
    let (status, reply) = create(
        &router,
        OTHER_REGION,
        elsewhere,
        "elsewhere@example.com",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"associate in another region\": expected 200, got {status} with {reply:?}"
    );

    let own = own_account();
    let rows: Vec<(&str, &str)> = vec![
        ("an account never associated", "111122223333"),
        ("the caller's own account", own.as_str()),
        ("an id no account of this store uses", "000000000000"),
        ("an account associated only in another region", elsewhere),
    ];

    for (case, id) in rows {
        let (status, reply) = read(&router, REGION, id).await;
        assert_eq!(
            status, 400,
            "case {case:?}: GetMember must refuse an account that is not an associated \
             member, got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            "ValidationException",
            "case {case:?}: the refusal must be the modelled ValidationException, \
             got {reply:?}"
        );
        assert_eq!(
            error_message(&reply),
            NOT_AN_ASSOCIATED_MEMBER_MESSAGE,
            "case {case:?}: expected {NOT_AN_ASSOCIATED_MEMBER_MESSAGE:?}, got {reply:?}"
        );
    }
}

/// An association belongs to the region the create was signed for: each region
/// reads only its own, and `DisableMacie` — which "deletes all settings and
/// resources for a Macie account" — takes that region's associations with it
/// and leaves another region's untouched.
#[tokio::test]
async fn an_association_belongs_to_the_region_it_was_made_in() {
    let router = emulator();
    let associations = [(REGION, "111122223333"), (OTHER_REGION, "222233334444")];

    for (region, account) in associations {
        enable_in(&router, region, "{}").await;
        let (status, reply) = create(
            &router,
            region,
            account,
            &format!("{account}@example.com"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?}: a create must answer 200, got {status} with {reply:?}"
        );
        assert_eq!(
            reply["arn"].as_str(),
            Some(expected_arn(region, account).as_str()),
            "case {region:?}: the ARN carries the region the create addressed, got {reply:?}"
        );
    }

    for (region, account) in associations {
        let (status, record) = read(&router, region, account).await;
        assert_eq!(
            status, 200,
            "case {region:?}: its own association must be readable, got {status} with {record:?}"
        );
        for (other, _) in associations.iter().filter(|(other, _)| *other != region) {
            let (status, reply) = read(&router, other, account).await;
            assert_eq!(
                status, 400,
                "case {region:?} read from {other:?}: an association of another region is \
                 not an associated member here, got {status} with {reply:?}"
            );
        }
    }

    let (status, reply) = call_in(&router, REGION, "DELETE", "/macie", "").await;
    assert_eq!(
        status, 200,
        "case \"disable Macie\": DisableMacie must answer 200, got {status} with {reply:?}"
    );
    enable_in(&router, REGION, "{}").await;

    let (status, reply) = read(&router, REGION, associations[0].1).await;
    assert_eq!(
        status, 400,
        "case \"after re-enabling Macie\": the association was deleted with the session, \
         got {status} with {reply:?}"
    );
    let (status, record) = read(&router, OTHER_REGION, associations[1].1).await;
    assert_eq!(
        status, 200,
        "case \"another region after a disable\": its association survives, \
         got {status} with {record:?}"
    );
}

/// Associating an account that is already a member states that one association
/// again: the ARN is the same, the details the second call names replace the
/// first call's, and there is still exactly one association to read. The rows
/// are the two members the second call can restate.
#[tokio::test]
async fn associating_the_same_account_again_restates_the_one_association() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    let account = "111122223333";
    let (status, first) = create(&router, REGION, account, "first@example.com", None).await;
    assert_eq!(
        status, 200,
        "case \"first create\": expected 200, got {status} with {first:?}"
    );

    let tags: BTreeMap<String, String> = [("stage".to_string(), "second".to_string())]
        .into_iter()
        .collect();
    let (status, second) =
        create(&router, REGION, account, "second@example.com", Some(&tags)).await;
    assert_eq!(
        status, 200,
        "case \"restate the association\": expected 200, got {status} with {second:?}"
    );
    assert_eq!(
        second["arn"], first["arn"],
        "case \"restate the association\": the account id determines the ARN, so it is \
         unchanged, got {second:?} after {first:?}"
    );

    let (status, record) = read(&router, REGION, account).await;
    assert_eq!(
        status, 200,
        "case \"read the restated association\": expected 200, got {status} with {record:?}"
    );
    assert_eq!(
        record["email"].as_str(),
        Some("second@example.com"),
        "case \"read the restated association\": the details the second call named are the \
         stored ones, got {record:?}"
    );
    assert_eq!(
        record["tags"]["stage"].as_str(),
        Some("second"),
        "case \"read the restated association\": the tags the second call named are stored, \
         got {record:?}"
    );
}

/// `ListMembers` asked for all accounts enumerates exactly the associations the
/// region holds, paging by `maxResults` and resuming from its own `nextToken`,
/// and reports each one with the same values the id-addressed read does. The
/// rows are the page sizes the enumeration is walked with, so what is pinned is
/// the whole enumeration rather than one page.
///
/// Every association here was just created, so no membership invitation has
/// been sent for it and only the view that asks for all accounts reaches it.
#[tokio::test]
async fn the_listing_enumerates_exactly_the_associations_a_region_holds() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    let accounts: Vec<String> = (1..=7)
        .map(|index| format!("1111222233{index:02}"))
        .collect();
    for account in &accounts {
        let (status, reply) = create(
            &router,
            REGION,
            account,
            &format!("{account}@example.com"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {account:?}: a create must answer 200, got {status} with {reply:?}"
        );
    }
    // One association in another region, which this region's enumeration must
    // not reach.
    let (status, reply) = create(
        &router,
        OTHER_REGION,
        "999988887777",
        "elsewhere@example.com",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"associate in another region\": expected 200, got {status} with {reply:?}"
    );

    let mut expected: Vec<String> = accounts.clone();
    expected.sort();

    for page_size in [None, Some(1), Some(3), Some(25)] {
        let case = format!("maxResults {page_size:?}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One request per page, plus one, so a token that never clears is a
        // failure rather than a hang.
        for _ in 0..=expected.len() {
            let mut uri = MEMBERS_URI.to_string();
            // Asked for ALL accounts, which is what makes this the whole
            // enumeration of what the region holds.
            let mut query: Vec<String> = vec!["onlyAssociated=false".to_string()];
            if let Some(size) = page_size {
                query.push(format!("maxResults={size}"));
            }
            if let Some(token) = token.as_deref() {
                query.push(format!("nextToken={token}"));
            }
            if !query.is_empty() {
                uri.push('?');
                uri.push_str(&query.join("&"));
            }

            let (status, page) = call_in(&router, REGION, "GET", &uri, "").await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListMembers must answer 200, got {status} with {page:?}"
            );
            let items = page["members"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a page must carry members, got {page:?}"));
            if let Some(size) = page_size {
                assert!(
                    items.len() <= usize::try_from(size).unwrap_or_default(),
                    "case {case:?}: a page must not exceed maxResults, got {page:?}"
                );
            }
            for item in items {
                let account = item["accountId"].as_str().unwrap_or_default().to_string();
                assert_eq!(
                    item["arn"].as_str(),
                    Some(expected_arn(REGION, &account).as_str()),
                    "case {case:?}: the summary carries the stored ARN, got {item:?}"
                );
                assert_eq!(
                    item["email"].as_str(),
                    Some(format!("{account}@example.com").as_str()),
                    "case {case:?}: the summary carries the stored email, got {item:?}"
                );
                assert_eq!(
                    item["relationshipStatus"].as_str(),
                    Some(CREATED_RELATIONSHIP_STATUS),
                    "case {case:?}: the summary carries the stored status, got {item:?}"
                );
                assert!(
                    item["updatedAt"]
                        .as_str()
                        .is_some_and(|instant| instant.ends_with('Z')),
                    "case {case:?}: an instant is reported as a UTC date-time string, \
                     got {item:?}"
                );
                seen.push(account);
            }

            token = page["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }

        assert!(
            token.is_none(),
            "case {case:?}: the enumeration must end, got a token after {seen:?}"
        );
        seen.sort();
        assert_eq!(
            seen, expected,
            "case {case:?}: the enumeration must report exactly what the region holds, \
             got {seen:?}"
        );
    }

    // `onlyAssociated` selects which accounts are reported: no association
    // here has a live membership yet, so only the view that asks for all
    // accounts reports them.
    for (only_associated, want) in [
        ("true", Vec::new()),
        ("false", expected.clone()),
        ("FALSE", expected.clone()),
    ] {
        let (status, page) = call_in(
            &router,
            REGION,
            "GET",
            &format!("{MEMBERS_URI}?onlyAssociated={only_associated}"),
            "",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {only_associated:?}: ListMembers must answer 200, got {status} with {page:?}"
        );
        let mut seen: Vec<String> = page["members"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item["accountId"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        seen.sort();
        assert_eq!(
            seen, want,
            "case {only_associated:?}: expected {want:?}, got {seen:?}"
        );
    }

    // The other region enumerates only its own.
    let (status, page) = call_in(
        &router,
        OTHER_REGION,
        "GET",
        &format!("{MEMBERS_URI}?onlyAssociated=false"),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"another region\": ListMembers must answer 200, got {status} with {page:?}"
    );
    let elsewhere: Vec<String> = page["members"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["accountId"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        elsewhere,
        vec!["999988887777".to_string()],
        "case \"another region\": each region enumerates its own associations, \
         got {elsewhere:?}"
    );
}

/// A `nextToken` this service did not issue names no page, so it is refused 400
/// `ValidationException` rather than read as "start again". The rows are the
/// token forms a client can send.
#[tokio::test]
async fn a_foreign_next_token_is_refused() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    for case in ["not-a-token", "abc", "ff", "%%%"] {
        let (status, reply) = call_in(
            &router,
            REGION,
            "GET",
            &format!("{MEMBERS_URI}?nextToken={case}"),
            "",
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a foreign nextToken must answer 400, got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            "ValidationException",
            "case {case:?}: the refusal must be the modelled ValidationException, \
             got {reply:?}"
        );
    }
}

/// Every operation of the member plane is refused 403 `AccessDeniedException` in
/// a region where nothing has enabled Macie: a member plane exists only under a
/// Macie session. The rows are the operations.
#[tokio::test]
async fn the_member_plane_needs_a_macie_session() {
    let router = emulator();

    let calls = [
        (
            "CreateMember",
            "POST",
            MEMBERS_URI.to_string(),
            serde_json::json!({
                "account": { "accountId": "111122223333", "email": "a@example.com" }
            })
            .to_string(),
        ),
        (
            "GetMember",
            "GET",
            format!("{MEMBERS_URI}/111122223333"),
            String::new(),
        ),
        ("ListMembers", "GET", MEMBERS_URI.to_string(), String::new()),
        (
            "DeleteMember",
            "DELETE",
            format!("{MEMBERS_URI}/111122223333"),
            String::new(),
        ),
        (
            "CreateMember naming the caller's own account",
            "POST",
            MEMBERS_URI.to_string(),
            serde_json::json!({
                "account": { "accountId": own_account(), "email": "self@example.com" }
            })
            .to_string(),
        ),
    ];

    for (case, method, uri, body) in &calls {
        let (status, reply) = call_in(&router, REGION, method, uri, body).await;
        assert_eq!(
            status, 403,
            "case {case:?}: Macie is not enabled here, so the call is refused, \
             got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            "AccessDeniedException",
            "case {case:?}: the refusal must be the modelled AccessDeniedException, \
             got {reply:?}"
        );
    }
}

/// Whether a reply carries no document of its own: `DeleteMemberResponse` models
/// no members, so an accepted delete answers an empty body or an empty object
/// and nothing else.
fn is_empty_document(reply: &serde_json::Value) -> bool {
    reply.is_null() || reply.as_object().is_some_and(|members| members.is_empty())
}

/// A delete drops EXACTLY the association it addresses: the account it names is
/// no longer readable and no longer enumerated, every other association the
/// region holds is untouched, and an association of the SAME account in another
/// region stays where it is — an association belongs to the region it was made
/// in. The rows are the associations the region holds, each deleted in turn out
/// of a registry that still holds the rest, so what is pinned is the whole
/// registry after each delete rather than one call.
#[tokio::test]
async fn a_delete_drops_exactly_the_association_it_addresses() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    let accounts: Vec<String> = (1..=5)
        .map(|index| format!("1111222233{index:02}"))
        .collect();
    for account in &accounts {
        let (status, reply) = create(
            &router,
            REGION,
            account,
            &format!("{account}@example.com"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {account:?}: a create must answer 200, got {status} with {reply:?}"
        );
    }
    // The first account is associated in the OTHER region too, so the delete of
    // its association here has a second association of the same account to
    // leave alone.
    let shared = accounts[0].clone();
    let (status, reply) = create(
        &router,
        OTHER_REGION,
        &shared,
        "shared@example.com",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"associate the same account in another region\": expected 200, \
         got {status} with {reply:?}"
    );

    let mut remaining: Vec<String> = accounts.clone();
    remaining.sort();

    for account in &accounts {
        let (status, reply) = delete(&router, REGION, account).await;
        assert_eq!(
            status, 200,
            "case {account:?}: DeleteMember must answer 200, got {status} with {reply:?}"
        );
        assert!(
            is_empty_document(&reply),
            "case {account:?}: a delete reports no document of its own, got {reply:?}"
        );

        let (read_status, read_reply) = read(&router, REGION, account).await;
        assert_eq!(
            read_status, 400,
            "case {account:?}: the deleted association must not be readable, \
             got {read_status} with {read_reply:?}"
        );
        assert_eq!(
            error_message(&read_reply),
            NOT_AN_ASSOCIATED_MEMBER_MESSAGE,
            "case {account:?}: expected {NOT_AN_ASSOCIATED_MEMBER_MESSAGE:?}, \
             got {read_reply:?}"
        );

        remaining.retain(|held| held != account);
        let enumerated = associated_accounts(&router, REGION, account).await;
        assert_eq!(
            enumerated, remaining,
            "case {account:?}: the enumeration must report exactly the associations \
             still held, got {enumerated:?}"
        );
        for held in &remaining {
            let (status, record) = read(&router, REGION, held).await;
            assert_eq!(
                status, 200,
                "case {account:?} with {held:?} still held: another association must be \
                 untouched, got {status} with {record:?}"
            );
        }
    }

    let (status, record) = read(&router, OTHER_REGION, &shared).await;
    assert_eq!(
        status, 200,
        "case \"the same account in another region\": its own association survives a \
         delete addressed elsewhere, got {status} with {record:?}"
    );
    assert_eq!(
        record["email"].as_str(),
        Some("shared@example.com"),
        "case \"the same account in another region\": that region's association is \
         reported unchanged, got {record:?}"
    );
    let elsewhere = associated_accounts(&router, OTHER_REGION, "another region").await;
    assert_eq!(
        elsewhere,
        vec![shared.clone()],
        "case \"another region\": each region holds its own associations, got {elsewhere:?}"
    );
}

/// What a delete STATES is its postcondition — the region holds no association
/// for the account it names — rather than the state it found, so it reports that
/// outcome whether or not a record was there to drop, and one delete cannot be
/// told from another by its reply. The rows span what the addressed id can be:
/// an association that exists, the same account a second time, an account never
/// associated, an id of twelve digits no account of this store uses, the
/// caller's own account (which can never be a member) and an account associated
/// only in another region. An id that is not an account id at all is not among
/// them: its FORM is read before any association is, and refuses the request
/// (`src/service`'s request-line suite). The READ of each of those accounts
/// keeps its own contract and is refused, and afterwards the account can be
/// associated again — so what the delete dropped was the record itself.
#[tokio::test]
async fn a_delete_reports_the_region_holding_no_association_whatever_was_there() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    enable_in(&router, OTHER_REGION, "{}").await;

    let associated = "111122223333";
    let (status, reply) = create(
        &router,
        REGION,
        associated,
        "associated@example.com",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"associate the account to delete\": expected 200, got {status} with {reply:?}"
    );

    let elsewhere = "555566667777";
    let (status, reply) = create(
        &router,
        OTHER_REGION,
        elsewhere,
        "elsewhere@example.com",
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"associate in another region\": expected 200, got {status} with {reply:?}"
    );

    let own = own_account();
    let rows: Vec<(&str, &str)> = vec![
        ("an association that exists", associated),
        ("the same account a second time", associated),
        ("an account never associated", "222233334444"),
        ("an id no account of this store uses", "000000000000"),
        ("the caller's own account", own.as_str()),
        ("an account associated only in another region", elsewhere),
    ];

    // The reply the row that DID drop a record answered, which every other row
    // has to answer too: what the call states is its postcondition, so one
    // delete cannot be told from another by its reply.
    let mut answered: Option<(u16, serde_json::Value)> = None;

    for (case, id) in rows {
        let (status, reply) = delete(&router, REGION, id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteMember must answer 200, got {status} with {reply:?}"
        );
        assert!(
            is_empty_document(&reply),
            "case {case:?}: a delete reports no document of its own, got {reply:?}"
        );
        match answered.as_ref() {
            None => answered = Some((status, reply.clone())),
            Some((first_status, first_reply)) => assert_eq!(
                (status, &reply),
                (*first_status, first_reply),
                "case {case:?}: every delete answers what the one that removed a record \
                 answered, got {status} with {reply:?}"
            ),
        }

        // The READ of such an account keeps its own contract: it has nothing to
        // report, so it is refused with the modelled ValidationException and the
        // service's sentence. Asserting both here is what keeps this case from
        // passing against a member plane that simply accepts everything.
        let (read_status, read_reply) = read(&router, REGION, id).await;
        assert_eq!(
            read_status, 400,
            "case {case:?}: the region must hold no association for the account \
             afterwards, got {read_status} with {read_reply:?}"
        );
        assert_eq!(
            error_code(&read_reply),
            "ValidationException",
            "case {case:?}: the read refusal must be the modelled ValidationException, \
             got {read_reply:?}"
        );
        assert_eq!(
            error_message(&read_reply),
            NOT_AN_ASSOCIATED_MEMBER_MESSAGE,
            "case {case:?}: expected {NOT_AN_ASSOCIATED_MEMBER_MESSAGE:?}, \
             got {read_reply:?}"
        );
    }

    let held = associated_accounts(&router, REGION, "after every delete").await;
    assert_eq!(
        held,
        Vec::<String>::new(),
        "case \"after every delete\": the region holds no association at all, got {held:?}"
    );

    // A delete addressed at this region never reached the other region's
    // association.
    let (status, record) = read(&router, OTHER_REGION, elsewhere).await;
    assert_eq!(
        status, 200,
        "case \"an account associated only in another region\": that association is \
         untouched, got {status} with {record:?}"
    );

    // The record itself went, so the account is associated afresh rather than
    // restated: the association reports what this create named.
    let (status, reply) = create(&router, REGION, associated, "again@example.com", None).await;
    assert_eq!(
        status, 200,
        "case \"associate again after the delete\": expected 200, got {status} with {reply:?}"
    );
    let (status, record) = read(&router, REGION, associated).await;
    assert_eq!(
        status, 200,
        "case \"associate again after the delete\": the new association must be readable, \
         got {status} with {record:?}"
    );
    assert_eq!(
        record["email"].as_str(),
        Some("again@example.com"),
        "case \"associate again after the delete\": the details the new create named are \
         the stored ones, got {record:?}"
    );
    assert_eq!(
        record["relationshipStatus"].as_str(),
        Some(CREATED_RELATIONSHIP_STATUS),
        "case \"associate again after the delete\": a fresh association starts in the \
         status the service assigns it, got {record:?}"
    );
}

// --- The invitation half of the member plane -------------------------------
//
// `CreateInvitations` sends the membership invitation an association is
// established by, and `GetInvitationsCount` sizes the invitations the region's
// endpoint received. They live in this suite because what a send acts on is the
// associations above: the cases below create them through `CreateMember` and
// read them back through `GetMember`.

/// The send's URI, from `CreateInvitations`'s `@http` binding.
const INVITATIONS_URI: &str = "/invitations";

/// The count's URI, from `GetInvitationsCount`'s `@http` binding.
const INVITATIONS_COUNT_URI: &str = "/invitations/count";

/// The `RelationshipStatus` an association carries once an invitation has been
/// sent for it. An entry of the modelled `RelationshipStatus` enum
/// (`smithy_query(query="shape",shape="RelationshipStatus")`).
const INVITED_RELATIONSHIP_STATUS: &str = "Invited";

/// The `ErrorCode` a per-account report names a failure of the caller's own
/// making under. An entry of the modelled `ErrorCode` enum.
const CLIENT_ERROR_CODE: &str = "ClientError";

/// How the service refuses a call made in a region where Macie is not enabled.
/// Fixed text, spelled out here rather than read from the crate so this
/// expectation can fail.
const MACIE_NOT_ENABLED_MESSAGE: &str = "Macie is not enabled";

/// How a paginated read refuses a `nextToken` it did not issue. Fixed text,
/// spelled out here for the same reason.
const FOREIGN_PAGE_TOKEN_MESSAGE: &str = "The nextToken is not a token that this service issued.";

/// Send a membership invitation to `accounts`, in `region`.
async fn invite(
    router: &MultiServiceRouter,
    region: &str,
    accounts: &[&str],
) -> (u16, serde_json::Value) {
    let body = serde_json::json!({ "accountIds": accounts });
    call_in(router, region, "POST", INVITATIONS_URI, &body.to_string()).await
}

/// The account ids `unprocessedAccounts` reports, in the order the response
/// carries them — each one required to carry the per-account error class and
/// the sentence the service states for an account it holds no association for.
fn unprocessed(reply: &serde_json::Value, case: &str) -> Vec<String> {
    let reported = reply["unprocessedAccounts"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the send reports an array, got {reply:?}"));
    reported
        .iter()
        .map(|entry| {
            assert_eq!(
                entry["errorCode"].as_str().unwrap_or_default(),
                CLIENT_ERROR_CODE,
                "case {case:?}: the per-account error class must be {CLIENT_ERROR_CODE:?}, \
                 got {entry:?}"
            );
            assert_eq!(
                entry["errorMessage"].as_str().unwrap_or_default(),
                NOT_AN_ASSOCIATED_MEMBER_MESSAGE,
                "case {case:?}: the per-account explanation must be the service's sentence, \
                 got {entry:?}"
            );
            entry["accountId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a reported account names an id, got {entry:?}")
                })
                .to_string()
        })
        .collect()
}

/// The invitations `region` reports as received, which every case requires to
/// be a number.
async fn invitations_count(router: &MultiServiceRouter, region: &str, case: &str) -> i64 {
    let (status, reply) = call_in(router, region, "GET", INVITATIONS_COUNT_URI, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetInvitationsCount must answer 200 in {region:?}, got {status} \
         with {reply:?}"
    );
    reply["invitationsCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: the count is a number, got {reply:?}"))
}

/// Associate `account` in `region`, requiring the documented 200 — the
/// precondition a send acts on.
async fn associate(router: &MultiServiceRouter, region: &str, account: &str, case: &str) {
    let (status, reply) = create(
        router,
        region,
        account,
        &format!("{account}@example.com"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateMember must answer 200 for {account:?}, got {status} \
         with {reply:?}"
    );
}

/// The count reports the invitations one region's endpoint received, and a send
/// explains every account it could not invite.
///
/// The rows differ along how many accounts are associated, how many of them the
/// send names, whether it names one twice, and whether it names an account with
/// no association at all.
#[tokio::test]
async fn the_invitations_count_reports_what_the_region_received() {
    struct Row {
        case: &'static str,
        associated: &'static [&'static str],
        invited: &'static [&'static str],
        expected: i64,
        unprocessed: &'static [&'static str],
    }
    let rows = [
        Row {
            case: "no association and no send",
            associated: &[],
            invited: &[],
            expected: 0,
            unprocessed: &[],
        },
        Row {
            case: "an association no invitation was sent for",
            associated: &["111111111111"],
            invited: &[],
            expected: 0,
            unprocessed: &[],
        },
        Row {
            case: "one associated account invited",
            associated: &["111111111111"],
            invited: &["111111111111"],
            expected: 1,
            unprocessed: &[],
        },
        Row {
            case: "two associated accounts invited by one call",
            associated: &["111111111111", "222222222222"],
            invited: &["111111111111", "222222222222"],
            expected: 1,
            unprocessed: &[],
        },
        Row {
            case: "the same account named twice by one call",
            associated: &["111111111111"],
            invited: &["111111111111", "111111111111"],
            expected: 1,
            unprocessed: &[],
        },
        Row {
            case: "an account with no association",
            associated: &[],
            invited: &["111111111111"],
            expected: 0,
            unprocessed: &["111111111111"],
        },
        Row {
            case: "one associated account beside one with no association",
            associated: &["111111111111"],
            invited: &["111111111111", "999999999999"],
            expected: 1,
            unprocessed: &["999999999999"],
        },
    ];

    for row in rows {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        enable_in(&router, OTHER_REGION, "{}").await;
        for account in row.associated {
            associate(&router, REGION, account, row.case).await;
        }
        if !row.invited.is_empty() {
            let (status, reply) = invite(&router, REGION, row.invited).await;
            assert_eq!(
                status, 200,
                "case {:?}: CreateInvitations must answer 200, got {status} with {reply:?}",
                row.case
            );
            let reported = unprocessed(&reply, row.case);
            assert_eq!(
                reported, row.unprocessed,
                "case {:?}: expected {:?} reported unprocessed, got {reported:?}",
                row.case, row.unprocessed
            );
        }
        let actual = invitations_count(&router, REGION, row.case).await;
        assert_eq!(
            actual, row.expected,
            "case {:?}: expected the region to report {} invitation(s), got {actual}",
            row.case, row.expected
        );
        // The send addressed one region's endpoint, so no other region's inbox
        // holds anything.
        let elsewhere = invitations_count(&router, OTHER_REGION, row.case).await;
        assert_eq!(
            elsewhere, 0,
            "case {:?}: another region's inbox must report 0, got {elsewhere}",
            row.case
        );
    }
}

/// A second send through the same endpoint re-sends the invitation that is
/// outstanding rather than adding another: one account sends it, so one
/// invitation of that account is outstanding at a time.
///
/// The rows are the ways a second send is made: the same account again, and a
/// further associated account.
#[tokio::test]
async fn a_second_send_re_sends_the_outstanding_invitation() {
    for (case, second) in [
        ("the same account again", "111111111111"),
        ("a second associated account", "222222222222"),
    ] {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        associate(&router, REGION, "111111111111", case).await;
        associate(&router, REGION, second, case).await;

        let (status, reply) = invite(&router, REGION, &["111111111111"]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first send must answer 200, got {status} with {reply:?}"
        );
        assert_eq!(
            invitations_count(&router, REGION, case).await,
            1,
            "case {case:?}: the region reports the invitation it received"
        );

        let (status, reply) = invite(&router, REGION, &[second]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the second send must answer 200, got {status} with {reply:?}"
        );
        assert_eq!(
            unprocessed(&reply, case),
            Vec::<String>::new(),
            "case {case:?}: an associated account is processed, got {reply:?}"
        );
        let actual = invitations_count(&router, REGION, case).await;
        assert_eq!(
            actual, 1,
            "case {case:?}: one invitation of the sending account is outstanding, got {actual}"
        );
        // The second send reached the association it named: a send stamps every
        // account it invites.
        let (status, record) = read(&router, REGION, second).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetMember must answer 200, got {status} with {record:?}"
        );
        assert_eq!(
            record["relationshipStatus"].as_str(),
            Some(INVITED_RELATIONSHIP_STATUS),
            "case {case:?}: the invitation is outstanding for that account, got {record:?}"
        );
    }
}

/// The caller's OWN account is one of the accounts no invitation can be sent
/// to: an account is never its own member, so it is reported rather than
/// invited, and the region's inbox stays empty.
#[tokio::test]
async fn the_calling_account_cannot_be_invited() {
    let case = "the calling account";
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    let own = own_account();
    let (status, reply) = invite(&router, REGION, &[own.as_str()]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateInvitations must answer 200, got {status} with {reply:?}"
    );
    let reported = unprocessed(&reply, case);
    assert_eq!(
        reported,
        vec![own.clone()],
        "case {case:?}: the calling account must be reported, got {reported:?}"
    );
    let actual = invitations_count(&router, REGION, case).await;
    assert_eq!(
        actual, 0,
        "case {case:?}: nothing was sent, so the count must be 0, got {actual}"
    );
}

/// The count is answered whatever session the addressed region carries, and the
/// invitations it received outlive one: an invitation was sent TO this account,
/// so it is none of what enabling Macie in a region creates or disabling it
/// deletes.
///
/// The rows are the ways a region comes to have no session: Macie was never
/// enabled there, and the session it had was disabled after an invitation had
/// been received through its endpoint.
#[tokio::test]
async fn the_invitations_count_is_answered_without_a_macie_session() {
    for (case, received_first, expected) in [
        ("a region Macie was never enabled in", false, 0_i64),
        ("a region whose session was disabled", true, 1),
    ] {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        if received_first {
            enable_in(&router, OTHER_REGION, "{}").await;
            associate(&router, OTHER_REGION, "111111111111", case).await;
            let (status, reply) = invite(&router, OTHER_REGION, &["111111111111"]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateInvitations must answer 200, got {status} with {reply:?}"
            );
            assert_eq!(
                invitations_count(&router, OTHER_REGION, case).await,
                1,
                "case {case:?}: the region must report the invitation it received"
            );
            let (status, reply) = call_in(&router, OTHER_REGION, "DELETE", "/macie", "").await;
            assert_eq!(
                status, 200,
                "case {case:?}: DisableMacie must answer 200, got {status} with {reply:?}"
            );
        }

        let actual = invitations_count(&router, OTHER_REGION, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the region to report {expected} invitation(s) with no \
             session, got {actual}"
        );
        let untouched = invitations_count(&router, REGION, case).await;
        assert_eq!(
            untouched, 0,
            "case {case:?}: the other region reports its own inbox, got {untouched}"
        );
    }
}

/// A send acts on the sending account's own associations, which exist only
/// where Macie is enabled, so it is refused in a region with no session and
/// leaves that region's inbox as it was.
///
/// The rows are the same two ways a region comes to have no session.
#[tokio::test]
async fn a_send_needs_a_macie_session_in_the_region() {
    for (case, received_first, expected) in [
        ("a region Macie was never enabled in", false, 0_i64),
        ("a region whose session was disabled", true, 1),
    ] {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        if received_first {
            enable_in(&router, OTHER_REGION, "{}").await;
            associate(&router, OTHER_REGION, "111111111111", case).await;
            let (status, reply) = invite(&router, OTHER_REGION, &["111111111111"]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateInvitations must answer 200, got {status} with {reply:?}"
            );
            let (status, reply) = call_in(&router, OTHER_REGION, "DELETE", "/macie", "").await;
            assert_eq!(
                status, 200,
                "case {case:?}: DisableMacie must answer 200, got {status} with {reply:?}"
            );
        }

        let (status, reply) = invite(&router, OTHER_REGION, &["111111111111"]).await;
        assert_eq!(
            status, 403,
            "case {case:?}: CreateInvitations must answer 403 with no session, got {status} \
             with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            "AccessDeniedException",
            "case {case:?}: the refusal must name the access-denied class, got {reply:?}"
        );
        assert_eq!(
            error_message(&reply),
            MACIE_NOT_ENABLED_MESSAGE,
            "case {case:?}: the refusal must state the service's sentence, got {reply:?}"
        );
        let actual = invitations_count(&router, OTHER_REGION, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: the refused send must leave the inbox at {expected}, got {actual}"
        );
    }
}

/// The send moves the association it was sent for, which that account's own
/// read reports: the status of an outstanding invitation and the instant the
/// invitation was sent at, where before the send there was neither.
#[tokio::test]
async fn a_send_moves_the_association_it_was_sent_for() {
    let case = "an associated account, invited";
    let router = emulator();
    enable_in(&router, REGION, "{}").await;
    let account = "111111111111";
    associate(&router, REGION, account, case).await;

    let (status, before) = read(&router, REGION, account).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMember must answer 200, got {status} with {before:?}"
    );
    assert_eq!(
        before["relationshipStatus"].as_str(),
        Some(CREATED_RELATIONSHIP_STATUS),
        "case {case:?}: an association starts in the created status, got {before:?}"
    );
    assert!(
        before["invitedAt"].is_null(),
        "case {case:?}: no invitation has been sent yet, got {before:?}"
    );

    let (status, reply) = invite(&router, REGION, &[account]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateInvitations must answer 200, got {status} with {reply:?}"
    );
    assert_eq!(
        unprocessed(&reply, case),
        Vec::<String>::new(),
        "case {case:?}: an associated account is processed, got {reply:?}"
    );

    let (status, after) = read(&router, REGION, account).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMember must answer 200, got {status} with {after:?}"
    );
    assert_eq!(
        after["relationshipStatus"].as_str(),
        Some(INVITED_RELATIONSHIP_STATUS),
        "case {case:?}: the invitation is outstanding, got {after:?}"
    );
    let invited_at = after["invitedAt"].as_str().unwrap_or_default();
    assert!(
        !invited_at.is_empty(),
        "case {case:?}: the association carries the instant the invitation was sent at, \
         got {after:?}"
    );
    assert_eq!(
        after["accountId"].as_str(),
        Some(account),
        "case {case:?}: the read reports the account the send named, got {after:?}"
    );
    assert_eq!(
        invitations_count(&router, REGION, case).await,
        1,
        "case {case:?}: the region reports the invitation it received"
    );
}

// --- The listing of what the region's endpoint received --------------------
//
// `ListInvitations` enumerates the same inbox `GetInvitationsCount` sizes, a
// page at a time, reporting every member the service holds for an invitation.
// The page the inbox hands out is stated over the store in the crate's
// `state::invitations` unit tests; what the cases below pin is the HTTP
// behaviour and the response body.

/// The invitations `region` reports as received, as the response carries them,
/// with `query` appended to the listing's URI.
async fn list_invitations(
    router: &MultiServiceRouter,
    region: &str,
    query: &str,
    case: &str,
) -> serde_json::Value {
    let uri = if query.is_empty() {
        INVITATIONS_URI.to_string()
    } else {
        format!("{INVITATIONS_URI}?{query}")
    };
    let (status, reply) = call_in(router, region, "GET", &uri, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListInvitations must answer 200 in {region:?}, got {status} \
         with {reply:?}"
    );
    reply
}

/// The accounts a listing reports as the senders of the invitations it carries,
/// requiring every record to carry the members the service holds for one.
fn senders(page: &serde_json::Value, case: &str) -> Vec<String> {
    page["invitations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a page must carry invitations, got {page:?}"))
        .iter()
        .map(|record| {
            let id = record["invitationId"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: an invitation names its id, got {record:?}")
            });
            // The id the service issued, in the grammar it issues a Macie
            // resource id in: lowercase alphanumerics, which is the alphabet
            // the model pins for an id of this service
            // (`CreateAllowListResponse$id` is `^[a-z0-9]{22}$`).
            assert!(
                !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                "case {case:?}: the invitation id must be the service's id grammar, got {id:?}"
            );
            assert!(
                record["invitedAt"]
                    .as_str()
                    .is_some_and(|instant| instant.ends_with('Z')),
                "case {case:?}: the instant the invitation was sent at is reported as a UTC \
                 date-time string, got {record:?}"
            );
            assert_eq!(
                record["relationshipStatus"].as_str(),
                Some(INVITED_RELATIONSHIP_STATUS),
                "case {case:?}: an invitation nobody answered is outstanding, got {record:?}"
            );
            record["accountId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an invitation names the sending account, got {record:?}")
                })
                .to_string()
        })
        .collect()
}

/// The listing enumerates exactly the invitations one region's endpoint
/// received, reporting each one with the members the service holds for it, and
/// reports nothing for a region that received none.
///
/// The rows differ along whether a send reached the region's endpoint and the
/// page size the listing is asked for, including every bound of the modelled
/// `maxResults` range (1 to 25,
/// `smithy_query(query="operation",operation="ListInvitations")`) and a request
/// naming none.
#[tokio::test]
async fn the_listing_enumerates_what_the_region_received() {
    for (case, sent) in [
        ("a region that received nothing", false),
        ("a region whose endpoint received an invitation", true),
    ] {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        if sent {
            associate(&router, REGION, "111111111111", case).await;
            let (status, reply) = invite(&router, REGION, &["111111111111"]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateInvitations must answer 200, got {status} with {reply:?}"
            );
        }

        // The send was made by this account through one region's endpoint, so
        // that is the inbox the invitation was delivered to and the account the
        // record names as its sender.
        let expected: Vec<String> = if sent {
            vec![own_account()]
        } else {
            Vec::new()
        };
        for query in ["", "maxResults=1", "maxResults=25"] {
            let case = format!("{case} asked for {query:?}");
            let page = list_invitations(&router, REGION, query, &case).await;
            let reported = senders(&page, &case);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?} as the senders, got {reported:?}"
            );
            assert!(
                page["nextToken"].is_null(),
                "case {case:?}: everything this region holds fits one page, got {page:?}"
            );
        }

        // The listing reports the inbox the request addressed, and the count
        // beside it sizes the same records.
        let elsewhere = list_invitations(&router, OTHER_REGION, "", case).await;
        assert_eq!(
            senders(&elsewhere, case),
            Vec::<String>::new(),
            "case {case:?}: another region enumerates its own inbox, got {elsewhere:?}"
        );
        let counted = invitations_count(&router, REGION, case).await;
        assert_eq!(
            counted,
            i64::try_from(expected.len()).unwrap_or_default(),
            "case {case:?}: the count sizes the records the listing reports, got {counted}"
        );
    }
}

/// The listing is answered whatever session the addressed region carries, and
/// the invitations it received outlive one: an invitation was sent TO this
/// account, so it is none of what enabling Macie in a region creates or
/// disabling it deletes.
///
/// The rows are the ways a region comes to have no session: Macie was never
/// enabled there, and the session it had was disabled after an invitation had
/// been received through its endpoint.
#[tokio::test]
async fn the_listing_is_answered_without_a_macie_session() {
    for (case, received_first) in [
        ("a region Macie was never enabled in", false),
        ("a region whose session was disabled", true),
    ] {
        let router = emulator();
        enable_in(&router, REGION, "{}").await;
        if received_first {
            enable_in(&router, OTHER_REGION, "{}").await;
            associate(&router, OTHER_REGION, "111111111111", case).await;
            let (status, reply) = invite(&router, OTHER_REGION, &["111111111111"]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: CreateInvitations must answer 200, got {status} with {reply:?}"
            );
            let (status, reply) = call_in(&router, OTHER_REGION, "DELETE", "/macie", "").await;
            assert_eq!(
                status, 200,
                "case {case:?}: DisableMacie must answer 200, got {status} with {reply:?}"
            );
        }

        let expected: Vec<String> = if received_first {
            vec![own_account()]
        } else {
            Vec::new()
        };
        let page = list_invitations(&router, OTHER_REGION, "", case).await;
        let reported = senders(&page, case);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected:?} reported with no session, got {reported:?}"
        );
    }
}

/// A `nextToken` this service did not issue names no page of the inbox either,
/// so the listing refuses it 400 `ValidationException` rather than reading it
/// as "start again". The rows are the token forms a client can send.
#[tokio::test]
async fn a_foreign_next_token_is_refused_by_the_invitation_listing() {
    let router = emulator();
    enable_in(&router, REGION, "{}").await;

    for case in ["not-a-token", "abc", "ff", "%%%"] {
        let (status, reply) = call_in(
            &router,
            REGION,
            "GET",
            &format!("{INVITATIONS_URI}?nextToken={case}"),
            "",
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a foreign nextToken must answer 400, got {status} with {reply:?}"
        );
        assert_eq!(
            error_code(&reply),
            "ValidationException",
            "case {case:?}: the refusal must be the modelled ValidationException, got {reply:?}"
        );
        assert_eq!(
            error_message(&reply),
            FOREIGN_PAGE_TOKEN_MESSAGE,
            "case {case:?}: the refusal must state the service's sentence, got {reply:?}"
        );
    }
}
