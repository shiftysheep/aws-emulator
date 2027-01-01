// SPDX-License-Identifier: CC0-1.0

//! What the bulk source-server starts and the action removal answer a client's first request
//! after its onboarding call — nothing else called on the emulator ahead of it — end to end over
//! HTTP.
//!
//! THE RULE UNDER TEST: on an account this service holds an initialization of — which a
//! concluded `InitializeService` is what records — every operation whose
//! model declares `UninitializedAccountException` answers by its OWN contract, and the account
//! refusal (HTTP 400, that shape in `x-amzn-errortype` and in the body's `__type`, the fixed
//! sentence `Account not initialized`) is reserved for an account it holds NO initialization
//! of. For the operations here that contract is:
//!
//! * a `@paginated` read reporting absence answers HTTP 200 with `items` as the empty list and
//!   no `nextToken` — a filter naming `sourceServerID`s the account does not hold selects
//!   nothing, which is not an error;
//! * a bulk start taking a `sourceServerIDs` list (`StartTest`, `StartCutover`,
//!   `TerminateTargetInstances`, none of which binds a 404) answers ids that resolve to nothing
//!   with the modelled `ConflictException` (HTTP 409) whose `errors` list carries ONE entry per
//!   offending id — `resourceId` that id, `resourceType` the source-server kind, `code` the
//!   not-found condition's own error shape and `message` this service's missing-source-server
//!   sentence — with nothing recorded for the request;
//! * an operation addressing ONE source server (`RemoveSourceServerAction`) answers an id the
//!   account holds no server under with the modelled `ResourceNotFoundException` (HTTP 404),
//!   the same sentence, `resourceId` that id and `resourceType` that kind.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (three
//! bulk starts, a read and a removal), HOW MANY ids the request carries and how many of them
//! resolve to nothing, WHERE in the list the offending ids sit, and the ALPHABET of each id
//! across the modelled `^s-[0-9a-zA-Z]{17}$` pattern.
//!
//! What this suite adds to its siblings: `migration_jobs.rs` drives the same batch refusal over a
//! longer sequence, and
//! `the_gated_surface_answers_a_first_request.rs` spans the creates, the paginated reads and the
//! single-server write and read; the rows here make no call but the onboarding ahead of the probe
//! for the
//! bulk starts and the removal, which is the position every client of this emulator starts its
//! work in,
//! and they follow the whole sequence a client drives — report the absent servers, be refused
//! about them by name, then read the job ledger back.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`, the
//! account constants) is the one `application_lifecycle.rs` defines, and the source-server
//! seeding is `source_server_post_migration_actions.rs`'s — nothing in this API registers a
//! source server, so a server the account DOES hold is seeded straight into the store.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};
use crate::source_server_post_migration_actions::seed_source_servers;

/// The modelled refusal a bulk start answers a batch it could not act on with, and its status
/// (`smithy_query(query="shape",shape="ConflictException")`: `errorKind` client, `httpError`
/// 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The modelled refusal for an id the account holds no source server under, and its status
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError` 404) — the
/// shape whose NAME a bulk start's per-id entry reports in `code`, that operation binding no
/// 404 of its own.
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The refusal an account this service holds no initialization of is answered with, its status
/// and the one fixed sentence this service words it with
/// (`smithy_query(query="operation",operation="StartCutover")`:
/// `UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The status `RemoveSourceServerAction` states for a success
/// (`smithy_query(query="operation",operation="RemoveSourceServerAction")`: `http.code` 204,
/// an empty output).
const REMOVED_STATUS: u16 = 204;

/// How this service names the source server kind — in `resourceType` and in the sentence alike.
const SOURCE_SERVER_KIND: &str = "Source server";

/// The bulk starts this rule spans: every operation of this service taking a `sourceServerIDs`
/// list and binding no not-found of its own
/// (`smithy_query(query="operation",operation="StartTest,StartCutover,
/// TerminateTargetInstances")`: `sourceServerIDs` required, errors `ConflictException`,
/// `UninitializedAccountException`, `ValidationException`).
const BULK_STARTS: &[&str] = &["StartTest", "StartCutover", "TerminateTargetInstances"];

/// `sourceServerID`s of the modelled shape (`^s-[0-9a-zA-Z]{17}$`, `@length` 19..19) that no
/// account in a fresh store holds a source server under, one per body alphabet the pattern
/// allows.
const UNHELD_DIGITS: &str = "s-99999999999999999";
const UNHELD_LETTERS: &str = "s-zzzzzzzzzzzzzzzzz";
const UNHELD_MIXED: &str = "s-A1b2C3d4E5f6G7h8I";

