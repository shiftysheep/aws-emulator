// SPDX-License-Identifier: CC0-1.0

//! WHEN the size of a control-plane request is judged, relative to everything else about it.
//!
//! RULE: this control plane measures a request's own BODY against the envelope ceiling it
//! publishes for the operation addressed BEFORE it reads that body as the operation's input —
//! so a body past the ceiling is refused `413 RequestEntityTooLargeException` stating that
//! ceiling and that operation (`Request must be smaller than <ceiling> bytes for the
//! <operation> operation`) whatever the request's members hold, whichever per-member quota one
//! of them would break, and whether or not the resource it names exists; a body AT the ceiling
//! is read as the input and answered on its merits.
//!
//! The rows span what the rule generalises over:
//!
//! * the OPERATION — `AddPermission`, `CreateAlias`, `PublishVersion` and
//!   `UpdateFunctionConfiguration`, four calls of this control plane bound to three different
//!   paths and three different methods;
//! * WHAT would otherwise have refused the request inside the ceiling — a member past its own
//!   modelled `@length` maximum, an environment past the per-member 4 KB quota, and a function
//!   this account does not hold — each asserted twice: once with the body inside the ceiling,
//!   where that judgement still answers, and once with the body past it, where the size answers
//!   first;
//! * the SIZE of the body, at the ceiling, one byte over it and far over it.
//!
//! Every row drives a real HTTP request through the router, and the `AddPermission` rows read
//! the function's policy back, so a statement stored for a refused request fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, function_arn, json_call, package_bytes, router_on, send, zip_file, Answer,
    ROLE,
};

/// Where `CreateFunction` and the function-scoped operations are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The envelope ceiling this control plane publishes for the operations below, in bytes.
const CEILING_BYTES: usize = 5_120;

/// The error code AWS's answer to an over-size request names on the wire, and the status the
/// modelled `RequestTooLargeException` declares (`@error("client")`, `@httpError(413)`).
const TOO_LARGE_CODE: &str = "RequestEntityTooLargeException";
/// See [`TOO_LARGE_CODE`].
const TOO_LARGE_STATUS: u16 = 413;

/// The modelled `400` a broken constraint is answered as.
const VALIDATION_CODE: &str = "ValidationException";

/// The modelled `400` a value this service refuses on its own terms is answered as.
const INVALID_PARAMETER_CODE: &str = "InvalidParameterValueException";

/// The modelled `404` for a function this account does not hold.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The function the rows that need one address.
const FUNCTION: &str = "ceiling-probe";

/// A function name this account never holds, for the rows about resolution order.
const ABSENT_FUNCTION: &str = "no-such-ceiling-probe";

/// The sentence a request past the ceiling is refused with: the ceiling and the operation, the
/// two variable parts of the one sentence this service refuses an over-size request with.
fn too_large_message(operation: &str) -> String {
    format!("Request must be smaller than {CEILING_BYTES} bytes for the {operation} operation")
}

/// The body text of an answer, for a failing assertion. A long value is the point of these
/// rows, so only the start of a body is reported.
fn text(answer: &Answer) -> String {
    let body = String::from_utf8_lossy(&answer.body).to_string();
    match body.char_indices().nth(300) {
        Some((at, _)) => format!("{}…", &body[..at]),
        None => body,
    }
}

/// The `message` of a wire error, however the protocol spells the member.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_default()
}

/// The bytes of a request body built by `build`, padded to EXACTLY `bytes`.
///
/// `build` takes the number of padding characters to put in the one member a row pads, each of
/// which lands as one byte in the serialized body, so the length is reached by padding the
/// difference rather than by guessing.
fn body_of(build: &dyn Fn(usize) -> Value, bytes: usize) -> Vec<u8> {
    let base = serde_json::to_vec(&build(0))
        .expect("the request body must serialize")
        .len();
    assert!(
        bytes >= base,
        "a body of {bytes} bytes is smaller than the smallest this row builds ({base})"
    );
    let payload = serde_json::to_vec(&build(bytes - base)).expect("the request body must serialize");
    assert_eq!(
        payload.len(),
        bytes,
        "the padded request body must be exactly {bytes} bytes"
    );
    payload
}

/// Create the function the rows address.
async fn given_function(router: &MultiServiceRouter) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: the function must be created, got {} {}",
        created.status,
        text(&created)
    );
}

