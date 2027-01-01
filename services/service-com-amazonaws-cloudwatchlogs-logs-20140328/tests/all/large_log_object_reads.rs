// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT `GetLogObject` answers for a large log object's pointer.
//!
//! The rules under test, over the objects the OTLP ingestion makes
//! (`crate::otlp_credentials_and_large_log_objects` covers how a record is split into them):
//!
//! 1. an object holds the WHOLE field the record carried, and the stream frames it closed by a
//!    line terminator, so a reader gets the field as the client logged it and not the remainder
//!    the stored event does not carry;
//! 2. an object is served only to a read that ASKS for the unmasked fields: a read that did not
//!    ask is answered as a read of an object that is not there;
//! 3. a pointer whose LOG GROUP has been deleted addresses nothing afterwards — the objects are
//!    parts of that group's events — so the read is refused as an object that is not there,
//!    while another group's pointers keep resolving;
//! 4. a value that is no log object pointer of this service's at all is a parameter in a form
//!    the operation does not take, which is a different refusal from a read of something that
//!    is not there;
//! 5. once the pointer HAS resolved, the read is decided against the caller's identity-based
//!    policies as `logs:GetLogObject` on the log group whose event the object is part of.
//!
//! Each case drives the surface the way a client does — a `POST` through the router that mounts
//! the service, the object fetched off the `vnd.amazon.eventstream` body an SDK decodes — and
//! every pointer comes from an ingestion this suite performed, so an answer that is not
//! computed from the shared store cannot pass.

use serde_json::{json, Value};

use crate::delivery_identity_authorization::{assumed_role, statement, Emulator};
use crate::harness::{now_ms, REGION};
use crate::http_ingestion_endpoints::{api_key, ingestible_group, stored, LOGS_API_KEY_SERVICE};
use crate::live_tail_sessions::decode_frames;

/// The path the OpenTelemetry form is served at, and the headers a client names its destination
/// in. Stated here independently of the crate under test.
const OTLP_PATH: &str = "/v1/logs";
const LOG_GROUP_HEADER: &str = "x-aws-log-group";
const LOG_STREAM_HEADER: &str = "x-aws-log-stream";

/// The log stream every record below is ingested into.
const STREAM: &str = "stream";

/// The largest single log event CloudWatch Logs holds. Source: `PutLogEvents` — "Each log event
/// can be no larger than 1 MB." Stated here independently of the crate under test.
const MAX_LOG_EVENT_BYTES: usize = 1_048_576;

/// What a TRUNCATED field closes with in the stored event.
const TRUNCATION_MARK: &str = "...[TRUNCATED]";

/// Nanoseconds in one millisecond, the factor between the unit an OTLP record states its instant
/// in and the one a log event's timestamp is counted in.
const NANOS_PER_MILLI: i64 = 1_000_000;

/// The modelled error codes the rules name.
const INVALID_PARAMETER: &str = "InvalidParameterException";
const NOT_FOUND: &str = "ResourceNotFoundException";
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The whole sentences the two refusals carry. Written out here, not read from the crate, so a
/// change of either wording fails this suite.
const OBJECT_NOT_FOUND: &str = "The requested log object could not be found.";
const POINTER_NOT_ISSUED: &str = "Invalid log object pointer format.";

/// A SigV4 `Authorization` header, as a client that signs its reads sends one.
fn sigv4_credential() -> String {
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/logs/aws4_request, \
     SignedHeaders=host, Signature=0123456789abcdef"
        .to_string()
}

/// One OTLP logs export document carrying one record whose body is `body`.
fn export_document(at_ms: i64, body: &str) -> String {
    json!({
        "resourceLogs": [{
            "scopeLogs": [{
                "logRecords": [{
                    "timeUnixNano": (at_ms * NANOS_PER_MILLI).to_string(),
                    "body": {"stringValue": body},
                    "attributes": [],
                }],
            }],
        }],
    })
    .to_string()
}

/// Ingest one record whose body is `field` into a bearer-enabled group named `group`, and answer
/// the `logObjectPointer` the stored event's reference field carries.
///
/// `writer` names the IAM user the API key is issued to, which IAM holds to its own name class.
async fn ingested_object(
    aws: &Emulator,
    case: &str,
    group: &str,
    writer: &str,
    field: &str,
) -> String {
    let key = api_key(aws, writer, LOGS_API_KEY_SERVICE).await;
    ingestible_group(aws, group, STREAM, None).await;
    let request = http::Request::builder()
        .method("POST")
        .uri(OTLP_PATH)
        .header("content-type", "application/json")
        .header(LOG_GROUP_HEADER, group)
        .header(LOG_STREAM_HEADER, STREAM)
        .header("authorization", format!("Bearer {}", key.secret))
        .body(bytes::Bytes::from(export_document(
            now_ms() - 60 * 1_000,
            field,
        )))
        .expect("a well-formed export request");
    let (status, answered) = aws.answered(request).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: a record past the ceiling is split, not refused, got {status} with {:?}",
        String::from_utf8_lossy(&answered)
    );
    let read_back = stored(aws, group, STREAM).await;
    let [held] = &read_back[..] else {
        panic!("case {case:?}: expected the one record in the stream, got {read_back:?}");
    };
    let event: Value = serde_json::from_str(held)
        .unwrap_or_else(|error| panic!("case {case:?}: the stored record is JSON: {error}"));
    let kept = event
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the record holds text at body, got {event}"));
    assert!(
        kept.ends_with(TRUNCATION_MARK),
        "case {case:?}: the stored field says it was cut, got {} bytes",
        kept.len()
    );
    event
        .get("@ptr.$['body']")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the body carries a pointer, got {event}"))
        .to_string()
}

