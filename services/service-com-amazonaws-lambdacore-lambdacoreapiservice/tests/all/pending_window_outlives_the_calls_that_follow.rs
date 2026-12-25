// SPDX-License-Identifier: CC0-1.0

//! What a client meets while the RECORD still owes the work a call of this control plane
//! started, and what the one window this clock holds open in the wall clock is for.
//!
//! RULE under test: the transient a starting call reports is a state the RECORD carries, so every
//! operation that reaches a record which still owes its work is answered from it — the reads
//! report the transient and both mutations are refused — and that holds for as many calls as a
//! client sends, because it follows the due instant the record carries and nothing else.
//! `CreateNetworkConnector` is asynchronous and "the network connector starts in `PENDING` state
//! while ENIs are provisioned in your VPC", a client being told to "use `GetNetworkConnector` to
//! poll the connector state until it reaches `ACTIVE`"; `UpdateNetworkConnector` states "the
//! connector must be in `ACTIVE` state to accept updates" and models `ResourceConflictException`
//! for it ("for example, attempting to update a connector that is not in `ACTIVE` state"), and
//! `DeleteNetworkConnector` models the same error and is documented for connectors in `ACTIVE`
//! or `FAILED` states. Each of those is answered to a REQUEST, from the record.
//!
//! EVERY one of those windows has a length in the wall clock, because a window of no length is
//! one no request can arrive inside: the work a create or an update starts falls due a span past
//! the call that started it (`state::PROVISIONING_COMPLETES_AFTER`), and a deletion in flight
//! keeps a window of its own because the model states a behaviour over that one too —
//! `DeleteNetworkConnector` is `idempotent: true` and documented "calling delete on a connector
//! that is already deleting or has been deleted succeeds without error", which is a repeat that
//! arrives while the record is still there (`state::DELETION_COMPLETES_AFTER`). Each is asserted
//! here off the instant the service armed rather than by racing it, and the convergence each
//! window reaches is looked for as a CONDITION
//! ([`crate::settled_state_is_owed_from_the_starting_call`] states the same with nothing
//! arranged at all).
//!
//! The rows span what the rule generalises over: WHICH requests a client sends next, in WHICH
//! order and HOW MANY of them (every read of the connector, both mutations, and a mutation taken
//! after several reads have already been served), WHICH identifier form each one addresses the
//! connector in, and WHICH transient the preceding call left on the record (the create's
//! provisioning, an accepted update in flight, and an accepted delete's cleanup).
//!
//! Nothing here sleeps or measures the wall clock: a case that has to find the work still in
//! flight holds the instant the record carries open (`lifecycle_convergence::reschedule`) instead
//! of racing a span, and every wait for a transition is the shared harness's poll for the
//! CONDITION.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::json;
use service_com_amazonaws_lambdacore_lambdacoreapiservice::state::{
    service_state, DELETION_COMPLETES_AFTER,
};

use crate::lifecycle_convergence::{reschedule, ALREADY_DUE, NOT_YET_DUE};
use crate::network_connector_lifecycle::{
    assert_conflict, assert_untouched, asked_configuration, at, create, delete,
    emulator_with_engine, forgotten, get, list, list_versions, listed_names, minimal_configuration,
    minimal_create, provisioned, text, update, update_settled, vpc_egress, Answer,
};
use smithy_server_runtime::MultiServiceRouter;

/// One request a client sends after the create, while the connector is still provisioning.
#[derive(Clone, Copy, Debug)]
enum Next {
    /// `GetNetworkConnector`, the read a client is told to poll.
    Read,
    /// `ListNetworkConnectors`, which reports the same record in its catalog — including under
    /// the `State` filter, so the state it reports is the record's.
    Catalog,
    /// `ListNetworkConnectorVersions`, which reports the version the create minted.
    Versions,
    /// `UpdateNetworkConnector`, refused while the connector is not `ACTIVE`.
    Update,
    /// `DeleteNetworkConnector`, refused outside the states it is documented for.
    Delete,
}

/// How a row's requests address the connector: `Identifier` is "the name, ARN, or ID of the
/// network connector", and the refusal is the resource's rather than the reference's.
#[derive(Clone, Copy, Debug)]
enum Form {
    Name,
    Id,
    Arn,
}