/// The sentence this service words a missing source server with, for the id a request asked
/// for: fixed text around the id, which is the only variable part.
fn missing_server_sentence(source_server_id: &str) -> String {
    format!("{SOURCE_SERVER_KIND} with Id: '{source_server_id}' was not found")
}

/// One batch a bulk start is refused: the `sourceServerIDs` the request carries, and the ids
/// the refusal must report as unresolved, in the order the request named them.
struct Batch {
    case: &'static str,
    requested: Vec<String>,
    unresolved: Vec<String>,
}

/// The batches these starts are refused for, given the one source server the account holds:
/// they differ in how many ids the request carries, how many resolve to nothing, where those
/// sit in the list, and the alphabet of each.
fn batches(held: &str) -> Vec<Batch> {
    vec![
        Batch {
            case: "only an unheld all-digit id",
            requested: vec![UNHELD_DIGITS.to_string()],
            unresolved: vec![UNHELD_DIGITS.to_string()],
        },
        Batch {
            case: "only an unheld all-letter id",
            requested: vec![UNHELD_LETTERS.to_string()],
            unresolved: vec![UNHELD_LETTERS.to_string()],
        },
        Batch {
            case: "an unheld mixed-case id after the held one",
            requested: vec![held.to_string(), UNHELD_MIXED.to_string()],
            unresolved: vec![UNHELD_MIXED.to_string()],
        },
        Batch {
            case: "an unheld id before the held one",
            requested: vec![UNHELD_DIGITS.to_string(), held.to_string()],
            unresolved: vec![UNHELD_DIGITS.to_string()],
        },
        Batch {
            case: "two unheld ids around the held one",
            requested: vec![
                UNHELD_LETTERS.to_string(),
                held.to_string(),
                UNHELD_MIXED.to_string(),
            ],
            unresolved: vec![UNHELD_LETTERS.to_string(), UNHELD_MIXED.to_string()],
        },
    ]
}

/// The `errors` entries an answer reports, as the members a per-id entry must carry.
fn reported_entries(answer: &Value) -> Vec<(String, String, String, String)> {
    answer["errors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let member = |name: &str| entry[name].as_str().unwrap_or_default().to_string();
            (
                member("resourceId"),
                member("resourceType"),
                member("code"),
                member("message"),
            )
        })
        .collect()
}

/// The entries the refusal of `unresolved` owes, in the order the request named them.
fn expected_entries(unresolved: &[String]) -> Vec<(String, String, String, String)> {
    unresolved
        .iter()
        .map(|id| {
            (
                id.clone(),
                SOURCE_SERVER_KIND.to_string(),
                NOT_FOUND.to_string(),
                missing_server_sentence(id),
            )
        })
        .collect()
}

/// The `items` of a page, asserting the answer is the empty page the rule owes: HTTP 200,
/// `items` present as a list and no `nextToken` after it.
async fn assert_empty_page(mgn: &Mgn, case: &str, operation: &str, request: &Value) {
    let (status, error_type, answer) = mgn.call_reporting_error_type(operation, request).await;
    assert_eq!(
        (status, error_type.as_deref()),
        (200, None),
        "case {case:?}: {operation} must report absence rather than refuse, got {status} with \
         {answer:?}"
    );
    assert_eq!(
        answer["items"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: {operation} expected items as the empty list, got {answer:?}"
    );
    assert!(
        answer["nextToken"].is_null(),
        "case {case:?}: {operation} has nothing following an empty page, got {:?}",
        answer["nextToken"]
    );
}

/// RULE: a bulk start naming `sourceServerID`s the account holds no source server under answers
/// the modelled conflict on a client's first request after its onboarding call, with one `errors`
/// entry per offending id
/// naming that id, its kind, the not-found condition's own shape and this service's
/// missing-source-server sentence — and the ids it was refused about stay readable as absent.
#[tokio::test]
async fn a_first_bulk_start_naming_unheld_servers_is_refused_about_those_servers() {
    for operation in BULK_STARTS {
        // A fresh emulator per operation with nothing but the onboarding called on it, holding
        // one source server of the served account: what decides the answer is the ids the request
        // names.
        let mgn = Mgn::new();
        mgn.initialize().await;
        let held = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1)
            .into_iter()
            .next()
            .expect("one source server was seeded");
        for Batch {
            case,
            requested,
            unresolved,
        } in batches(&held)
        {
            let case = format!("{operation}: {case}");
            // What a client does first: ask which of the ids the account holds. Absence is
            // reported, not refused.
            assert_empty_page(
                &mgn,
                &case,
                "DescribeSourceServers",
                &json!({"filters": {"sourceServerIDs": unresolved}}),
            )
            .await;

            let (status, error_type, refused) = mgn
                .call_reporting_error_type(operation, &json!({"sourceServerIDs": requested}))
                .await;
            assert_eq!(
                (status, error_code(&refused), error_type.as_deref()),
                (CONFLICT_STATUS, CONFLICT, Some(CONFLICT)),
                "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT} in the body and the \
                 header, got {status} with {refused:?} and {error_type:?}"
            );
            assert_eq!(
                reported_entries(&refused),
                expected_entries(&unresolved),
                "case {case:?}: expected one entry per unresolved id naming it, got {refused:?}"
            );
            // The per-id breakdown is where the ids live: the top-level sentence is the fixed
            // one this start words a batch with and quotes none of them.
            for id in &requested {
                assert!(
                    !refused["message"]
                        .as_str()
                        .unwrap_or_default()
                        .contains(id.as_str()),
                    "case {case:?}: the top-level sentence names no id, got {:?}",
                    refused["message"]
                );
            }
            // Nothing was recorded for a refused start: the job ledger is readable and empty.
            assert_empty_page(&mgn, &case, "DescribeJobs", &json!({})).await;
        }
    }
}

