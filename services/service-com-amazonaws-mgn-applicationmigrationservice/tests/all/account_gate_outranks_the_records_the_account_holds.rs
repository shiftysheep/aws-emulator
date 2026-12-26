// SPDX-License-Identifier: CC0-1.0

//! What a client reaches on an account this service holds no onboarding of, end to end over
//! HTTP and with NO seam into the store.
//!
//! THE RULE UNDER TEST: an account is initialized for this service only once an
//! `InitializeService` call has concluded for it, so on a store a client has made no such call
//! to, every operation whose model declares `UninitializedAccountException` refuses with it —
//! HTTP 400, that shape in the `x-amzn-errortype` header and in the body's `__type`, and the
//! fixed sentence `Account not initialized` — and the refusal OUTRANKS the operation's own
//! answer whatever the account's records say: a request addressing a resource the account DOES
//! hold is answered about the account exactly as one addressing an id it holds nothing under is,
//! because the account precondition is read ahead of the per-resource lookup. `InitializeService`
//! itself is NOT gated (nothing else could ever record an onboarding), and once it has concluded
//! every one of those requests is answered by the operation's OWN contract — the record the
//! account holds included.
//!
//! What this suite adds to its siblings: `initialization_precedes_every_resource_answer.rs` and
//! `onboarding_is_recorded_not_assumed.rs` read the gate for ids nothing holds; the rows here
//! address records the store DOES hold, which is what separates "the gate is read first" from
//! "the lookup happened to fail too", and they reach the refusal through the API alone, with
//! nothing written into the store to put the account in that position.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (three
//! creates, three listings, a filtered read, two updates and two deletes), WHICH resource family
//! it belongs to (applications, waves, connectors, source servers, launch configuration
//! templates), the FORM of the request (members present or absent, filters, tags) and WHETHER
//! the resource the request addresses EXISTS in the account.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Mgn`, `error_code`, the
//! account constants) is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{
    launch_configuration_template_arn, AggregatedStatus, Application, LaunchConfigurationTemplate,
};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, REGION};

/// The modelled refusal of an account this service holds no onboarding of, the status the model
/// states for it (`smithy_query(query="operation",operation="CreateApplication")`:
/// `UninitializedAccountException`, `httpError` 400) and the one sentence it carries, which is
/// wholly fixed text — it names no request value, so it is the same string for every operation.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The modelled refusal of a resource the account holds no record of
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `httpError` 404).
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The un-gated positive control: `ListNetworkMigrationDefinitions` declares
/// `AccessDeniedException` (403) and no account precondition
/// (`smithy_query(query="operation",operation="ListNetworkMigrationDefinitions")`), and its
/// modelled HTTP binding is a POST to this path rather than to `/<Operation>`.
const UNGATED_PATH: &str = "/network-migration/ListNetworkMigrationDefinitions";

/// The status the model states for a concluded onboarding
/// (`smithy_query(query="operation",operation="InitializeService")`: `http` code 204).
const ONBOARDED_STATUS: u16 = 204;

/// The record the account HOLDS in every row: an `applicationID` and a
/// `launchConfigurationTemplateID` of the modelled shapes (`^app-[0-9a-zA-Z]{17}$`,
/// `^lct-[0-9a-zA-Z]{17}$`), seeded straight into the store because the create that mints a
/// template is still a stub.
const HELD_APPLICATION: &str = "app-0123456789abcdefg";
const HELD_TEMPLATE: &str = "lct-0123456789abcdefg";

/// Ids of those same shapes the account holds NOTHING under, so a row can ask the same operation
/// about a resource that does not exist.
const UNHELD_APPLICATION: &str = "app-00000000000000000";
const UNHELD_TEMPLATE: &str = "lct-00000000000000000";

/// One gated call: the case, the operation, the request, the status the operation owes it ONCE
/// the onboarding is recorded, and the error code among those answers that is a refusal.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    onboarded_status: u16,
    onboarded_code: Option<&'static str>,
}

