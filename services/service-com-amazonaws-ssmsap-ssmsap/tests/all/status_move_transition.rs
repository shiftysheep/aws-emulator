// SPDX-License-Identifier: CC0-1.0

//! The step a control call takes when it moves an application's own `ApplicationStatus`
//! without re-running its discovery — driven over the wire through BOTH calls that take it.
//!
//! RULE under test: such a call puts the application in the transient `ApplicationStatus`
//! of the move now and owes it the settled one one `TRANSITION_SPAN` later, and because it
//! re-runs no discovery it carries the discovery result the application is GOING to report
//! and the sentence that result explains itself with forward unchanged — including the
//! result a change it supersedes already owed, whose delivery it takes over. One rule, so
//! one place takes the step: `StartApplication` and `StopApplication` both file their move
//! through `StoredApplication::transition`, the counterpart of `StoredDbms::transition` for
//! the application itself.
//!
//! The rows span what the rule generalises over: which call takes the step
//! (`StartApplication`, `StopApplication`, and a stop naming the connected entity to stop,
//! so the switches of the same call are crossed with the rule), which transient/settled pair
//! the move owes, and whether the call supersedes a change that already owed a discovery
//! result and a sentence explaining it (a stop overtaking a registration whose discovery the
//! owner of the instance cannot let this service carry out) or carries the result the
//! application already reports.
//!
//! Every case goes through the real router with the owner of the application's Amazon EC2
//! instances mounted beside this service (the harness `tests/all/ec2_instance_shutdown.rs`
//! owns), so the restJson1 routing, the boundary constraint validation, the discovery hop
//! into EC2, the handler and the response serialization all run exactly as they do in the
//! emulator binary. Nothing reaches into `crate::state`: what a call left the application
//! reporting is only believed when `GetApplication` reports it back.
//!
//! Nothing here waits a fixed time: every outcome is a stored due instant nothing sleeps
//! for, so a case LOOKS AGAIN until the application reports it or [`SETTLE_DEADLINE`]
//! passes, and no assertion is made about elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::CONNECTED_ENTITY_TYPE_VALUES;
use service_com_amazonaws_ssmsap_ssmsap::state::{
    APPLICATION_STATUS_ACTIVATED, APPLICATION_STATUS_STARTING, APPLICATION_STATUS_STOPPED,
    APPLICATION_STATUS_STOPPING, DISCOVERY_STATUS_REGISTRATION_FAILED, DISCOVERY_STATUS_SUCCESS,
};

use crate::ec2_instance_shutdown::{
    register_activated, registration, Emulator as WithEc2, POLL_INTERVAL, UNHELD_INSTANCE,
};

/// How long a case is given for a change the clock owes an application.
///
/// Generous on purpose: the change is a stored due instant and nothing sleeps for one, so a
/// case looks again until it is reported. All this bound is for is that a change which never
/// comes fails instead of hanging; nothing asserts on elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// What `GetApplication` reports of the status an application is in and the discovery result
/// it explains.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    /// `Application$Status`.
    status: String,
    /// `Application$DiscoveryStatus`.
    discovery_status: String,
    /// `Application$StatusMessage`, with an absent member read as the `None` it is.
    status_message: Option<String>,
}

