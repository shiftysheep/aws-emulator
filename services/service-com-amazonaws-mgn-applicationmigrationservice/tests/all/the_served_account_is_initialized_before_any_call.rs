// SPDX-License-Identifier: CC0-1.0

//! What a client is answered by a store that has just come up — nothing called on it and no seam
//! touched — end to end over HTTP.
//!
//! THE RULE UNDER TEST: Application Migration Service is initialized in the ONE account this
//! emulator presents credentials for from the moment the store comes up, so every operation whose
//! model declares `UninitializedAccountException` answers a request acting on that account by the
//! operation's OWN contract from the client's very first call — a create mints its record (HTTP
//! 201) and that record is what this service's own listing reports, a listing answers its items
//! list (HTTP 200), a call addressing a typed id the account holds nothing under answers
//! `ResourceNotFoundException` (HTTP 404), and a create under a name the account already holds
//! answers `ConflictException` (HTTP 409) naming the application that holds it. The account
//! precondition is still read AFTER the request's own shape is checked, so a member outside its
//! modelled pattern is the front end's value refusal.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate (four
//! creates, four listings, an update and a delete, across applications, waves, connectors, remote
//! source actions, source servers and launch configuration templates), the FORM of the request
//! (members present or absent, filters, a page size, tags, a timeout, a well-formed id nothing
//! holds), WHETHER the account is named in an `accountID` member or left to the signature, and —
//! for the conflict — the form of the name and the case the second request spells it in.
//!
//! What an account this service holds NO initialization of is answered with — the linked-account
//! path an `accountID` member addresses, and the served account once its record is taken back
//! out — is `onboarding_is_recorded_not_assumed.rs`.
//!
//! What this suite adds to its siblings: `served_account_is_onboarded_without_a_call.rs` and
//! `the_gated_surface_answers_a_first_request.rs` make the onboarding call ahead of the probe;
//! the rows here call NOTHING and touch no seam, so what they pin is the position a store comes
//! up in, which is the one every client of a freshly started emulator meets.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what a create wrote is read back
//! through this service's own listings. The harness (`Mgn`, `error_code`, the account constants)
//! is the one `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT};

/// The modelled refusal of an account this service holds no initialization of
/// (`smithy_query(query="operation",operation="CreateApplication")`:
/// `UninitializedAccountException`, `httpError` 400), which is what no row of this suite may be
/// answered with. What an account holding no initialization IS answered with is read by
/// `onboarding_is_recorded_not_assumed.rs`.
const UNINITIALIZED: &str = "UninitializedAccountException";

/// The modelled refusal of a create under a name the account already holds, and its status
/// (`smithy_query(query="operation",operation="CreateApplication")`: `ConflictException`,
/// `httpError` 409).
const CONFLICT: &str = "ConflictException";
const CONFLICT_STATUS: u16 = 409;

/// The code this service's REST front end refuses a body failing a member's modelled value
/// constraints with, its status and the one sentence it words that failure with
/// (`src/service.rs` owns the rule, `tests/all/request_body_validation.rs` states it).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;
const BAD_REQUEST_MESSAGE: &str = "Invalid request body";

/// The prefix of every Parameter Store parameter a remote source action may name
/// (`remote_source_action_parameter_prefix.rs` holds that rule and its refusals).
const MANAGED_PREFIX: &str = "ManagedByAWSApplicationMigrationService-";

/// One gated call: the case, the operation, the request and the status the operation owes the
/// account this emulator serves.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    served_status: u16,
}