/// The gated calls this suite spans: each is well formed, so the only things that can decide it
/// are the account precondition and then the operation's own contract — and four of them address
/// the records the account HOLDS.
fn gated_calls() -> Vec<GatedCall> {
    vec![
        GatedCall {
            case: "CreateApplication, a name and tags",
            operation: "CreateApplication",
            body: json!({"name": "billing-app", "tags": {"env": "dev"}}),
            onboarded_status: 201,
            onboarded_code: None,
        },
        GatedCall {
            case: "CreateWave, a name only",
            operation: "CreateWave",
            body: json!({"name": "cutover-wave"}),
            onboarded_status: 201,
            onboarded_code: None,
        },
        GatedCall {
            // The `ssmInstanceID` satisfies the member's own constraints (`@length` 19..20,
            // `@pattern` `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and names a managed
            // instance nothing holds, so the request clears the front end and meets the gate.
            case: "CreateConnector, a well-formed managed-instance ssmInstanceID",
            operation: "CreateConnector",
            body: json!({"name": "migration-connector", "ssmInstanceID": "mi-00000000000000000"}),
            onboarded_status: 201,
            onboarded_code: None,
        },
        GatedCall {
            case: "ListApplications, no members",
            operation: "ListApplications",
            body: json!({}),
            onboarded_status: 200,
            onboarded_code: None,
        },
        GatedCall {
            case: "ListConnectors, no members",
            operation: "ListConnectors",
            body: json!({}),
            onboarded_status: 200,
            onboarded_code: None,
        },
        GatedCall {
            case: "DescribeSourceServers, no filters",
            operation: "DescribeSourceServers",
            body: json!({}),
            onboarded_status: 200,
            onboarded_code: None,
        },
        GatedCall {
            case: "DescribeSourceServers, filtered to the unarchived servers",
            operation: "DescribeSourceServers",
            body: json!({"filters": {"isArchived": false}}),
            onboarded_status: 200,
            onboarded_code: None,
        },
        GatedCall {
            case: "UpdateApplication, an application the account HOLDS",
            operation: "UpdateApplication",
            body: json!({"applicationID": HELD_APPLICATION, "name": "renamed"}),
            onboarded_status: 200,
            onboarded_code: None,
        },
        GatedCall {
            case: "UpdateApplication, an applicationID nothing holds",
            operation: "UpdateApplication",
            body: json!({"applicationID": UNHELD_APPLICATION, "name": "renamed"}),
            onboarded_status: 404,
            onboarded_code: Some(NOT_FOUND),
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, a template the account HOLDS",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": HELD_TEMPLATE}),
            onboarded_status: 204,
            onboarded_code: None,
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, an id nothing holds",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": UNHELD_TEMPLATE}),
            onboarded_status: 404,
            onboarded_code: Some(NOT_FOUND),
        },
    ]
}

/// An emulator on which NOTHING has been called, holding one application and one launch
/// configuration template of the account the requests act on.
///
/// The records go straight into the store: what the rows are about is a request addressing a
/// resource that EXISTS, and on an un-onboarded account no call of this service's API could have
/// created one (that is the rule itself).
fn emulator_holding_records() -> Mgn {
    let mgn = Mgn::new();
    let now = "2026-12-22T16:36:20.000000000Z".to_string();
    let stored = mgn.store().lock().insert_application(Application {
        application_id: HELD_APPLICATION.to_string(),
        arn: format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:application/{HELD_APPLICATION}"),
        name: "billing".to_string(),
        aggregated_status: AggregatedStatus {
            last_update_date_time: now.clone(),
            ..AggregatedStatus::default()
        },
        creation_date_time: now.clone(),
        last_modified_date_time: now,
        account_id: EMULATOR_ACCOUNT.to_string(),
        ..Application::default()
    });
    assert!(
        stored,
        "seeding {HELD_APPLICATION:?} must store it (the store bound was not reached)"
    );
    let stored = mgn
        .store()
        .lock()
        .insert_launch_configuration_template(LaunchConfigurationTemplate {
            launch_configuration_template_id: HELD_TEMPLATE.to_string(),
            arn: launch_configuration_template_arn(REGION, HELD_TEMPLATE),
            account_id: EMULATOR_ACCOUNT.to_string(),
        });
    assert!(
        stored,
        "seeding {HELD_TEMPLATE:?} must store it (the store bound was not reached)"
    );
    mgn
}