/// One `GetLogObject` read: the status, and either the refusal or the bytes the field stream
/// carried.
async fn read_object(
    aws: &Emulator,
    pointer: &str,
    unmask: Option<bool>,
) -> (u16, Value, bytes::Bytes) {
    let mut body = json!({"logObjectPointer": pointer});
    if let Some(unmask) = unmask {
        body["unmask"] = Value::Bool(unmask);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "Logs_20140328.GetLogObject")
        .header("authorization", sigv4_credential())
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed GetLogObject request");
    let (status, payload) = aws.answered(request).await;
    let parsed = serde_json::from_slice(&payload).unwrap_or(Value::Null);
    (status, parsed, payload)
}

/// The refusal a read answered: its error code and sentence.
fn refusal_of(case: &str, status: u16, parsed: &Value) -> (String, String) {
    assert_eq!(
        status, 400,
        "case {case:?}: a refused read is a client error, got {status} {parsed}"
    );
    (
        crate::harness::error_code(parsed),
        parsed
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// The bytes the field stream of a SERVED read carried, concatenated as an SDK's decoder reads
/// them: the `data` of every `fields` event, in order.
fn streamed(case: &str, payload: &bytes::Bytes) -> String {
    decode_frames(case, payload)
        .iter()
        .filter(|frame| frame.event_type == "fields")
        .map(|frame| {
            let data = frame
                .payload
                .get("data")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a fields event carries data, got {}", frame.payload)
                });
            let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data)
                .unwrap_or_else(|error| panic!("case {case:?}: a blob travels as base64: {error}"));
            String::from_utf8(bytes)
                .unwrap_or_else(|error| panic!("case {case:?}: the object is text: {error}"))
        })
        .collect()
}

/// RULE 1 and 2: the object holds the whole field, closed by the line terminator the stream
/// frames one with, and it is served only to a read that asks for the unmasked fields.
///
/// The rows span what the rule generalises over: how the request spells `unmask` — absent (the
/// member has a default, so an absent one is a third form of the same request), `false`, and
/// `true` — over fields that differ in SIZE, from one just past the ceiling to one several times
/// it.
#[tokio::test]
async fn an_object_is_served_whole_and_only_to_a_read_that_asks_for_the_unmasked_fields() {
    let aws = Emulator::new();

    // (case, the field the record carried)
    let fields: Vec<(&str, String)> = vec![
        (
            "a field one byte past the ceiling",
            "a".repeat(MAX_LOG_EVENT_BYTES + 1),
        ),
        (
            "a field half again the ceiling",
            "b".repeat(MAX_LOG_EVENT_BYTES + MAX_LOG_EVENT_BYTES / 2),
        ),
        (
            "a field three times the ceiling",
            "c".repeat(MAX_LOG_EVENT_BYTES * 3),
        ),
    ];
    // How the request spells `unmask`, and whether the object is served to it.
    let forms: [(&str, Option<bool>, bool); 3] = [
        ("absent", None, false),
        ("false", Some(false), false),
        ("true", Some(true), true),
    ];

    for (index, (case, field)) in fields.iter().enumerate() {
        let group = format!("/objects/served-{index}");
        let pointer = ingested_object(
            &aws,
            case,
            &group,
            &format!("objects-served-writer-{index}"),
            field,
        )
        .await;
        for (form, unmask, served) in forms {
            let scoped = format!("{case} with unmask {form}");
            let (status, parsed, payload) = read_object(&aws, &pointer, unmask).await;
            if !served {
                let answered = refusal_of(&scoped, status, &parsed);
                assert_eq!(
                    (answered.0.as_str(), answered.1.as_str()),
                    (NOT_FOUND, OBJECT_NOT_FOUND),
                    "case {scoped}: expected ({NOT_FOUND}, {OBJECT_NOT_FOUND:?}), got {answered:?}"
                );
                continue;
            }
            assert_eq!(
                status, 200,
                "case {scoped}: a read that asks is served, got {status} {parsed}"
            );
            let answered = streamed(&scoped, &payload);
            assert_eq!(
                answered,
                format!("{field}\n"),
                "case {scoped}: expected the whole field closed by the line terminator, got {} \
                 bytes against {}",
                answered.len(),
                field.len() + 1
            );
        }
    }
}

