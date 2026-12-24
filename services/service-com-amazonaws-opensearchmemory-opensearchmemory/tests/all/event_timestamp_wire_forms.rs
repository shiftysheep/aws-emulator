// SPDX-License-Identifier: CC0-1.0

//! The INPUT direction of this model's `date-time` timestamp members: what instant the
//! service reads when a client states one.
//!
//! The rule under test: a timestamp member whose model declares
//! `@timestampFormat("date-time")` is read off the JSON wire as the RFC 3339 date-time
//! STRING the model declares — at whatever sub-second precision the text carries — and names
//! the instant that text names, never the protocol's default epoch-seconds reading. A
//! request that states such an instant is a valid request, so it is served and stored rather
//! than refused.
//!
//! The members this covers on the event plane are `CreateEventInput$eventTimestamp` and
//! `ListEventsInput$eventTimestampAfter` / `$eventTimestampBefore`
//! (`smithy_query(query="operation",operation="CreateEvent,ListEvents")`: each targets
//! `EventTimestamp`, which carries the `date-time` trait). The OUTPUT direction of the same
//! rule, and the list of members it holds for, are pinned by `tests/all/update_memory.rs`.
//!
//! Nothing here waits on the clock: the `CREATING` -> `ACTIVE` move the store owes is
//! brought due through the store itself, which is what the clock reaching the stored due
//! instant does.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor every event below belongs to.
const ACTOR: &str = "agent-a";

/// The session every event below belongs to. A NAMED session is what the listing cases
/// scope to, and what makes a `clientToken` replay comparable.
const SESSION: &str = "session-one";

/// `2026-01-01T00:00:00Z` in epoch milliseconds — the instant most rows below state in one
/// rendering or another, and the base the listing case steps away from.
const BASE_MILLIS: i64 = 1_767_225_600_000;

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4 credential
        // scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, operation: &str, body: Value) -> Call {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call {
            status,
            body,
            error_type_header,
        }
    }

    /// Bring the status move the clock owes due, the way the passage of time would: the due
    /// instant lives on the record, so moving it into the past is exactly what the clock
    /// reaching it does.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// A freshly created, `ACTIVE` space named `name`.
    async fn active_space_id(&self, case: &str, name: &str) -> String {
        let created = self.call("CreateSpace", json!({"name": name})).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// The instant the STORE holds for an event, in the epoch milliseconds the records use:
    /// what the service read off the wire, read back from where it was written rather than
    /// from the answer it rendered.
    fn stored_millis(&self, space_id: &str, event_id: &str) -> Option<i64> {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(space_id)
            .and_then(|space| space.events.get(event_id))
            .map(|event| event.event_timestamp_millis)
    }

    /// `CreateEvent` at the stated instant, in [`SESSION`].
    async fn create_event(&self, space_id: &str, timestamp: &str, text: &str) -> Call {
        self.call(
            "CreateEvent",
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": SESSION,
                "infer": false,
                "eventTimestamp": timestamp,
                "payload": conversational_payload(text),
            }),
        )
        .await
    }
}

impl Call {
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            self.status, self.body
        );
        &self.body
    }

    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// A `conversational` payload carrying one turn — the payload form the event plane's cases
/// use, so what each row below varies is the timestamp and nothing else.
fn conversational_payload(text: &str) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": "USER", "content": {"text": text}}]
    }}}}})
}

/// One rendering of an instant, and the instant it names.
struct Row {
    case: &'static str,
    /// The text the client sends for the `date-time` member.
    sent: &'static str,
    /// The epoch milliseconds that text names, which is what the store must hold.
    expected_millis: i64,
}

/// The renderings a client puts on the wire for a `date-time` member, each naming an instant
/// this table states independently.
///
/// Source: Smithy's `date-time` format is RFC 3339 section 5.6 `date-time` at the `Z`
/// offset, whose `time-secfrac` group is optional and of any width — which is what every
/// generated SDK writes for such a member. The rows therefore differ along the width of that
/// group and along the era of the instant (the epoch itself, a leap-day instant, a past and
/// a far-future one). The store keeps instants in milliseconds, so a finer group is read to
/// its nearest millisecond.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the whole second",
            sent: "2026-01-01T00:00:00Z",
            expected_millis: BASE_MILLIS,
        },
        Row {
            case: "three fractional digits",
            sent: "2026-01-01T00:00:00.250Z",
            expected_millis: BASE_MILLIS + 250,
        },
        Row {
            case: "one fractional digit",
            sent: "2026-01-01T00:00:00.5Z",
            expected_millis: BASE_MILLIS + 500,
        },
        Row {
            case: "six fractional digits, read to the nearest millisecond",
            sent: "2026-01-01T00:00:00.123456Z",
            expected_millis: BASE_MILLIS + 123,
        },
        Row {
            case: "the epoch itself",
            sent: "1970-01-01T00:00:00Z",
            expected_millis: 0,
        },
        Row {
            case: "an instant years before the base",
            sent: "2019-07-04T12:34:56Z",
            expected_millis: 1_562_243_696_000,
        },
        Row {
            case: "a leap-day instant",
            sent: "2028-02-29T12:00:00Z",
            expected_millis: 1_835_438_400_000,
        },
        Row {
            case: "a far-future instant",
            sent: "2099-12-31T23:59:59.999Z",
            expected_millis: 4_102_444_799_999,
        },
    ]
}

