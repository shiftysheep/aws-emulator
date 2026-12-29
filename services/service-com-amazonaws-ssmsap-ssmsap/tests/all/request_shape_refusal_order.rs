// SPDX-License-Identifier: CC0-1.0

//! The ORDER in which a handler of this service states its two kinds of refusal.
//!
//! RULE under test: a refusal about what the request CARRIES — a bound or a catalogue the
//! handler re-states for an input member — is answered before any refusal about the
//! resource the request NAMES or the state that resource is in, so a caller whose request
//! is unusable is told to fix the request whatever the store holds, and the member-level
//! refusal an operation owns is reachable for every request that breaks it.
//!
//! Every case goes through the real router (the harness `tests/all/application_lifecycle.rs`
//! owns), so the restJson1 routing, the boundary constraint walk, the handler and the
//! response serialization all run exactly as they do in the emulator binary; the ONE
//! re-check the boundary walk refuses first (a catalogue over an enum member) is driven
//! through the handler itself, the way `tests/all/persisted_enum_handler_recheck.rs` drives
//! the same class of check.
//!
//! The rows span what the rule generalises over: the STATE of the resource the request
//! names (no such application, one still registering, one with a control call in flight,
//! one settled and idle, one deregistered), the request-shape refusal's own class (a
//! re-stated list bound, a catalogue over a list's entries, a catalogue over a filter name,
//! a conditional-requirement refusal), how far past the bound the request is, and WHICH
//! operation answers it (`StartConfigurationChecks`, three filtered listings and
//! `UpdateApplicationSettings`) — and, for each of those, WHAT the resource refusal it
//! would otherwise answer is: the error its own model declares for that resource, so the
//! rows where that is the 404 `ResourceNotFoundException` make the ordering observable in
//! the status line, and the rows whose model declares no 404 — answering the same 400
//! `ValidationException` the request-shape refusal carries — make it observable only in
//! the sentence stated. Both halves are asserted rather than asserted of one and claimed
//! of the other: every cross-operation row drives its operation twice against the same
//! unresolvable resource, once with the request broken and once well-shaped.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::start_configuration_checks::{
    StartConfigurationChecks, StartConfigurationChecksErrorModeled,
};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::{
    StartConfigurationChecksInput, CONFIGURATION_CHECK_TYPE_VALUES,
};
use service_com_amazonaws_ssmsap_ssmsap::scaffolded::Scaffolded;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    APPLICATION_STATUS_ACTIVATED, CONFIGURATION_CHECK_FILTER_NAMES,
    MAX_CONFIGURATION_CHECKS_PER_REQUEST, MISSING_SETTINGS_MESSAGE, OPERATION_EVENT_FILTER_NAMES,
    OPERATION_FILTER_NAMES,
};
use smithy_server_runtime::{Operation, OperationError};

use crate::application_lifecycle::{valid_registration, Emulator, Reply};
use crate::persisted_enum_catalogues::expected_refusal;
use crate::validation_message_rendering::{message, VALIDATION_EXCEPTION};

/// The modelled error code an `ApplicationId` naming no registered application is refused
/// with where the operation models one (`smithy_query(query="operation",
/// operation="StartConfigurationChecks")`: `ResourceNotFoundException` `@httpError 404`).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// How long a poll for a state the clock owes may go on before the test fails. Generous by
/// design: the loop waits for the CONDITION, so only a store that never settles runs it out.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// A `ListMode` the model's `ConfigurationCheckOperationListingMode` declares, so the
/// listing row's only failing member is its filter (`smithy_query(query="shape",
/// shape="ConfigurationCheckOperationListingMode")`: `ALL_OPERATIONS` |
/// `LATEST_PER_CHECK`).
const ALL_OPERATIONS: &str = "ALL_OPERATIONS";

/// A well-formed `OperationId` (the model's `OperationId` pattern) this emulator never
/// issued, so the listing that names it resolves to no record.
const UNISSUED_OPERATION_ID: &str = "00000000-0000-0000-0000-000000000000";

