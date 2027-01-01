// SPDX-License-Identifier: CC0-1.0

//! An application's SOURCE-SERVER membership, end to end over HTTP:
//! `AssociateSourceServers` and `DisassociateSourceServers`.
//!
//! THE RULE UNDER TEST: application membership is a single-valued property of the SOURCE
//! SERVER record, and a source server belongs to ONE application, so associating records the
//! named application on each named server only while none of them belongs to ANOTHER
//! application — one already in this application is untouched, one in another application is
//! the modelled `ConflictException` (409) — and disassociating clears it only on servers this
//! application actually holds, refusing a pair it does not hold with the same conflict. A
//! served change answers the modelled empty success (HTTP 200, a response shape that declares
//! no member), both operations resolve the application and every source server in the account
//! the request acts on BEFORE writing anything, refusing an id that account holds no record of
//! with `ResourceNotFoundException` (404) and an account this service holds no onboarding of
//! with `UninitializedAccountException` (400), and a repeat of a request that was served
//! changes nothing.
//!
//! The rows differ along what the rule generalises over: how many source servers one call
//! names (one, several, a subset, the same id twice, the modelled maximum), whether the
//! servers start in no application or in another one, which id of the request is the one the
//! account holds no record of, and whether the request names the served account explicitly.
//! Membership is read back through this service's own operations — the `applicationID`
//! `DescribeSourceServers` reports and the `totalSourceServers` an application counts from its
//! servers — so what is asserted is the state a later caller sees.
//!
//! Nothing in this service registers a source server (in AWS the replication agent does, and
//! that protocol is not part of this API), so the fleet a membership change acts on is seeded
//! straight into the store, exactly as `source_server_discovery.rs` seeds one. Every assertion
//! goes through the router's `dispatch`, so it exercises the same restJson1 deserialize →
//! handle → serialize path a client drives. The harness (`Mgn`, `error_code`, the account
//! constants) is the one `application_lifecycle.rs` defines.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{source_server_arn, SourceServer};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::wave_application_membership::create_application;

/// The status the model states for a membership change
/// (`smithy_query(query="operation",operation="AssociateSourceServers")`: `http.code` 200).
const SUCCESS_STATUS: u16 = 200;

/// The modelled refusal for an id the account holds no record of, and its status
/// (`ResourceNotFoundException`, `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled refusal for a request that conflicts with a resource's current state
/// (`ConflictException`, `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The modelled refusal for an account this service holds no onboarding of, and the one
/// sentence it carries.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;

/// The most `sourceServerIDs` one call may carry
/// (`smithy_query(query="operation",operation="AssociateSourceServers")`: `sourceServerIDs`
/// `@length` 1..50).
const MAX_SOURCE_SERVER_IDS: usize = 50;

/// An `applicationID` in the modelled shape (`^app-[0-9a-zA-Z]{17}$`) no application holds.
const ABSENT_APPLICATION_ID: &str = "app-zzzzzzzzzzzzzzzzz";

/// A `sourceServerID` in the modelled shape (`^s-[0-9a-zA-Z]{17}$`) no source server holds.
const ABSENT_SOURCE_SERVER_ID: &str = "s-zzzzzzzzzzzzzzzzz";

/// The `resourceType` this service names a source server with, and the spelling its
/// not-found sentence carries (`source_server_discovery.rs` reads the same records back).
const SOURCE_SERVER_RESOURCE_TYPE: &str = "Source server";

/// A `sourceServerID` of the shape the model requires (`^s-[0-9a-zA-Z]{17}$`, length 19..19),
/// so every id seeded here is one the service itself could have minted.
fn server_id(ordinal: usize) -> String {
    let id = format!("s-{ordinal:017}");
    assert_eq!(
        id.len(),
        19,
        "case {ordinal:?}: a seeded sourceServerID must be 19 characters, got {id:?}"
    );
    id
}

