// SPDX-License-Identifier: CC0-1.0

//! What this service answers the account the client's own onboarding call recorded, end to end
//! over HTTP.
//!
//! THE RULE UNDER TEST: the account an `InitializeService` call RECORDED an onboarding for is one
//! Application Migration Service is INITIALIZED in, so every operation whose model declares
//! `UninitializedAccountException` answers a request acting on it by the operation's OWN contract
//! (a create mints its record, a listing answers its items list, a call addressing an id the
//! account holds nothing under answers the not-found refusal), and the call is idempotent, so
//! repeating it changes none of those answers. The account precondition is the answer for an
//! account this store holds no initialization of: the account the request is signed for before
//! its onboarding is recorded, the linked-account path an `accountID` member addresses, and an
//! account whose record was taken back out.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate and in
//! WHICH resource family (creates for applications, waves, connectors and remote source
//! actions, two listings, an update and a delete naming a well-formed id nothing holds), the
//! FORM of the request (members present or absent, tags, a timeout), WHICH account the
//! request acts on (the signature's, the same one named explicitly, a linked one) and HOW MANY
//! times the client made the onboarding call.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what a create wrote is read back
//! through this service's own listing. The harness (`Mgn`, `error_code`, the account constants)
//! is the one `application_lifecycle.rs` defines; what nothing but the onboarding call records
//! for any account is `only_the_onboarding_call_records_an_onboarding.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::state::DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS;

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};

/// The modelled refusal of an account this service holds no onboarding of, the status the model
/// states for it (`smithy_query(query="operation",operation="CreateRemoteSourceAction")`:
/// `UninitializedAccountException`, `httpError` 400) and the one sentence it carries, which is
/// wholly fixed text.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The prefix of every Parameter Store parameter a remote source action may name
/// (`remote_source_action_parameter_prefix.rs` holds that rule and its refusals).
const MANAGED_PREFIX: &str = "ManagedByAWSApplicationMigrationService-";

/// One gated call: the case, the operation, the request, the status the operation owes the
/// account this emulator serves, and whether the operation's model carries an `accountID`
/// member at all (`smithy_query(query="operation",…)`) — only such an operation can be asked
/// about an account other than the one the request is signed for.
struct GatedCall {
    case: &'static str,
    operation: &'static str,
    body: Value,
    served_status: u16,
    addresses_an_account: bool,
}

/// How a store is put in the position a row is about: the client's own onboarding call made, or
/// the account left with no record of one at all.
#[derive(Clone, Copy)]
enum Precondition {
    Onboarded,
    Withdrawn,
}

/// The gated calls this suite spans: a create in four resource families, two listings, and an
/// update and a delete naming a well-formed id nothing holds — each well formed, so the only
/// thing that could refuse it is the account precondition.
///
/// `account` names the account the request addresses for the operations whose model carries an
/// `accountID` member; a request that names none acts on the account it was signed for.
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
            served_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            case: "CreateWave, a name only",
            operation: "CreateWave",
            body: scoped(json!({"name": "cutover-wave"}), true),
            served_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            // `CreateConnector` models no `accountID`. The `ssmInstanceID` satisfies the
            // member's own constraints (`@length` 19..20, `@pattern`
            // `(^i-[0-9a-zA-Z]{17}$)|(^mi-[0-9a-zA-Z]{17}$)`).
            case: "CreateConnector, a well-formed managed-instance ssmInstanceID",
            operation: "CreateConnector",
            body: json!({"name": "migration-connector", "ssmInstanceID": "mi-00000000000000000"}),
            served_status: 201,
            addresses_an_account: false,
        },
        GatedCall {
            case: "CreateRemoteSourceAction, a managed parameter and a timeout",
            operation: "CreateRemoteSourceAction",
            body: scoped(
                json!({
                    "name": "collect-inventory",
                    "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
                    "timeoutSeconds": 60,
                    "operatingSystem": "linux",
                }),
                true,
            ),
            served_status: 201,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListApplications, no members",
            operation: "ListApplications",
            body: scoped(json!({}), true),
            served_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            case: "ListRemoteSourceActions, no members",
            operation: "ListRemoteSourceActions",
            body: scoped(json!({}), true),
            served_status: 200,
            addresses_an_account: true,
        },
        GatedCall {
            // The account precondition is read ahead of the per-resource lookup, so the served
            // account gets the 404 these two owe and an account holding no onboarding is told
            // about the account instead.
            case: "UpdateApplication, an applicationID nothing holds",
            operation: "UpdateApplication",
            body: scoped(
                json!({"applicationID": "app-00000000000000000", "name": "renamed"}),
                true,
            ),
            served_status: 404,
            addresses_an_account: true,
        },
        GatedCall {
            case: "DeleteLaunchConfigurationTemplate, an id nothing holds",
            operation: "DeleteLaunchConfigurationTemplate",
            body: json!({"launchConfigurationTemplateID": "lct-00000000000000000"}),
            served_status: 404,
            addresses_an_account: false,
        },
    ]
}

