// SPDX-License-Identifier: CC0-1.0

//! What this service answers an account it holds NO onboarding of, end to end over HTTP.
//!
//! THE RULE UNDER TEST: whether an account is initialized for this service is DERIVED from the
//! initializations this store holds and from nothing else — the standing one of the account this
//! emulator serves, and whatever an `InitializeService` recorded. An account it holds none of —
//! a linked account an `accountID` member names, or the served account once its record is taken
//! back out — is an account every operation whose model declares
//! `UninitializedAccountException` refuses until an onboarding is
//! recorded for it, with HTTP 400, that
//! shape in both the `x-amzn-errortype` header and the body's `__type`, and this service's
//! fixed sentence `Account not initialized`. `InitializeService` records one, and taking the
//! record back OUT puts the account back where an account nothing has onboarded is. The refusal
//! is decided AFTER the
//! front end's own value validation (a member outside its modelled pattern is still the value
//! refusal) and BEFORE any resource lookup (a well-formed id the account holds nothing under is
//! answered about the ACCOUNT, not with the not-found refusal), and a refused call mints
//! nothing. An operation whose model declares no such error is answered normally either way —
//! `ListNetworkMigrationDefinitions` is the positive control.
//!
//! What this suite adds to its siblings: they read what the gate answers once an onboarding is
//! recorded; the first test below reads what a store holding no initialization of the account
//! answers, about the account it is asked about by the signature and about one an `accountID`
//! names alike. The whole gated surface, the
//! linked-account path and the refusal's framing stay where they live
//! (`account_gate_needs_onboarding.rs`, `served_account_is_onboarded_without_a_call.rs`,
//! `initialization_refusal_on_the_wire.rs`).
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (two
//! creates in different resource families, three listings, a filtered read, an update and a
//! delete, each naming an id nothing holds), the FORM of the request (members present or absent,
//! filters, tags) and WHETHER the request names the account it acts on or leaves it to the
//! signature.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`, the
//! account constants) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};

/// The modelled refusal of an account this service holds no onboarding of, the status the model
/// states for it (`smithy_query(query="operation",operation="CreateApplication")`:
/// `UninitializedAccountException`, `httpError` 400) and the one sentence it carries, which is
/// wholly fixed text: it names no request value, so it is the same string for every operation.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The un-gated positive control: `ListNetworkMigrationDefinitions` models
/// `AccessDeniedException` (403) and nothing else
/// (`smithy_query(query="operation",operation="ListNetworkMigrationDefinitions")`), so it is
/// answered whether or not the account has been onboarded — and its modelled HTTP binding is a
/// POST to this path rather than to `/<Operation>`.
const UNGATED_PATH: &str = "/network-migration/ListNetworkMigrationDefinitions";

/// The code this service's REST front end refuses a body failing the model's member value
/// constraints with, and the status it answers (`tests/all/request_body_validation.rs` states
/// that rule over its own rows).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_MESSAGE: &str = "Invalid request body";

/// One gated call: the case, the operation, the request, the status the operation owes it
/// once the account's onboarding IS recorded, and whether the operation's model carries an
/// `accountID` member at all (`smithy_query(query="operation",…)`) — only such an operation
/// can be asked about an account other than the one the request is signed for.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    onboarded_status: u16,
    addresses_an_account: bool,
}

