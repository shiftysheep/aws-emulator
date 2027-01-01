// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN `UpdateAlias` decides its `RevisionId` precondition.
//!
//! RULE: `RevisionId` on the request is a conditional over the ALIAS — "Only update the
//! alias if the revision ID matches the ID that's specified. Use this option to avoid
//! modifying an alias that has changed since you last read it"
//! (`smithy_query(query="operation", operation="UpdateAlias")`) — so it is decided once that
//! alias AND the version the request states FOR it have been resolved. A version the function
//! never published is a permanent fault of the request that no reread of the alias could
//! correct, so `FunctionVersion` naming one is answered `ResourceNotFoundException` (HTTP 404)
//! whatever revision the caller holds — identically with a stale revision, with the held one
//! and with none. Every OTHER value the request states is judged after the precondition — the
//! whole routing configuration included, the second versions it names among them — so a caller
//! holding a revision the alias has already moved past is answered the modelled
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
//! The second test pins the OTHER half of the same rule: the refusal a version the function
//! never published earns is the SAME answer at every revision form — the same HTTP 404, the
//! same `ResourceNotFoundException` and the same sentence, this service's fixed
//! `Function not found: ` followed by the function's own ARN qualified by exactly the version
//! the request asked for — whether the request carries no revision, the revision the alias has
//! genuinely moved past, or the revision it currently holds, and the alias is left on the
//! version and the revision it already had. A version named by the ROUTING CONFIGURATION earns
//! that same answer once the precondition is satisfied, and the 412 before it.
//!
//! The harness is the one [`crate::alias_update`] owns, driven as an SDK drives it (real
//! HTTP through the router).

