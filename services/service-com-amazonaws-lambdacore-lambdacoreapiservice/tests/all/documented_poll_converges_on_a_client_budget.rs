// SPDX-License-Identifier: CC0-1.0

//! What a client whose poll runs at ITS OWN interval is answered, over the same router the
//! emulator serves from (the shared `network_connector_lifecycle` harness), with nothing about
//! the store arranged.
//!
//! RULE under test: the asynchronous work a call of this control plane starts falls due on its
//! own, with no call bringing it forward, so the loop the documentation prescribes converges
//! whatever interval the client probes at. `CreateNetworkConnector` is asynchronous — the
//! connector "starts in `PENDING` state while ENIs are provisioned in your VPC" and a client is
//! told to "use `GetNetworkConnector` to poll the connector state until it reaches `ACTIVE`" —
//! and an update's status "transitions through `InProgress` to `Successful`", while a delete's
//! cleanup ends in the `ResourceNotFoundException` a read of a removed connector is answered.
//! Each of those is a loop a client runs, so a window that never closed would leave the client
//! with no terminal state at all, and everything the model states over the state the work reaches
//! (attaching the connector to a compute resource, updating it, deleting it) unreachable.
//!
//! The rows span what the rule generalises over: WHICH window a call of this control plane opens
//! (the create's provisioning, an accepted update in flight, an accepted delete's cleanup) and
//! WHICH interval the client probes at — from a tenth of a second to a second — since the
//! convergence is the clock's and no property of how often it is looked at.
//!
//! The other end of the same window — that it is still OPEN to the requests a client sends next,
//! so the transient and the refusals the model states over it are reachable — is the sibling
//! suites' ([`crate::pending_window_outlives_the_calls_that_follow`] end to end, and
//! [`crate::owed_transitions_fall_due_inside_a_poll`] off the record's own arithmetic).
//!
//! Nothing here asserts on the wall clock or waits outside a poll loop: each row looks again for
//! its CONDITION until a generous deadline passes, and a row that converges answers on the look
//! that finds it. A slower host spends longer per look, which only gives the condition more room,
//! so no row is decided by how fast the host runs.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::network_connector_lifecycle::{
    asked_configuration, at, create, delete, emulator, get, minimal_create, provisioned, text,
    update, Answer,
};

/// How long a row's poll keeps looking before it gives up.
///
/// Generous: the condition is owed by the emulator's clock and nothing here measures how long it
/// took to fall due — only that it does, with no call bringing it forward.
const DEADLINE: Duration = Duration::from_secs(120);

/// One client's poll: how long it waits between two looks.
#[derive(Clone, Copy, Debug)]
struct ClientPoll {
    case: &'static str,
    between_looks: Duration,
}

/// Three intervals a client probes at, an order of magnitude apart end to end.
const CLIENT_POLLS: [ClientPoll; 3] = [
    ClientPoll {
        case: "looks a tenth of a second apart",
        between_looks: Duration::from_millis(100),
    },
    ClientPoll {
        case: "looks a quarter of a second apart",
        between_looks: Duration::from_millis(250),
    },
    ClientPoll {
        case: "looks a second apart",
        between_looks: Duration::from_secs(1),
    },
];

/// Which window a row is about: every one a call of this control plane opens.
#[derive(Clone, Copy, Debug)]
enum Window {
    /// `CreateNetworkConnector`: the connector "starts in `PENDING` state while ENIs are
    /// provisioned in your VPC" and the poll runs "until it reaches `ACTIVE`".
    Provisioning,
    /// `UpdateNetworkConnector`: `LastUpdateStatus` "transitions through `InProgress` to
    /// `Successful`".
    UpdateInFlight,
    /// `DeleteNetworkConnector`: "the connector transitions to `DELETING` state", and once the
    /// deletion completes a read answers `ResourceNotFoundException`.
    DeleteInFlight,
}

/// Every window, so no row's starting call can be special-cased.
const EVERY_WINDOW: [Window; 3] = [
    Window::Provisioning,
    Window::UpdateInFlight,
    Window::DeleteInFlight,
];

/// What the loop a client runs over this window is waiting to be answered.
fn converges_on(window: Window) -> &'static str {
    match window {
        Window::Provisioning => "State ACTIVE",
        Window::UpdateInFlight => "LastUpdateStatus Successful",
        Window::DeleteInFlight => "HTTP 404 for the removed connector",
    }
}

/// Whether `answer` is the one the loop over this window is waiting for.
fn has_converged(window: Window, answer: &Answer) -> bool {
    match window {
        Window::Provisioning => answer.status == 200 && text(&answer.body, "/State") == "ACTIVE",
        Window::UpdateInFlight => {
            answer.status == 200 && text(&answer.body, "/LastUpdateStatus") == "Successful"
        }
        Window::DeleteInFlight => answer.status == 404,
    }
}

