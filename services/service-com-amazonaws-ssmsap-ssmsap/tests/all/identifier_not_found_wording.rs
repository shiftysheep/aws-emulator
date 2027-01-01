// SPDX-License-Identifier: CC0-1.0

//! How this service words a well-formed identifier that names no resource, driven over
//! the wire.
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the restJson1 routing, the boundary constraint walk, the handler and the
//! error serialization all run exactly as they do in the emulator binary.
//!
//! RULE under test: a read that resolves a resource by a required identifier and finds
//! none is refused with the only client error those operations model, the 400
//! `ValidationException` (`smithy_query(query="operation",
//! operation="GetOperation,ListOperationEvents,GetConfigurationCheckOperation,ListSubCheckResults,ListSubCheckRuleResults")`:
//! each declares `InternalServerException` and the service-common `ValidationException`
//! `@httpError 400` and no not-found error), stating the KIND of resource the identifier
//! addresses, the fixed text `Not Found:` and the identifier exactly as the request
//! supplied it — and nothing else, so the prefix is what a client branches on and the
//! request's own identifier is what it reads back out.
//!
//! The rows span what the rule generalises over: every call of this service that takes
//! one of those identifiers, both identifier members (`OperationId` and
//! `SubCheckResultId`) with the resource each names, and the forms their shared pattern
//! admits (`^[{]?[0-9a-fA-F]{8}-([0-9a-fA-F]{4}-){3}[0-9a-fA-F]{12}[}]?$`: hex digit case,
//! the optional braces, digits-only and letters-only groups). The second case adds the
//! identifiers that DO resolve, so the refusals are about the reference rather than about
//! the route, and the identifier of one resource presented to the reader of another.
//!
//! Nothing here waits for a fixed time: a change the clock owes is waited out by LOOKING
//! AGAIN until the condition holds or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONFIGURATION_CHECK_TYPE_VALUES;

use crate::application_lifecycle::{valid_registration, Emulator, REGION};
use crate::configuration_checks::{started, string_field};
use crate::database_arn_region_scope::wait_until_activated;
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The status the refusal arrives on (`ValidationException` `@httpError 400`).
const VALIDATION_STATUS: u16 = 400;

/// How long a poll for a change the clock owes may go on before the case fails. Generous
/// on purpose: the waits below look again for the CONDITION, and this only stops a broken
/// build polling forever — it pins nothing about how fast the host runs.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// One call that resolves a resource by a required identifier: the operation, the path the
/// model binds it to, the input member carrying the identifier, and the resource that
/// identifier names — which is what the refusal states.
struct Call {
    operation: &'static str,
    path: &'static str,
    member: &'static str,
    resource: &'static str,
}

/// Every call of this service that takes one of those identifiers
/// (`smithy_query(query="digest")`: the four that take an `OperationId` and the one that
/// takes a `SubCheckResultId`).
const CALLS: &[Call] = &[
    Call {
        operation: "GetOperation",
        path: "/get-operation",
        member: "OperationId",
        resource: "Operation",
    },
    Call {
        operation: "ListOperationEvents",
        path: "/list-operation-events",
        member: "OperationId",
        resource: "Operation",
    },
    Call {
        operation: "GetConfigurationCheckOperation",
        path: "/get-configuration-check-operation",
        member: "OperationId",
        resource: "Operation",
    },
    Call {
        operation: "ListSubCheckResults",
        path: "/list-sub-check-results",
        member: "OperationId",
        resource: "Operation",
    },
    Call {
        operation: "ListSubCheckRuleResults",
        path: "/list-sub-check-rule-results",
        member: "SubCheckResultId",
        resource: "SubCheckResult",
    },
];

/// Identifiers the modelled pattern admits that name nothing this suite ever created. The
/// rows span what that pattern generalises over: hex digit case, the optional braces, and
/// digits-only versus letters-only groups.
const UNKNOWN_IDENTIFIERS: &[&str] = &[
    "32bbca0b-59b0-4db1-b47f-28cb94931155",
    "5D243780-C089-41B7-B166-9BC58A2A20F4",
    "{7c1f6b2e-9a40-4d55-8f3c-1b2a3c4d5e6f}",
    "00000000-0000-0000-0000-000000000000",
    "abcdefab-abcd-abcd-abcd-abcdefabcdef",
];

/// What the refusal must state for `resource` and `identifier`: the template written out
/// here rather than taken from the crate, so the fixed text is pinned independently of the
/// code that renders it.
fn expected_message(resource: &str, identifier: &str) -> String {
    format!("{resource} Not Found: {identifier}")
}

/// The request body `call` takes for `identifier`: its one required member.
fn body(call: &Call, identifier: &str) -> Value {
    let mut members = serde_json::Map::new();
    members.insert(call.member.to_string(), json!(identifier));
    Value::Object(members)
}

