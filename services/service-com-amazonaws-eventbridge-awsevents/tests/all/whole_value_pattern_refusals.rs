// SPDX-License-Identifier: CC0-1.0

//! A member's modelled `@pattern` held to the WHOLE submitted value, end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through the real
//! `MultiServiceRouter`.
//!
//! The RULE asserted here: a member's `@pattern` is a requirement the submitted value has to
//! account for END TO END, decided at the request boundary before any resource the request
//! names is resolved. The expression this model writes for a description is a dot repetition
//! (`.*`, `smithy_query(query="shape", shape="ReplayDescription,ApiDestinationDescription,\
//! ArchiveDescription,ConnectionDescription")`), and a `.` matches every character except a
//! line terminator — so a description carrying one does NOT account for its whole value and is
//! refused `ValidationException` (HTTP 400) over the constraint-clause template, quoting the
//! description the request carried and the expression as this service publishes it.
//!
//! Two things follow and are asserted here: the refusal comes BEFORE the handler's own
//! resource lookup, so a request whose description carries a terminator is never answered
//! about an archive or an api-destination that does not exist; and such a description is never
//! STORED, so a resource the refused call named reads back exactly as it was.
//!
//! The rows span the class rather than one case: they differ in the OPERATION (creates,
//! updates and the replay, over four description shapes), in WHERE the terminator sits (the
//! start of the value, inside it, its end, and the terminator as the whole value) and in how
//! many it carries. The terminator every row uses is the line feed, the one character both the
//! expression's own grammar and every engine behind it exclude from a `.`.
//!
//! Two CONTROLS keep the rule from being read as "a description may not carry one": a
//! description carrying a TAB — whitespace, but no line terminator — is admitted and stored,
//! and a description whose shape declares NO expression at all (`EventBusDescription`, which
//! is `@length 0..512` with no `@pattern`) carries a line feed into the store and reads back
//! with it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-east-2";

/// The error code this service answers a refused input member under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The expression this model declares for a description, as the model spells it
/// (`smithy_query(query="shape", shape="ApiDestinationDescription")`), written out here rather
/// than imported so a wrong constant in the implementation cannot make a row pass.
const DESCRIPTION_PATTERN: &str = ".*";

/// The endpoint the api-destination rows are pointed at.
const INVOCATION_ENDPOINT: &str = "https://example.com/hook";

struct Emulator {
    router: MultiServiceRouter,
}

fn emulator() -> Emulator {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    Emulator { router }
}

async fn call(emulator: &Emulator, operation: &str, body: &Value) -> (u16, Value) {
    let credential = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("events.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"))
        .header(
            "authorization",
            format!("AWS4-HMAC-SHA256 Credential={credential}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code (`__type`) without its namespace; the empty string on a success.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The `message` an error body carries.
fn message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Epoch seconds now, which is what an `awsJson1_1` time stamp carries.
fn epoch_now() -> i64 {
    ::aws_smithy_types::DateTime::from(::std::time::SystemTime::now()).secs()
}

/// The whole message a refusal of `description` must carry: the envelope over one clause
/// naming the value that was rejected, the member path it sat at and the expression it failed.
fn expected_message(description: &str) -> String {
    format!(
        "1 validation error detected: Value '{description}' at 'description' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {DESCRIPTION_PATTERN}"
    )
}

/// The resources the rows are made against: a bus, an archive on it, a connection and an
/// api-destination through that connection.
struct Fixtures {
    bus_arn: String,
    archive: String,
    archive_arn: String,
    connection: String,
    connection_arn: String,
    destination: String,
}

/// The description every fixture is created with, which a refused call must leave untouched.
const ORIGINAL_DESCRIPTION: &str = "the description a refused call must not change";

async fn given_fixtures(emulator: &Emulator) -> Fixtures {
    let (status, body) = call(
        emulator,
        "CreateEventBus",
        &json!({ "Name": "whole-value-bus" }),
    )
    .await;
    assert_eq!(status, 200, "CreateEventBus answered {status} {body}");
    let bus_arn = body["EventBusArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no EventBusArn in {body}"))
        .to_string();

    let archive = "whole-value-archive".to_string();
    let (status, body) = call(
        emulator,
        "CreateArchive",
        &json!({
            "ArchiveName": archive,
            "EventSourceArn": bus_arn,
            "Description": ORIGINAL_DESCRIPTION,
        }),
    )
    .await;
    assert_eq!(status, 200, "CreateArchive answered {status} {body}");
    let archive_arn = body["ArchiveArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no ArchiveArn in {body}"))
        .to_string();

    let connection = "whole-value-connection".to_string();
    let (status, body) = call(
        emulator,
        "CreateConnection",
        &json!({
            "Name": connection,
            "Description": ORIGINAL_DESCRIPTION,
            "AuthorizationType": "API_KEY",
            "AuthParameters": {
                "ApiKeyAuthParameters": { "ApiKeyName": "x-api-key", "ApiKeyValue": "sekrit" },
            },
        }),
    )
    .await;
    assert_eq!(status, 200, "CreateConnection answered {status} {body}");
    let connection_arn = body["ConnectionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no ConnectionArn in {body}"))
        .to_string();

    let destination = "whole-value-destination".to_string();
    let (status, body) = call(
        emulator,
        "CreateApiDestination",
        &json!({
            "Name": destination,
            "Description": ORIGINAL_DESCRIPTION,
            "ConnectionArn": connection_arn,
            "InvocationEndpoint": INVOCATION_ENDPOINT,
            "HttpMethod": "POST",
        }),
    )
    .await;
    assert_eq!(status, 200, "CreateApiDestination answered {status} {body}");

    Fixtures {
        bus_arn,
        archive,
        archive_arn,
        connection,
        connection_arn,
        destination,
    }
}

