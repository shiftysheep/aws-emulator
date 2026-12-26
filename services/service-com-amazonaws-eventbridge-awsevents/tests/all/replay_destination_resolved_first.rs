// SPDX-License-Identifier: CC0-1.0

//! WHICH resource a `StartReplay` that names two missing ones is answered about, end to end
//! over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`) through
//! the real `MultiServiceRouter`.
//!
//! The RULE asserted here: a replay is addressed to the event bus its events are re-published
//! onto, so that DESTINATION is resolved before the event source — a request naming a bus no
//! account of this Region holds is refused `ResourceNotFoundException` (HTTP 400) naming that
//! bus, whatever its `EventSourceArn` names. The archive refusal is kept for a request whose
//! destination bus exists.
//!
//! Why the order is observable: the two refusals are different ERROR CLASSES — the missing
//! bus is the resource-shaped error the model declares for this operation
//! (`smithy_query(query="operation", operation="StartReplay")` lists
//! `ResourceNotFoundException`), while an unusable `EventSourceArn` is a bad parameter — so a
//! client branching on the error type, or an operator reading the sentence, is pointed at the
//! resource that is actually missing.
//!
//! The rows span the class rather than one case: they differ in what the `EventSourceArn`
//! beside the missing destination carries (an archive that does not exist, the account's own
//! archive, and an ARN that names no archive resource at all) and in the bus the destination
//! names, and they carry the two controls — an existing destination over a missing archive,
//! and an existing destination over the real one — beside them.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for, and so the region segment of every ARN
/// these rows build.
const REGION: &str = "eu-west-1";

/// The error code this service answers a refused input member under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code this operation answers a resource that is not there with.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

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

/// This emulator's account id — the account segment of every ARN it mints.
fn account() -> &'static str {
    engine::emulator_account_id()
}

/// An ARN of this service in the region every row is signed for.
fn events_arn(resource: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:{resource}", account())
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

/// A bus and an archive on it; answers (bus name, bus ARN, archive name, archive ARN).
async fn given_archive(emulator: &Emulator) -> (String, String, String, String) {
    let bus = "replay-destination-bus".to_string();
    let (status, body) = call(emulator, "CreateEventBus", &json!({ "Name": bus })).await;
    assert_eq!(status, 200, "CreateEventBus answered {status} {body}");
    let bus_arn = body["EventBusArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no EventBusArn in {body}"))
        .to_string();

    let archive = "replay-destination-archive".to_string();
    let (status, body) = call(
        emulator,
        "CreateArchive",
        &json!({ "ArchiveName": archive, "EventSourceArn": bus_arn }),
    )
    .await;
    assert_eq!(status, 200, "CreateArchive answered {status} {body}");
    let archive_arn = body["ArchiveArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no ArchiveArn in {body}"))
        .to_string();
    (bus, bus_arn, archive, archive_arn)
}

/// What one row expects of the refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The destination bus is not there, which is the resource-shaped error.
    MissingBus,
    /// The destination exists and the event source cannot be used, which is a bad parameter.
    BadEventSource,
    /// Both resources are there and the replay starts.
    Started,
}

/// The destination event bus is resolved BEFORE the event source: a destination that does not
/// exist is reported as the missing bus it is, whatever the `EventSourceArn` carries.
#[tokio::test]
async fn a_replay_is_answered_about_its_destination_before_its_event_source() {
    let emulator = emulator();
    let (bus, bus_arn, archive, archive_arn) = given_archive(&emulator).await;
    let missing_bus = "no-such-bus";
    let missing_bus_arn = events_arn(&format!("event-bus/{missing_bus}"));
    let other_missing_bus = "another-bus-that-is-not-there";
    let other_missing_bus_arn = events_arn(&format!("event-bus/{other_missing_bus}"));
    let missing_archive = format!("{archive}-does-not-exist");
    let missing_archive_arn = events_arn(&format!("archive/{missing_archive}"));
    // An ARN of this service that names no archive resource at all, which the event-source
    // member is refused for only once a destination that exists has been resolved.
    let rule_arn = events_arn("rule/a-rule");

    // (case, the destination bus's name and ARN, the EventSourceArn, what is expected)
    let rows: [(&str, &str, &str, &str, Expected); 5] = [
        (
            "a destination that does not exist, over an archive that does not exist either",
            missing_bus,
            missing_bus_arn.as_str(),
            missing_archive_arn.as_str(),
            Expected::MissingBus,
        ),
        (
            "a destination that does not exist, over the account's own archive",
            missing_bus,
            missing_bus_arn.as_str(),
            archive_arn.as_str(),
            Expected::MissingBus,
        ),
        (
            "another destination that does not exist, over an ARN that names no archive",
            other_missing_bus,
            other_missing_bus_arn.as_str(),
            rule_arn.as_str(),
            Expected::MissingBus,
        ),
        (
            "a destination that exists, over an archive that does not",
            bus.as_str(),
            bus_arn.as_str(),
            missing_archive_arn.as_str(),
            Expected::BadEventSource,
        ),
        (
            "a destination that exists, over the archive it holds",
            bus.as_str(),
            bus_arn.as_str(),
            archive_arn.as_str(),
            Expected::Started,
        ),
    ];

    for (index, (case, destination, destination_arn, source, expected)) in
        rows.into_iter().enumerate()
    {
        let now = epoch_now();
        let name = format!("destination-row-{index}");
        let (status, body) = call(
            &emulator,
            "StartReplay",
            &json!({
                "ReplayName": name,
                "EventSourceArn": source,
                "EventStartTime": now - 3_600,
                "EventEndTime": now,
                "Destination": { "Arn": destination_arn },
            }),
        )
        .await;
        match expected {
            Expected::MissingBus => {
                let sentence = format!("Event bus {destination} does not exist.");
                assert_eq!(
                    (status, error_code(&body), message(&body)),
                    (400, RESOURCE_NOT_FOUND, sentence.as_str()),
                    "case {case:?}: expected 400 {RESOURCE_NOT_FOUND} {sentence:?}, got {status} \
                     {body}"
                );
            }
            Expected::BadEventSource => {
                let sentence = format!(
                    "Parameter EventSourceArn is not valid. Reason: Archive {missing_archive} \
                     does not exist."
                );
                assert_eq!(
                    (status, error_code(&body), message(&body)),
                    (400, VALIDATION_EXCEPTION, sentence.as_str()),
                    "case {case:?}: expected 400 {VALIDATION_EXCEPTION} {sentence:?}, got \
                     {status} {body}"
                );
            }
            Expected::Started => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the replay to start, got {status} {body}"
                );
            }
        }

        // A refused call leaves no replay behind, under either refusal.
        if expected != Expected::Started {
            let (status, read) = call(
                &emulator,
                "DescribeReplay",
                &json!({ "ReplayName": name }),
            )
            .await;
            assert_eq!(
                (status, error_code(&read)),
                (400, RESOURCE_NOT_FOUND),
                "case {case:?}: a refused replay is not there to read, got {status} {read}"
            );
        }
    }
}
