// SPDX-License-Identifier: CC0-1.0

//! Which values of a member documented as "the ARN of the archive" name an ARCHIVE at all,
//! end to end over the wire (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.<Operation>`)
//! through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: a member documented as the ARN of an archive names an archive when
//! the ARN's resource TYPE is `archive` AND the name that segment carries is one an archive can
//! be called — `ArchiveName`'s grammar, `@length 1..48` over `^[\.\-_A-Za-z0-9]+$`
//! (`smithy_query(query="shape", shape="ArchiveName")`, written out below rather than imported
//! so a wrong constant in the implementation cannot make a row pass), the one namespace every
//! archive of every account is named in. A value addressing another resource kind, and one whose
//! `archive/` segment holds text no archive could be named, both name no archive of any account,
//! and both are refused as the PARAMETER they are — a `ValidationException` (HTTP 400) stating
//! what the member has to contain. Whether an archive of a well-formed NAME exists is the
//! account's answer, never the ARN's: that is an archive to create or to wait for rather than an
//! ARN built wrong. The modelled `@pattern`
//! of the member admits every row
//! (`^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$` constrains neither the
//! resource type nor the text after it), which is why this is the service's own check.
//!
//! The two operations that read such a member read it for different purposes: `ListReplays` is
//! a FILTER and answers an empty page for an archive it finds no replay of, while `StartReplay`
//! resolves the archive and reports a missing one by name.
//!
//! The rows span the class rather than one case: they differ in the LENGTH of the name (one
//! character, the published maximum, one past it, and a name padded until the whole value
//! reaches the member's own 1600-character bound), in the CHARACTERS it carries (the published
//! set, a space, a colon, a slash), and in the resource KIND the ARN addresses (an event bus, a
//! rule, a replay), over the two operations that read such a member.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for, and so the region segment of every ARN
/// these rows build.
const REGION: &str = "us-west-2";

/// The error code this service answers a refused input member under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `ArchiveName`'s modelled maximum, in characters
/// (`smithy_query(query="shape", shape="ArchiveName")`: `@length 1..48`).
const ARCHIVE_NAME_MAX: usize = 48;

/// The maximum the member itself declares, in characters
/// (`smithy_query(query="shape", shape="ArchiveArn")`: `@length 1..1600`).
const EVENT_SOURCE_ARN_MAX: usize = 1600;

/// What a refusal of a member that holds no archive ARN states.
const MUST_CONTAIN_AN_ARCHIVE_ARN: &str =
    "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.";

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

/// A bus and an archive on it; answers (bus ARN, archive name).
async fn given_archive(emulator: &Emulator) -> (String, String) {
    let (status, body) = call(
        emulator,
        "CreateEventBus",
        &json!({ "Name": "archive-arn-bus" }),
    )
    .await;
    assert_eq!(status, 200, "CreateEventBus answered {status} {body}");
    let bus_arn = body["EventBusArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no EventBusArn in {body}"))
        .to_string();

    let archive = "archive-arn-archive".to_string();
    let (status, body) = call(
        emulator,
        "CreateArchive",
        &json!({ "ArchiveName": archive, "EventSourceArn": bus_arn }),
    )
    .await;
    assert_eq!(status, 200, "CreateArchive answered {status} {body}");
    (bus_arn, archive)
}

/// A `StartReplay` of `source` onto `bus_arn`, under a name of this row's own.
async fn start_replay(
    emulator: &Emulator,
    name: &str,
    source: &str,
    bus_arn: &str,
) -> (u16, Value) {
    let now = epoch_now();
    call(
        emulator,
        "StartReplay",
        &json!({
            "ReplayName": name,
            "EventSourceArn": source,
            "EventStartTime": now - 3_600,
            "EventEndTime": now,
            "Destination": { "Arn": bus_arn },
        }),
    )
    .await
}

