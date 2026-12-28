// SPDX-License-Identifier: CC0-1.0

//! The OUTPUT wire form of the event plane's `eventTimestamp`, including the instant the
//! SERVICE supplies when a request omits the member.
//!
//! The rule under test: a response member whose model resolves the `date-time` timestamp
//! format — declared on the member or on the timestamp shape it targets — is written to this
//! `awsJson1_0` wire as a quoted RFC-3339 date-time STRING, never as the epoch-seconds
//! NUMBER the protocol otherwise defaults to, and whatever named the instant: a value the
//! request carried, or the service's own clock where the request carried none.
//!
//! `smithy_query(query="shape",shape="EventTimestamp,EventDetail,Event,EventSummary")`: the
//! `EventTimestamp` shape carries `@timestampFormat("date-time")`, and
//! `EventDetail$eventTimestamp` (what `CreateEvent` answers, "the value supplied, or the time
//! the request was received"), `Event$eventTimestamp` (`GetEvent`, `BatchGetEvent`) and
//! `EventSummary$eventTimestamp` (`ListEvents`) each target it and each restate the format.
//! The correction that supplies the format the generated member schemas drop is taken once,
//! at this service's protocol seam, over `service::date_time_members::DATE_TIME_MEMBERS`;
//! `tests/all/update_memory.rs` re-derives that list from the model document, and
//! `tests/all/event_timestamp_wire_forms.rs` pins the INPUT direction of the same rule.
//! What this suite adds is the direction a client that states no instant sees: the projection
//! of a service-supplied instant, in each of the three shapes above.
//!
//! Nothing here waits on the clock: the `CREATING` -> `ACTIVE` move the store owes is brought
//! due through the store itself, and the instant a stored event carries is set on the record,
//! which is what the clock having been there leaves behind.

use std::sync::Arc;
use std::time::SystemTime;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor every event below belongs to.
const ACTOR: &str = "agent-a";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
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
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call { status, body }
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

    /// A freshly created, `ACTIVE` space.
    async fn active_space_id(&self, case: &str, name: &str) -> String {
        let created = self.call("CreateSpace", json!({"name": name})).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// `CreateEvent` in `session`, stating NO `eventTimestamp`, so the instant the answer
    /// reports is the one the service supplied.
    async fn create_event(&self, space_id: &str, session: &str, text: &str) -> Call {
        self.call(
            "CreateEvent",
            json!({
                "spaceId": space_id,
                "actorId": ACTOR,
                "sessionId": session,
                "infer": false,
                "payload": conversational_payload(text),
            }),
        )
        .await
    }

    /// The instant the STORE holds for an event, in the epoch milliseconds its records use.
    fn stored_millis(&self, space_id: &str, event_id: &str) -> Option<i64> {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(space_id)
            .and_then(|space| space.events.get(event_id))
            .map(|event| event.event_timestamp_millis)
    }

    /// Put the instant a stored event carries where a row needs it, which is what the clock
    /// having been at that instant when the event was received leaves behind.
    fn set_stored_millis(&self, space_id: &str, event_id: &str, millis: i64) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        let event = store
            .spaces
            .get_mut(space_id)
            .and_then(|space| space.events.get_mut(event_id))
            .expect("the stored event");
        event.event_timestamp_millis = millis;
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
}

/// A `conversational` payload carrying one turn — the payload form the event plane's cases
/// use, so what the rows below vary is the instant and nothing else.
fn conversational_payload(text: &str) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": "USER", "content": {"text": text}}]
    }}}}})
}

/// Every `eventTimestamp` member anywhere in a response body, with the JSON path it sits at —
/// so a projection this suite does not name by hand is still covered.
fn event_timestamps(value: &Value, path: &str, found: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let child = format!("{path}.{name}");
                if name == "eventTimestamp" {
                    found.push((child.clone(), member.clone()));
                }
                event_timestamps(member, &child, found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                event_timestamps(item, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// The instant every `eventTimestamp` of a body names, in epoch milliseconds, having first
/// insisted that each is the date-time STRING the model declares.
///
/// Reading the member as a string is the point: a numeric read is exactly the wire form this
/// suite pins against, and comparing a number with a number would pass quietly.
fn instants_of(case: &str, body: &Value) -> Vec<(String, i64)> {
    let mut found = Vec::new();
    event_timestamps(body, "$", &mut found);
    assert!(
        !found.is_empty(),
        "case {case:?}: the answer must carry an eventTimestamp, got {body}"
    );
    found
        .into_iter()
        .map(|(path, value)| {
            let rendered = value.as_str().unwrap_or_else(|| {
                panic!(
                    "case {case:?}: {path} must be the date-time string the model declares, got \
                     the JSON value {value}"
                )
            });
            let parsed = DateTime::from_str(rendered, Format::DateTime).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: {path} must be an RFC-3339 date-time, got {rendered:?} \
                     ({error})"
                )
            });
            (
                path,
                parsed.secs() * 1_000 + i64::from(parsed.subsec_nanos()) / 1_000_000,
            )
        })
        .collect()
}

/// One instant a stored event can carry, and the date-time text every projection of it must
/// report.
struct Row {
    case: &'static str,
    /// The instant the record holds, in the epoch milliseconds the store keeps.
    millis: i64,
    /// Its RFC-3339 rendering in UTC: the date and time at the `Z` offset, with the optional
    /// `time-secfrac` group present only where the instant has sub-second digits.
    expected: &'static str,
}