/// The gated calls this suite spans, each well formed — so on a store that has just come up the
/// answer is decided by the operation's own contract and by nothing else.
///
/// `account` names the account the request addresses for the operations whose model carries an
/// `accountID` member (`smithy_query(query="operation",…)`); a request that names none acts on
/// the account it was signed for.
fn gated_calls(account: Option<&str>) -> Vec<GatedCall> {
    let scoped = |mut body: Value, addresses_an_account: bool| -> Value {
        if let (Some(account), true) = (account, addresses_an_account) {
            body["accountID"] = json!(account);
        }
        body
    };
    vec![
        GatedCall {
            case: "CreateApplication, a name only",
            operation: "CreateApplication",
            body: scoped(json!({"name": "billing-app"}), true),
            served_status: 201,
        },
        GatedCall {
            case: "CreateWave, a name, a description and tags",
            operation: "CreateWave",
            body: scoped(
                json!({"name": "cutover-wave", "description": "demo", "tags": {"env": "dev"}}),
                true,
            ),
            served_status: 201,
        },
        GatedCall {
            // `CreateConnector` models no `accountID`. The `ssmInstanceID` satisfies the member's
            // own constraints (`@length` 19..20, `@pattern`
            // `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and names a managed instance nothing
            // holds, so the request clears the front end and meets the gate.
            case: "CreateConnector, a well-formed managed-instance ssmInstanceID and tags",
            operation: "CreateConnector",
            body: json!({
                "name": "migration-connector",
                "ssmInstanceID": "mi-00000000000000000",
                "tags": {"team": "migration"},
            }),
            served_status: 201,
        },
        GatedCall {
            case: "CreateRemoteSourceAction, a managed parameter and a timeout",
            operation: "CreateRemoteSourceAction",
            body: scoped(
                json!({
                    "name": "collect-inventory",
                    "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
                    "timeoutSeconds": 1800,
                    "operatingSystem": "linux",
                }),
                true,
            ),
            served_status: 201,
        },
        GatedCall {
            case: "ListApplications, no members",
            operation: "ListApplications",
            body: scoped(json!({}), true),
            served_status: 200,
        },
        GatedCall {
            case: "ListWaves, a page size",
            operation: "ListWaves",
            body: scoped(json!({"maxResults": 10}), true),
            served_status: 200,
        },
        GatedCall {
            case: "ListConnectors, no members",
            operation: "ListConnectors",
            body: json!({}),
            served_status: 200,
        },
        GatedCall {
            case: "DescribeSourceServers, filtered to the unarchived servers",
            operation: "DescribeSourceServers",
            body: scoped(json!({"filters": {"isArchived": false}}), true),
            served_status: 200,
        },
        GatedCall {
            // The account precondition is read ahead of the per-resource lookup, so these two owe
            // the modelled not-found on a store that has just come up and the account refusal for
            // an account this service holds no initialization of.
            case: "UpdateApplication, an applicationID nothing holds",
            operation: "UpdateApplication",
            body: scoped(
                json!({"applicationID": "app-00000000000000000", "name": "renamed"}),
                true,
            ),
            served_status: 404,
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, an id nothing holds",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": "lct-00000000000000000"}),
            served_status: 404,
        },
    ]
}

/// RULE: a store that has just come up holds the initialization of the account this emulator
/// serves, so every gated entry point answers a client's first request by the operation's own
/// contract — whether the request leaves that account to its signature or names it in an
/// `accountID` member — and never with the account refusal.
#[tokio::test]
async fn a_store_that_has_just_come_up_serves_every_gated_request() {
    // The account the request leaves to its signature, and that same account named explicitly.
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for call in gated_calls(account) {
            // A fresh emulator per row with NOTHING called on it and no seam touched: this is the
            // position a store comes up in.
            let mgn = Mgn::new();
            assert!(
                mgn.store().lock().is_initialized(EMULATOR_ACCOUNT),
                "case {:?} (accountID {account:?}): a store that has just come up must hold the \
                 initialization of the account this emulator serves",
                call.case
            );
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(call.operation, &call.body)
                .await;
            assert_eq!(
                status, call.served_status,
                "case {:?} (accountID {account:?}): expected {} on a first request, got {status} \
                 with {answer:?}",
                call.case, call.served_status
            );
            assert_ne!(
                error_code(&answer),
                UNINITIALIZED,
                "case {:?} (accountID {account:?}): the served account must never be told to \
                 initialize itself, got {answer:?}",
                call.case
            );
            if call.served_status == 201 {
                assert_eq!(
                    error_type, None,
                    "case {:?} (accountID {account:?}): a served create carries no error-type \
                     header, got {error_type:?}",
                    call.case
                );
            }
        }
    }
}