/// An `EventSourceArn` names an archive whenever its resource type is `archive` and the name
/// that segment carries is one an archive can be called: the account resolves such a name, so
/// one it holds no archive under is reported as the missing archive it is, while an ARN of
/// another resource kind — or one whose `archive/` segment holds text no archive could be named
/// — is refused as the parameter it is, by the listing that would have filtered on it and by
/// the replay that would have resolved it.
#[tokio::test]
async fn an_event_source_arn_names_the_archive_its_resource_segment_carries() {
    let emulator = emulator();
    let (bus_arn, archive) = given_archive(&emulator).await;

    let at_the_bound = "a".repeat(ARCHIVE_NAME_MAX);
    let past_the_bound = "a".repeat(ARCHIVE_NAME_MAX + 1);
    // A name padded until the WHOLE value sits exactly on the member's own length bound, so
    // the member's `@length` and its loose `@pattern` are both satisfied and what decides the
    // call is the resource segment and the name it carries.
    let prefix = events_arn("archive/");
    let at_the_member_bound = "p".repeat(EVENT_SOURCE_ARN_MAX - prefix.chars().count());

    // (case, the ARN's resource segment, the archive it names — `None` when it names none)
    let rows: [(&str, String, Option<&str>); 13] = [
        ("one character", "archive/a".to_string(), Some("a")),
        (
            "the published character set",
            "archive/a.b-c_D9".to_string(),
            Some("a.b-c_D9"),
        ),
        (
            "the published maximum",
            format!("archive/{at_the_bound}"),
            Some(at_the_bound.as_str()),
        ),
        (
            "one character past the published maximum, which names no archive at all",
            format!("archive/{past_the_bound}"),
            None,
        ),
        (
            "a name padded until the whole value sits on the member's length bound",
            format!("archive/{at_the_member_bound}"),
            None,
        ),
        (
            "a space in the name",
            "archive/two words".to_string(),
            None,
        ),
        ("a colon in the name", "archive/a:b".to_string(), None),
        ("a slash in the name", "archive/a/b".to_string(), None),
        (
            "an event bus ARN, which names no archive resource",
            "event-bus/archive-arn-bus".to_string(),
            None,
        ),
        (
            "a rule ARN, which names no archive resource either",
            "rule/archive-arn-bus/a-rule".to_string(),
            None,
        ),
        ("a replay ARN", "replay/a-replay".to_string(), None),
        (
            "a connection ARN",
            "connection/a-connection/abc123".to_string(),
            None,
        ),
        (
            "the archive's own name",
            format!("archive/{archive}"),
            Some(archive.as_str()),
        ),
    ];

    for (index, (case, resource, names)) in rows.iter().enumerate() {
        let source = events_arn(resource);

        // The listing FILTERS on such a member, so a value that names an archive is a filter
        // (an empty page, no replay having been started) and one that does not is refused.
        let (status, body) = call(
            &emulator,
            "ListReplays",
            &json!({ "EventSourceArn": source }),
        )
        .await;
        if names.is_some() {
            assert_eq!(
                (status, &body["Replays"]),
                (200, &json!([])),
                "case {case:?}: an archive ARN is a filter, got {status} {body}"
            );
        } else {
            assert_eq!(
                (status, error_code(&body), message(&body)),
                (400, VALIDATION_EXCEPTION, MUST_CONTAIN_AN_ARCHIVE_ARN),
                "case {case:?}: expected the archive-ARN requirement, got {status} {body}"
            );
        }

        // The replay RESOLVES it: a value that names an archive is answered about that
        // archive — by name when it is not there, and with a replay when it is — and one that
        // names none is refused in the listing's words.
        let (status, body) = start_replay(
            &emulator,
            &format!("archive-arn-row-{index}"),
            &source,
            &bus_arn,
        )
        .await;
        if *names == Some(archive.as_str()) {
            assert_eq!(
                status, 200,
                "case {case:?}: the account's own archive starts a replay, got {status} {body}"
            );
            continue;
        }
        let expected = match names {
            Some(name) => format!(
                "Parameter EventSourceArn is not valid. Reason: Archive {name} does not exist."
            ),
            None => MUST_CONTAIN_AN_ARCHIVE_ARN.to_string(),
        };
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (400, VALIDATION_EXCEPTION, expected.as_str()),
            "case {case:?}: expected {expected:?}, got {status} {body}"
        );

        // The refused call left no replay behind, whichever refusal it earned.
        let name = format!("archive-arn-row-{index}");
        let (status, body) = call(&emulator, "ListReplays", &json!({ "NamePrefix": name })).await;
        assert_eq!(
            (status, &body["Replays"]),
            (200, &json!([])),
            "case {case:?}: a refused StartReplay leaves nothing to list, got {status} {body}"
        );
    }
}

/// The CONTROL on the row that sits on the member's length bound: one character past it is
/// refused by the member's own declared maximum, which is the boundary's clause and not this
/// service's archive-ARN requirement.
#[tokio::test]
async fn an_event_source_arn_past_the_declared_maximum_is_refused_by_that_bound() {
    let emulator = emulator();
    let prefix = events_arn("archive/");
    let padding = "p".repeat(EVENT_SOURCE_ARN_MAX + 1 - prefix.chars().count());
    let source = format!("{prefix}{padding}");
    assert_eq!(
        source.chars().count(),
        EVENT_SOURCE_ARN_MAX + 1,
        "the row's value is one character past the declared maximum, got {} characters",
        source.chars().count()
    );

    let (status, body) = call(
        &emulator,
        "ListReplays",
        &json!({ "EventSourceArn": source }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, VALIDATION_EXCEPTION),
        "a value past the declared maximum: expected 400 {VALIDATION_EXCEPTION}, got {status} \
         {body}"
    );
    let stated = message(&body);
    let bound = format!("Member must have length less than or equal to {EVENT_SOURCE_ARN_MAX}");
    assert!(
        stated.contains(&bound),
        "a value past the declared maximum: expected the clause {bound:?}, got {stated:?}"
    );
}