/// What a client sent as the identifier, in this row's form.
fn addressed(form: Form, name: &str, id: &str, arn: &str) -> String {
    match form {
        Form::Name => name.to_string(),
        Form::Id => id.to_string(),
        Form::Arn => arn.to_string(),
    }
}

/// Send `next` and assert the answer a connector whose provisioning is still owed must give it.
async fn send_and_assert_pending(
    router: &MultiServiceRouter,
    case: &str,
    next: Next,
    name: &str,
    id: &str,
    identifier: &str,
) {
    match next {
        Next::Read => {
            let answer = get(router, identifier).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: the read of a provisioning connector answers HTTP 200, got {} \
                 with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                text(&answer.body, "/State"),
                "PENDING",
                "case {case:?}: the read taken while the record still owes the provisioning \
                 reports it, got {:?}",
                at(&answer.body, "/State")
            );
        }
        Next::Catalog => {
            let pending = list(router, "?State=PENDING").await;
            assert!(
                listed_names(&pending).iter().any(|listed| listed == name),
                "case {case:?}: the catalog filtered on PENDING reports the provisioning \
                 connector, got {:?}",
                listed_names(&pending)
            );
            let active = list(router, "?State=ACTIVE").await;
            assert!(
                !listed_names(&active).iter().any(|listed| listed == name),
                "case {case:?}: the catalog filtered on ACTIVE reports no connector that is \
                 still provisioning, got {:?}",
                listed_names(&active)
            );
        }
        Next::Versions => {
            let answer = list_versions(router, identifier, "").await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: the version listing answers HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                at(&answer.body, "/NetworkConnectorVersions/0/State"),
                json!("PENDING"),
                "case {case:?}: the version the create minted is provisioning too, got {:?}",
                at(&answer.body, "/NetworkConnectorVersions/0/State")
            );
        }
        Next::Update => {
            let answer = update(
                router,
                identifier,
                json!({ "Configuration": asked_configuration() }),
            )
            .await;
            // The refusal names the connector by the Id the SERVICE assigned it, whichever form
            // the request addressed, and the state spelled as a word.
            assert_conflict(
                case,
                &answer,
                &format!(
                    "Network connector {id} is in state Pending and cannot be updated. Only \
                     ACTIVE connectors can be updated."
                ),
            );
        }
        Next::Delete => {
            let answer = delete(router, identifier).await;
            assert_conflict(
                case,
                &answer,
                "Network connector is in PENDING state and cannot be deleted",
            );
        }
    }
}

/// RULE: while the record still owes the provisioning the create started, every request the
/// client sends next is answered from it — the reads report `PENDING`, and both mutations are
/// refused the modelled `ResourceConflictException` without changing anything.
#[tokio::test]
async fn the_requests_a_client_sends_next_meet_the_provisioning_connector() {
    // (the row, the Name the create uses, how its requests address the connector, the requests)
    let rows: [(&str, &str, Form, &[Next]); 5] = [
        (
            "the update is the very next request",
            "next_update",
            Form::Id,
            &[Next::Update, Next::Delete],
        ),
        (
            "the delete is the very next request",
            "next_delete",
            Form::Name,
            &[Next::Delete, Next::Update],
        ),
        (
            "a read first, then both mutations",
            "read_then_mutations",
            Form::Arn,
            &[Next::Read, Next::Update, Next::Delete],
        ),
        (
            "every report of the connector, then both mutations",
            "reports_then_mutations",
            Form::Id,
            &[
                Next::Read,
                Next::Catalog,
                Next::Versions,
                Next::Read,
                Next::Update,
                Next::Delete,
            ],
        ),
        (
            "both mutations twice over",
            "mutations_twice",
            Form::Name,
            &[
                Next::Update,
                Next::Delete,
                Next::Update,
                Next::Delete,
                Next::Read,
            ],
        ),
    ];

    for (case, name, form, requests) in rows {
        let (router, engine) = emulator_with_engine();
        let created = create(&router, minimal_create(name)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: creating {name:?} must succeed, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            text(&created.body, "/State"),
            "PENDING",
            "case {case:?}: the create carries the transient state in its own answer, got {:?}",
            at(&created.body, "/State")
        );
        let id = text(&created.body, "/Id");
        let arn = text(&created.body, "/Arn");
        let identifier = addressed(form, name, &id, &arn);

        // The provisioning this row's requests have to meet, held owed on the record: what a
        // call is answered follows the due instant the record carries, never how long the host
        // took between two calls.
        reschedule(&engine, name, case, SystemTime::now() + NOT_YET_DUE);

        for next in requests {
            send_and_assert_pending(&router, case, *next, name, &id, &identifier).await;
            assert_untouched(&router, case, &identifier).await;
        }
    }
}