/// RULE: a create a store that has just come up answers wrote REAL state — the record it answered
/// is the record this service's own listing reports, under the id the create minted.
///
/// The rows differ along the resource family the create belongs to and the member its listing
/// identifies an item by.
#[tokio::test]
async fn a_create_on_a_first_request_is_backed_by_state() {
    // (the case, the create, the listing that reports it, the member its items are identified by,
    // the prefix the minted id carries and its modelled length)
    let rows: Vec<(&str, &str, Value, &str, &str, &str, usize)> = vec![
        (
            "an application, a name and tags",
            "CreateApplication",
            json!({"name": "billing-app", "tags": {"env": "dev"}}),
            "ListApplications",
            "applicationID",
            "app-",
            21,
        ),
        (
            "a wave, a name and a description",
            "CreateWave",
            json!({"name": "cutover-wave", "description": "demo"}),
            "ListWaves",
            "waveID",
            "wave-",
            22,
        ),
        (
            "a connector, a name and a managed-instance id",
            "CreateConnector",
            json!({"name": "migration-connector", "ssmInstanceID": "mi-00000000000000000"}),
            "ListConnectors",
            "connectorID",
            "connector-",
            27,
        ),
        (
            "a remote source action, a managed parameter",
            "CreateRemoteSourceAction",
            json!({
                "name": "collect-inventory",
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
            }),
            "ListRemoteSourceActions",
            "remoteSourceActionID",
            "rsa-",
            21,
        ),
    ];
    for (case, create, body, listing, member, prefix, id_length) in rows {
        // Nothing but the create itself is called on this emulator.
        let mgn = Mgn::new();
        let (status, created) = mgn.call(create, &body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: a create on a first request must mint its record, got {status} with \
             {created:?}"
        );
        let id = created[member].as_str().unwrap_or_default();
        // The id class the model states for this member: the kind's prefix and the modelled
        // length, the body in `[0-9a-zA-Z]`.
        assert!(
            id.len() == id_length
                && id.starts_with(prefix)
                && id[prefix.len()..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric()),
            "case {case:?}: expected a {member} of {id_length} characters starting {prefix:?} \
             with an alphanumeric body, got {id:?}"
        );
        assert_eq!(
            created["name"], body["name"],
            "case {case:?}: the create must answer the name the request asked for, got {:?}",
            created["name"]
        );

        let (status, listed) = mgn.call(listing, &json!({})).await;
        let reported: Vec<(&str, &str)> = listed["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| Some((item[member].as_str()?, item["name"].as_str()?)))
                    .collect()
            })
            .unwrap_or_default();
        let expected_name = body["name"].as_str().unwrap_or_default();
        assert_eq!(
            (status, reported.as_slice()),
            (200, [(id, expected_name)].as_slice()),
            "case {case:?}: {listing} must report the record the create minted, got {status} with \
             {listed:?}"
        );
    }
}

/// RULE: an application name identifies an application within its account, so a create on a first
/// request under a name the account already holds is the modelled conflict — HTTP 409, the
/// sentence's fixed text around the name the REQUEST asked for, and `resourceId` the id of the
/// application already holding it — and it mints no second application.
///
/// The rows differ along the name's form (plain, spaced and punctuated, the modelled maximum
/// length) and along how the second request spells it: identically, or differing only in case,
/// the comparison being case-insensitive.
#[tokio::test]
async fn a_name_the_account_already_holds_is_the_modeled_conflict_on_a_first_request() {
    // The name class: the modelled `ApplicationName` (`@length` 1..256, `@pattern`
    // `^[^\s\x00]( *[^\s\x00])*$`).
    for (case, name) in [
        ("a plain name", "billing-app".to_string()),
        ("interior spaces and punctuation", "SAP ERP  prod (wave 1)".to_string()),
        ("a single-character name", "a".to_string()),
        ("the modelled maximum length", "n".repeat(256)),
    ] {
        for (spelling, second) in [
            ("the same spelling", name.clone()),
            ("the same name in another case", name.to_ascii_uppercase()),
        ] {
            let mgn = Mgn::new();
            let (status, created) = mgn
                .call("CreateApplication", &json!({"name": name}))
                .await;
            assert_eq!(
                status, 201,
                "case {case:?} / {spelling:?}: the first create must be served, got {status} with \
                 {created:?}"
            );
            let held = created["applicationID"].as_str().unwrap_or_default().to_string();

            let (status, error_type, refused) = mgn
                .call_reporting_error_type("CreateApplication", &json!({"name": second}))
                .await;
            assert_eq!(
                (status, error_code(&refused)),
                (CONFLICT_STATUS, CONFLICT),
                "case {case:?} / {spelling:?}: a name the account already holds must be the \
                 modelled conflict, got {status} with {refused:?}"
            );
            assert_eq!(
                error_type.as_deref(),
                Some(CONFLICT),
                "case {case:?} / {spelling:?}: the header must name the bare shape {CONFLICT:?}, \
                 got {error_type:?}"
            );
            let expected = format!("Application with name {second} already exists");
            assert_eq!(
                refused["message"].as_str(),
                Some(expected.as_str()),
                "case {case:?} / {spelling:?}: expected the sentence {expected:?}, got {:?}",
                refused["message"]
            );
            assert_eq!(
                refused["resourceId"].as_str(),
                Some(held.as_str()),
                "case {case:?} / {spelling:?}: the conflict must name the application holding the \
                 name, got {:?}",
                refused["resourceId"]
            );

            // The refused create minted nothing: the account still holds the one application.
            let (status, listed) = mgn.call("ListApplications", &json!({})).await;
            let ids: Vec<&str> = listed["items"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| item["applicationID"].as_str())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                (status, ids.as_slice()),
                (200, [held.as_str()].as_slice()),
                "case {case:?} / {spelling:?}: the refused create must have minted nothing, got \
                 {status} with {listed:?}"
            );
        }
    }
}