/// RULE: on a store a client has made no onboarding call to, every gated request is the account
/// refusal — the status, the shape in both the header and the body, and the fixed sentence —
/// whether the resource it addresses exists in the account or not; the un-gated operation is
/// served on the same emulator, and once the onboarding is recorded each request is answered by
/// the operation's own contract, the held records included.
#[tokio::test]
async fn the_gate_outranks_every_resource_answer_until_the_onboarding_is_recorded() {
    for call in gated_calls() {
        // One emulator per row, holding the records and nothing called on it: the refusal below
        // is one a client reaches with its very first request.
        let mgn = emulator_holding_records();
        let (status, error_type, refused) = mgn
            .call_reporting_error_type(call.operation, &call.body)
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: an account with no onboarding must be refused about the account, got \
             {status} with {refused:?}",
            call.case
        );
        assert_eq!(
            error_type.as_deref(),
            Some(UNINITIALIZED),
            "case {:?}: the header must name the bare shape {UNINITIALIZED:?}, got {error_type:?}",
            call.case
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(UNINITIALIZED_MESSAGE),
            "case {:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, got {:?}",
            call.case,
            refused["message"]
        );

        // The same emulator answers an operation whose model declares no such error, so the
        // refusal is the missing record's doing rather than a store that answers nothing.
        let (status, _, ungated) = mgn.call_http("POST", UNGATED_PATH, Some(&json!({}))).await;
        assert_eq!(
            (status, ungated["items"].as_array().is_some()),
            (200, true),
            "case {:?}: an un-gated operation must answer its own items list on the same \
             emulator, got {status} with {ungated:?}",
            call.case
        );

        // The client's own onboarding call, and the same request once more: it is now the
        // operation's own answer — a 200 or a 204 for the records the account holds, the
        // per-resource not-found for the ids it holds nothing under.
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
        if let Some(code) = call.onboarded_code {
            assert_eq!(
                error_code(&answer),
                code,
                "case {:?}: the onboarded account's refusal must be {code:?}, got {answer:?}",
                call.case
            );
        }
    }
}

/// RULE: a refused call does the operation's work NEITHER in part nor in whole — the gate is read
/// before anything is minted, changed or deleted — so once the onboarding is recorded the account
/// still holds exactly the records it held before the refused calls, with the member values it
/// held them under.
#[tokio::test]
async fn a_refused_call_leaves_the_account_s_records_as_they_were() {
    let mgn = emulator_holding_records();
    for call in gated_calls() {
        let (status, refused) = mgn.call(call.operation, &call.body).await;
        assert_eq!(
            (status, error_code(&refused)),
            (UNINITIALIZED_STATUS, UNINITIALIZED),
            "case {:?}: the call must be refused before it does anything, got {status} with \
             {refused:?}",
            call.case
        );
    }

    mgn.initialize().await;
    let (status, listed) = mgn.call("ListApplications", &json!({})).await;
    let applications: Vec<(&str, &str)> = listed["items"]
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
    assert_eq!(
        (status, applications.as_slice()),
        (200, [(HELD_APPLICATION, "billing")].as_slice()),
        "the refused create must have minted nothing and the refused update must have renamed \
         nothing, got {status} with {listed:?}"
    );

    // The template the refused delete addressed is still there, which its own delete now reports
    // by removing it.
    let (status, answer) = mgn
        .call(
            "DeleteLaunchConfigurationTemplate",
            &json!({"launchConfigurationTemplateID": HELD_TEMPLATE}),
        )
        .await;
    assert_eq!(
        status, 204,
        "the refused delete must have deleted nothing, so the template is still there to delete, \
         got {status} with {answer:?}"
    );

    for (case, operation, member) in [
        ("the refused wave create", "ListWaves", "waveID"),
        ("the refused connector create", "ListConnectors", "connectorID"),
    ] {
        let (status, listed) = mgn.call(operation, &json!({})).await;
        let ids: Vec<&str> = listed["items"]
            .as_array()
            .map(|items| items.iter().filter_map(|item| item[member].as_str()).collect())
            .unwrap_or_default();
        assert_eq!(
            (status, ids.as_slice()),
            (200, [].as_slice()),
            "case {case:?}: the account must hold no such record, got {status} with {listed:?}"
        );
    }
}

/// RULE: the onboarding call is itself UN-gated — it is what records an onboarding, so nothing
/// else could ever open the gate — and it is idempotent: a second call changes nothing and still
/// answers the modelled success.
#[tokio::test]
async fn the_onboarding_call_is_the_one_call_an_un_onboarded_account_is_served() {
    let mgn = Mgn::new();
    for attempt in ["the first onboarding call", "a second, repeated one"] {
        let (status, _, body) = mgn
            .call_reporting_error_type("InitializeService", &json!({}))
            .await;
        assert_eq!(
            status, ONBOARDED_STATUS,
            "case {attempt:?}: expected {ONBOARDED_STATUS}, got {status} with {body:?}"
        );
    }
    let (status, listed) = mgn.call("ListApplications", &json!({})).await;
    assert_eq!(
        (status, listed["items"].as_array().map(Vec::len)),
        (200, Some(0)),
        "the onboarded account's listing must answer its own empty items list, got {status} with \
         {listed:?}"
    );
}