/// Bring the connector `name` to the point this row's starting call is made from, and make that
/// call, answering what it reported.
///
/// The two rows whose window a mutation opens need an `ACTIVE` connector to make that mutation
/// on, which is what the clock owes a new one: the harness's poll looks for that CONDITION, and
/// only the window the row's own starting call opens is the one its budget is spent on.
async fn start_the_work(router: &MultiServiceRouter, window: Window, name: &str) -> Answer {
    let created = create(router, minimal_create(name)).await;
    if let Window::Provisioning = window {
        return created;
    }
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

/// Run `client`'s poll over `GetNetworkConnector` and answer the look that finds the window
/// closed, or the last one taken once the deadline passes.
async fn poll_until_closed(
    router: &MultiServiceRouter,
    name: &str,
    window: Window,
    client: ClientPoll,
) -> Answer {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = get(router, name).await;
        if has_converged(window, &answer) {
            return answer;
        }
        if Instant::now() >= deadline {
            return answer;
        }
        // This service runs no background work, so a look answers from the record whatever the
        // thread did in between: the wait is the interval this client probes at, inside its loop.
        std::thread::sleep(client.between_looks);
    }
}

/// RULE: every window a call of this control plane opens closes on its own, so the loop the
/// documentation prescribes converges whatever interval the client probes at.
#[tokio::test]
async fn every_window_a_call_opens_closes_inside_a_short_client_poll() {
    for window in EVERY_WINDOW {
        for client in CLIENT_POLLS {
            let case = format!("{window:?}, polled by a client that {}", client.case);

            let router = emulator();
            let name = "short_budget";
            let started = start_the_work(&router, window, name).await;
            assert_eq!(
                started.status, 202,
                "case {case:?}: the call that opens the window must be accepted, got {} with {:?}",
                started.status, started.body
            );

            let last = poll_until_closed(&router, name, window, client).await;
            assert!(
                has_converged(window, &last),
                "case {case:?}: the documented poll must converge on {} with no call bringing it \
                 forward (looks {:?} apart), last answer {} with {:?}",
                converges_on(window),
                client.between_looks,
                last.status,
                last.body
            );
        }
    }
}

/// RULE, stated of the loop the create's own documentation prescribes and of the connector that
/// loop reports: a client that creates a connector and polls `GetNetworkConnector` is answered
/// the connector it created, in the state the provisioning reached, and the calls the
/// documentation gates on that state are served from there.
///
/// The rows differ in which `Identifier` form the poll addresses the connector in — `Name`, the
/// service-assigned `Id` and the `Arn` are all forms `NetworkConnectorIdentifier` accepts — since
/// the convergence is the resource's and not the reference's.
#[tokio::test]
async fn a_client_that_creates_and_polls_on_a_short_budget_can_use_the_connector() {
    let forms = ["name", "id", "arn"];

    for form in forms {
        let client = CLIENT_POLLS[0];
        let case = format!("the poll addresses the connector by {form}");
        let router = emulator();
        let name = "short_budget_usable";
        let created = create(&router, minimal_create(name)).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: creating {name:?} must be accepted, got {} with {:?}",
            created.status, created.body
        );
        let id = text(&created.body, "/Id");
        let arn = text(&created.body, "/Arn");
        let identifier = match form {
            "name" => name.to_string(),
            "id" => id.clone(),
            _ => arn.clone(),
        };

        let settled = poll_until_closed(&router, &identifier, Window::Provisioning, client).await;
        assert!(
            has_converged(Window::Provisioning, &settled),
            "case {case:?}: the documented poll must converge on State ACTIVE with no call \
             bringing it forward (looks {:?} apart), last answer {} with {:?}",
            client.between_looks,
            settled.status,
            settled.body
        );
        assert_eq!(
            at(&settled.body, "/Id"),
            json!(id),
            "case {case:?}: the poll reports the connector the create minted, got {:?}",
            at(&settled.body, "/Id")
        );
        assert_eq!(
            at(&settled.body, "/Arn"),
            json!(arn),
            "case {case:?}: the poll reports the ARN the create issued, got {:?}",
            at(&settled.body, "/Arn")
        );

        // "The connector must be in `ACTIVE` state to accept updates": the state the poll
        // converged on is the one that call is stated over, so it is served from there.
        let accepted = update(
            &router,
            &identifier,
            json!({ "Configuration": asked_configuration() }),
        )
        .await;
        assert_eq!(
            accepted.status, 202,
            "case {case:?}: the connector the poll found ACTIVE accepts an update, got {} with \
             {:?}",
            accepted.status, accepted.body
        );
    }
}