/// The gated calls this suite spans: a create and a listing in several resource families, a
/// bare and a filtered read, and three calls naming a well-formed id nothing holds — each well
/// formed, so the only thing that can refuse it is the gate.
///
/// `account` names the account the request addresses for the operations whose model carries an
/// `accountID` member (`smithy_query(query="operation",…)`); a request that names none acts on
/// the account it was signed for, and both are that same account here.
fn gated_calls(account: Option<&str>) -> Vec<GatedCall> {
    let scoped = |mut body: Value, addresses_an_account: bool| -> Value {
        if let (Some(account), true) = (account, addresses_an_account) {
            body["accountID"] = json!(account);
        }
        body
    };
    vec![
        GatedCall {
            case: "CreateApplication, a name and tags",
            operation: "CreateApplication",
            body: scoped(json!({"name": "billing-app", "tags": {"env": "dev"}}), true),
            onboarded_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            case: "CreateWave, a name only",
            operation: "CreateWave",
            body: scoped(json!({"name": "cutover-wave"}), true),
            onboarded_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            // `CreateConnector` models no `accountID`. The `ssmInstanceID` satisfies the
            // member's own constraints (`@length` 19..20, `@pattern`
            // `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and names no instance, so the
            // request clears the front end's value validation and meets the gate.
            case: "CreateConnector, a well-formed managed-instance ssmInstanceID",
            operation: "CreateConnector",
            body: json!({"name": "migration-connector", "ssmInstanceID": "mi-00000000000000000"}),
            onboarded_status: 201,
            addresses_an_account: false,
        },
        GatedCall {
            case: "ListApplications, no members",
            operation: "ListApplications",
            body: scoped(json!({}), true),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListConnectors, no members",
            operation: "ListConnectors",
            body: json!({}),
            onboarded_status: 200,
            addresses_an_account: false,
        },
        GatedCall {
            case: "DescribeSourceServers, no filters",
            operation: "DescribeSourceServers",
            body: scoped(json!({}), true),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DescribeSourceServers, filtered to the unarchived servers",
            operation: "DescribeSourceServers",
            body: scoped(json!({"filters": {"isArchived": false}}), true),
            onboarded_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            // The account precondition is read ahead of the per-resource lookup, so an
            // onboarded account gets the 404 these three owe and an un-onboarded one is told
            // about the account instead.
            case: "UpdateApplication, an applicationID nothing holds",
            operation: "UpdateApplication",
            body: scoped(
                json!({"applicationID": "app-00000000000000000", "name": "renamed"}),
                true,
            ),
            onboarded_status: 404,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, an id nothing holds",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": "lct-00000000000000000"}),
            onboarded_status: 404,
            addresses_an_account: false,
        },
    ]
}