/// The resource-based policy document of the function, as `GetPolicy` reports it, or the empty
/// string when it holds none.
async fn held_policy(router: &MultiServiceRouter) -> String {
    let uri = format!("{FUNCTIONS_URI}/{FUNCTION}/policy");
    let answer = json_call(router, "GET", &uri, &Value::Null).await;
    if answer.status == 404 {
        return String::new();
    }
    assert_eq!(
        answer.status,
        200,
        "the policy read must answer 200 or 404, got {} {}",
        answer.status,
        text(&answer)
    );
    answer.string("Policy").unwrap_or_default()
}

/// RULE: a request whose body is at the envelope ceiling is served, and one past it is refused
/// `413` naming the ceiling and the operation — with nothing of the request stored.
///
/// `AddPermission` is the row that can be padded to the ceiling and still carry members that
/// are all inside their own constraints: its `SourceArn` admits 10000 characters
/// (`smithy_query(query="operation", operation="AddPermission")`), so only the BODY's size
/// differs between the rows. The grant is read back out of the function's policy, so a
/// statement stored for a refused request fails here.
#[tokio::test]
async fn a_grant_at_the_ceiling_is_stored_and_one_past_it_is_refused() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router).await;

    let uri = format!("{FUNCTIONS_URI}/{FUNCTION}/policy");
    // (case, the statement id, the body size, whether the ceiling admits it)
    let rows: &[(&str, &str, usize, bool)] = &[
        ("a small body", "small", 160, true),
        ("one byte under the ceiling", "under", CEILING_BYTES - 1, true),
        ("exactly the ceiling", "at-the-ceiling", CEILING_BYTES, true),
        (
            "one byte over the ceiling",
            "over-by-one",
            CEILING_BYTES + 1,
            false,
        ),
        (
            "far over the ceiling",
            "far-over",
            CEILING_BYTES * 8,
            false,
        ),
    ];

    for (case, statement, bytes, admitted) in rows {
        let build = |padding: usize| {
            json!({
                "StatementId": statement,
                "Action": "lambda:InvokeFunction",
                "Principal": "s3.amazonaws.com",
                "SourceArn": format!("arn:aws:s3:::bucket{}", "b".repeat(padding)),
            })
        };
        let answered = send(
            &router,
            "POST",
            &uri,
            "application/json",
            body_of(&build, *bytes),
            &[],
        )
        .await;
        if *admitted {
            assert_eq!(
                answered.status,
                201,
                "case {case:?}: a body inside the ceiling must be served, got {} {}",
                answered.status,
                text(&answered)
            );
        } else {
            assert_eq!(
                (answered.status, answered.error_code()),
                (TOO_LARGE_STATUS, TOO_LARGE_CODE.to_string()),
                "case {case:?}: expected {TOO_LARGE_STATUS} {TOO_LARGE_CODE}, got {} {}",
                answered.status,
                text(&answered)
            );
            let expected = too_large_message("AddPermission");
            assert_eq!(
                message(&answered),
                expected,
                "case {case:?}: expected the message {expected:?}, got {:?}",
                message(&answered)
            );
        }
        let document = held_policy(&router).await;
        assert_eq!(
            document.contains(statement),
            *admitted,
            "case {case:?}: expected the statement stored only for a served request, got \
             {document}"
        );
    }
}