/// RULE, the other end of the same record: the provisioning is a transition and not a halt. Once
/// the instant the record carries has been reached, with no call bringing it forward, the
/// documented poll converges on `ACTIVE`, and from there the very update and the very delete that
/// were refused are served.
#[tokio::test]
async fn the_window_closes_on_its_own_and_then_both_mutations_are_served() {
    let (router, engine) = emulator_with_engine();
    let name = "window_closes";
    let created = create(&router, minimal_create(name)).await;
    assert_eq!(
        created.status, 202,
        "creating {name:?} must succeed, got {} with {:?}",
        created.status, created.body
    );
    reschedule(
        &engine,
        name,
        "refused while provisioning",
        SystemTime::now() + NOT_YET_DUE,
    );
    let refused = update(
        &router,
        name,
        json!({ "Configuration": asked_configuration() }),
    )
    .await;
    assert_conflict(
        "refused while provisioning",
        &refused,
        &format!(
            "Network connector {} is in state Pending and cannot be updated. Only ACTIVE \
             connectors can be updated.",
            text(&created.body, "/Id")
        ),
    );

    // The documented poll, from the instant the provisioning falls due: looking for the
    // CONDITION, so it holds whether the record has reached it at the first look or a later one.
    reschedule(
        &engine,
        name,
        "served once provisioned",
        SystemTime::now() - ALREADY_DUE,
    );
    provisioned(&router, name).await;
    let accepted = update(
        &router,
        name,
        json!({ "Configuration": asked_configuration() }),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "the connector that reached ACTIVE accepts the update it refused, got {} with {:?}",
        accepted.status, accepted.body
    );
    let settled = update_settled(&router, name).await;
    assert_eq!(
        at(
            &settled.body,
            "/Configuration/VpcEgressConfiguration/SubnetIds"
        ),
        json!(["subnet-0fedcba9876543210"]),
        "the accepted update is what the settled connector reports, got {:?}",
        at(
            &settled.body,
            "/Configuration/VpcEgressConfiguration/SubnetIds"
        )
    );
    let accepted_delete = delete(&router, name).await;
    assert_eq!(
        accepted_delete.status, 202,
        "the connector that reached ACTIVE accepts the delete it refused, got {} with {:?}",
        accepted_delete.status, accepted_delete.body
    );
}

/// Which transient window a row of the generalisation below is about: every one a call of this
/// control plane opens.
#[derive(Clone, Copy, Debug)]
enum Window {
    /// `CreateNetworkConnector`: the connector "starts in `PENDING` state while ENIs are
    /// provisioned in your VPC".
    Provisioning,
    /// `UpdateNetworkConnector`: `LastUpdateStatus` "transitions through `InProgress` to
    /// `Successful`".
    UpdateInFlight,
    /// `DeleteNetworkConnector`: "the connector transitions to `DELETING` state" while its
    /// resources are cleaned up.
    DeleteInFlight,
}

/// What a row watches: the member its window moves, and the value the record carries while the
/// work is in flight.
fn in_flight(window: Window) -> (&'static str, &'static str) {
    match window {
        Window::Provisioning => ("/State", "PENDING"),
        Window::UpdateInFlight => ("/LastUpdateStatus", "InProgress"),
        Window::DeleteInFlight => ("/State", "DELETING"),
    }
}

/// Bring the connector `name` to the point the row's starting call is made from, and make that
/// call, answering what it reported.
async fn start_the_work(router: &MultiServiceRouter, window: Window, name: &str) -> Answer {
    if let Window::Provisioning = window {
        return create(router, minimal_create(name)).await;
    }
    create(router, minimal_create(name)).await;
    // Both calls below are stated over an ACTIVE connector, which the clock owes the new one:
    // the harness polls for that condition.
    provisioned(router, name).await;
    match window {
        Window::UpdateInFlight => {
            update(
                router,
                name,
                json!({ "Configuration": asked_configuration() }),
            )
            .await
        }
        _ => delete(router, name).await,
    }
}

