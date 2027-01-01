// SPDX-License-Identifier: CC0-1.0

//! What the account-gated surface answers a client's FIRST request after its onboarding call —
//! nothing else called on the emulator ahead of it — end to end over HTTP.
//!
//! THE RULE UNDER TEST: an account an `InitializeService` call recorded an onboarding for is one
//! Application Migration Service is INITIALIZED in, so every operation whose model declares
//! `UninitializedAccountException` answers a request acting on that account by the
//! operation's OWN contract from the client's first call after it: a create mints its record (HTTP
//! 201), a
//! `@paginated` read answers HTTP 200 with `items` present as a list (the empty list while the
//! account holds nothing the request selects), and a call addressing a resource answers the
//! refusal its own model declares for what it finds — `ResourceNotFoundException` (HTTP 404, the
//! sentence naming the kind and the id, `resourceId` the id asked for and `resourceType` that
//! kind) for a typed id the account holds no such resource under, and `ConflictException` (HTTP
//! 409, the sentence naming the API) for a request-level precondition the operation states. The
//! account refusal (HTTP 400, that shape in the `x-amzn-errortype` header and the body's
//! `__type`, and the fixed sentence `Account not initialized`) is the answer for an account this
//! service holds no initialization of: a linked account an `accountID` member names, and the
//! account the request is signed for while no onboarding of it is recorded.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (a create,
//! four `@paginated` reads, a write and a read addressing a source server by its typed id, and an
//! update stating a precondition on the request), WHICH resource family it belongs to
//! (applications, source servers, post-migration actions, remote source actions, connectors,
//! migration jobs), the FORM of the request (members present or absent, filters, tags, a page
//! size, the account named explicitly, left to the signature or not modelled at all), the ALPHABET
//! of the id asked for across the modelled `^s-[0-9a-zA-Z]{17}$` pattern and the target value
//! across the modelled `ReplicationType` catalog.
//!
//! What this suite adds to its siblings: `first_call_reads_and_refusals.rs` reads the same
//! surface and `served_account_is_onboarded_without_a_call.rs` spans the creates and listings;
//! the rows here make NO call but the onboarding ahead of the probe, which is the position every
//! client of this emulator starts its work in.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what a create wrote is read back
//! through this service's own listing. The harness (`Mgn`, `error_code`, the account constants)
//! is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::ops::types::REPLICATION_TYPE_VALUES;
use service_com_amazonaws_mgn_applicationmigrationservice::state::AGENTLESS_REPLICATION_TYPE;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};

/// The refusal a request acting on the account this emulator serves must never be answered with,
/// the status the model states for it
/// (`smithy_query(query="operation",operation="CreateApplication")`:
/// `UninitializedAccountException`, `httpError` 400) and the one fixed sentence this service
/// words it with.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The modelled refusal for a typed id the account holds no resource under, and its status
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for a request whose target value an API may not set, and its status
/// (`smithy_query(query="shape",shape="ConflictException")`: `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// How this service names the source server kind in a not-found refusal, in `resourceType` and in
/// the sentence alike.
const SOURCE_SERVER_KIND: &str = "Source server";

/// `sourceServerID`s of the modelled shape (`^s-[0-9a-zA-Z]{17}$`, `@length` 19..19) that the
/// account holds no source server under, one per body alphabet the pattern allows.
const UNHELD_SERVERS: &[(&str, &str)] = &[
    ("an all-digit sourceServerID", "s-00000000000000000"),
    ("an all-letter sourceServerID", "s-zzzzzzzzzzzzzzzzz"),
    ("a mixed-case sourceServerID", "s-A1b2C3d4E5f6G7h8I"),
];

/// What one gated call owes the account this emulator serves on a client's first request.
struct FirstRequest {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The status the operation's own contract owes it.
    status: u16,
    /// The error shape among those answers that is a refusal, `None` for a served answer.
    code: Option<&'static str>,
    /// Whether the answer carries a `@paginated` page, whose `items` must be the empty list.
    pages: bool,
    /// Whether the operation's model carries an `accountID` member
    /// (`smithy_query(query="operation",…)`) — only such an operation can be asked about an
    /// account other than the one the request is signed for.
    addresses_an_account: bool,
}