/// One request of `operation` carrying `description`, with every OTHER member of it
/// acceptable, so what a row decides is the description alone. `label` keeps the name a
/// create would mint unique to its row.
fn request(operation: &str, description: &str, label: &str, fixtures: &Fixtures) -> Value {
    let now = epoch_now();
    match operation {
        "CreateArchive" => json!({
            "ArchiveName": format!("a{label}"),
            "EventSourceArn": fixtures.bus_arn,
            "Description": description,
        }),
        "UpdateArchive" => json!({
            "ArchiveName": fixtures.archive,
            "Description": description,
        }),
        "CreateConnection" => json!({
            "Name": format!("c{label}"),
            "Description": description,
            "AuthorizationType": "API_KEY",
            "AuthParameters": {
                "ApiKeyAuthParameters": { "ApiKeyName": "x-api-key", "ApiKeyValue": "sekrit" },
            },
        }),
        "UpdateConnection" => json!({
            "Name": fixtures.connection,
            "Description": description,
        }),
        "CreateApiDestination" => json!({
            "Name": format!("d{label}"),
            "Description": description,
            "ConnectionArn": fixtures.connection_arn,
            "InvocationEndpoint": INVOCATION_ENDPOINT,
            "HttpMethod": "POST",
        }),
        "UpdateApiDestination" => json!({
            "Name": fixtures.destination,
            "Description": description,
        }),
        "StartReplay" => json!({
            "ReplayName": format!("r{label}"),
            "Description": description,
            "EventSourceArn": fixtures.archive_arn,
            "EventStartTime": now - 3_600,
            "EventEndTime": now,
            "Destination": { "Arn": fixtures.bus_arn },
        }),
        other => panic!("no request is written for {other}"),
    }
}

/// A description that does not account for its whole value is refused at the boundary,
/// whichever operation carries it and wherever the terminator sits.
#[tokio::test]
async fn a_description_carrying_a_line_terminator_is_refused_by_its_expression() {
    let emulator = emulator();
    let fixtures = given_fixtures(&emulator).await;

    // (case, the operation, the description the request carries)
    let rows: [(&str, &str, &str); 8] = [
        (
            "CreateArchive, the terminator inside the value",
            "CreateArchive",
            "first line\nsecond line",
        ),
        (
            "UpdateArchive, the terminator at the end of the value",
            "UpdateArchive",
            "ends with a terminator\n",
        ),
        (
            "CreateConnection, the terminator at the start of the value",
            "CreateConnection",
            "\nstarts with a terminator",
        ),
        (
            "UpdateConnection, the terminator as the whole value",
            "UpdateConnection",
            "\n",
        ),
        (
            "CreateApiDestination, two terminators",
            "CreateApiDestination",
            "one\ntwo\nthree",
        ),
        (
            "UpdateApiDestination, the terminator inside the value",
            "UpdateApiDestination",
            "Forwards order events.\nSecond line.",
        ),
        (
            "StartReplay, the terminator inside the value",
            "StartReplay",
            "first line\nsecond line",
        ),
        (
            "StartReplay, the terminator at the end of the value",
            "StartReplay",
            "replayed\n",
        ),
    ];

    for (index, (case, operation, description)) in rows.into_iter().enumerate() {
        let body = request(operation, description, &format!("row{index}"), &fixtures);
        let (status, answered) = call(&emulator, operation, &body).await;
        let expected = expected_message(description);
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (400, VALIDATION_EXCEPTION, expected.as_str()),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION} {expected:?}, got {status} \
             {answered}"
        );
    }

    // Nothing a refused call named was changed: the fixtures keep the description they were
    // created with, and the replay the refused `StartReplay` would have started is not there.
    let (status, read) = call(
        &emulator,
        "DescribeApiDestination",
        &json!({ "Name": fixtures.destination }),
    )
    .await;
    assert_eq!(
        (status, read["Description"].as_str()),
        (200, Some(ORIGINAL_DESCRIPTION)),
        "a refused update leaves the api-destination's description as it was, got {status} \
         {read}"
    );
    let (status, read) = call(
        &emulator,
        "DescribeArchive",
        &json!({ "ArchiveName": fixtures.archive }),
    )
    .await;
    assert_eq!(
        (status, read["Description"].as_str()),
        (200, Some(ORIGINAL_DESCRIPTION)),
        "a refused update leaves the archive's description as it was, got {status} {read}"
    );
    let (status, read) = call(
        &emulator,
        "ListReplays",
        &json!({ "NamePrefix": "rrow" }),
    )
    .await;
    assert_eq!(
        (status, &read["Replays"]),
        (200, &json!([])),
        "a refused StartReplay starts no replay, got {status} {read}"
    );
}