/// One row of the ordering table: what the request would otherwise have been refused for, and
/// the answer it gets inside and past the ceiling.
struct Ordering {
    /// The case name.
    case: &'static str,
    /// The operation the refusal names, as the model names it.
    operation: &'static str,
    /// The method and path of the request.
    method: &'static str,
    /// See [`Ordering::method`].
    uri: String,
    /// The body, padded in the one member this row grows.
    build: fn(usize) -> Value,
    /// The status and error code a body INSIDE the ceiling is answered with — the judgement
    /// the size gate runs ahead of.
    inside: (u16, &'static str),
    /// A fragment of the message that judgement states, so a row cannot pass on another
    /// refusal of the same code.
    inside_says: &'static str,
}

/// RULE: inside the ceiling the request is read as the operation's input and answered on its
/// merits; past the ceiling the size answers first, in the one `413` sentence, whatever that
/// judgement would have been.
#[tokio::test]
async fn the_size_of_a_request_is_judged_before_everything_else_about_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router).await;

    let rows = [
        // A member past its own modelled maximum: `CreateAlias$Description` admits 256
        // characters, so every body here breaks it — inside the ceiling that is what refuses
        // the request, and past it the size is.
        Ordering {
            case: "an alias description past its modelled maximum",
            operation: "CreateAlias",
            method: "POST",
            uri: format!("{FUNCTIONS_URI}/{FUNCTION}/aliases"),
            build: |padding| {
                json!({
                    "Name": "ceiling-alias",
                    "FunctionVersion": "$LATEST",
                    "Description": "d".repeat(padding),
                })
            },
            inside: (400, VALIDATION_CODE),
            inside_says: "failed to satisfy constraint",
        },
        // The same member on the publish path, so the rule is not one route's.
        Ordering {
            case: "a version description past its modelled maximum",
            operation: "PublishVersion",
            method: "POST",
            uri: format!("{FUNCTIONS_URI}/{FUNCTION}/versions"),
            build: |padding| json!({ "Description": "d".repeat(padding) }),
            inside: (400, VALIDATION_CODE),
            inside_says: "failed to satisfy constraint",
        },
        // A PER-MEMBER quota rather than a modelled constraint: the environment's own 4 KB
        // budget. Inside the ceiling it is what refuses the request; past the ceiling the
        // caller is told about the request's size instead, which is the constraint it can
        // act on.
        Ordering {
            case: "an environment past its 4 KB quota",
            operation: "UpdateFunctionConfiguration",
            method: "PUT",
            uri: format!("{FUNCTIONS_URI}/{FUNCTION}/configuration"),
            build: |padding| {
                json!({ "Environment": { "Variables": { "BIG": "v".repeat(padding) } } })
            },
            inside: (400, INVALID_PARAMETER_CODE),
            inside_says: "exceeded the 4KB limit",
        },
        // And the RESOLUTION of the resource named: a function this account does not hold is
        // a 404 inside the ceiling and the same 413 past it.
        Ordering {
            case: "a function this account does not hold",
            operation: "UpdateFunctionConfiguration",
            method: "PUT",
            uri: format!("{FUNCTIONS_URI}/{ABSENT_FUNCTION}/configuration"),
            build: |padding| {
                json!({ "Environment": { "Variables": { "BIG": "v".repeat(padding) } } })
            },
            inside: (404, NOT_FOUND_CODE),
            inside_says: "Function not found",
        },
    ];

    for row in &rows {
        // Inside the ceiling: the judgement the size gate runs ahead of still answers.
        let inside = send(
            &router,
            row.method,
            &row.uri,
            "application/json",
            body_of(&row.build, CEILING_BYTES),
            &[],
        )
        .await;
        assert_eq!(
            (inside.status, inside.error_code()),
            (row.inside.0, row.inside.1.to_string()),
            "case {:?} inside the ceiling: expected {} {}, got {} {}",
            row.case,
            row.inside.0,
            row.inside.1,
            inside.status,
            text(&inside)
        );
        assert!(
            message(&inside).contains(row.inside_says),
            "case {:?} inside the ceiling: expected a message stating {:?}, got {:?}",
            row.case,
            row.inside_says,
            message(&inside)
        );

        // And past it, at two sizes, the one size refusal — naming the operation addressed.
        for (over, bytes) in [
            ("one byte over", CEILING_BYTES + 1),
            ("far over", CEILING_BYTES * 8),
        ] {
            let past = send(
                &router,
                row.method,
                &row.uri,
                "application/json",
                body_of(&row.build, bytes),
                &[],
            )
            .await;
            assert_eq!(
                (past.status, past.error_code()),
                (TOO_LARGE_STATUS, TOO_LARGE_CODE.to_string()),
                "case {:?} {over} the ceiling: expected {TOO_LARGE_STATUS} {TOO_LARGE_CODE}, \
                 got {} {}",
                row.case,
                past.status,
                text(&past)
            );
            let expected = too_large_message(row.operation);
            assert_eq!(
                message(&past),
                expected,
                "case {:?} {over} the ceiling: expected the message {expected:?}, got {:?}",
                row.case,
                message(&past)
            );
        }
    }

    // Nothing the refused requests carried was stored: no alias was created, and the function
    // the rows addressed carries none of the environment they tried to write.
    let aliases = json_call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/aliases"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        aliases.status,
        200,
        "the alias listing must answer 200, got {} {}",
        aliases.status,
        text(&aliases)
    );
    assert!(
        !String::from_utf8_lossy(&aliases.body).contains("ceiling-alias"),
        "a refused create must have minted no alias, got {}",
        text(&aliases)
    );
    let configuration = json_call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/configuration"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        configuration.string("FunctionArn"),
        Some(function_arn(FUNCTION)),
        "the function the rows addressed must still be the one created, got {}",
        text(&configuration)
    );
    assert!(
        !String::from_utf8_lossy(&configuration.body).contains("\"BIG\""),
        "a refused update must have stored no environment, got {}",
        text(&configuration)
    );
}