/// The instants a service-supplied `eventTimestamp` can name, each stated independently of
/// the renderer under test.
///
/// Source: Smithy's `date-time` format is RFC 3339 section 5.6 `date-time` at the `Z` offset,
/// whose `time-secfrac` group is optional. The rows therefore differ along the era of the
/// instant (the epoch itself, a past one, a leap-day one, a far-future one) and along whether
/// it falls on a whole second or carries a sub-second part — the shape of value a receive
/// time has.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the epoch itself",
            millis: 0,
            expected: "1970-01-01T00:00:00Z",
        },
        Row {
            case: "a whole second",
            millis: 1_767_225_600_000,
            expected: "2026-01-01T00:00:00Z",
        },
        Row {
            case: "a receive time carrying milliseconds",
            millis: 1_767_225_600_742,
            expected: "2026-01-01T00:00:00.742Z",
        },
        Row {
            case: "an instant years before the others",
            millis: 1_562_243_696_000,
            expected: "2019-07-04T12:34:56Z",
        },
        Row {
            case: "a leap-day instant",
            millis: 1_835_438_400_000,
            expected: "2028-02-29T12:00:00Z",
        },
        Row {
            case: "a far-future instant",
            millis: 4_102_444_799_999,
            expected: "2099-12-31T23:59:59.999Z",
        },
    ]
}

/// A client that states no `eventTimestamp` is answered the instant the service supplied, as
/// the date-time string the model declares — in the `CreateEvent` answer and in every later
/// projection of the same record.
#[tokio::test]
async fn a_service_supplied_event_timestamp_is_a_date_time_string() {
    let case = "receive-time";
    let emulator = Emulator::new();
    let space_id = emulator.active_space_id(case, "receive time").await;
    let session = "session-receive-time";

    let created = emulator
        .create_event(&space_id, session, "Booked the aisle seat.")
        .await;
    let detail = created.ok(case)["event"].clone();
    let event_id = detail["eventId"].as_str().unwrap_or_default().to_string();

    // What the answer reports is the instant the record holds, read off the store rather than
    // off a clock this test reads itself.
    let stored = emulator
        .stored_millis(&space_id, &event_id)
        .unwrap_or_else(|| panic!("case {case:?}: the event must be stored"));
    for (path, answered) in instants_of(case, created.ok(case)) {
        assert_eq!(
            answered, stored,
            "case {case:?}: {path} must name the instant the record holds, expected {stored} ms, \
             got {answered} ms"
        );
    }

    // The same record, through the two read projections.
    let read_back = emulator
        .call(
            "GetEvent",
            json!({"spaceId": space_id, "eventId": event_id}),
        )
        .await;
    for (path, answered) in instants_of(case, read_back.ok(case)) {
        assert_eq!(
            answered, stored,
            "case {case:?}: GetEvent's {path} must name the stored instant, expected {stored} ms, \
             got {answered} ms"
        );
    }

    let listed = emulator
        .call(
            "ListEvents",
            json!({"spaceId": space_id, "actorId": ACTOR, "sessionId": session}),
        )
        .await;
    for (path, answered) in instants_of(case, listed.ok(case)) {
        assert_eq!(
            answered, stored,
            "case {case:?}: ListEvents' {path} must name the stored instant, expected {stored} \
             ms, got {answered} ms"
        );
    }
}

/// Whatever instant the record holds, every projection of it renders the same date-time text:
/// the `CreateEvent` detail, the `GetEvent` event and the `ListEvents` summary.
#[tokio::test]
async fn every_event_projection_renders_the_stored_instant_as_the_same_text() {
    let emulator = Emulator::new();
    let space_id = emulator.active_space_id("setup", "stored instants").await;

    for row in rows() {
        let case = row.case;
        // One session per row, so the listing below holds exactly the row's own event.
        let session = format!("session-{}", row.millis);
        let created = emulator.create_event(&space_id, &session, case).await;
        let event_id = created.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        emulator.set_stored_millis(&space_id, &event_id, row.millis);

        let read_back = emulator
            .call(
                "GetEvent",
                json!({"spaceId": space_id, "eventId": event_id}),
            )
            .await;
        assert_eq!(
            read_back.ok(case)["event"]["eventTimestamp"].as_str(),
            Some(row.expected),
            "case {case:?}: GetEvent must report the stored instant as {:?}, got {}",
            row.expected,
            read_back.body
        );

        let listed = emulator
            .call(
                "ListEvents",
                json!({"spaceId": space_id, "actorId": ACTOR, "sessionId": session}),
            )
            .await;
        assert_eq!(
            listed.ok(case)["events"][0]["eventTimestamp"].as_str(),
            Some(row.expected),
            "case {case:?}: a listed summary must report it as {:?}, got {}",
            row.expected,
            listed.body
        );

        // And the text that renders is one the same member READS back as the same instant, so
        // a client can round-trip it into the listing's own window members.
        let windowed = emulator
            .call(
                "ListEvents",
                json!({
                    "spaceId": space_id,
                    "actorId": ACTOR,
                    "sessionId": session,
                    "eventTimestampAfter": row.expected,
                    "eventTimestampBefore": row.expected,
                }),
            )
            .await;
        let answered: Vec<i64> = instants_of(case, windowed.ok(case))
            .into_iter()
            .map(|(_, millis)| millis)
            .collect();
        assert_eq!(
            answered.as_slice(),
            [row.millis].as_slice(),
            "case {case:?}: a window closed on the answered text must hold the event it came \
             from, got {}",
            windowed.body
        );
    }
}
