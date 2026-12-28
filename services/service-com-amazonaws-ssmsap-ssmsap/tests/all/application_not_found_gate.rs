// SPDX-License-Identifier: CC0-1.0

//! The ONE decision every call that models `ResourceNotFoundException` puts an
//! `ApplicationId` through before it acts on, or lists over, the application that id
//! names.
//!
//! RULE under test: an `ApplicationId` naming no application registered in the Region the
//! request was signed for is refused by ONE decision, on ONE status and error shape, in ONE
//! sentence, whichever such call carried it — the control calls, the settings update, the
//! configuration-check start and the application-scoped listings alike — and the same
//! decision ADMITS an id that does name a registration, so each of those calls goes on to
//! its own work. The decision and the wording belong to the Region's partition
//! (`service_com_amazonaws_ssmsap_ssmsap::state::RegionState::existing_application`, which
//! the optionally-scoped listings also narrow with, beside the 400-family
//! `registered_application`); each handler only lifts what comes back into the error
//! variant its own model declares.
//!
//! The table spans what the rule generalises over: the operation (one row for each call
//! that used to decide this for itself, plus the two listings whose `ApplicationId` is
//! optional), what the request carries beside the id (nothing, a credential to update, a
//! listing mode, a page size), and the form of the `ApplicationId` itself — shortest,
//! longest, digits only, every character class the modelled pattern admits, and the
//! registered id in another case.
//!
//! Every call goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the error serialization all run exactly as they do in
//! the emulator binary. Nothing here waits for a fixed time: the one wait looks again for
//! the CONDITION the clock owes until it holds or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::state::APPLICATION_STATUS_ACTIVATED;

use crate::application_lifecycle::{valid_registration, Emulator, Reply};
use crate::validation_message_rendering::message;

/// The modelled error code and status every operation in the table below declares for an
/// application reference that resolves to nothing (`smithy_query(query="operation",
/// operation="StartApplication")`: `ResourceNotFoundException`, `@httpError 404`).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";
const NOT_FOUND_STATUS: u16 = 404;

/// The application this suite registers, so the admitted rows have a real registration to
/// name.
const REGISTERED_ID: &str = "NFGATE-TEST";

/// How long the one poll for the status the clock owes a fresh registration may go on
/// before the case fails. Generous on purpose: the wait polls for the CONDITION, and this
/// only stops a broken build polling forever — it pins nothing about how fast the host
/// runs.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// What an operation that models `ResourceNotFoundException` states for an `ApplicationId`
/// this account and Region hold no registration for: the reference the REQUEST carried,
/// inside a fixed template, and nothing of the environment the call reached.
fn refusal_message(reference: &str) -> String {
    format!("Application {reference} doesn't exist.")
}

/// One call that puts an `ApplicationId` through the 404-family decision: how an assertion
/// names it, the restJson1 path the model binds it to, and how a request naming
/// `reference` as its application is built — carrying whatever else that operation needs to
/// reach the lookup, so the refusal under test is the id's and not a missing member's.
struct Gate {
    label: &'static str,
    path: &'static str,
    body: fn(&str) -> Value,
}

/// The rows: every operation that answers the unregistered-application condition with the
/// 404 `ResourceNotFoundException` it models. The first six used to decide and word it in
/// their own bodies; the last two narrow with the same decision through the
/// optionally-scoped listing rule.
const GATES: &[Gate] = &[
    Gate {
        label: "ListConfigurationCheckOperations",
        path: "/list-configuration-check-operations",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        // The same listing with the members it pages and collapses by: the refusal is the
        // id's whatever mode and page size the request carries.
        label: "ListConfigurationCheckOperations in ALL_OPERATIONS mode",
        path: "/list-configuration-check-operations",
        body: |reference| {
            json!({
                "ApplicationId": reference,
                "ListMode": "ALL_OPERATIONS",
                "MaxResults": 1,
            })
        },
    },
    Gate {
        label: "StartApplication",
        path: "/start-application",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        label: "StopApplication",
        path: "/stop-application",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        label: "StartApplicationRefresh",
        path: "/start-application-refresh",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        // The settings update needs a setting to change, or it refuses the empty request
        // before it resolves anything.
        label: "UpdateApplicationSettings",
        path: "/update-application-settings",
        body: |reference| {
            json!({
                "ApplicationId": reference,
                "CredentialsToAddOrUpdate": [{
                    "DatabaseName": "HDB",
                    "CredentialType": "ADMIN",
                    "SecretId": "sap/hdb/admin",
                }],
            })
        },
    },
    Gate {
        label: "StartConfigurationChecks",
        path: "/start-configuration-checks",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        // `ApplicationId` is OPTIONAL here, so a request that names one is scoped to that
        // application and an id naming none is refused rather than answered with the
        // components of every application.
        label: "ListComponents scoped to an application",
        path: "/list-components",
        body: |reference| json!({ "ApplicationId": reference }),
    },
    Gate {
        label: "ListDatabases scoped to an application",
        path: "/list-databases",
        body: |reference| json!({ "ApplicationId": reference }),
    },
];