/// What `GetApplication` reports for `id`.
async fn reported(emulator: &WithEc2, case: &str, id: &str) -> Reported {
    let reply = emulator
        .ssm_sap("/get-application", json!({"ApplicationId": id}))
        .await;
    let member = |name: &str| {
        reply
            .get("Application")
            .and_then(|application| application.get(name))
            .filter(|value| !value.is_null())
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    Reported {
        status: member("Status").unwrap_or_else(|| {
            panic!("case {case:?}: expected an Application Status, got {reply}")
        }),
        discovery_status: member("DiscoveryStatus").unwrap_or_else(|| {
            panic!("case {case:?}: expected an Application DiscoveryStatus, got {reply}")
        }),
        status_message: member("StatusMessage"),
    }
}

/// Look again until `id` reports `status` — the settled half of the move, which is a stored
/// due instant nothing sleeps for — and answer what it reported then.
async fn reported_when(emulator: &WithEc2, case: &str, id: &str, status: &str) -> Reported {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let reported = reported(emulator, case, id).await;
        if reported.status == status {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {id} to reach {status}, it reports {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A control call that moves an application's own `ApplicationStatus` without re-running its
/// discovery — one variant per handler that used to spell the step out for itself.
#[derive(Debug, Clone, Copy)]
enum Control {
    /// `StartApplication`.
    Start,
    /// `StopApplication`, carrying neither switch.
    Stop,
    /// `StopApplication` naming the connected entity to stop with the application, so the
    /// same call is made with its switch set.
    StopWithConnectedEntity,
}

impl Control {
    /// The path the call is made at, as the model binds it.
    fn path(self) -> &'static str {
        match self {
            Self::Start => "/start-application",
            Self::Stop | Self::StopWithConnectedEntity => "/stop-application",
        }
    }

    /// The request body: the application it names, plus the switch this variant carries.
    fn body(self, id: &str) -> Value {
        let mut body = json!({"ApplicationId": id});
        if matches!(self, Self::StopWithConnectedEntity) {
            // Read off the crate's own catalogue of the model's `ConnectedEntityType`
            // (`smithy_query(query="shape", shape="ConnectedEntityType")`) rather than
            // spelled a second time here.
            body["StopConnectedEntity"] = json!(CONNECTED_ENTITY_TYPE_VALUES[0]);
        }
        body
    }
}

/// What the application is when the control call is made.
#[derive(Debug, Clone, Copy)]
enum Setup {
    /// A registration the service carried out: the application is `ACTIVATED` and the clock
    /// owes it nothing.
    Discovered,
    /// A registration still under way whose discovery the owner of the named instance cannot
    /// let this service carry out, so the change it owes carries a discovery result and the
    /// sentence explaining it — and the control call supersedes that change.
    OvertakenRegistration,
}

/// One control call, what it is made against, and the step it takes.
#[derive(Debug)]
struct Row {
    case: &'static str,
    /// The `ApplicationId` the row registers, spanning the forms the modelled `^[\w\d\.-]+$`
    /// admits.
    id: &'static str,
    setup: Setup,
    control: Control,
    /// The `ApplicationStatus` the application is in while the move's work runs.
    transient: &'static str,
    /// The `ApplicationStatus` the clock owes it one span later.
    settled: &'static str,
    /// The `ApplicationDiscoveryStatus` it reports once that status is its own: the result
    /// the move carried forward.
    discovery_after: &'static str,
    /// Whether that result has a sentence explaining it.
    explained_after: bool,
}

/// The rows: each call that takes the step, crossed with what it carries.
const ROWS: &[Row] = &[
    Row {
        case: "a start of a discovered application",
        id: "move-start",
        setup: Setup::Discovered,
        control: Control::Start,
        transient: APPLICATION_STATUS_STARTING,
        settled: APPLICATION_STATUS_ACTIVATED,
        discovery_after: DISCOVERY_STATUS_SUCCESS,
        explained_after: false,
    },
    Row {
        case: "a stop of a discovered application",
        id: "move.stop",
        setup: Setup::Discovered,
        control: Control::Stop,
        transient: APPLICATION_STATUS_STOPPING,
        settled: APPLICATION_STATUS_STOPPED,
        discovery_after: DISCOVERY_STATUS_SUCCESS,
        explained_after: false,
    },
    Row {
        case: "a stop of the connected entity too, of a discovered application",
        id: "MOVE_STOP_DBMS",
        setup: Setup::Discovered,
        control: Control::StopWithConnectedEntity,
        transient: APPLICATION_STATUS_STOPPING,
        settled: APPLICATION_STATUS_STOPPED,
        discovery_after: DISCOVERY_STATUS_SUCCESS,
        explained_after: false,
    },
    Row {
        case: "a stop overtaking a registration whose discovery cannot be carried out",
        id: "m",
        setup: Setup::OvertakenRegistration,
        control: Control::Stop,
        transient: APPLICATION_STATUS_STOPPING,
        settled: APPLICATION_STATUS_STOPPED,
        discovery_after: DISCOVERY_STATUS_REGISTRATION_FAILED,
        explained_after: true,
    },
];

/// RULE: every control call that moves an application's own status without re-discovering it
/// takes the same step — the transient status now, the settled one one span later, and the
/// discovery result the application is going to report with the sentence explaining it
/// carried forward.
#[tokio::test]
async fn every_status_move_takes_the_transient_then_settled_step() {
    for row in ROWS {
        let case = row.case;
        let emulator = WithEc2::new();

        // The instance the application's SAP system runs on: one the owner holds and reports
        // running where the registration has to be carried out, and one it resolves to no
        // instance where the row needs a registration whose discovery it refuses.
        let instance = match row.setup {
            Setup::Discovered => emulator.launch_running(1).await[0].clone(),
            Setup::OvertakenRegistration => UNHELD_INSTANCE.to_string(),
        };
        match row.setup {
            Setup::Discovered => register_activated(&emulator, row.id, &instance, &[]).await,
            Setup::OvertakenRegistration => {
                emulator
                    .ssm_sap("/register-application", registration(row.id, &instance, &[]))
                    .await;
            }
        }

        let before = reported(&emulator, case, row.id).await;

        let reply = emulator
            .ssm_sap(row.control.path(), row.control.body(row.id))
            .await;
        assert!(
            reply.get("OperationId").and_then(Value::as_str).is_some(),
            "case {case:?}: the call hands out the record of the work it filed, got {reply}"
        );

        // The transient half: the move is owed one span, which is never zero, so a caller
        // acting straight after the call still observes it. A host slow enough for the span
        // to have passed already reports the settled status instead, which is the same step
        // seen later — never a third status, and never a discovery result the move invented.
        let in_flight = reported(&emulator, case, row.id).await;
        assert!(
            in_flight.status == row.transient || in_flight.status == row.settled,
            "case {case:?}: expected {} or {}, got {in_flight:?}",
            row.transient,
            row.settled
        );
        if in_flight.status == row.transient {
            assert_eq!(
                (
                    in_flight.discovery_status.as_str(),
                    in_flight.status_message.as_deref()
                ),
                (
                    before.discovery_status.as_str(),
                    before.status_message.as_deref()
                ),
                "case {case:?}: a move still in flight reports the discovery the application \
                 already reported ({before:?}), got {in_flight:?}"
            );
        }

        // The settled half, and the pair the step carried into it.
        let after = reported_when(&emulator, case, row.id, row.settled).await;
        assert_eq!(
            after.discovery_status, row.discovery_after,
            "case {case:?}: expected the discovery result {} carried into {}, got {after:?}",
            row.discovery_after, row.settled
        );
        assert_eq!(
            after.status_message.is_some(),
            row.explained_after,
            "case {case:?}: expected an explanation = {}, got {after:?}",
            row.explained_after
        );
        if let Some(explanation) = &after.status_message {
            // The sentence is the one the work this call superseded computed, so it names the
            // instance that work could not be carried out on.
            assert!(
                explanation.contains(instance.as_str()),
                "case {case:?}: expected the carried explanation to name {instance}, got \
                 {explanation:?}"
            );
        }

        // A read changes nothing a later caller sees: the step left state, not something a
        // read computed.
        let again = reported(&emulator, case, row.id).await;
        assert_eq!(
            again, after,
            "case {case:?}: expected a second read to report the same application, got {again:?}"
        );
    }
}