/// The post-migration action a write addresses an unheld source server with: the members
/// `PutSourceServerAction` requires (`smithy_query(query="operation",
/// operation="PutSourceServerAction")`: `actionID`, `actionName`, `documentIdentifier`, `order`,
/// with `OrderType` range 1001..10000), so the request clears the boundary and reaches the
/// handler.
fn action_members(server: &str) -> Value {
    json!({
        "sourceServerID": server,
        "actionID": "validate-connectivity",
        "actionName": "validate connectivity",
        "documentIdentifier": "AWSMigration-ValidateNetworkConnectivity",
        "order": 1001,
    })
}

/// The gated calls this suite spans, each well formed, so what decides the answer is the
/// account's initialization and then the operation's own contract and nothing else.
///
/// `account` names the account the request addresses for the operations whose model carries an
/// `accountID` member; a request that names none acts on the account it was signed for.
fn first_requests(account: Option<&str>) -> Vec<FirstRequest> {
    let scoped = |mut body: Value, addresses_an_account: bool| -> Value {
        if let (Some(account), true) = (account, addresses_an_account) {
            body["accountID"] = json!(account);
        }
        body
    };
    let mut rows = vec![
        FirstRequest {
            case: "CreateApplication, a name only",
            operation: "CreateApplication",
            body: scoped(json!({"name": "billing-app"}), true),
            status: 201,
            code: None,
            pages: false,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "CreateApplication, a name, a description and tags",
            operation: "CreateApplication",
            body: scoped(
                json!({"name": "search-app", "description": "demo", "tags": {"env": "dev"}}),
                true,
            ),
            status: 201,
            code: None,
            pages: false,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "DescribeSourceServers, no filters",
            operation: "DescribeSourceServers",
            body: scoped(json!({}), true),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "DescribeSourceServers, a sourceServerIDs filter the account holds none of",
            operation: "DescribeSourceServers",
            body: scoped(
                json!({"filters": {"sourceServerIDs": [UNHELD_SERVERS[0].1]}}),
                true,
            ),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "DescribeJobs, no filters",
            operation: "DescribeJobs",
            body: scoped(json!({}), true),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "DescribeJobs, a jobIDs filter naming a job nothing holds and a page size",
            operation: "DescribeJobs",
            body: scoped(
                json!({"filters": {"jobIDs": ["mgnjob-00000000000000000"]}, "maxResults": 10}),
                true,
            ),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "ListRemoteSourceActions, no members",
            operation: "ListRemoteSourceActions",
            body: scoped(json!({}), true),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: true,
        },
        FirstRequest {
            case: "ListRemoteSourceActions, a page size",
            operation: "ListRemoteSourceActions",
            body: scoped(json!({"maxResults": 5}), true),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: true,
        },
        FirstRequest {
            // `ListConnectors` models no `accountID` member, so it can only ever act on the
            // account the request is signed for: the row that shows the gate's answer does not
            // depend on an operation carrying that member.
            case: "ListConnectors, no members",
            operation: "ListConnectors",
            body: json!({}),
            status: 200,
            code: None,
            pages: true,
            addresses_an_account: false,
        },
    ];
    // One row per id alphabet, for the write and the read that address a source server by its
    // typed id and for the update whose target the API may set: the account holds none of them,
    // so each owes the per-resource not-found rather than the account refusal.
    for (case, server) in UNHELD_SERVERS {
        rows.push(FirstRequest {
            case,
            operation: "PutSourceServerAction",
            body: scoped(action_members(server), true),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            pages: false,
            addresses_an_account: true,
        });
        rows.push(FirstRequest {
            case,
            operation: "ListSourceServerActions",
            body: scoped(json!({"sourceServerID": server}), true),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            pages: false,
            addresses_an_account: true,
        });
        rows.push(FirstRequest {
            case,
            operation: "UpdateSourceServerReplicationType",
            body: scoped(
                json!({
                    "sourceServerID": server,
                    "replicationType": AGENTLESS_REPLICATION_TYPE,
                }),
                true,
            ),
            status: NOT_FOUND_STATUS,
            code: Some(NOT_FOUND),
            pages: false,
            addresses_an_account: true,
        });
    }
    // The replication types this API may NOT set: a fact about the request, so the conflict
    // outranks the not-found for the same unheld server.
    for replication_type in REPLICATION_TYPE_VALUES
        .iter()
        .filter(|value| **value != AGENTLESS_REPLICATION_TYPE)
    {
        rows.push(FirstRequest {
            case: "UpdateSourceServerReplicationType, a type this API may not set",
            operation: "UpdateSourceServerReplicationType",
            body: scoped(
                json!({
                    "sourceServerID": UNHELD_SERVERS[0].1,
                    "replicationType": replication_type,
                }),
                true,
            ),
            status: CONFLICT_STATUS,
            code: Some(CONFLICT),
            pages: false,
            addresses_an_account: true,
        });
    }
    rows
}