/// Put one source server straight into the store, as a registration would have, in
/// `account` and already belonging to `application` (or to no application at all).
fn seed_server(mgn: &Mgn, ordinal: usize, account: &str, application: Option<&str>) -> String {
    let id = server_id(ordinal);
    let stored = mgn.store().lock().insert_source_server(SourceServer {
        source_server_id: id.clone(),
        arn: source_server_arn(REGION, &id),
        account_id: account.to_string(),
        tags: BTreeMap::from([("env".to_string(), "dev".to_string())]),
        application_id: application.map(ToString::to_string),
        user_provided_id: Some(format!("host-{ordinal}")),
        ..SourceServer::default()
    });
    assert!(
        stored,
        "seeding {id:?} must store the record (the store bound was not reached)"
    );
    if let Some(application) = application {
        // The membership a registration recorded lives on BOTH records, exactly as a
        // membership change writes it.
        let store = mgn.store();
        let mut store = store.lock();
        let application = store
            .application_of_mut(account, application)
            .expect("the application a seeded server belongs to is stored");
        application.source_server_ids.insert(id.clone());
    }
    id
}

/// POST `/<operation>`, answering the status and the RAW body bytes, so an answer that
/// carries no member is checked as the absence of one rather than as a parse.
async fn membership_call(mgn: &Mgn, operation: &str, body: &Value) -> (u16, Vec<u8>) {
    let (status, _, raw) = mgn
        .call_http_raw("POST", &format!("/{operation}"), Some(body))
        .await;
    (status, raw)
}

/// Assert `operation` answered the modelled empty success: the status the model states and a
/// body carrying no member at all.
fn assert_empty_success(case: &str, operation: &str, status: u16, raw: &[u8]) {
    let text = String::from_utf8_lossy(raw).to_string();
    assert_eq!(
        status, SUCCESS_STATUS,
        "case {case:?}: {operation} expected {SUCCESS_STATUS}, got {status} with {text:?}"
    );
    let carries_no_member = raw.is_empty()
        || serde_json::from_slice::<Value>(raw)
            .ok()
            .and_then(|body| body.as_object().map(serde_json::Map::is_empty))
            .unwrap_or(false);
    assert!(
        carries_no_member,
        "case {case:?}: {operation}'s modelled response declares no member, so its answer \
         carries none, got {text:?}"
    );
}

/// `AssociateSourceServers`, asserting the modelled empty success.
async fn associate(mgn: &Mgn, case: &str, body: &Value) {
    let (status, raw) = membership_call(mgn, "AssociateSourceServers", body).await;
    assert_empty_success(case, "AssociateSourceServers", status, &raw);
}

/// `DisassociateSourceServers`, asserting the modelled empty success.
async fn disassociate(mgn: &Mgn, case: &str, body: &Value) {
    let (status, raw) = membership_call(mgn, "DisassociateSourceServers", body).await;
    assert_empty_success(case, "DisassociateSourceServers", status, &raw);
}

/// The `applicationID` the stored source server reports, read back through
/// `DescribeSourceServers`; `None` when it belongs to no application.
async fn application_of(mgn: &Mgn, case: &str, source_server_id: &str) -> Option<String> {
    let (status, listed) = mgn
        .call(
            "DescribeSourceServers",
            &json!({"filters": {"sourceServerIDs": [source_server_id]}}),
        )
        .await;
    assert_eq!(
        status, SUCCESS_STATUS,
        "case {case:?}: DescribeSourceServers expected {SUCCESS_STATUS}, got {status} with \
         {listed:?}"
    );
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: DescribeSourceServers must report exactly {source_server_id:?}, got \
         {listed:?}"
    );
    items[0]["applicationID"].as_str().map(ToString::to_string)
}

/// The one application `application_id` names, as `ListApplications` reports it.
async fn application(mgn: &Mgn, case: &str, application_id: &str) -> Value {
    let (status, listed) = mgn
        .call(
            "ListApplications",
            &json!({"filters": {"applicationIDs": [application_id]}}),
        )
        .await;
    assert_eq!(
        status, SUCCESS_STATUS,
        "case {case:?}: ListApplications expected {SUCCESS_STATUS}, got {status} with {listed:?}"
    );
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: ListApplications must report exactly {application_id:?}, got {listed:?}"
    );
    items[0].clone()
}