/// RULE: once the client's own onboarding call has recorded the account this emulator serves,
/// every gated entry point answers it by the operation's own contract — whether the request
/// leaves that account to the signature or names it in an `accountID` member — and never with
/// the account precondition; the onboarding call is idempotent, so a second one leaves every
/// answer where the first one put it.
#[tokio::test]
async fn every_gated_operation_serves_the_served_account() {
    for account in [None, Some(EMULATOR_ACCOUNT)] {
        for call in gated_calls(account) {
            // How many times the client made the onboarding call: the record is a set
            // membership, so one call and two leave the account in the same position.
            for onboarding_calls in [1, 2] {
                let mgn = Mgn::new();
                for _ in 0..onboarding_calls {
                    mgn.initialize().await;
                }
                let (status, answer) = mgn.call(call.operation, &call.body).await;
                assert_eq!(
                    status, call.served_status,
                    "case {:?} (accountID {account:?}, {onboarding_calls} onboarding call(s)): \
                     the onboarded account must be answered {}, got {status} with {answer:?}",
                    call.case, call.served_status
                );
                assert_ne!(
                    error_code(&answer),
                    UNINITIALIZED,
                    "case {:?} (accountID {account:?}, {onboarding_calls} onboarding call(s)): \
                     an onboarded account must never be told it is uninitialized, got {answer:?}",
                    call.case
                );
            }
        }
    }
}