/// RULE 3 and 4: a pointer whose log group has been deleted addresses nothing afterwards,
/// another group's pointers keep resolving, and a value that is no pointer of this service's is
/// refused as a parameter in a form the operation does not take.
#[tokio::test]
async fn a_pointer_of_a_deleted_log_group_addresses_nothing() {
    let aws = Emulator::new();
    let field = "d".repeat(MAX_LOG_EVENT_BYTES + 4_096);
    let deleted = "/objects/deleted";
    let kept = "/objects/kept";
    let deleted_pointer =
        ingested_object(&aws, "the deleted group", deleted, "objects-deleted-writer", &field)
            .await;
    let kept_pointer =
        ingested_object(&aws, "the kept group", kept, "objects-kept-writer", &field).await;

    aws.ok("DeleteLogGroup", &json!({"logGroupName": deleted}))
        .await;

    // (case, the pointer presented, the refusal it answers)
    let rows: Vec<(&str, String, (&str, &str))> = vec![
        (
            "a pointer of the deleted group",
            deleted_pointer,
            (NOT_FOUND, OBJECT_NOT_FOUND),
        ),
        (
            "a token in no scheme of this service's",
            "not-a-pointer".to_string(),
            (INVALID_PARAMETER, POINTER_NOT_ISSUED),
        ),
        (
            "a reference-field spelling a client wrote itself",
            "@ptr.$['body']".to_string(),
            (INVALID_PARAMETER, POINTER_NOT_ISSUED),
        ),
    ];
    for (case, pointer, expected) in &rows {
        let (status, parsed, _payload) = read_object(&aws, pointer, Some(true)).await;
        let answered = refusal_of(case, status, &parsed);
        assert_eq!(
            (answered.0.as_str(), answered.1.as_str()),
            *expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
    }

    // The other group's object is untouched: deleting one group takes away its own pointers and
    // nothing else.
    let (status, parsed, payload) = read_object(&aws, &kept_pointer, Some(true)).await;
    assert_eq!(
        status, 200,
        "case the kept group: its object still resolves, got {status} {parsed}"
    );
    let answered = streamed("the kept group", &payload);
    assert_eq!(
        answered,
        format!("{field}\n"),
        "case the kept group: expected the whole field, got {} bytes",
        answered.len()
    );
}

/// RULE 5: a pointer that RESOLVES is decided against the caller's identity-based policies —
/// `logs:GetLogObject` on the log group whose event the object is part of — before any byte of
/// it is framed.
///
/// The rows span what the rule generalises over: the policies a caller may hold (none, a deny of
/// the action, a grant of it on every resource, a grant scoped to the group the object belongs
/// to, and a grant scoped to another group only).
#[tokio::test]
async fn a_resolved_pointer_is_decided_against_the_callers_policies() {
    let aws = Emulator::new();
    let field = "e".repeat(MAX_LOG_EVENT_BYTES + 4_096);
    let group = "/objects/authorized";
    let pointer =
        ingested_object(&aws, "the read's own group", group, "objects-auth-writer", &field).await;
    let account = engine::emulator_account_id();
    let group_arn = format!("arn:aws:logs:{REGION}:{account}:log-group:{group}");
    let other_arn = format!("arn:aws:logs:{REGION}:{account}:log-group:/objects/elsewhere");

    // (case, the policies the caller holds, whether the read is served)
    let callers: Vec<(&str, Vec<String>, bool)> = vec![
        ("a caller holding no policy at all", Vec::new(), false),
        (
            "a caller whose policy denies the action",
            vec![statement("Deny", "logs:GetLogObject", "*")],
            false,
        ),
        (
            "a caller granted the action on every resource",
            vec![statement("Allow", "logs:GetLogObject", "*")],
            true,
        ),
        (
            "a caller granted it on the group the object is part of",
            vec![statement("Allow", "logs:GetLogObject", &group_arn)],
            true,
        ),
        (
            "a caller granted it on another group only",
            vec![statement("Allow", "logs:GetLogObject", &other_arn)],
            false,
        ),
    ];

    for (index, (case, policies, served)) in callers.iter().enumerate() {
        let caller = assumed_role(&aws, &format!("log-object-reader-{index}"), policies).await;
        let (status, parsed) = aws
            .call_as(
                &caller.access_key_id,
                "GetLogObject",
                &json!({"logObjectPointer": pointer, "unmask": true}),
            )
            .await;
        if *served {
            assert_eq!(
                status, 200,
                "case {case:?}: the read is served to a caller the policies allow, got {status} \
                 {parsed}"
            );
            assert_eq!(
                parsed.get("__type"),
                None,
                "case {case:?}: a served read carries no error, got {parsed}"
            );
            continue;
        }
        let answered = refusal_of(case, status, &parsed);
        assert_eq!(
            answered.0.as_str(),
            ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {answered:?}"
        );
        assert!(
            answered.1.contains("logs:GetLogObject"),
            "case {case:?}: the refusal states the action it decided, got {answered:?}"
        );
    }
}