/// The `totalSourceServers` the application reports — counted from the servers associated
/// with it.
async fn total_source_servers(mgn: &Mgn, case: &str, application_id: &str) -> i64 {
    application(mgn, case, application_id).await["applicationAggregatedStatus"]
        ["totalSourceServers"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: no totalSourceServers reported"))
}

/// The application's `lastModifiedDateTime`, for the rule that a membership a call did not
/// change leaves the record exactly as it was.
async fn last_modified(mgn: &Mgn, case: &str, application_id: &str) -> String {
    application(mgn, case, application_id).await["lastModifiedDateTime"]
        .as_str()
        .unwrap_or("<absent>")
        .to_string()
}

/// One membership case: how many source servers the account holds, which of them (by index,
/// repeats allowed) one call names, and whether the request names the served account.
struct Case {
    case: &'static str,
    servers: usize,
    picks: Vec<usize>,
    names_the_account: bool,
}

/// The class a membership request spans: one server, several, a subset of the account's, the
/// same id twice in one list, the modelled maximum of ids, and a request that names the
/// served account explicitly.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "one source server",
            servers: 1,
            picks: vec![0],
            names_the_account: false,
        },
        Case {
            case: "three source servers in one call",
            servers: 3,
            picks: vec![0, 1, 2],
            names_the_account: false,
        },
        Case {
            case: "a subset of the account's source servers",
            servers: 4,
            picks: vec![1, 3],
            names_the_account: false,
        },
        Case {
            case: "the same source server twice in one list",
            servers: 2,
            picks: vec![0, 0],
            names_the_account: false,
        },
        Case {
            case: "the modelled maximum of sourceServerIDs",
            servers: MAX_SOURCE_SERVER_IDS,
            picks: (0..MAX_SOURCE_SERVER_IDS).collect(),
            names_the_account: false,
        },
        Case {
            case: "explicit accountID — the caller's own account",
            servers: 2,
            picks: vec![0, 1],
            names_the_account: true,
        },
    ]
}

/// RULE: associating records the application on every source server the call names,
/// idempotently; the membership is what `DescribeSourceServers` reports and what the
/// application counts, and disassociating takes it back out.
#[tokio::test]
async fn membership_round_trips_through_state_for_every_shape_of_request() {
    for Case {
        case,
        servers,
        picks,
        names_the_account,
    } in cases()
    {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let application_id = create_application(&mgn, case, "billing-app").await;
        let ids: Vec<String> = (0..servers)
            .map(|ordinal| seed_server(&mgn, ordinal + 1, EMULATOR_ACCOUNT, None))
            .collect();
        let named: Vec<String> = picks.iter().map(|index| ids[*index].clone()).collect();
        let mut distinct: Vec<String> = Vec::new();
        for id in &named {
            if !distinct.contains(id) {
                distinct.push(id.clone());
            }
        }

        let mut request = json!({"applicationID": application_id, "sourceServerIDs": named});
        if names_the_account {
            request["accountID"] = json!(EMULATOR_ACCOUNT);
        }

        associate(&mgn, case, &request).await;
        for id in &ids {
            let held = application_of(&mgn, case, id).await;
            let expected = distinct
                .contains(id)
                .then(|| application_id.clone());
            assert_eq!(
                held, expected,
                "case {case:?}: after the association {id:?} must report {expected:?}, got \
                 {held:?}"
            );
        }
        assert_eq!(
            total_source_servers(&mgn, case, &application_id).await,
            distinct.len() as i64,
            "case {case:?}: the application must count the {} servers it holds",
            distinct.len()
        );

        // The operation is `@idempotent`: the repeat asks for the membership the store
        // already holds, so it is served and changes nothing — not even the record's
        // `lastModifiedDateTime`.
        let before = last_modified(&mgn, case, &application_id).await;
        associate(&mgn, case, &request).await;
        assert_eq!(
            last_modified(&mgn, case, &application_id).await,
            before,
            "case {case:?}: a repeat of a served association must change nothing"
        );
        assert_eq!(
            total_source_servers(&mgn, case, &application_id).await,
            distinct.len() as i64,
            "case {case:?}: a repeat of a served association must leave the count alone"
        );

        disassociate(&mgn, case, &request).await;
        for id in &ids {
            let held = application_of(&mgn, case, id).await;
            assert_eq!(
                held, None,
                "case {case:?}: after the disassociation {id:?} must belong to no \
                 application, got {held:?}"
            );
        }
        assert_eq!(
            total_source_servers(&mgn, case, &application_id).await,
            0,
            "case {case:?}: the application counts no server once the membership is cleared"
        );
    }
}