/// `ApplicationId` values inside the modelled class (`@length(1, 60)`,
/// `@pattern ^[\w\d\.-]+$`, from `smithy_query(query="operation",
/// operation="ListConfigurationCheckOperations")`) that name no registered application.
fn unregistered_ids() -> Vec<String> {
    vec![
        "NO-SUCH".to_string(),
        // The minimum modelled length.
        "a".to_string(),
        // Word characters, digits, a dot, a hyphen and an underscore.
        "gate.4-5_6".to_string(),
        // Digits only.
        "7".to_string(),
        // The maximum modelled length.
        "N".repeat(60),
        // The registered id in another case: the lookup is exact, and the refusal echoes
        // what the CALLER sent rather than what is stored.
        REGISTERED_ID.to_lowercase(),
    ]
}

/// Register the application the admitted rows name and look again until the status change
/// the clock owes that registration has fallen due, so a control call made after it is not
/// refused for work already under way.
async fn register_settled(emulator: &Emulator) {
    let reply = emulator
        .send(
            "/register-application",
            valid_registration(REGISTERED_ID, "HANA"),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {REGISTERED_ID:?}: expected 200 from RegisterApplication, got {reply:?}"
    );
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let read = emulator
            .send("/get-application", json!({ "ApplicationId": REGISTERED_ID }))
            .await;
        if read.status == 200 && read.app_str("Status") == APPLICATION_STATUS_ACTIVATED {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {REGISTERED_ID:?}: expected Status {APPLICATION_STATUS_ACTIVATED}, got {read:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: one decision, one wording — every call that models the not-found error refuses an
/// `ApplicationId` naming no registration of this Region at the same status, in the same
/// error shape and in the same sentence, and nothing of the call's own work runs.
#[tokio::test]
async fn every_call_refuses_an_unregistered_application_id_as_one_404() {
    let emulator = Emulator::new();
    register_settled(&emulator).await;

    for gate in GATES {
        for reference in unregistered_ids() {
            let case = format!("{} / {reference:?}", gate.label);
            let reply: Reply = emulator.send(gate.path, (gate.body)(&reference)).await;

            assert_eq!(
                reply.status, NOT_FOUND_STATUS,
                "case {case}: expected {NOT_FOUND_STATUS}, got {reply:?}"
            );
            assert_eq!(
                reply.code(),
                RESOURCE_NOT_FOUND_EXCEPTION,
                "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {reply:?}"
            );
            let actual = message(&reply);
            let expected = refusal_message(&reference);
            assert_eq!(
                actual, expected,
                "case {case}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                reply.member("OperationId").is_none()
                    && reply.member("Components").is_none()
                    && reply.member("Databases").is_none()
                    && reply.member("ConfigurationCheckOperations").is_none(),
                "case {case}: a refused reference reports nothing of the work, got {reply:?}"
            );
        }
    }

    // The registered application is untouched by every refusal above: it is still
    // readable, so none of the refused calls reached the work behind the decision.
    let fetched = emulator
        .send("/get-application", json!({ "ApplicationId": REGISTERED_ID }))
        .await;
    assert_eq!(
        fetched.status, 200,
        "case {REGISTERED_ID:?}: the registered application is still readable, got {fetched:?}"
    );
    assert_eq!(
        fetched.app_str("Status"),
        APPLICATION_STATUS_ACTIVATED,
        "case {REGISTERED_ID:?}: expected the refusals to move nothing, got {fetched:?}"
    );
}

/// RULE, the other side: the SAME decision admits an id that does name a registration of
/// this Region, so each call goes on to its own work — the application-scoped listings
/// answer over that application and the control call files an operation against it.
#[tokio::test]
async fn the_same_decision_admits_a_registered_application_id() {
    let emulator = Emulator::new();
    register_settled(&emulator).await;

    // The listing whose `ApplicationId` is required, and the two whose id is optional:
    // each answers its own collection for the registered application.
    for (label, path, member) in [
        (
            "ListConfigurationCheckOperations",
            "/list-configuration-check-operations",
            "ConfigurationCheckOperations",
        ),
        ("ListComponents", "/list-components", "Components"),
        ("ListDatabases", "/list-databases", "Databases"),
    ] {
        let reply = emulator
            .send(path, json!({ "ApplicationId": REGISTERED_ID }))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {label}: expected 200 for the registered application, got {reply:?}"
        );
        assert!(
            reply.member(member).is_some(),
            "case {label}: expected a {member} member, got {reply:?}"
        );
    }

    // And a call that ACTS on the application: admitted by the same decision, it files the
    // work it answers with.
    let started = emulator
        .send("/start-application", json!({ "ApplicationId": REGISTERED_ID }))
        .await;
    assert_eq!(
        started.status, 200,
        "case StartApplication: expected 200 for the registered application, got {started:?}"
    );
    assert!(
        started.member("OperationId").is_some(),
        "case StartApplication: expected an OperationId, got {started:?}"
    );
}