/// Drive `call` for `identifier` and assert the refusal the rule requires.
async fn assert_refused(emulator: &Emulator, call: &Call, label: &str, identifier: &str) {
    let reply = emulator.send(call.path, body(call, identifier)).await;
    let case = format!("{}/{label} ({identifier})", call.operation);

    assert_eq!(
        reply.status, VALIDATION_STATUS,
        "case {case:?}: expected HTTP {VALIDATION_STATUS}, got {reply:?}"
    );
    assert_eq!(
        reply.code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
        reply.code()
    );

    let stated = message(&reply);
    let expected = expected_message(call.resource, identifier);
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
    // The identifier is the only variable part: the fixed text is what a client matches
    // this condition on, and the request's own identifier is what it reads out of it.
    assert!(
        stated.starts_with(&format!("{} Not Found: ", call.resource))
            && stated.ends_with(identifier),
        "case {case:?}: expected the fixed text around the request's own identifier, got \
         {stated:?}"
    );
}

/// RULE: every read keyed on one of this service's resource identifiers refuses an
/// identifier that resolves to nothing with the 400 `ValidationException`, stating the
/// resource the identifier names, `Not Found:` and the identifier from the request.
#[tokio::test]
async fn an_identifier_that_names_nothing_is_refused_in_the_services_own_wording() {
    let emulator = Emulator::new();

    for call in CALLS {
        for identifier in UNKNOWN_IDENTIFIERS {
            assert_refused(&emulator, call, "an identifier naming nothing", identifier).await;
        }
    }
}

/// RULE, the other half: the identifiers the service HANDS OUT resolve through the readers
/// that take them — so the refusals above are about the reference — and an identifier of
/// one resource presented to the reader of another is refused in exactly the same words.
#[tokio::test]
async fn the_identifiers_the_service_hands_out_resolve_and_the_others_do_not() {
    let emulator = Emulator::new();

    // An application operation record: a registration files one and reports its id.
    let registered = emulator
        .send(
            "/register-application",
            valid_registration("idnf-app", "HANA"),
        )
        .await;
    assert_eq!(
        registered.status, 200,
        "expected 200 from RegisterApplication, got {registered:?}"
    );
    let operation_id = registered
        .member("OperationId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !operation_id.is_empty(),
        "expected RegisterApplication to report an OperationId, got {registered:?}"
    );

    // A configuration check run: started once the registration has settled, since no check
    // may be started while work is under way on the application.
    wait_until_activated(&emulator, "idnf-app", REGION, "idnf-app").await;
    let start = emulator
        .send(
            "/start-configuration-checks",
            json!({
                "ApplicationId": "idnf-app",
                "ConfigurationCheckIds": [CONFIGURATION_CHECK_TYPE_VALUES[0]],
            }),
        )
        .await;
    assert_eq!(
        start.status, 200,
        "expected 200 from StartConfigurationChecks, got {start:?}"
    );
    let operations = started(&start);
    assert_eq!(
        operations.len(),
        1,
        "expected exactly one started check, got {operations:?}"
    );
    let run_id = string_field(&operations[0], "Id");

    // The run produces its sub-check results at the instant the clock brings it to its
    // terminal status, so the id of one is waited for by looking again.
    let sub_check_result_id = first_sub_check_result_id(&emulator, &run_id).await;

    // (label, call, the identifier that resolves through it).
    let resolvable: Vec<(&str, &Call, &str)> = vec![
        ("the operation a registration filed", &CALLS[0], operation_id.as_str()),
        ("the operation a registration filed", &CALLS[1], operation_id.as_str()),
        ("a configuration check run", &CALLS[2], run_id.as_str()),
        ("a configuration check run", &CALLS[3], run_id.as_str()),
        (
            "a sub-check result the run produced",
            &CALLS[4],
            sub_check_result_id.as_str(),
        ),
    ];
    for (label, call, identifier) in resolvable {
        let reply = emulator.send(call.path, body(call, identifier)).await;
        assert_eq!(
            reply.status,
            200,
            "case {:?}/{label}: {identifier} resolves here, got {reply:?}",
            call.operation
        );
    }

    // An application operation, a configuration check run and a sub-check result are
    // separate resources, so the id of one resolves through no reader of another — and the
    // refusal is worded for the resource the reader's own identifier member names.
    for (label, call, identifier) in [
        ("a configuration check run", &CALLS[0], run_id.as_str()),
        ("a configuration check run", &CALLS[1], run_id.as_str()),
        (
            "an application operation",
            &CALLS[2],
            operation_id.as_str(),
        ),
        (
            "an application operation",
            &CALLS[3],
            operation_id.as_str(),
        ),
        ("a configuration check run", &CALLS[4], run_id.as_str()),
        (
            "a sub-check result",
            &CALLS[0],
            sub_check_result_id.as_str(),
        ),
    ] {
        assert_refused(&emulator, call, label, identifier).await;
    }
}

/// Look at `ListSubCheckResults` until the run `run_id` names reports a sub-check result,
/// and answer that result's `SubCheckResultId`.
async fn first_sub_check_result_id(emulator: &Emulator, run_id: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reply = emulator
            .send("/list-sub-check-results", json!({ "OperationId": run_id }))
            .await;
        let reported = reply
            .member("SubCheckResults")
            .and_then(Value::as_array)
            .and_then(|results| results.first().cloned());
        if let Some(id) = reported
            .as_ref()
            // `SubCheckResult$Id` is what the listing reports a result's own id in
            // (`smithy_query(query="shape", shape="SubCheckResult")`), which is the
            // `SubCheckResultId` the rule-result listing resolves.
            .and_then(|result| result.get("Id"))
            .and_then(Value::as_str)
        {
            return id.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "expected the run {run_id} to report a sub-check result, last read {reply:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}