/// RULE: both operations resolve the application and every source server in the account the
/// request acts on before writing anything, so a request naming an id that account holds no
/// record of is refused whole with `ResourceNotFoundException` and changes nothing.
#[tokio::test]
async fn an_id_the_account_holds_no_record_of_is_refused_and_writes_nothing() {
    for operation in ["AssociateSourceServers", "DisassociateSourceServers"] {
        // (case, whether the applicationID names the stored application, which seeded
        // source servers the request names by ordinal, whether it also names an id nothing
        // holds, the id the refusal must report)
        let rows: Vec<(&str, bool, Vec<usize>, bool, String)> = vec![
            (
                "an applicationID nothing holds",
                false,
                vec![1],
                false,
                ABSENT_APPLICATION_ID.to_string(),
            ),
            (
                "a sourceServerID nothing holds",
                true,
                vec![],
                true,
                ABSENT_SOURCE_SERVER_ID.to_string(),
            ),
            (
                "a stored id beside one nothing holds",
                true,
                vec![1],
                true,
                ABSENT_SOURCE_SERVER_ID.to_string(),
            ),
            (
                "a source server of ANOTHER account",
                true,
                vec![2],
                false,
                server_id(2),
            ),
        ];

        for (case, real_application, picks, absent_server, reported) in rows {
            let case = &format!("{operation}: {case}");
            let mgn = Mgn::new();
            mgn.initialize().await;
            let application_id = create_application(&mgn, case, "billing-app").await;
            // Ordinal 1 is a server of the served account; ordinal 2 belongs to another
            // account, so this account holds no record of it.
            let held = seed_server(&mgn, 1, EMULATOR_ACCOUNT, None);
            seed_server(&mgn, 2, OTHER_ACCOUNT, None);
            if operation == "DisassociateSourceServers" {
                // A disassociation of a server this application holds would be served, so
                // the membership exists before the refusal: what is tested is the id that
                // resolves to nothing, not the membership.
                associate(
                    &mgn,
                    case,
                    &json!({"applicationID": application_id, "sourceServerIDs": [held]}),
                )
                .await;
            }

            let mut named: Vec<String> = picks.iter().map(|ordinal| server_id(*ordinal)).collect();
            if absent_server {
                named.push(ABSENT_SOURCE_SERVER_ID.to_string());
            }
            let request = json!({
                "applicationID": if real_application { application_id.clone() } else { ABSENT_APPLICATION_ID.to_string() },
                "sourceServerIDs": named,
            });

            let (status, answer) = mgn.call(operation, &request).await;
            assert_eq!(
                (status, error_code(&answer)),
                (NOT_FOUND_STATUS, NOT_FOUND),
                "case {case:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with \
                 {answer:?}"
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(reported.as_str()),
                "case {case:?}: the refusal must report the id that resolved to nothing, got \
                 {answer:?}"
            );

            // Nothing is half applied: the membership is exactly what it was.
            let expected = (operation == "DisassociateSourceServers").then(|| application_id.clone());
            let actual = application_of(&mgn, case, &server_id(1)).await;
            assert_eq!(
                actual, expected,
                "case {case:?}: a refused request must write nothing, expected {expected:?}, \
                 got {actual:?}"
            );
        }
    }
}