use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::alias_update::{
    call, create_alias, create_function, get_alias, router_on, update_alias, Answer, ACCOUNT,
    FUNCTIONS_URI, REGION,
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

/// The error code the model declares at HTTP 404 for a resource this operation cannot find:
/// `smithy_query(query="operation", operation="UpdateAlias")` lists `ResourceNotFoundException`
/// — "The resource specified in the request does not exist."
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code the model declares at HTTP 412 for a `RevisionId` that is not the one the
/// alias holds: `smithy_query(query="operation", operation="UpdateAlias")` lists
/// `PreconditionFailedException`.
const PRECONDITION_FAILED: &str = "PreconditionFailedException";

/// How many versions the function of the second test publishes, so a row can reach just past
/// the newest published one.
const PUBLISHED_VERSIONS: usize = 2;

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
    /// Whether the fault is the version the request states FOR THE ALIAS and the function
    /// never published, which is resolved AHEAD of the precondition and so answers a stale
    /// revision too.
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
            // A SECOND version belongs to the routing configuration, which is judged after
            // the precondition like every other value the request states about it.
            names_an_unpublished_version: false,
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
    create_function(&router, &engine, function, 3).await;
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

/// The versions a function with [`PUBLISHED_VERSIONS`] published versions never minted, each
/// well formed for the member that states it: the input member's shape is
/// `VersionWithLatestPublished` (length 1..1024, pattern `^(\$LATEST(\.PUBLISHED)?|[0-9]+)$`,
/// from `smithy_query(query="shape", shape="com.amazonaws.lambda#VersionWithLatestPublished")`)
/// and a publish mints `1`, `2`, … — so every row below names a version the function has not
/// got. The rows span what the rule generalises over: how far past the newest published
/// version the number reaches, a number no publish ever mints, both sides of the 64-bit
/// boundary, and the one qualifier of the member's shape that names no version of a function
/// at all.
fn unpublished_versions() -> Vec<(String, String)> {
    vec![
        (
            // Derived from the fixture, so the row stays absent if it publishes more.
            "the version just past the newest published one".to_string(),
            (PUBLISHED_VERSIONS + 1).to_string(),
        ),
        (
            "a version far past the newest published one".to_string(),
            "97".to_string(),
        ),
        ("zero, which no publish mints".to_string(), "0".to_string()),
        (
            "the largest 64-bit version number".to_string(),
            "18446744073709551615".to_string(),
        ),
        (
            "a version number wider than 64 bits".to_string(),
            "999999999999999999999999999999".to_string(),
        ),
        (
            "the published-latest qualifier, which no alias invokes".to_string(),
            "$LATEST.PUBLISHED".to_string(),
        ),
    ]
}

/// The members of one `UpdateAlias` request that REFERENCE a version of the function, each
/// stating `version`, named by its member path and paired with whether it is resolved AHEAD of
/// the `RevisionId` precondition: "The function version that the alias invokes", which is the
/// version the request states for the alias itself, and the keys of
/// `RoutingConfig.AdditionalVersionWeights` (the second version traffic is split to), which
/// belong to the routing configuration and are therefore resolved after it. The routing key is
/// stated only for a version inside the map key's own shape
/// (`AdditionalVersionWeights$key`, pattern `^[0-9]+$`), which the published-latest qualifier
/// is outside of.
fn version_members(version: &str) -> Vec<(&'static str, Value, bool)> {
    let mut members = vec![(
        "FunctionVersion",
        json!({ "FunctionVersion": version }),
        true,
    )];
    if version.bytes().all(|byte| byte.is_ascii_digit()) {
        members.push((
            "RoutingConfig.AdditionalVersionWeights key",
            json!({ "RoutingConfig": { "AdditionalVersionWeights": { version: 0.5 } } }),
            false,
        ));
    }
    members
}

/// The refusal itself, rather than the order the test above reads off the status codes: the
/// sentence and the alias's own state, which neither that test (status and error code only)
/// nor [`crate::alias_version_not_found_sentence`] (the no-`RevisionId` form only) asserts for
/// a request that carries a revision.
#[tokio::test]
async fn a_version_the_function_never_published_earns_one_answer_at_every_revision() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "ar-version-before-precondition";
    create_function(&router, &engine, function, PUBLISHED_VERSIONS).await;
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
    let read_at = revision_of("the alias as first read", &created);

    // The alias then MOVES, so `read_at` is a revision the alias has genuinely moved past —
    // the view an optimistic-concurrency caller holds after another writer got there first —
    // rather than an id no alias ever carried.
    let moved = update_alias(
        &router,
        function,
        "live",
        &json!({ "FunctionVersion": "2", "RevisionId": read_at.clone() }),
    )
    .await;
    assert_eq!(
        moved.status,
        200,
        "the alias must be retargeted to set up a superseded revision, got {} {}",
        moved.status,
        moved.text()
    );
    let held = revision_of("the alias after it moved", &moved);
    assert_ne!(
        held, read_at,
        "the retarget must move the revision, got {held:?} for both"
    );
    // What every refusal below must leave the alias at.
    let settled = (Some("2".to_string()), Some(held.clone()));

    for (label, version) in unpublished_versions() {
        for (member, body, ahead_of_the_precondition) in version_members(&version) {
            // The ARN in the sentence is the function's own, qualified by exactly the version
            // the request asked for — values from the request and from this account and
            // Region, after the fixed prefix.
            let expected = format!(
                "Function not found: arn:aws:lambda:{REGION}:{ACCOUNT}:function:{function}:{version}"
            );
            for (pass, revision, stale) in [
                ("no revision at all", None, false),
                (
                    "the revision the alias moved past",
                    Some(read_at.as_str()),
                    true,
                ),
                ("the revision the alias holds", Some(held.as_str()), false),
            ] {
                let case = format!("{label} ({version}) as {member}, with {pass}");
                // A value of the ROUTING CONFIGURATION is judged after the precondition, so a
                // caller whose view of the alias is stale is told that first.
                let (status, code, sentence) = if stale && !ahead_of_the_precondition {
                    (412, PRECONDITION_FAILED, PRECONDITION_MESSAGE.to_string())
                } else {
                    (404, RESOURCE_NOT_FOUND, expected.clone())
                };
                let answer =
                    update_alias(&router, function, "live", &with_revision(&body, revision)).await;
                assert_eq!(
                    (answer.status, answer.error_code().as_str()),
                    (status, code),
                    "case {case:?}: expected {status} {code}, got {} {}",
                    answer.status,
                    answer.text()
                );
                assert_eq!(
                    answer.message(),
                    sentence,
                    "case {case:?}: expected {sentence:?}, got {:?}",
                    answer.message()
                );

                // And the refusal wrote nothing: the alias still invokes the version it was
                // retargeted to, at the revision that retarget minted.
                let read = get_alias(&router, function, "live").await;
                assert_eq!(
                    (read.string("FunctionVersion"), read.string("RevisionId")),
                    settled,
                    "case {case:?}: the refused update must leave the alias as it was, got {}",
                    read.text()
                );
            }
        }
    }

    // The controls: the precondition DOES fire for a request whose values all resolve, so the
    // rows above are the ORDER rather than a handler that never reaches it...
    for (pass, revision, status, code) in [
        (
            "the revision the alias moved past",
            read_at.as_str(),
            412,
            "PreconditionFailedException",
        ),
        ("the revision the alias holds", held.as_str(), 200, ""),
    ] {
        let case = format!("retargeting to the published version 1 with {pass}");
        let answer = update_alias(
            &router,
            function,
            "live",
            &json!({ "FunctionVersion": "1", "RevisionId": revision }),
        )
        .await;
        assert_eq!(
            answer.status,
            status,
            "case {case:?}: expected {status}, got {} {}",
            answer.status,
            answer.text()
        );
        if !code.is_empty() {
            assert_eq!(
                (answer.error_code().as_str(), answer.message().as_str()),
                (code, PRECONDITION_MESSAGE),
                "case {case:?}: expected {code} stating the precondition sentence, got {}",
                answer.text()
            );
        }
    }

    // ...and the accepted one persisted, so the reads above are not passing against a handler
    // that refuses everything.
    let read = get_alias(&router, function, "live").await;
    assert_eq!(
        read.string("FunctionVersion"),
        Some("1".to_string()),
        "the update served at the held revision must be readable back, got {}",
        read.text()
    );
    assert_ne!(
        read.string("RevisionId"),
        Some(held),
        "the served update must mint a new revision, got {}",
        read.text()
    );
}