/// RULE: every gated entry point answers a client's first request after its onboarding call by
/// the operation's own contract — the status it owes, the refusal its own model declares for what
/// it finds, and an `items` list for a page — and never with the account refusal, because the
/// account the onboarding recorded is one the service is initialized in.
#[tokio::test]
async fn every_gated_entry_point_answers_a_first_request_by_its_own_contract() {
    // The account the request names explicitly, and the account it leaves to the signature: both
    // are the account this emulator serves, so both read the same record.
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for row in first_requests(account) {
            // A fresh emulator per row with nothing but the onboarding called on it: the answer
            // below is the one a client gets with its first request after that call.
            let mgn = Mgn::new();
            mgn.initialize().await;
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(row.operation, &row.body)
                .await;
            assert_eq!(
                status, row.status,
                "case {:?} / {} (accountID {account:?}): expected {} on a first request, got \
                 {status} with {answer:?}",
                row.case, row.operation, row.status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} / {} (accountID {account:?}): an onboarded account must never be told \
                 to initialize itself, got {answer:?}",
                row.case, row.operation
            );
            match row.code {
                Some(code) => assert_eq!(
                    (error_code(&answer), error_type.as_deref()),
                    (code, Some(code)),
                    "case {:?} / {} (accountID {account:?}): expected {code:?} in both the body \
                     and the header, got {answer:?} with {error_type:?}",
                    row.case, row.operation
                ),
                None => assert_eq!(
                    error_type, None,
                    "case {:?} / {} (accountID {account:?}): a served answer carries no \
                     error-type header, got {error_type:?}",
                    row.case, row.operation
                ),
            }
            if row.pages {
                assert_eq!(
                    answer["items"].as_array().map(Vec::len),
                    Some(0),
                    "case {:?} / {} (accountID {account:?}): expected items as the empty list, \
                     got {answer:?}",
                    row.case, row.operation
                );
                assert!(
                    answer["nextToken"].is_null(),
                    "case {:?} / {} (accountID {account:?}): an empty page has nothing following \
                     it, got {:?}",
                    row.case,
                    row.operation,
                    answer["nextToken"]
                );
            }
        }
    }
}