/// The ids a listing reports under `member`, in the order it reported them.
fn listed_ids(listing: &Value, member: &str) -> Vec<String> {
    listing["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item[member].as_str().map(ToString::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: on an emulator holding no initialization of the account a request acts on, every gated
/// entry point answers the account refusal — for the account the request is signed for, for that
/// same account named in an `accountID` member, and for a linked account alike: the status, the
/// shape in both the header and the body, and the fixed sentence.
#[tokio::test]
async fn an_account_this_store_holds_no_onboarding_of_is_refused() {
    for account in [None, Some(EMULATOR_ACCOUNT), Some(OTHER_ACCOUNT)] {
        for call in gated_calls(account) {
            if account == Some(OTHER_ACCOUNT) && !call.addresses_an_account {
                // Only an operation whose model carries an `accountID` member can be asked
                // about an account other than the one the request is signed for.
                continue;
            }
            // A fresh emulator per row with the served account's own initialization withdrawn
            // and nothing else written into its store: the rule is about what a store holding no
            // initialization of the account answers.
            let mgn = Mgn::new();
            mgn.withdraw_initialization();
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(call.operation, &call.body)
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {:?} (accountID {account:?}): an account nothing has onboarded must \
                 be refused about the account, got {status} with {answer:?}",
                call.case
            );
            assert_eq!(
                error_type.as_deref(),
                Some(UNINITIALIZED),
                "case {:?} (accountID {account:?}): the header must name the bare shape \
                 {UNINITIALIZED:?}, got {error_type:?}",
                call.case
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(UNINITIALIZED_MESSAGE),
                "case {:?} (accountID {account:?}): expected the fixed sentence \
                 {UNINITIALIZED_MESSAGE:?}, got {:?}",
                call.case,
                answer["message"]
            );

            // The un-gated operation models no such error, so the same emulator answers it: the
            // refusal above is the missing record's doing rather than a store that answers
            // nothing.
            let (status, _, ungated) = mgn.call_http("POST", UNGATED_PATH, Some(&json!({}))).await;
            assert_eq!(
                (status, ungated["items"].as_array().is_some()),
                (200, true),
                "case {:?}: an un-gated operation must answer its own items list on the same \
                 emulator, got {status} with {ungated:?}",
                call.case
            );
        }
    }
}

/// RULE: the onboarding RECORD is what decides — while the store holds none the call is
/// refused about the account, and the `InitializeService` call a client makes records one, so
/// every request refused meanwhile is then answered by the operation's OWN contract: the
/// created record, the items list, or the per-resource not-found for an id nothing holds.
#[tokio::test]
async fn the_onboarding_record_is_what_opens_every_gated_entry_point() {
    for call in gated_calls(None) {
        // The served account's record withdrawn, which is the position an account this service
        // holds no initialization of is in.
        let mgn = Mgn::new();
        mgn.withdraw_initialization();
        let (status, refused) = mgn.call(call.operation, &call.body).await;
        assert_eq!(
            (status, error_code(&refused)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: the call must be refused while no record is held, got {status} with \
             {refused:?}",
            call.case
        );

        mgn.initialize().await;
        let (status, answer) = mgn.call(call.operation, &call.body).await;
        assert_eq!(
            status, call.onboarded_status,
            "case {:?}: an onboarded account must be answered {}, got {status} with {answer:?}",
            call.case, call.onboarded_status
        );
        assert_ne!(
            error_code(&answer),
            UNINITIALIZED,
            "case {:?}: an onboarded account must never be told it is uninitialized, got \
             {answer:?}",
            call.case
        );
    }
}

/// RULE: a refused call does nothing — the gate is read before the operation's own work, so
/// nothing a refused create would have minted exists once the account IS onboarded.
#[tokio::test]
async fn a_refused_call_mints_nothing() {
    let mgn = Mgn::new();
    mgn.withdraw_initialization();
    for call in gated_calls(None) {
        let (status, answer) = mgn.call(call.operation, &call.body).await;
        assert_eq!(
            (status, error_code(&answer)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: the call must be refused before anything is minted, got {status} with \
             {answer:?}",
            call.case
        );
    }

    mgn.initialize().await;
    // (the listing, the member its items are identified by) — one per resource family a refused
    // create above would have added a record to.
    for (operation, member) in [
        ("ListApplications", "applicationID"),
        ("ListWaves", "waveID"),
        ("ListConnectors", "connectorID"),
    ] {
        let (status, listed) = mgn.call(operation, &json!({})).await;
        assert_eq!(
            (status, listed_ids(&listed, member).as_slice()),
            (200, [].as_slice()),
            "case {operation:?}: a refused create must have left the account empty, got {status} \
             with {listed:?}"
        );
    }
}

/// RULE: the gate is read AFTER the front end's own value validation, so a member outside its
/// modelled constraints is the value refusal on an un-onboarded account exactly as it is on an
/// onboarded one, while the same request with a well-formed member reaches the gate.
///
/// The rows are `ssmInstanceID`s outside the member's `@pattern`
/// (`(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and `@length` 19..20
/// (`smithy_query(query="operation",operation="CreateConnector")`), each falling outside it in a
/// different way.
#[tokio::test]
async fn a_malformed_member_is_the_value_refusal_ahead_of_the_gate() {
    for (case, instance) in [
        ("not an instance id at all", "not-a-valid-ssm-instance-id"),
        ("the right prefix, too short a body", "i-0123456789abcde"),
        ("the right prefix, too long a body", "mi-0123456789abcdefgh"),
        ("an underscore outside the alphabet", "i-0123456789abcde_g"),
    ] {
        for onboarded in [false, true] {
            let mgn = Mgn::new();
            if onboarded {
                mgn.initialize().await;
            } else {
                mgn.withdraw_initialization();
            }
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(
                    "CreateConnector",
                    &json!({"name": "migration-connector", "ssmInstanceID": instance}),
                )
                .await;
            assert_eq!(
                (status, error_code(&answer), error_type.as_deref()),
                (BAD_REQUEST_STATUS, BAD_REQUEST, Some(BAD_REQUEST)),
                "case {case:?} (onboarded {onboarded}): a member outside its modelled \
                 constraints is the value refusal, got {status} with {answer:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(BAD_REQUEST_MESSAGE),
                "case {case:?} (onboarded {onboarded}): expected the front end's fixed sentence \
                 {BAD_REQUEST_MESSAGE:?}, got {:?}",
                answer["message"]
            );

            // Nothing was minted, whichever refusal answered: the connector listing is a gated
            // read, so it is asked with an onboarding recorded.
            if !onboarded {
                mgn.initialize().await;
            }
            let (status, listed) = mgn.call("ListConnectors", &json!({})).await;
            assert_eq!(
                (status, listed_ids(&listed, "connectorID").as_slice()),
                (200, [].as_slice()),
                "case {case:?} (onboarded {onboarded}): a refused create must have minted \
                 nothing, got {status} with {listed:?}"
            );
        }
    }
}