/// RULE: `RemoveSourceServerAction` answers an id the account holds no source server under with
/// the modelled not-found on a client's first request after its onboarding call — the sentence
/// naming the kind and the id
/// asked for, `resourceId` that id and `resourceType` that kind — while an action the HELD
/// server does not carry is simply gone, which is what the removal asks for.
#[tokio::test]
async fn a_first_removal_on_an_unheld_server_is_the_modeled_not_found() {
    for (case, source_server_id) in [
        ("an all-digit sourceServerID", UNHELD_DIGITS),
        ("an all-letter sourceServerID", UNHELD_LETTERS),
        ("a mixed-case sourceServerID", UNHELD_MIXED),
    ] {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (status, error_type, refused) = mgn
            .call_reporting_error_type(
                "RemoveSourceServerAction",
                &json!({"sourceServerID": source_server_id, "actionID": "a1"}),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused), error_type.as_deref()),
            (NOT_FOUND_STATUS, NOT_FOUND, Some(NOT_FOUND)),
            "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND} in the body and the header, \
             got {status} with {refused:?} and {error_type:?}"
        );
        let sentence = missing_server_sentence(source_server_id);
        assert_eq!(
            (
                refused["message"].as_str(),
                refused["resourceId"].as_str(),
                refused["resourceType"].as_str(),
            ),
            (
                Some(sentence.as_str()),
                Some(source_server_id),
                Some(SOURCE_SERVER_KIND),
            ),
            "case {case:?}: the refusal must report what was missing and which one, got \
             {refused:?}"
        );
    }

    // The refusal follows the server lookup: on a server the account DOES hold, the same
    // removal is served even though that server carries no such action.
    let mgn = Mgn::new();
    mgn.initialize().await;
    let held = seed_source_servers(&mgn, EMULATOR_ACCOUNT, 1)
        .into_iter()
        .next()
        .expect("one source server was seeded");
    let (status, error_type, answer) = mgn
        .call_reporting_error_type(
            "RemoveSourceServerAction",
            &json!({"sourceServerID": held, "actionID": "a1"}),
        )
        .await;
    assert_eq!(
        (status, error_type.as_deref()),
        (REMOVED_STATUS, None),
        "a removal on a held source server is served, got {status} with {answer:?}"
    );
}

/// RULE: the account refusal stays answerable — the same requests are refused about the ACCOUNT,
/// with the modelled shape in both the header and the body and the fixed sentence, once this
/// service holds no initialization of the account they act on. So the answers above are the
/// operations' own contracts being reached, not the gate being gone.
#[tokio::test]
async fn the_same_requests_are_the_account_refusal_once_no_record_is_held() {
    let mut rows: Vec<(&str, Value)> = BULK_STARTS
        .iter()
        .map(|operation| {
            (
                *operation,
                json!({"sourceServerIDs": [UNHELD_DIGITS, UNHELD_LETTERS]}),
            )
        })
        .collect();
    rows.push((
        "RemoveSourceServerAction",
        json!({"sourceServerID": UNHELD_MIXED, "actionID": "a1"}),
    ));
    rows.push((
        "DescribeSourceServers",
        json!({"filters": {"sourceServerIDs": [UNHELD_DIGITS]}}),
    ));
    rows.push(("DescribeJobs", json!({})));

    for (operation, body) in rows {
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let (status, error_type, refused) = mgn.call_reporting_error_type(operation, &body).await;
        assert_eq!(
            (status, error_code(&refused), error_type.as_deref()),
            (UNINITIALIZED_STATUS, UNINITIALIZED, Some(UNINITIALIZED)),
            "case {operation}: an account holding no initialization must be refused about the \
             account, got {status} with {refused:?} and {error_type:?}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {operation}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            refused["message"]
        );
    }
}