/// A `Filter$Name` no listing of this service reports, inside `FilterName`'s modelled
/// length so the boundary walk passes it to the handler.
const UNKNOWN_FILTER_NAME: &str = "NotAFilterName";

/// The one `FilterOperator` every filtered listing of this service offers, so a filter row
/// is refused for its NAME rather than for its operator (`smithy_query(query="shape",
/// shape="FilterOperator")`).
const EQUALS: &str = "Equals";

/// How this service states that `ConfigurationCheckIds` carries more entries than one
/// request may name.
///
/// Spelled out here rather than taken from the handler, so the sentence is pinned
/// independently of the one place the crate builds it — the ceiling itself is read from the
/// crate, so raising it does not make this row pass for the wrong reason.
fn over_long_list_refusal(count: usize) -> String {
    format!(
        "ConfigurationCheckIds holds at most {MAX_CONFIGURATION_CHECKS_PER_REQUEST} entries, \
         but {count} were given"
    )
}

/// How this service states that a listing cannot filter by the name a request carries.
fn unknown_filter_name_refusal(allowed_names: &[&str]) -> String {
    expected_refusal("Filter Name", allowed_names, UNKNOWN_FILTER_NAME)
}

/// An `ApplicationId` inside the modelled class that no case of this suite registers, so
/// every call naming it resolves to nothing.
const ABSENT_APPLICATION: &str = "no-such-application";

/// How a call that MODELS `ResourceNotFoundException` states that the `ApplicationId` it
/// carried names no application registered in this account and Region
/// (`tests/all/application_not_found_gate.rs` pins the one decision this comes from, for
/// every call that models it). Spelled out here rather than taken from the crate, so the
/// sentence a row expects is pinned independently of the one place the crate builds it.
fn application_not_found_refusal() -> String {
    format!("Application {ABSENT_APPLICATION} doesn't exist.")
}

/// How `ListOperations`, which models NO `ResourceNotFoundException`
/// (`smithy_query(query="operation", operation="ListOperations")`: `ValidationException`
/// `@httpError 400` and `InternalServerException` 500 only), states that same condition on
/// the 400 it does model.
fn application_does_not_exist_refusal() -> String {
    format!("The application '{ABSENT_APPLICATION}' does not exist")
}

/// How the calls that take an `OperationId` — `ListOperationEvents` among them, which
/// models no 404 either (`smithy_query(query="operation",
/// operation="ListOperationEvents")`) — state that the id names no record of this account
/// and Region.
fn operation_not_found_refusal() -> String {
    format!("Operation Not Found: {UNISSUED_OPERATION_ID}")
}

/// One `CredentialsToAddOrUpdate` entry whose `CredentialType` is a value the model's
/// `CredentialType` declares, so a settings update carrying it names a setting to change
/// and is refused for nothing it carries.
fn a_credential() -> Value {
    json!([{
        "DatabaseName": "HDB",
        "CredentialType": "ADMIN",
        "SecretId": "sap/hdb/admin",
    }])
}

/// `count` `ConfigurationCheckIds` entries, every one a value the model's
/// `ConfigurationCheckType` declares (read off the crate's catalogue constant, so a check
/// added to the model is spanned too), cycling the catalogue when more entries are wanted
/// than it holds — so the boundary walk passes the list through and the only thing that can
/// refuse it is the handler's own ceiling.
fn legal_checks(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| {
            CONFIGURATION_CHECK_TYPE_VALUES[index % CONFIGURATION_CHECK_TYPE_VALUES.len()]
                .to_string()
        })
        .collect()
}

/// A `StartConfigurationChecks` body naming `application_id` and `count` legal checks.
fn start_checks_body(application_id: &str, count: usize) -> Value {
    json!({
        "ApplicationId": application_id,
        "ConfigurationCheckIds": legal_checks(count),
    })
}