/// RULE applied to EVERY transient a call of this control plane leaves on the record, not only
/// the create's: the requests a client sends next are answered from the record for as long as it
/// carries the work in flight, however many of them there are.
#[tokio::test]
async fn every_window_a_call_opens_is_open_to_the_requests_that_follow() {
    let windows = [
        Window::Provisioning,
        Window::UpdateInFlight,
        Window::DeleteInFlight,
    ];

    for window in windows {
        let (router, engine) = emulator_with_engine();
        let name = "every_window";
        let started = start_the_work(&router, window, name).await;
        let (pointer, transient) = in_flight(window);
        let window = format!("{window:?}");
        assert_eq!(
            started.status, 202,
            "case {window:?}: the call that starts the work must be accepted, got {} with {:?}",
            started.status, started.body
        );
        assert_eq!(
            text(&started.body, pointer),
            transient,
            "case {window:?}: the starting call carries the transient at {pointer} in its own \
             answer, got {:?}",
            at(&started.body, pointer)
        );

        // The work this row's looks have to find in flight, held owed on the record.
        reschedule(&engine, name, &window, SystemTime::now() + NOT_YET_DUE);

        // Three requests a client would send next, the catalog among them: each is answered from
        // the record, which still carries the work in flight.
        for look in 1..=3 {
            let listed = list(&router, "").await;
            assert_eq!(
                listed.status, 200,
                "case {window:?}: look {look}: the catalog must answer HTTP 200, got {} with {:?}",
                listed.status, listed.body
            );
            let read = get(&router, name).await;
            assert_eq!(
                read.status, 200,
                "case {window:?}: look {look}: the record is still there while the work is in \
                 flight, got {} with {:?}",
                read.status, read.body
            );
            assert_eq!(
                text(&read.body, pointer),
                transient,
                "case {window:?}: look {look}: the request a client sends next is answered from \
                 the work in flight at {pointer}, got {:?}",
                at(&read.body, pointer)
            );
        }
    }
}

/// The instant the removal the delete of `name` started falls due, as the STORE records it.
fn removal_due(engine: &Arc<engine::InMemoryEngine>, name: &str) -> SystemTime {
    let store = service_state(&**engine).expect("the shared engine holds this service's store");
    let store = store.lock();
    let connector = store
        .connectors
        .get(name)
        .unwrap_or_else(|| panic!("the service stored a connector named {name:?}"));
    connector
        .pending
        .as_ref()
        .unwrap_or_else(|| panic!("the delete of {name:?} must leave the clock a removal to owe"))
        .due
}