/// The refusal is taken at the request BOUNDARY, so it outranks the handler's own resource
/// lookup: a request whose description carries a terminator is answered about the description
/// even when the resource it names does not exist.
#[tokio::test]
async fn the_expression_is_decided_before_the_handlers_resource_lookup() {
    let emulator = emulator();
    let fixtures = given_fixtures(&emulator).await;
    let description = "first line\nsecond line";
    let expected = expected_message(description);

    // (case, the operation, the request naming a resource that does not exist)
    let rows: [(&str, &str, Value); 2] = [
        (
            "UpdateApiDestination naming an api-destination that does not exist",
            "UpdateApiDestination",
            json!({ "Name": "no-such-destination", "Description": description }),
        ),
        (
            "StartReplay naming an archive that does not exist",
            "StartReplay",
            json!({
                "ReplayName": "boundary-before-lookup",
                "Description": description,
                "EventSourceArn": format!("{}-does-not-exist", fixtures.archive_arn),
                "EventStartTime": epoch_now() - 3_600,
                "EventEndTime": epoch_now(),
                "Destination": { "Arn": fixtures.bus_arn },
            }),
        ),
    ];

    for (case, operation, body) in rows {
        let (status, answered) = call(&emulator, operation, &body).await;
        assert_eq!(
            (status, error_code(&answered), message(&answered)),
            (400, VALIDATION_EXCEPTION, expected.as_str()),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION} {expected:?}, got {status} \
             {answered}"
        );
    }
}

/// The CONTROLS: what the rule does NOT refuse. A description carrying a tab — whitespace that
/// is no line terminator — is admitted and stored, and a description whose shape declares no
/// expression at all carries a line feed into the store and reads back with it.
#[tokio::test]
async fn a_value_the_declared_expression_accounts_for_is_stored_as_submitted() {
    let emulator = emulator();
    let fixtures = given_fixtures(&emulator).await;

    let with_a_tab = "first part\tsecond part";
    let (status, body) = call(
        &emulator,
        "UpdateApiDestination",
        &json!({ "Name": fixtures.destination, "Description": with_a_tab }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a tab is no line terminator, so the update is accepted, got {status} {body}"
    );
    let (status, read) = call(
        &emulator,
        "DescribeApiDestination",
        &json!({ "Name": fixtures.destination }),
    )
    .await;
    assert_eq!(
        (status, read["Description"].as_str()),
        (200, Some(with_a_tab)),
        "the accepted description is stored as submitted, got {status} {read}"
    );

    // `EventBusDescription` declares no `@pattern`
    // (`smithy_query(query="operation", operation="CreateEventBus")`), so the requirement this
    // suite is about does not reach it at all.
    let across_lines = "first line\nsecond line";
    let (status, body) = call(
        &emulator,
        "CreateEventBus",
        &json!({ "Name": "unpatterned-description-bus", "Description": across_lines }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a description whose shape declares no expression is accepted, got {status} {body}"
    );
    let (status, read) = call(
        &emulator,
        "DescribeEventBus",
        &json!({ "Name": "unpatterned-description-bus" }),
    )
    .await;
    assert_eq!(
        (status, read["Description"].as_str()),
        (200, Some(across_lines)),
        "the bus description is stored as submitted, got {status} {read}"
    );
}