/// Every rendering of a `date-time` a client sends for `eventTimestamp` is served, and names
/// the instant its text names — in the store, in the answer, and in a later read of the
/// event.
#[tokio::test]
async fn create_event_reads_the_date_time_string_it_is_sent() {
    let emulator = Emulator::new();
    let space_id = emulator.active_space_id("setup", "timestamp forms").await;

    for row in rows() {
        let case = row.case;
        let created = emulator.create_event(&space_id, row.sent, case).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: a request stating the instant {:?} is valid and must be served, \
             got HTTP {} {:?} {:?} with body {}",
            row.sent,
            created.status,
            created.code(),
            created.message(),
            created.body
        );

        let detail = created.ok(case)["event"].clone();
        let event_id = detail["eventId"].as_str().unwrap_or_default().to_string();
        let stored = emulator.stored_millis(&space_id, &event_id);
        assert_eq!(
            stored,
            Some(row.expected_millis),
            "case {case:?}: the service must store the instant {:?} names, expected {} ms, got \
             {stored:?}",
            row.sent,
            row.expected_millis
        );

        // The answer reports the stored instant as the date-time STRING the model declares,
        // and that text, sent back for the same member, names the same instant: the member
        // reads what it writes, whatever width the service renders the fraction at.
        let Some(answered) = detail["eventTimestamp"].as_str().map(str::to_string) else {
            panic!(
                "case {case:?}: eventTimestamp must be answered as a date-time string, got \
                 {detail}"
            );
        };
        let round_trip = emulator.create_event(&space_id, &answered, case).await;
        let round_trip_id = round_trip.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let round_trip_millis = emulator.stored_millis(&space_id, &round_trip_id);
        assert_eq!(
            round_trip_millis,
            Some(row.expected_millis),
            "case {case:?}: the answered text {answered:?} must name the same instant when it \
             is sent back, expected {} ms, got {round_trip_millis:?}",
            row.expected_millis
        );

        // And the read path reports the same text for the same record.
        let read_back = emulator
            .call(
                "GetEvent",
                json!({"spaceId": space_id, "eventId": event_id}),
            )
            .await;
        assert_eq!(
            read_back.ok(case)["event"]["eventTimestamp"].as_str(),
            Some(answered.as_str()),
            "case {case:?}: GetEvent must report the stored instant in the same form, got {}",
            read_back.body
        );
    }
}

/// The same reading on `ListEvents`' own `date-time` members: a window stated as date-time
/// strings selects the events whose instant falls inside it.
#[tokio::test]
async fn the_list_events_window_reads_date_time_strings() {
    let emulator = Emulator::new();
    let space_id = emulator.active_space_id("setup", "timestamp window").await;

    // Three events a minute apart, submitted in an order that is not their time order, so
    // only the stated instants can decide which the listing answers.
    for (label, at) in [
        ("middle", "2026-01-01T00:01:00Z"),
        ("last", "2026-01-01T00:02:00Z"),
        ("first", "2026-01-01T00:00:00Z"),
    ] {
        emulator.create_event(&space_id, at, label).await.ok(label);
    }

    // Each row states a window holding the middle minute alone: a window of whole seconds,
    // one whose bounds carry a fractional group, and one whose bounds ARE that instant —
    // "Inclusive lower bound on eventTimestamp" and "Inclusive upper bound", so a bound
    // equal to the instant holds it.
    let windows = [
        (
            "a window of whole seconds",
            "2026-01-01T00:00:30Z",
            "2026-01-01T00:01:30Z",
        ),
        (
            "a window whose bounds carry fractional seconds",
            "2026-01-01T00:00:59.999Z",
            "2026-01-01T00:01:00.001Z",
        ),
        (
            "a window closed on the instant itself",
            "2026-01-01T00:01:00Z",
            "2026-01-01T00:01:00Z",
        ),
    ];
    for (case, after, before) in windows {
        let listed = emulator
            .call(
                "ListEvents",
                json!({
                    "spaceId": space_id,
                    "actorId": ACTOR,
                    "sessionId": SESSION,
                    "eventTimestampAfter": after,
                    "eventTimestampBefore": before,
                }),
            )
            .await;
        let events = listed.ok(case)["events"].clone();
        let texts: Vec<String> = events
            .as_array()
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|event| event["eventTimestamp"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            texts.as_slice(),
            ["2026-01-01T00:01:00Z".to_string()].as_slice(),
            "case {case:?}: the window must hold the one event of the middle minute, got \
             {events}"
        );
    }
}

/// The reading is the `date-time` FORM's, not "any text is an instant": text that is no
/// date-time is still a client fault, which is what keeps the rule above from describing a
/// parser that accepts anything.
#[tokio::test]
async fn text_that_is_no_date_time_is_refused() {
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space_id("setup", "timestamp refusals")
        .await;

    // One row per way the text misses the form: not a date at all, a month past the
    // calendar, a date with no time, a human rendering, and an empty string.
    for case in [
        "not-a-timestamp",
        "2026-13-01T00:00:00Z",
        "2026-01-01",
        "Thu, 01 Jan 2026 00:00:00 GMT",
        "",
    ] {
        let refused = emulator.create_event(&space_id, case, "refused").await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            (wire_http_status(400), "ValidationException"),
            "case {case:?}: text that names no instant must be refused as a client fault, got \
             HTTP {} {:?} with body {}",
            refused.status,
            refused.code(),
            refused.body
        );
    }

    // Nothing any of those refusals carried was written.
    let state = osm_state::service_state(&*emulator.engine).expect("the service state");
    let stored = state
        .lock()
        .spaces
        .get(&space_id)
        .map(|space| space.events.len())
        .unwrap_or_default();
    assert_eq!(
        stored, 0,
        "case \"refused\": a refused CreateEvent writes nothing, the space holds {stored} events"
    );
}