/// RULE: the account precondition stays answerable — an account this store holds no onboarding
/// of is refused with the modelled shape, the status and the fixed sentence, for the linked
/// account an `accountID` member addresses and for the account the request is signed for while
/// no record of its onboarding exists.
#[tokio::test]
async fn an_account_holding_no_onboarding_is_still_refused() {
    // (the case, the account the request names, how the store is put in that position)
    let rows: Vec<(&str, Option<&str>, Precondition)> = vec![
        (
            "a linked account the caller cannot onboard",
            Some(OTHER_ACCOUNT),
            Precondition::Onboarded,
        ),
        (
            "the served account holding no onboarding record",
            None,
            Precondition::Withdrawn,
        ),
        (
            "the served account named explicitly, holding no onboarding record",
            Some(EMULATOR_ACCOUNT),
            Precondition::Withdrawn,
        ),
    ];
    for (case, account, precondition) in rows {
        for call in gated_calls(account) {
            if account == Some(OTHER_ACCOUNT) && !call.addresses_an_account {
                // Only an operation whose model carries an `accountID` member can be asked
                // about an account other than the one the request is signed for.
                continue;
            }
            let mgn = Mgn::new();
            match precondition {
                Precondition::Onboarded => mgn.initialize().await,
                Precondition::Withdrawn => mgn.withdraw_initialization(),
            }
            let (status, error_type, answer) = mgn
                .call_reporting_error_type(call.operation, &call.body)
                .await;
            assert_eq!(
                (status, error_code(&answer)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {case:?} / {:?}: an account holding no onboarding must be refused about \
                 the account, got {status} with {answer:?}",
                call.case
            );
            assert_eq!(
                error_type.as_deref(),
                Some(UNINITIALIZED),
                "case {case:?} / {:?}: the header must name the bare shape {UNINITIALIZED:?}, \
                 got {error_type:?}",
                call.case
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(UNINITIALIZED_MESSAGE),
                "case {case:?} / {:?}: expected the fixed sentence {UNINITIALIZED_MESSAGE:?}, \
                 got {:?}",
                call.case,
                answer["message"]
            );
        }
    }
}

/// RULE: a create the onboarded account is answered wrote REAL state —
/// the record it answered is the record this service's own listing reports, with the timeout the
/// request set (or the service's default where it set none) and the tags it named: `tags` is
/// answered by the create only when the request asked for tags, and reported by the listing as
/// the stored action's container.
///
/// The rows differ along the tag count (none, an explicitly empty map, one pair, several) and
/// the `timeoutSeconds` the request sets, across the modelled range and including a request
/// that sets none
/// (`smithy_query(query="operation",operation="CreateRemoteSourceAction")`:
/// `RemoteSourceActionTimeoutSeconds` range 60..5400, `TagsMap` `@length` 0..50).
#[tokio::test]
async fn a_create_served_after_the_onboarding_call_is_backed_by_state() {
    // The default the service establishes is a time the modelled member can carry
    // (`RemoteSourceActionTimeoutSeconds`, range 60..5400).
    assert!(
        (60..=5400).contains(&DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS),
        "the default script timeout must lie inside the modelled range 60..5400, got \
         {DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS}"
    );
    let rows: Vec<(&str, Value)> = vec![
        (
            "no tags member at all, the lower end of the timeout range",
            json!({"timeoutSeconds": 60}),
        ),
        (
            "an explicitly empty tag map, a timeout inside the range",
            json!({"timeoutSeconds": 1800, "tags": {}}),
        ),
        (
            "one pair, the upper end of the timeout range",
            json!({"timeoutSeconds": 5400, "tags": {"env": "dev"}}),
        ),
        (
            "several pairs, no timeout at all",
            json!({"tags": {"env": "prod", "team": "migration"}}),
        ),
    ];
    for (case, extra) in rows {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let mut body = json!({
            "name": "collect-inventory",
            "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
        });
        for (member, value) in extra.as_object().expect("the row is an object") {
            body[member] = value.clone();
        }

        let (status, created) = mgn.call("CreateRemoteSourceAction", &body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: an onboarded account's create must be served, got {status} with \
             {created:?}"
        );
        assert_eq!(
            created["timeoutSeconds"].as_i64(),
            Some(
                body["timeoutSeconds"]
                    .as_i64()
                    .unwrap_or(i64::from(DEFAULT_REMOTE_SOURCE_ACTION_TIMEOUT_SECONDS))
            ),
            "case {case:?}: the created action must report the time the request set, or the \
             service's default where it set none, got {:?}",
            created["timeoutSeconds"]
        );
        // `tags` is the entries the action carries, and absent when it carries none.
        let expected_tags = body
            .get("tags")
            .filter(|tags| tags.as_object().is_some_and(|pairs| !pairs.is_empty()))
            .cloned();
        assert_eq!(
            created.get("tags").cloned(),
            expected_tags,
            "case {case:?}: expected tags {expected_tags:?}, got {:?}",
            created.get("tags")
        );

        let (status, listed) = mgn.call("ListRemoteSourceActions", &json!({})).await;
        // The listing reports the stored action's tag container — the empty map for an action
        // carrying no tags — while the create above states only the tags it was asked for.
        let mut listed_record = created.clone();
        listed_record["tags"] = expected_tags.clone().unwrap_or_else(|| json!({}));
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::as_slice)),
            (200, Some([listed_record].as_slice())),
            "case {case:?}: the listing must report the created action unchanged, got {status} \
             with {listed:?}"
        );
    }
}