/// RULE: the not-found a first request addressing an unheld source server is answered with names
/// WHAT was missing and WHICH one — the sentence's fixed text around the id the request asked
/// for, `resourceId` that id and `resourceType` the kind.
#[tokio::test]
async fn the_not_found_of_a_first_request_names_the_id_the_request_asked_for() {
    for (case, server) in UNHELD_SERVERS {
        for (operation, body) in [
            ("PutSourceServerAction", action_members(server)),
            (
                "ListSourceServerActions",
                json!({"sourceServerID": server}),
            ),
            (
                "UpdateSourceServerReplicationType",
                json!({
                    "sourceServerID": server,
                    "replicationType": AGENTLESS_REPLICATION_TYPE,
                }),
            ),
        ] {
            let mgn = Mgn::new();
            mgn.initialize().await;
            let (status, refused) = mgn.call(operation, &body).await;
            assert_eq!(
                (status, error_code(&refused)),
                (NOT_FOUND_STATUS, NOT_FOUND),
                "case {case:?} / {operation}: expected {NOT_FOUND_STATUS} {NOT_FOUND} on a first \
                 request, got {status} with {refused:?}"
            );
            let expected = format!("Source server with Id: '{server}' was not found");
            assert_eq!(
                refused["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?} / {operation}: expected the sentence {expected:?}, got {:?}",
                refused["message"]
            );
            assert_eq!(
                (
                    refused["resourceId"].as_str(),
                    refused["resourceType"].as_str(),
                ),
                (Some(*server), Some(SOURCE_SERVER_KIND)),
                "case {case:?} / {operation}: the refusal must report what was missing and which \
                 one, got {refused:?}"
            );
        }
    }
}

/// RULE: a create a first request is answered is BACKED BY STATE — the application it minted is
/// the one this service's own listing reports, under the id and the members the create answered.
#[tokio::test]
async fn a_create_on_a_first_request_is_backed_by_state() {
    for (case, request) in [
        ("a name only", json!({"name": "billing-app"})),
        (
            "a name, a description and tags",
            json!({"name": "search-app", "description": "demo", "tags": {"env": "dev"}}),
        ),
    ] {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (status, created) = mgn.call("CreateApplication", &request).await;
        assert_eq!(
            status, 201,
            "case {case:?}: a create on a first request must mint its record, got {status} with \
             {created:?}"
        );
        let application_id = created["applicationID"].as_str().unwrap_or_default();
        // `^app-[0-9a-zA-Z]{17}$`, the model's `ApplicationID` pattern (`@length` 21..21).
        assert!(
            application_id.len() == 21
                && application_id.starts_with("app-")
                && application_id[4..].chars().all(|c| c.is_ascii_alphanumeric()),
            "case {case:?}: expected an applicationID matching ^app-[0-9a-zA-Z]{{17}}$, got \
             {application_id:?}"
        );

        let (status, listed) = mgn.call("ListApplications", &json!({})).await;
        let reported: Vec<(&str, &str)> = listed["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        Some((item["applicationID"].as_str()?, item["name"].as_str()?))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected_name = request["name"].as_str().unwrap_or_default();
        assert_eq!(
            (status, reported.as_slice()),
            (200, [(application_id, expected_name)].as_slice()),
            "case {case:?}: the listing must report the application the create minted, got \
             {status} with {listed:?}"
        );
    }
}

/// RULE: the account refusal stays answerable — an account this service holds no initialization
/// of is refused with the modelled shape, the status and the fixed sentence: the account the
/// request is signed for while nothing recorded its onboarding, and the linked account an
/// `accountID` member names.
#[tokio::test]
async fn an_account_this_service_holds_no_initialization_of_is_refused() {
    // (the case, the account the request names, whether this service holds no record of the
    // signing account's onboarding)
    for (case, account, withdrawn) in [
        ("the served account with its record taken back out", None, true),
        (
            "the served account named explicitly, with its record taken back out",
            Some(EMULATOR_ACCOUNT),
            true,
        ),
        (
            "a linked account this emulator presents no credentials for",
            Some(OTHER_ACCOUNT),
            false,
        ),
    ] {
        for row in first_requests(account) {
            if account == Some(OTHER_ACCOUNT) && !row.addresses_an_account {
                continue;
            }
            let mgn = Mgn::new();
            if withdrawn {
                // The served account comes up initialized, so the position these rows are
                // about is reached by taking that record back out.
                mgn.withdraw_initialization();
            } else {
                // The linked-account rows act on an account the caller cannot onboard, so the
                // caller's own initialization is left in place: what refuses them is the
                // account they name and nothing else.
                mgn.initialize().await;
            }
            let (status, error_type, refused) = mgn
                .call_reporting_error_type(row.operation, &row.body)
                .await;
            assert_eq!(
                (status, error_code(&refused)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {case:?} / {:?} / {}: an account holding no initialization must be refused \
                 about the account, got {status} with {refused:?}",
                row.case, row.operation
            );
            assert_eq!(
                error_type.as_deref(),
                Some(UNINITIALIZED),
                "case {case:?} / {:?} / {}: the header must name the bare shape \
                 {UNINITIALIZED:?}, got {error_type:?}",
                row.case,
                row.operation
            );
            assert_eq!(
                refused["message"].as_str(),
                Some(UNINITIALIZED_MESSAGE),
                "case {case:?} / {:?} / {}: expected the fixed sentence \
                 {UNINITIALIZED_MESSAGE:?}, got {:?}",
                row.case,
                row.operation,
                refused["message"]
            );
        }
    }
}