/// RULE: the account precondition is read AFTER the request's own shape is checked, so a member
/// outside its modelled pattern is the front end's value refusal and mints nothing, on the very
/// same store a well-formed request is served on.
///
/// The rows differ in HOW the `ssmInstanceID` falls outside the modelled pattern
/// (`smithy_query(query="shape",shape="SsmInstanceID")`: `@length` 19..20, `@pattern`
/// `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`) and, for the ones inside it, which of the two
/// alternatives the id spells.
#[tokio::test]
async fn a_malformed_member_is_refused_ahead_of_the_account_precondition() {
    // (the case, the ssmInstanceID) — outside the modelled pattern.
    for (case, ssm_instance_id) in [
        ("neither prefix the pattern allows", "not-a-valid-ssm-instance-id"),
        ("the instance prefix with too short a body", "i-0123456789abcde"),
        ("the managed prefix with too long a body", "mi-000000000000000000"),
        ("a body outside the pattern's alphabet", "i-0123456789abcdef_"),
        ("an empty id", ""),
    ] {
        let mgn = Mgn::new();
        let (status, answer) = mgn
            .call(
                "CreateConnector",
                &json!({"name": "migration-connector", "ssmInstanceID": ssm_instance_id}),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (BAD_REQUEST_STATUS, BAD_REQUEST),
            "case {case:?}: a member outside its modelled pattern must be the value refusal, got \
             {status} with {answer:?}"
        );
        assert_eq!(
            answer["message"].as_str(),
            Some(BAD_REQUEST_MESSAGE),
            "case {case:?}: expected the front end's fixed sentence {BAD_REQUEST_MESSAGE:?}, got \
             {:?}",
            answer["message"]
        );

        // The refused create recorded no connector.
        let (status, listed) = mgn.call("ListConnectors", &json!({})).await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {case:?}: a refused create must have minted no connector, got {status} with \
             {listed:?}"
        );
    }

    // (the case, the ssmInstanceID) — inside it, one row per alternative the pattern allows.
    for (case, ssm_instance_id) in [
        ("an instance id inside the pattern", "i-0123456789abcdefg"),
        ("a managed-instance id inside the pattern", "mi-00000000000000000"),
    ] {
        let mgn = Mgn::new();
        let (status, answer) = mgn
            .call(
                "CreateConnector",
                &json!({"name": "migration-connector", "ssmInstanceID": ssm_instance_id}),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: a well-formed id must clear the front end and be served, got {status} \
             with {answer:?}"
        );
        assert_eq!(
            answer["ssmInstanceID"].as_str(),
            Some(ssm_instance_id),
            "case {case:?}: the created connector must carry the instance the request named, got \
             {:?}",
            answer["ssmInstanceID"]
        );
    }
}

