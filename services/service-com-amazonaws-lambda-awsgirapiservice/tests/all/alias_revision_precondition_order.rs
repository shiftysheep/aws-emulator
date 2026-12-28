// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN `UpdateAlias` decides its `RevisionId` precondition.
//!
//! RULE: `RevisionId` on the request is a conditional over the ALIAS — "Only update the
//! alias if the revision ID matches the ID that's specified. Use this option to avoid
//! modifying an alias that has changed since you last read it"
//! (`smithy_query(query="operation", operation="UpdateAlias")`) — so it is decided once that
//! alias AND the versions the request NAMES have been resolved. A version the function never
//! published is a permanent fault of the request that no reread of the alias could correct,
//! so it is answered `ResourceNotFoundException` (HTTP 404) whatever revision the caller
//! holds — identically with a stale revision, with the held one and with none. Every OTHER
//! value the request states is judged after the precondition, so a caller holding a revision
//! the alias has already moved past is answered the modelled
//! `PreconditionFailedException` (HTTP 412) about its stale view rather than about a value it
//! computed from that view.
//!
//! The rows span what the rule generalises over: WHICH other fault the request carries
//! beside the stale revision — a routing configuration naming the version the alias
//! invokes, one naming a version the function never published, one carrying more second
//! versions than an alias may hold, traffic shifting off the unpublished version, and a
//! `FunctionVersion` the function does not have — i.e. each class of refusal this operation
//! answers, over both of the status classes they fall in (400 and 404). Every row is sent
//! three times: with a revision the alias has moved past, with the revision it holds, and
//! with no revision at all.
//!
//! The controls are the other side of the rule: with the held revision (or none) each row
//! earns its OWN refusal, and a request whose only fault is the stale revision earns the
//! 412 — so neither half is satisfied by a handler that answers one status for everything.
//!
//! The harness is the one [`crate::alias_update`] owns, driven as an SDK drives it (real
//! HTTP through the router).

use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::alias_update::{
    call, create_alias, create_function, get_alias, router_on, update_alias, Answer, FUNCTIONS_URI,
};

/// The sentence every operation taking a `RevisionId` precondition on a function or an
/// alias refuses a mismatch with, spelled out here rather than read off the crate under
/// test (`PreconditionFailedException`'s documented branch: "For all other API operations:
/// Call GetFunction or GetAlias to retrieve the latest RevisionId").
const PRECONDITION_MESSAGE: &str =
    "The Revision Id provided does not match the latest Revision Id. Call the \
     GetFunction/GetAlias API to retrieve the latest Revision Id";

/// A revision id of the shape this service mints that no alias of the function holds.
const STALE_REVISION: &str = "11111111-2222-4333-8444-555555555555";

/// One row: a request that is refusable on its own terms, and the status and error code that
/// refusal carries once the precondition has been passed.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The members the update states beside the `RevisionId` each pass adds.
    body: Value,
    /// The status the request earns once its revision matches.
    status: u16,
    /// The error code it earns once its revision matches.
    code: &'static str,
    /// Whether the fault is a version the function never published, which is resolved AHEAD
    /// of the precondition and so answers a stale revision too.
    names_an_unpublished_version: bool,
}

/// Every row of the table: one per class of refusal `UpdateAlias` answers for a request of
/// its own, on either side of the precondition.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a second version that is the one the alias already invokes",
            body: json!({ "RoutingConfig": { "AdditionalVersionWeights": { "1": 0.5 } } }),
            status: 400,
            code: "InvalidParameterValueException",
            names_an_unpublished_version: false,
        },
        Row {
            case: "a second version the function has not published",
            body: json!({ "RoutingConfig": { "AdditionalVersionWeights": { "9": 0.5 } } }),
            status: 404,
            code: "ResourceNotFoundException",
            names_an_unpublished_version: true,
        },
        Row {
            case: "more second versions than an alias may hold",
            body: json!({
                "RoutingConfig": { "AdditionalVersionWeights": { "2": 0.3, "3": 0.3 } },
            }),
            status: 400,
            code: "InvalidParameterValueException",
            names_an_unpublished_version: false,
        },
        Row {
            case: "traffic shifting off the unpublished version",
            body: json!({
                "FunctionVersion": "$LATEST",
                "RoutingConfig": { "AdditionalVersionWeights": { "2": 0.5 } },
            }),
            status: 400,
            code: "InvalidParameterValueException",
            names_an_unpublished_version: false,
        },
        Row {
            case: "a version the function has not published",
            body: json!({ "FunctionVersion": "9" }),
            status: 404,
            code: "ResourceNotFoundException",
            names_an_unpublished_version: true,
        },
    ]
}

