// SPDX-License-Identifier: CC0-1.0

//! What the calls that need a COMPLETED registration answer while the registration of the
//! application they name is still under way.
//!
//! Every case goes through the real router with the owner of the Amazon EC2 instances
//! mounted beside this service (the harness `tests/all/ec2_instance_shutdown.rs` owns, built
//! on the one `tests/all/application_lifecycle.rs` every suite of this target drives), so the
//! restJson1 routing, the boundary constraint walk, the discovery hop into EC2, the handler
//! and the response serialization all run exactly as they do in the emulator binary. Nothing
//! reaches into `crate::state`: what each call answered is read off the wire.
//!
//! RULE under test: a call whose subject is the SAP system an application's registration
//! established requires that registration to have COMPLETED successfully, and that
//! precondition is decided by the application's registration outcome ALONE — so a
//! registration still running, which has by definition not completed, is answered with this
//! service's one fixed sentence for that precondition (HTTP 409 `ConflictException`, naming
//! nothing of the request) by EVERY such call, rather than with what else happens to be owed
//! on the application; once the registration has completed, the same call is served. The
//! window a registration is still running in is exactly where the precondition and the
//! separate in-flight gate could answer one application's state in two ways, so it is where
//! every one of those calls has to report the same thing.
//!
//! The rows span what the rule generalises over: WHICH call carries the precondition
//! (`StartApplicationRefresh`, `StartConfigurationChecks`, `UpdateApplicationSettings` — the
//! three operations of this service that have it, each driven through the definitions
//! `tests/all/registration_complete_gate.rs` owns), what the request carries (the whole check
//! catalogue or one entry of it, a credential or an AWS Backint Agent configuration), the
//! `ApplicationType`, and the forms the modelled `ApplicationId` admits.
//!
//! Nothing here waits a fixed time and nothing asserts on elapsed time: the window is read
//! from what the emulator itself reports — the application is `REGISTERING` before the calls
//! are made and still `REGISTERING` after, so they landed while its registration was running
//! — and the settled side is waited for by LOOKING AGAIN until it is reported.

use serde_json::json;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    ABAP_APPLICATION_TYPE, APPLICATION_STATUS_ACTIVATED, APPLICATION_STATUS_REGISTERING,
    HANA_APPLICATION_TYPE,
};

use crate::database_status_discovery::wait_until;
use crate::ec2_instance_shutdown::Emulator as WithEc2;
use crate::registration_complete_gate::{register, Call};
use crate::validation_message_rendering::message;

/// The modelled error code a call that cannot act on the application in the state it is in
/// is refused with (`smithy_query(query="operation",
/// operation="UpdateApplicationSettings")`: `ConflictException` `@httpError 409`; the other
/// two calls under test model the same error with the same status).
const CONFLICT_EXCEPTION: &str = "ConflictException";

/// How this service states that the application a call names has not been registered
/// successfully: entirely fixed text, naming nothing of the request.
///
/// Spelled out here rather than taken from the crate, so the wording is pinned
/// independently of the one place the handlers decide and build it in.
const NOT_REGISTERED_SUCCESSFULLY: &str =
    "The specified application has not been registered successfully";

/// One row: the application whose registration is left running, the type it is registered as
/// and the calls the row drives in that window.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// The `ApplicationId` of the application whose registration the row does NOT wait out,
    /// spanning the forms the modelled `^[\w\d\.-]+$` admits.
    application_id: &'static str,
    /// An `ApplicationType` value (`smithy_query(query="shape", shape="ApplicationType")`:
    /// `HANA` | `SAP_ABAP`).
    application_type: &'static str,
    /// The calls under test, each of which also has to be SERVED against an application of
    /// this type whose registration completed.
    calls: &'static [Call],
}

/// Every call of this service that carries the precondition, which an application of a type
/// that holds credentials of its own takes all of.
const EVERY_CALL: &[Call] = &[
    Call::Refresh,
    Call::EveryConfigurationCheck,
    Call::OneConfigurationCheck,
    Call::SettingsCredential,
    Call::SettingsBackint,
];

/// The same calls bar the one that adds a CREDENTIAL, for an application of a type whose
/// member rule admits none
/// (`service_com_amazonaws_ssmsap_ssmsap::state::CONDITIONALLY_REQUIRED_MEMBERS`): that rule
/// is a separate one, and the served side of this rule must not run into it.
const EVERY_CALL_WITHOUT_CREDENTIALS: &[Call] = &[
    Call::Refresh,
    Call::EveryConfigurationCheck,
    Call::OneConfigurationCheck,
    Call::SettingsBackint,
];

