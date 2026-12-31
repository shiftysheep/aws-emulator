// SPDX-License-Identifier: CC0-1.0

//! What a web function's parts SAY about themselves while the work a create started is still
//! outstanding, and what they say once the clock has settled them.
//!
//! RULE, one level above the recorded case: **`stateReason` is "the reason for the current
//! state" of the resource it belongs to (source: `smithy_query(query="shape",
//! shape="FunctionEndpointSummary,FunctionRevisionSummary")`), so a resource in a NON-TERMINAL
//! state reports the service's own sentence for the work still outstanding on it — fixed text,
//! carrying no part of the request and no value of this run — and a resource the clock has
//! settled reports the sentence for the state it settled in. One sentence per state, reported
//! identically by every reader of that resource.**
//!
//! An endpoint that is not yet serving traffic says that it is being ACTIVATED and cannot be
//! invoked anywhere yet, which is the thing a client polling for an invokable address waits
//! on; a revision that has not finished says that its code is being BUILT ("`Pending` – The
//! revision is being built.", `smithy_query(query="shape", shape="RevisionState")`).
//!
//! The rows span what the rule generalises over: which resource carries the state (an
//! endpoint and a revision), which call created it (the function create's own initial pair and
//! the endpoint and revision creates that add one later), and which reader reports it (the
//! create's own answer, the single read, and the listing) — crossed with both ends of the
//! transition, so a case pins the sentence a caller reads before the clock settles the
//! resource and the one it reads after.
//!
//! Everything is read off the wire through the same router the production emulator mounts;
//! nothing reaches into the store. The expected sentences are written out here rather than
//! taken from the service's own constants, so a case pins the text a client reads.

use serde_json::{json, Value};

use super::web_function_endpoint::{
    create_endpoint, get_endpoint, initial_revision, list_endpoints, member, poll_until_active,
};
use super::web_function_lifecycle::{Emulator, Reply};

/// The Region every call here signs with.
const REGION: &str = "us-east-1";

/// What an endpoint that has been accepted and is not yet serving traffic anywhere reports as
/// its `stateReason`.
const ENDPOINT_PENDING: &str =
    "The endpoint is being activated and is not yet invokable in any region.";

/// What it reports once the clock has made it `Active`.
const ENDPOINT_ACTIVE: &str = "The endpoint is active.";

/// What a revision whose build has been accepted and has not finished reports.
const REVISION_PENDING: &str = "The revision is being built.";

/// `PUT /web-functions` with `body`.
async fn create(emulator: &Emulator, body: Value) -> Reply {
    emulator
        .send("PUT", "/web-functions", REGION, Some(body))
        .await
}

/// The `stateReason` of a JSON object, or the empty string when it carries none.
fn state_reason(object: &Value) -> String {
    member(object, "stateReason")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `state` of a JSON object, or the empty string when it carries none.
fn state(object: &Value) -> String {
    member(object, "state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The entry for `endpoint_name` in a `ListWebFunctionEndpoints` page.
fn listed_endpoint(listed: &Value, endpoint_name: &str) -> Value {
    listed
        .get("endpoints")
        .and_then(Value::as_array)
        .and_then(|endpoints| {
            endpoints
                .iter()
                .find(|endpoint| member(endpoint, "endpointName") == json!(endpoint_name))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// One row: how the endpoint under test is created.
struct Row {
    case: &'static str,
    function: &'static str,
    endpoint_name: &'static str,
    /// Whether the endpoint is the one `CreateWebFunction` creates WITH the function, as
    /// opposed to one `CreateWebFunctionEndpoint` adds afterwards.
    initial: bool,
}

/// Create the endpoint one row names and report the answer that published it: the function
/// create's own answer for the initial endpoint, the endpoint create's for an added one.
async fn created_endpoint(emulator: &Emulator, row: &Row) -> Value {
    if row.initial {
        let created = create(
            emulator,
            json!({
                "functionName": row.function,
                "revisionConfig": initial_revision(row.function),
                "endpointConfig": {
                    "endpointName": row.endpoint_name,
                    "endpointType": "HomeRegion",
                    "authType": "IamAuth",
                },
            }),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {:?}: CreateWebFunction expected 202, got {} with {:?}",
            row.case, created.status, created.body
        );
        return created
            .field("endpoint")
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the create reports no endpoint, got {:?}",
                    row.case, created.body
                )
            });
    }
    let created = create(
        emulator,
        json!({
            "functionName": row.function,
            "revisionConfig": initial_revision(row.function),
        }),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {:?}: the function the endpoint is added to must exist, got {} with {:?}",
        row.case, created.status, created.body
    );
    let revision_id = created
        .field("revision")
        .map(|revision| member(revision, "revisionId"))
        .and_then(|id| id.as_str().map(str::to_string))
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the create reports no revision id, got {:?}",
                row.case, created.body
            )
        });
    let added = create_endpoint(
        emulator,
        row.function,
        json!({
            "endpointName": row.endpoint_name,
            "endpointType": "HomeRegion",
            "authType": "IamAuth",
            "revisionWeights": [{ "revisionId": revision_id, "weight": 100 }],
        }),
    )
    .await;
    assert_eq!(
        added.status, 202,
        "case {:?}: CreateWebFunctionEndpoint expected 202, got {} with {:?}",
        row.case, added.status, added.body
    );
    added.body
}