/// `GetApplication` for `application_id`, over the wire.
async fn application(emulator: &Emulator, application_id: &str) -> Reply {
    emulator
        .send("/get-application", json!({"ApplicationId": application_id}))
        .await
}

/// Register `application_id` and look at `GetApplication` until the registration has
/// settled `ACTIVATED`, so the row's call is made against an application that is up.
///
/// The emulator never sleeps: a change the clock owes is materialised by the first request
/// at or after its due instant, so this looks AGAIN rather than waiting a fixed time.
async fn register_and_settle(emulator: &Emulator, application_id: &str) {
    let registered = emulator
        .send(
            "/register-application",
            valid_registration(application_id, "HANA"),
        )
        .await;
    assert_eq!(
        registered.status, 200,
        "setup {application_id:?}: expected 200 from RegisterApplication, got {registered:?}"
    );
    let started_at = Instant::now();
    loop {
        let reply = application(emulator, application_id).await;
        if reply.status == 200 && reply.app_str("Status") == APPLICATION_STATUS_ACTIVATED {
            return;
        }
        assert!(
            started_at.elapsed() < POLL_DEADLINE,
            "setup {application_id:?}: expected Status {APPLICATION_STATUS_ACTIVATED}, got \
             {reply:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The state the application a row names is in when the row's call is made.
#[derive(Debug, Clone, Copy)]
enum Named {
    /// Nothing was ever registered under the id, so resolving it answers the operation's
    /// not-found refusal.
    Absent,
    /// A registration still running, which `StartConfigurationChecks` refuses as a
    /// precondition the application has not met.
    Registering,
    /// A settled application with a control call still in flight, which every control call
    /// of this service refuses as work already under way.
    ControlInFlight,
    /// A settled application that owes nothing: the side of the rule where the resource
    /// refusals are silent.
    Idle,
    /// An application whose deregistration has completed, so the id names nothing again.
    Deregistered,
}

/// The id the row drives, with the store put in this state.
async fn named_application(emulator: &Emulator, state: Named, id: &str) -> String {
    match state {
        Named::Absent => id.to_string(),
        Named::Registering => {
            let registered = emulator
                .send("/register-application", valid_registration(id, "HANA"))
                .await;
            assert_eq!(
                registered.status, 200,
                "setup {id:?}: expected 200 from RegisterApplication, got {registered:?}"
            );
            id.to_string()
        }
        Named::ControlInFlight => {
            register_and_settle(emulator, id).await;
            let started = emulator
                .send("/start-application", json!({"ApplicationId": id}))
                .await;
            assert_eq!(
                started.status, 200,
                "setup {id:?}: expected 200 from StartApplication, got {started:?}"
            );
            id.to_string()
        }
        Named::Idle => {
            register_and_settle(emulator, id).await;
            id.to_string()
        }
        Named::Deregistered => {
            register_and_settle(emulator, id).await;
            let dropped = emulator
                .send("/deregister-application", json!({"ApplicationId": id}))
                .await;
            assert_eq!(
                dropped.status, 200,
                "setup {id:?}: expected 200 from DeregisterApplication, got {dropped:?}"
            );
            let started_at = Instant::now();
            loop {
                let reply = application(emulator, id).await;
                if reply.status != 200 {
                    return id.to_string();
                }
                assert!(
                    started_at.elapsed() < POLL_DEADLINE,
                    "setup {id:?}: expected the deregistration to remove the application, got \
                     {reply:?}"
                );
                tokio::time::sleep(POLL_PAUSE).await;
            }
        }
    }
}

/// Assert `reply` is the modelled request-shape refusal — HTTP 400 `ValidationException`
/// stating `expected` — and that it reports no started run.
fn assert_refused_for_the_request(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.code()),
        (400, VALIDATION_EXCEPTION),
        "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {reply:?}"
    );
    let actual = message(reply);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
    assert!(
        reply.member("ConfigurationCheckOperations").is_none(),
        "case {case:?}: a refusal files no run, got {reply:?}"
    );
}

/// RULE: the re-stated `ConfigurationCheckIds` ceiling is answered whatever the application
/// the request names is — absent, still registering, busy with a control call, idle or
/// deregistered — so the 400 the member owns is reachable for every request that breaks it
/// instead of being hidden behind the 404 or the 409 the store happens to warrant.
#[tokio::test]
async fn an_over_long_check_list_is_refused_whatever_the_named_application_is() {
    let emulator = Emulator::new();

    // (label, the state the named application is in)
    let states = [
        ("no application of that id", Named::Absent),
        ("a registration still running", Named::Registering),
        ("a start still in flight", Named::ControlInFlight),
        ("a settled, idle application", Named::Idle),
        ("a completed deregistration", Named::Deregistered),
    ];

    for (index, (label, state)) in states.into_iter().enumerate() {
        let application_id =
            named_application(&emulator, state, &format!("order-{index}")).await;

        // How far past the ceiling the request is: one entry over, a few over, and twice
        // the ceiling.
        for count in [
            MAX_CONFIGURATION_CHECKS_PER_REQUEST + 1,
            MAX_CONFIGURATION_CHECKS_PER_REQUEST + 7,
            MAX_CONFIGURATION_CHECKS_PER_REQUEST * 2,
        ] {
            let case = format!("{label} with {count} checks");
            let reply = emulator
                .send(
                    "/start-configuration-checks",
                    start_checks_body(&application_id, count),
                )
                .await;
            assert_refused_for_the_request(&case, &reply, &over_long_list_refusal(count));
        }
    }

    // Nothing any of those refusals carried reached the store: the idle application, the
    // one row whose own reads are served, has no configuration check operation filed.
    let runs = emulator
        .send(
            "/list-configuration-check-operations",
            json!({"ApplicationId": "order-3", "ListMode": ALL_OPERATIONS}),
        )
        .await;
    assert_eq!(
        runs.status, 200,
        "expected 200 from ListConfigurationCheckOperations, got {runs:?}"
    );
    assert_eq!(
        runs.member("ConfigurationCheckOperations")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or_default(),
        0,
        "a refused start files no run, got {runs:?}"
    );
}

/// RULE, the other side: a list the ceiling admits is NOT refused for it, so putting the
/// bound first swallows no resource refusal and shifts no boundary — the resource refusals
/// still answer at the ceiling, one under it, and for a request naming no check at all,
/// and the same request against a registered application is served.
#[tokio::test]
async fn a_list_within_the_ceiling_still_meets_the_resource_refusal() {
    let emulator = Emulator::new();

    // (label, the body's `ConfigurationCheckIds`) — at the ceiling, well under it, one
    // entry, and the member omitted altogether.
    let bodies: Vec<(String, Value)> = vec![
        (
            format!("{MAX_CONFIGURATION_CHECKS_PER_REQUEST} checks, exactly the ceiling"),
            json!(legal_checks(MAX_CONFIGURATION_CHECKS_PER_REQUEST)),
        ),
        (
            "two checks".to_string(),
            json!(legal_checks(2)),
        ),
        ("one check".to_string(), json!(legal_checks(1))),
        ("no checks named at all".to_string(), Value::Null),
    ];

    // One settled application per row: a started run is IN PROGRESS until the clock brings
    // it due, and a check already running is refused for that — a conflict about the store
    // rather than about the list, which is not what these rows are about.
    let served_ids: Vec<String> = (0..bodies.len())
        .map(|index| format!("within-bound-{index}"))
        .collect();
    for application_id in &served_ids {
        register_and_settle(&emulator, application_id).await;
    }

    for ((label, checks), served_id) in bodies.into_iter().zip(&served_ids) {
        let mut body = json!({"ApplicationId": ABSENT_APPLICATION});
        if !checks.is_null() {
            body["ConfigurationCheckIds"] = checks.clone();
        }
        let absent = emulator.send("/start-configuration-checks", body).await;
        assert_eq!(
            (absent.status, absent.code()),
            (404, RESOURCE_NOT_FOUND_EXCEPTION),
            "case {label:?}: expected 404 {RESOURCE_NOT_FOUND_EXCEPTION} for an application \
             that does not exist, got {absent:?}"
        );
        let expected = application_not_found_refusal();
        assert_eq!(
            message(&absent),
            expected,
            "case {label:?}: expected {expected:?}, got {:?}",
            message(&absent)
        );

        let mut served_body = json!({"ApplicationId": served_id});
        if !checks.is_null() {
            served_body["ConfigurationCheckIds"] = checks;
        }
        let served = emulator
            .send("/start-configuration-checks", served_body)
            .await;
        assert_eq!(
            served.status, 200,
            "case {label:?}: expected a list within the ceiling to be served, got {served:?}"
        );
        assert!(
            served
                .member("ConfigurationCheckOperations")
                .and_then(Value::as_array)
                .is_some_and(|started| !started.is_empty()),
            "case {label:?}: a served start reports the runs it filed, got {served:?}"
        );
    }
}

/// RULE, for the re-check the boundary walk refuses first: the catalogue
/// `ConfigurationCheckIds` entries are re-stated against is also answered before the
/// application is resolved, so a request carrying an undefined check id is refused for that
/// id and not for an application id that names nothing.
///
/// Driven through the handler, because an enum member is walked by the boundary validator
/// the model generates and a request over the wire can never reach the handler's own
/// re-check (`tests/all/persisted_enum_handler_recheck.rs` says the same).
#[tokio::test]
async fn an_off_catalogue_check_is_refused_before_the_application_is_resolved() {
    // Nothing is registered at all, so every resolution of an `ApplicationId` here fails.
    let emulator = Emulator::new();
    let operation = StartConfigurationChecks::new(emulator.engine());
    let ctx = emulator.context();
    let legal = CONFIGURATION_CHECK_TYPE_VALUES[0].to_string();

    // The arrangements of a bad entry among good ones: alone, after a legal one, and
    // between two legal ones — plus a list that is BOTH over the ceiling and off the
    // catalogue, where the ceiling is the first thing stated.
    let rows: Vec<(&str, Vec<String>, String)> = vec![
        (
            "one undefined check, the only entry",
            vec!["SAP_CHECK_NOT_A_REAL_ID".to_string()],
            expected_refusal(
                "ConfigurationCheckIds",
                CONFIGURATION_CHECK_TYPE_VALUES,
                "SAP_CHECK_NOT_A_REAL_ID",
            ),
        ),
        (
            "an undefined check after a legal one",
            vec![legal.clone(), "NOT_A_CHECK".to_string()],
            expected_refusal(
                "ConfigurationCheckIds",
                CONFIGURATION_CHECK_TYPE_VALUES,
                "NOT_A_CHECK",
            ),
        ),
        (
            "an undefined check between two legal ones",
            vec![legal.clone(), "nope".to_string(), legal.clone()],
            expected_refusal("ConfigurationCheckIds", CONFIGURATION_CHECK_TYPE_VALUES, "nope"),
        ),
        (
            "over the ceiling AND off the catalogue",
            {
                let mut checks = legal_checks(MAX_CONFIGURATION_CHECKS_PER_REQUEST + 1);
                checks.push("NOT_A_CHECK".to_string());
                checks
            },
            over_long_list_refusal(MAX_CONFIGURATION_CHECKS_PER_REQUEST + 2),
        ),
    ];

    for (case, checks, expected) in rows {
        let answered = operation
            .handle(
                StartConfigurationChecksInput {
                    application_id: ABSENT_APPLICATION.to_string(),
                    configuration_check_ids: Some(checks),
                },
                &ctx,
            )
            .await;
        let error = match answered {
            Err(error) => error,
            Ok(output) => panic!(
                "case {case:?}: expected the request to be refused for what it carries, got \
                 {output:?}"
            ),
        };
        assert_eq!(
            (error.http_status(), error.shape_name()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {error:?}"
        );
        let stated = match &error {
            Scaffolded::Modeled(StartConfigurationChecksErrorModeled::ValidationException(
                refusal,
            )) => refusal.message.clone().unwrap_or_default(),
            other => panic!("case {case:?}: expected a ValidationException, got {other:?}"),
        };
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// What tells a row's two refusals apart once BOTH have been observed, which is decided
/// by the errors the operation's own model declares rather than by the kind of resource
/// the request names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Observable {
    /// The operation declares `ResourceNotFoundException`, so its resource refusal arrives
    /// on a status of its own and the ordering shows in the status line.
    AsAStatus,
    /// The operation declares no 404, so its resource refusal is the same 400
    /// `ValidationException` the request-shape refusal carries and only the sentence
    /// stated tells the two apart.
    AsTheSentence,
}

/// One operation of the census: the request-shape refusal it owns, and the refusal it
/// answers for the resource the SAME request names once nothing is wrong with what the
/// request carries.
struct Row {
    /// How an assertion names the case.
    label: &'static str,
    /// The restJson1 path the model binds the operation to.
    path: &'static str,
    /// A body that breaks the constraint the handler re-states, naming a resource that
    /// resolves to nothing.
    broken: Value,
    /// The sentence the request-shape refusal states.
    request_refusal: String,
    /// The same request with nothing wrong in what it carries, so what answers it is the
    /// operation's own resource refusal.
    well_shaped: Value,
    /// The status, error shape and sentence that resource refusal arrives on.
    resource_refusal: (u16, &'static str, String),
    /// Which of the two the ordering is observable by for this operation.
    observable: Observable,
}

/// RULE, across the operations it holds for: every handler of this crate that re-states a
/// constraint on what the request CARRIES answers that refusal before the resource the
/// request names is resolved, and the refusal it would otherwise have answered is the one
/// its OWN model declares for that resource — the 404 `ResourceNotFoundException` only
/// where the operation declares one, and otherwise the 400 `ValidationException` it does
/// declare.
///
/// Each row therefore drives one operation TWICE against the same unresolvable resource —
/// once with the request broken, once well-shaped — and says which of the two the ordering
/// is observable by, so neither half of the census rests on a claim: for the three rows
/// whose model declares the 404 (`StartConfigurationChecks`,
/// `ListConfigurationCheckOperations` and `UpdateApplicationSettings`) the order shows in
/// the status line, and for the two whose model declares none (`ListOperations` and
/// `ListOperationEvents`) it shows in the sentence alone.
#[tokio::test]
async fn every_request_shape_refusal_precedes_the_resource_refusal() {
    // Nothing is registered and no record was ever filed, so every resource a row names
    // resolves to nothing.
    let emulator = Emulator::new();
    let bad_filter = json!([{"Name": UNKNOWN_FILTER_NAME, "Operator": EQUALS, "Value": "x"}]);

    let rows: Vec<Row> = vec![
        Row {
            label: "StartConfigurationChecks over its check-list ceiling",
            path: "/start-configuration-checks",
            broken: start_checks_body(ABSENT_APPLICATION, MAX_CONFIGURATION_CHECKS_PER_REQUEST + 1),
            request_refusal: over_long_list_refusal(MAX_CONFIGURATION_CHECKS_PER_REQUEST + 1),
            well_shaped: start_checks_body(ABSENT_APPLICATION, 1),
            resource_refusal: (
                404,
                RESOURCE_NOT_FOUND_EXCEPTION,
                application_not_found_refusal(),
            ),
            observable: Observable::AsAStatus,
        },
        Row {
            label: "ListOperations with a filter name it does not report",
            path: "/list-operations",
            broken: json!({"ApplicationId": ABSENT_APPLICATION, "Filters": bad_filter}),
            request_refusal: unknown_filter_name_refusal(OPERATION_FILTER_NAMES),
            well_shaped: json!({"ApplicationId": ABSENT_APPLICATION}),
            resource_refusal: (
                400,
                VALIDATION_EXCEPTION,
                application_does_not_exist_refusal(),
            ),
            observable: Observable::AsTheSentence,
        },
        Row {
            label: "ListConfigurationCheckOperations with a filter name it does not report",
            path: "/list-configuration-check-operations",
            broken: json!({
                "ApplicationId": ABSENT_APPLICATION,
                "ListMode": ALL_OPERATIONS,
                "Filters": bad_filter,
            }),
            request_refusal: unknown_filter_name_refusal(CONFIGURATION_CHECK_FILTER_NAMES),
            well_shaped: json!({
                "ApplicationId": ABSENT_APPLICATION,
                "ListMode": ALL_OPERATIONS,
            }),
            resource_refusal: (
                404,
                RESOURCE_NOT_FOUND_EXCEPTION,
                application_not_found_refusal(),
            ),
            observable: Observable::AsAStatus,
        },
        Row {
            label: "ListOperationEvents with a filter name it does not report",
            path: "/list-operation-events",
            broken: json!({"OperationId": UNISSUED_OPERATION_ID, "Filters": bad_filter}),
            request_refusal: unknown_filter_name_refusal(OPERATION_EVENT_FILTER_NAMES),
            well_shaped: json!({"OperationId": UNISSUED_OPERATION_ID}),
            resource_refusal: (400, VALIDATION_EXCEPTION, operation_not_found_refusal()),
            observable: Observable::AsTheSentence,
        },
        Row {
            label: "UpdateApplicationSettings naming no setting to change",
            path: "/update-application-settings",
            broken: json!({"ApplicationId": ABSENT_APPLICATION}),
            request_refusal: MISSING_SETTINGS_MESSAGE.to_string(),
            // One setting to change, so the call reaches the application it names: the
            // credential is inside both catalogues the update re-states, so nothing it
            // carries is refused either.
            well_shaped: json!({
                "ApplicationId": ABSENT_APPLICATION,
                "CredentialsToAddOrUpdate": a_credential(),
            }),
            resource_refusal: (
                404,
                RESOURCE_NOT_FOUND_EXCEPTION,
                application_not_found_refusal(),
            ),
            observable: Observable::AsAStatus,
        },
    ];

    for row in rows {
        let refused = emulator.send(row.path, row.broken).await;
        assert_refused_for_the_request(row.label, &refused, &row.request_refusal);

        // The same operation against the same resource, with nothing wrong in what the
        // request carries: this is the refusal the ordering put second.
        let resolved = emulator.send(row.path, row.well_shaped).await;
        let (status, code, sentence) = row.resource_refusal;
        assert_eq!(
            (resolved.status, resolved.code()),
            (status, code),
            "case {:?}: expected the resource refusal to be {status} {code}, got {resolved:?}",
            row.label
        );
        let stated = message(&resolved);
        assert_eq!(
            stated, sentence,
            "case {:?}: expected {sentence:?}, got {stated:?}",
            row.label
        );

        // And what the census is about: whether the two refusals of this operation differ
        // in their status line or only in the sentence they state.
        match row.observable {
            Observable::AsAStatus => assert_ne!(
                resolved.status, refused.status,
                "case {:?}: expected the resource refusal on a status of its own, got \
                 {} for both",
                row.label, refused.status
            ),
            Observable::AsTheSentence => {
                assert_eq!(
                    (resolved.status, resolved.code()),
                    (refused.status, refused.code()),
                    "case {:?}: expected both refusals on one status and shape, got \
                     {resolved:?} and {refused:?}",
                    row.label
                );
                let carried = message(&refused);
                assert_ne!(
                    stated, carried,
                    "case {:?}: expected the two refusals to state different sentences, got \
                     {stated:?} for both",
                    row.label
                );
            }
        }
    }
}