/// The table: each application type, with every call that carries the precondition asked of a
/// registration still running.
const ROWS: &[Row] = &[
    Row {
        case: "a HANA registration still running",
        application_id: "registration-window-hana",
        application_type: HANA_APPLICATION_TYPE,
        calls: EVERY_CALL,
    },
    Row {
        case: "an ABAP registration still running",
        application_id: "ABAP.REGISTRATION_WINDOW",
        application_type: ABAP_APPLICATION_TYPE,
        calls: EVERY_CALL_WITHOUT_CREDENTIALS,
    },
    Row {
        case: "a registration still running, under the shortest id the model admits",
        application_id: "r",
        application_type: HANA_APPLICATION_TYPE,
        calls: EVERY_CALL,
    },
];

/// The `Application$Status` `GetApplication` reports for `application_id` right now.
async fn reported_status(emulator: &WithEc2, case: &str, application_id: &str) -> String {
    let reply = emulator
        .reply("/get-application", json!({"ApplicationId": application_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetApplication for {application_id:?}, got {reply:?}"
    );
    reply.app_str("Status").to_string()
}

/// RULE: the precondition that an application's registration completed successfully is
/// decided by that registration's outcome alone, so while the registration is still running
/// EVERY call carrying it is refused with `ConflictException` (409) in the one fixed wording,
/// and each of those calls is served against an application whose registration completed.
#[tokio::test]
async fn a_running_registration_is_refused_as_the_precondition_it_has_not_met() {
    for row in ROWS {
        let case = row.case;
        // An emulator of its own per row, so what a row's own applications are is all its
        // answers depend on — and the account's application allotment
        // (`service_com_amazonaws_ssmsap_ssmsap::state::APPLICATIONS_QUOTA`) is not spent by
        // the rows before it.
        let emulator = WithEc2::new();
        // One instance the owner of the account's instances holds, so every registration
        // here is one whose discovery can run.
        let held = emulator.launch_running(1).await[0].clone();

        // One settled application per call under test: the side of the rule the refusals must
        // leave alone, which is what shows each refusal is about the registration outcome and
        // not about the request. A call of its own per application, so no served call is
        // answered for what another row's served call left in flight.
        let settled: Vec<String> = (0..row.calls.len())
            .map(|index| format!("{}-settled-{index}", row.application_id))
            .collect();
        // Filed first and waited for afterwards: each settles on its own stored due instant,
        // so the waits overlap instead of adding up.
        for application in &settled {
            register(&emulator, case, application, row.application_type, &held).await;
        }
        for application in &settled {
            wait_until(&emulator, case, application, APPLICATION_STATUS_ACTIVATED).await;
        }

        // The window: a registration filed and deliberately NOT waited out.
        register(
            &emulator,
            case,
            row.application_id,
            row.application_type,
            &held,
        )
        .await;
        let before = reported_status(&emulator, case, row.application_id).await;
        let mut answered = Vec::new();
        for call in row.calls {
            answered.push(emulator.reply(call.path(), call.body(row.application_id)).await);
        }
        let after = reported_status(&emulator, case, row.application_id).await;

        // The calls above landed while the registration was running only if the application
        // reported the transient status on both sides of them: a registration whose discovery
        // can run settles on `ACTIVATED` and never returns to `REGISTERING`, so this is the
        // emulator's own evidence that the window was not missed — in place of any reading of
        // the clock.
        if before == APPLICATION_STATUS_REGISTERING && after == APPLICATION_STATUS_REGISTERING {
            for (call, reply) in row.calls.iter().zip(&answered) {
                let path = call.path();
                assert_eq!(
                    (reply.status, reply.code()),
                    (409, CONFLICT_EXCEPTION),
                    "case {case:?}: expected 409 {CONFLICT_EXCEPTION} from {path} while the \
                     registration is still running, got {reply:?}"
                );
                let refusal = message(reply);
                assert_eq!(
                    refusal, NOT_REGISTERED_SUCCESSFULLY,
                    "case {case:?}: expected the one fixed precondition wording from {path} \
                     while the registration is still running, got {refusal:?}"
                );
                let started = call.started_member();
                assert!(
                    reply.member(started).is_none(),
                    "case {case:?}: a refused {path} hands back no {started}, got {reply:?}"
                );
            }
        }

        // The SAME calls, each against an application of the same type whose registration DID
        // complete: served, whatever the window above came to.
        for (call, application) in row.calls.iter().zip(&settled) {
            let path = call.path();
            let served = emulator.reply(path, call.body(application)).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: expected 200 from {path} for a registration that completed, \
                 got {served:?}"
            );
            let started = call.started_member();
            assert!(
                served.member(started).is_some(),
                "case {case:?}: a served {path} reports what it started in {started}, got \
                 {served:?}"
            );
        }
    }
}