/// RULE: an endpoint that is not yet serving traffic reports the service's sentence for an
/// endpoint still coming up, and reports it from EVERY reader — the create's own answer, the
/// single read and the listing — until the clock settles it `Active`, from when every reader
/// reports the settled sentence instead.
#[tokio::test]
async fn an_endpoint_states_the_reason_for_the_state_it_is_in() {
    let emulator = Emulator::new();
    let rows = [
        Row {
            case: "the function create's own endpoint",
            function: "reason-initial",
            endpoint_name: "site",
            initial: true,
        },
        Row {
            case: "an endpoint added to a function",
            function: "reason-added",
            endpoint_name: "added",
            initial: false,
        },
    ];
    for row in &rows {
        let case = row.case;
        let created = created_endpoint(&emulator, row).await;
        // The create's own answer, before the clock has settled anything.
        assert_eq!(
            state(&created),
            "Pending",
            "case {case:?}: a freshly created endpoint is not serving traffic yet, got \
             {created:?}"
        );
        assert_eq!(
            state_reason(&created),
            ENDPOINT_PENDING,
            "case {case:?}: expected {ENDPOINT_PENDING:?}, got {:?}",
            state_reason(&created)
        );

        // The single read of the same endpoint, which reports the one stored sentence.
        let read = get_endpoint(&emulator, row.function, row.endpoint_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetWebFunctionEndpoint expected 200, got {} with {:?}",
            read.status, read.body
        );
        if state(&read.body) == "Pending" {
            assert_eq!(
                state_reason(&read.body),
                ENDPOINT_PENDING,
                "case {case:?}: the read of a Pending endpoint expected {ENDPOINT_PENDING:?}, \
                 got {:?}",
                state_reason(&read.body)
            );
        }

        // And the listing, which reports the same record.
        let listed = list_endpoints(&emulator, row.function, json!({})).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListWebFunctionEndpoints expected 200, got {} with {:?}",
            listed.status, listed.body
        );
        let entry = listed_endpoint(&listed.body, row.endpoint_name);
        if state(&entry) == "Pending" {
            assert_eq!(
                state_reason(&entry),
                ENDPOINT_PENDING,
                "case {case:?}: the listed Pending endpoint expected {ENDPOINT_PENDING:?}, got \
                 {entry:?}"
            );
        }

        // The other end of the transition: the clock owes this endpoint `Active`, and the
        // sentence moves with the state rather than staying where the create left it.
        let active = poll_until_active(&emulator, row.function, row.endpoint_name).await;
        assert_eq!(
            state_reason(&active),
            ENDPOINT_ACTIVE,
            "case {case:?}: expected {ENDPOINT_ACTIVE:?} once the endpoint is Active, got {:?}",
            state_reason(&active)
        );
        let listed = list_endpoints(&emulator, row.function, json!({})).await;
        let entry = listed_endpoint(&listed.body, row.endpoint_name);
        assert_eq!(
            state_reason(&entry),
            ENDPOINT_ACTIVE,
            "case {case:?}: the listed Active endpoint expected {ENDPOINT_ACTIVE:?}, got \
             {entry:?}"
        );
    }
}

/// RULE: a revision whose build has not finished reports the service's sentence for a build
/// still running, whichever call created it and whichever reader reports it.
///
/// The rows span the two calls that mint a revision: the function create's initial revision
/// and `CreateWebFunctionRevision`.
#[tokio::test]
async fn a_revision_states_the_reason_for_the_state_it_is_in() {
    let emulator = Emulator::new();
    // (case, whether the revision is the function create's own initial one)
    let rows: &[(&str, bool)] = &[
        ("the function create's initial revision", true),
        ("a revision added to the function", false),
    ];
    for (case, initial) in rows {
        let function = format!("reason-revision-{}", usize::from(*initial));
        let created = create(
            &emulator,
            json!({
                "functionName": function,
                "revisionConfig": initial_revision(&function),
            }),
        )
        .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: CreateWebFunction expected 202, got {} with {:?}",
            created.status, created.body
        );
        let reported = if *initial {
            created
                .field("revision")
                .cloned()
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: the create reports no revision, got {:?}",
                        created.body
                    )
                })
        } else {
            let added = emulator
                .send(
                    "POST",
                    &format!("/web-functions/{function}/revisions"),
                    REGION,
                    Some(initial_revision(&function)),
                )
                .await;
            assert_eq!(
                added.status, 202,
                "case {case:?}: CreateWebFunctionRevision expected 202, got {} with {:?}",
                added.status, added.body
            );
            added.body
        };
        assert_eq!(
            state(&reported),
            "Pending",
            "case {case:?}: a freshly minted revision has not built yet, got {reported:?}"
        );
        assert_eq!(
            state_reason(&reported),
            REVISION_PENDING,
            "case {case:?}: expected {REVISION_PENDING:?}, got {:?}",
            state_reason(&reported)
        );

        // The read of the same revision reports the one stored sentence while it is still
        // Pending — the build is the clock's to settle, and this asserts nothing about when.
        let revision_id = member(&reported, "revisionId")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let read = emulator
            .send(
                "GET",
                &format!("/web-functions/{function}/revisions/{revision_id}"),
                REGION,
                None,
            )
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetWebFunctionRevision expected 200, got {} with {:?}",
            read.status, read.body
        );
        if state(&read.body) == "Pending" {
            assert_eq!(
                state_reason(&read.body),
                REVISION_PENDING,
                "case {case:?}: the read of a Pending revision expected {REVISION_PENDING:?}, \
                 got {:?}",
                state_reason(&read.body)
            );
        }
    }
}