/// `body` with `RevisionId` set to `revision`, where one is given.
fn with_revision(body: &Value, revision: Option<&str>) -> Value {
    let mut members: Map<String, Value> = body
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(revision) = revision {
        members.insert("RevisionId".to_string(), json!(revision));
    }
    Value::Object(members)
}

/// The `RevisionId` an answer describing an alias carries.
fn revision_of(case: &str, answer: &Answer) -> String {
    answer
        .string("RevisionId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a RevisionId, got {}", answer.text()))
}

#[tokio::test]
async fn a_stale_revision_is_refused_before_the_requests_own_values_are_judged() {    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "ar-precondition-order";
    // Three published versions, so a row can name a second version the function HAS and
    // another it has not.
    create_function(&router, function, 3).await;
    let created = create_alias(
        &router,
        function,
        &json!({ "Name": "live", "FunctionVersion": "1" }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateAlias must succeed, got {} {}",
        created.status,
        created.text()
    );
    let held = revision_of("setup", &created);

    for row in rows() {
        let case = row.case;

        // A revision the alias has moved past: the precondition is what answers, UNLESS the
        // request names a version the function never published, which is resolved ahead of it
        // and is the same permanent refusal at every revision.
        let (stale_status, stale_code) = if row.names_an_unpublished_version {
            (row.status, row.code)
        } else {
            (412, "PreconditionFailedException")
        };
        let stale = update_alias(
            &router,
            function,
            "live",
            &with_revision(&row.body, Some(STALE_REVISION)),
        )
        .await;
        assert_eq!(
            (stale.status, stale.error_code().as_str()),
            (stale_status, stale_code),
            "case {case:?} with a stale revision: expected {stale_status} {stale_code}, got \
             {} {}",
            stale.status,
            stale.text()
        );
        if !row.names_an_unpublished_version {
            assert_eq!(
                stale.message(),
                PRECONDITION_MESSAGE,
                "case {case:?} with a stale revision: expected the precondition sentence, got {:?}",
                stale.message()
            );
        }

        // The SAME request at the revision the alias holds — and with no revision at all —
        // reaches its own values and is refused about them, which is what makes the rows
        // above the ORDER rather than a blanket 412 or a blanket 404.
        for (pass, revision) in [("the held revision", Some(held.as_str())), ("no revision", None)]
        {
            let reply =
                update_alias(&router, function, "live", &with_revision(&row.body, revision)).await;
            assert_eq!(
                (reply.status, reply.error_code().as_str()),
                (row.status, row.code),
                "case {case:?} with {pass}: expected {} {}, got {} {}",
                row.status,
                row.code,
                reply.status,
                reply.text()
            );
        }
    }

    // A request whose ONLY fault is the stale revision earns the same 412, so the rows
    // above are not reporting a refusal of their own values under another status.
    let only_stale = update_alias(
        &router,
        function,
        "live",
        &json!({ "Description": "at a stale revision", "RevisionId": STALE_REVISION }),
    )
    .await;
    assert_eq!(
        (only_stale.status, only_stale.error_code().as_str()),
        (412, "PreconditionFailedException"),
        "a stale revision alone must be refused 412, got {} {}",
        only_stale.status,
        only_stale.text()
    );

    // Nothing above changed the alias: it still invokes the version it was created for, at
    // the revision it was created with.
    let read = get_alias(&router, function, "live").await;
    assert_eq!(
        (read.string("FunctionVersion"), read.string("RevisionId")),
        (Some("1".to_string()), Some(held.clone())),
        "every refusal above must leave the alias exactly as it was, got {}",
        read.text()
    );

    // And the alias IS writable at that revision, so the reads above are not passing
    // against a handler that refuses everything.
    let accepted = update_alias(
        &router,
        function,
        "live",
        &json!({ "Description": "accepted at the held revision", "RevisionId": held }),
    )
    .await;
    assert_eq!(
        accepted.status,
        200,
        "an update at the held revision must be served, got {} {}",
        accepted.status,
        accepted.text()
    );
    let after = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{function}/aliases/live"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        after.string("Description"),
        Some("accepted at the held revision".to_string()),
        "the accepted update must be readable back, got {}",
        after.text()
    );
}