/// RULE: a source server belongs to ONE application, so an association naming one that
/// belongs to ANOTHER application conflicts, a disassociation naming one this application
/// does not hold conflicts, and neither writes anything; an archived application is not
/// modifiable at all.
#[tokio::test]
async fn a_membership_the_request_cannot_be_served_against_conflicts() {
    // (case, the operation, whether the target application is archived, whether the server
    // starts in the OTHER application, whether it starts in the target application)
    let rows: Vec<(&str, &str, bool, bool, bool)> = vec![
        (
            "associating a server another application holds",
            "AssociateSourceServers",
            false,
            true,
            false,
        ),
        (
            "disassociating a server in no application",
            "DisassociateSourceServers",
            false,
            false,
            false,
        ),
        (
            "disassociating a server another application holds",
            "DisassociateSourceServers",
            false,
            true,
            false,
        ),
        (
            "associating onto an archived application",
            "AssociateSourceServers",
            true,
            false,
            false,
        ),
        (
            "disassociating from an archived application",
            "DisassociateSourceServers",
            true,
            false,
            true,
        ),
    ];

    for (case, operation, archived, in_other, in_target) in rows {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let target = create_application(&mgn, case, "billing-app").await;
        let other = create_application(&mgn, case, "payroll-app").await;
        let starts_in = match (in_other, in_target) {
            (true, _) => Some(other.as_str()),
            (_, true) => Some(target.as_str()),
            _ => None,
        };
        let server = seed_server(&mgn, 1, EMULATOR_ACCOUNT, starts_in);
        if archived {
            let (status, answer) = mgn
                .call("ArchiveApplication", &json!({"applicationID": target}))
                .await;
            assert_eq!(
                status, SUCCESS_STATUS,
                "case {case:?}: ArchiveApplication expected {SUCCESS_STATUS}, got {status} with \
                 {answer:?}"
            );
        }

        let (status, answer) = mgn
            .call(
                operation,
                &json!({"applicationID": target, "sourceServerIDs": [server]}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (CONFLICT_STATUS, CONFLICT),
            "case {case:?}: expected {CONFLICT_STATUS} {CONFLICT}, got {status} with {answer:?}"
        );

        // The server is left exactly where it was.
        let held = application_of(&mgn, case, &server).await;
        let expected = starts_in.map(ToString::to_string);
        assert_eq!(
            held, expected,
            "case {case:?}: a refused request must leave the membership alone, expected \
             {expected:?}, got {held:?}"
        );
    }
}

/// RULE: the account precondition is read ahead of every per-resource check, so an account
/// this store holds no onboarding of is told about the ACCOUNT rather than about a resource —
/// the linked account an `accountID` member addresses, and the signing account once its own
/// record is taken back out.
#[tokio::test]
async fn both_operations_refuse_an_account_holding_no_onboarding() {
    for operation in ["AssociateSourceServers", "DisassociateSourceServers"] {
        // (case, whether the served account's record is withdrawn, the account the request
        // names)
        let rows: Vec<(&str, bool, Option<&str>)> = vec![
            ("the served account, its record withdrawn", true, None),
            (
                "a linked account the caller cannot onboard",
                false,
                Some(OTHER_ACCOUNT),
            ),
        ];

        for (case, withdrawn, account) in rows {
            let case = &format!("{operation}: {case}");
            let mgn = Mgn::new();
            mgn.initialize().await;
            // A well-formed request on a store that holds the resources, so the only thing
            // that could refuse it is the account precondition.
            let application_id = create_application(&mgn, case, "billing-app").await;
            let server = seed_server(&mgn, 1, EMULATOR_ACCOUNT, None);
            if withdrawn {
                mgn.withdraw_initialization();
            }

            let mut request =
                json!({"applicationID": application_id, "sourceServerIDs": [server]});
            if let Some(account) = account {
                request["accountID"] = json!(account);
            }

            let (status, answer) = mgn.call(operation, &request).await;
            assert_eq!(
                (status, error_code(&answer)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {case:?}: expected {UNINITIALIZED_STATUS} {UNINITIALIZED}, got {status} \
                 with {answer:?}"
            );
        }
    }
}

/// RULE: this service words a missing source server one way, whichever operation met it, and
/// names its kind the way the API spells it — so the membership operations' 404 reads exactly
/// as the one a read of that id answers.
#[tokio::test]
async fn a_missing_source_server_is_worded_as_this_service_words_one() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    let application_id = create_application(&mgn, "wording", "billing-app").await;

    for operation in ["AssociateSourceServers", "DisassociateSourceServers"] {
        let (status, answer) = mgn
            .call(
                operation,
                &json!({
                    "applicationID": application_id,
                    "sourceServerIDs": [ABSENT_SOURCE_SERVER_ID],
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (NOT_FOUND_STATUS, NOT_FOUND),
            "case {operation:?}: expected {NOT_FOUND_STATUS} {NOT_FOUND}, got {status} with \
             {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(
                format!("{SOURCE_SERVER_RESOURCE_TYPE} with Id: '{ABSENT_SOURCE_SERVER_ID}' was not found")
                    .as_str()
            ),
            "case {operation:?}: the sentence must be this service's one wording of a missing \
             source server, got {answer:?}"
        );
        assert_eq!(
            answer["resourceType"].as_str(),
            Some(SOURCE_SERVER_RESOURCE_TYPE),
            "case {operation:?}: the refusal must name the kind the way the API spells it, got \
             {answer:?}"
        );
    }
}