/// RULE for the ONE window this clock holds open in the wall clock: a deletion in flight.
/// `DeleteNetworkConnector` is `idempotent: true` and documented "calling delete on a connector
/// that is already deleting or has been deleted succeeds without error", so the repeat that
/// succeeds is the one arriving while the record is still there — which makes the window one the
/// calls a client sends next outlive, rather than one the first of them closes.
///
/// How long it is is read off the instant the SERVICE armed, so nothing here races it: the
/// removal falls due no sooner than the span this service publishes for a deletion past the call
/// that started it. The calls taken inside it are then taken with that instant held open, and the
/// convergence the deletion reaches — "after deletion completes, subsequent calls to
/// GetNetworkConnector return `ResourceNotFoundException`" — is the harness's poll for the
/// condition.
#[tokio::test]
async fn the_deletion_window_outlives_the_calls_a_client_sends_next() {
    let (router, engine) = emulator_with_engine();
    let name = "deletion_window";
    let created = create(&router, minimal_create(name)).await;
    assert_eq!(
        created.status, 202,
        "creating {name:?} must succeed, got {} with {:?}",
        created.status, created.body
    );
    let id = text(&created.body, "/Id");
    // "You can delete connectors in ACTIVE or FAILED states": the delete below is stated over an
    // ACTIVE connector, which the clock owes this new one — the harness polls for that condition.
    provisioned(&router, name).await;

    let started = SystemTime::now();
    let accepted = delete(&router, name).await;
    assert_eq!(
        accepted.status, 202,
        "the delete of the connector must be accepted, got {} with {:?}",
        accepted.status, accepted.body
    );
    assert_eq!(
        text(&accepted.body, "/State"),
        "DELETING",
        "the delete carries the transient state in its own answer, got {:?}",
        at(&accepted.body, "/State")
    );

    // The window has a length, read off what the service armed: the removal is owed no sooner
    // than the published span past the call that started it, so the calls below arrive inside it.
    let due = removal_due(&engine, name);
    assert!(
        due >= started + DELETION_COMPLETES_AFTER,
        "the removal must fall due no sooner than {DELETION_COMPLETES_AFTER:?} past the delete \
         that started it ({started:?}), but it is owed at {due:?}"
    );

    // Held open for exactly the calls a client sends next, so what they are answered follows the
    // record rather than how fast the host runs.
    reschedule(&engine, name, "the deletion in flight", SystemTime::now() + NOT_YET_DUE);

    let repeated = delete(&router, name).await;
    assert_eq!(
        repeated.status, 202,
        "a delete of a connector that is already deleting succeeds without error, got {} with \
         {:?}",
        repeated.status, repeated.body
    );
    let read = get(&router, name).await;
    assert_eq!(
        text(&read.body, "/State"),
        "DELETING",
        "the read taken while the deletion is in flight reports it, got {:?}",
        at(&read.body, "/State")
    );
    let refused = update(
        &router,
        name,
        json!({ "Configuration": asked_configuration() }),
    )
    .await;
    assert_conflict(
        "the update of a connector being deleted",
        &refused,
        &format!(
            "Network connector {id} is in state Deleting and cannot be updated. Only ACTIVE \
             connectors can be updated."
        ),
    );

    // The deletion completes on its own: from the instant it falls due, the read the
    // documentation names answers `ResourceNotFoundException`.
    reschedule(
        &engine,
        name,
        "the deletion completed",
        SystemTime::now() - ALREADY_DUE,
    );
    forgotten(&router, name).await;
}

/// RULE for the configuration a refused update asked for: a connector created with one
/// configuration and refused an update to another keeps the first, whatever the asked-for
/// configuration looks like.
///
/// The rows differ in the shape of the configuration the refused update asks for — how many
/// subnets and security groups it names, and which of the optional members it carries — because
/// the refusal is the connector's state and never a property of the request's payload. The
/// member names and value sets come from `NetworkConnectorVpcEgressConfiguration` (SubnetIds
/// 1..16, SecurityGroupIds 0..16, NetworkProtocol one of `IPv4` / `DualStack`,
/// AssociatedComputeResourceTypes one of `MicroVm` / `WebFunction`).
#[tokio::test]
async fn a_refused_update_stores_nothing_whatever_it_asked_for() {
    let rows = [
        (
            "one subnet, nothing else",
            vpc_egress(&["subnet-0fedcba9876543210"], &[], None, None),
        ),
        (
            "two subnets and two security groups",
            vpc_egress(
                &["subnet-0fedcba9876543210", "subnet-00112233445566778"],
                &["sg-0123456789abcdef0", "sg-0fedcba9876543210"],
                None,
                None,
            ),
        ),
        (
            "the dual-stack protocol and the web-function compute type",
            vpc_egress(
                &["subnet-00112233445566778"],
                &["sg-0123456789abcdef0"],
                Some("DualStack"),
                Some("WebFunction"),
            ),
        ),
        (
            "the configuration the connector already holds",
            minimal_configuration(),
        ),
    ];

    for (case, configuration) in rows {
        let (router, engine) = emulator_with_engine();
        let name = "refused_payloads";
        let created = create(&router, minimal_create(name)).await;
        let id = text(&created.body, "/Id");
        reschedule(&engine, name, case, SystemTime::now() + NOT_YET_DUE);
        let refused = update(&router, name, json!({ "Configuration": configuration })).await;
        assert_conflict(
            case,
            &refused,
            &format!(
                "Network connector {id} is in state Pending and cannot be updated. Only ACTIVE \
                 connectors can be updated."
            ),
        );
        assert_untouched(&router, case, name).await;
    }
}
