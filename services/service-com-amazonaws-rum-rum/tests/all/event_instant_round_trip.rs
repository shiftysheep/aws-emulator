// SPDX-License-Identifier: CC0-1.0

//! The INSTANT a delivered `RumEvent` occurred at, as the data plane persists it.
//!
//! The rule under test: a `@required` instant a client delivered is persisted in the unit a
//! RUM event document carries it in — `event_timestamp`, MILLISECONDS since the epoch, the
//! same unit `TimeRange`'s bounds are expressed in — so every event `PutRumEvents`
//! acknowledges is reported by `GetAppMonitorData` for a time range covering it, and only
//! for such a range, and the copy stored in CloudWatch Logs still says when the event
//! occurred. `RumEvent$timestamp` travels as the epoch seconds restJson1 carries a
//! `Timestamp` as and carries no `@range`, so an instant whose millisecond count no `i64`
//! can hold is one a client may send, and it is placed at the nearest instant one can hold
//! rather than wrapping onto the other side of the epoch.
//!
//! The rows span what the rule generalises over — the value of the instant: an ordinary
//! one, the epoch, the second before it, each end of the range RFC 3339 can spell, one
//! second past each end, instants far outside that range in both directions, instants whose
//! millisecond count saturates an `i64` in both directions, and one carrying a subsecond
//! part.
//!
//! The second half of the suite pins the SOURCE of each instant the document carries, over
//! events whose occurrence instant is nowhere near the moment their batch is received. The
//! document carries TWO instants from two sources: `event_timestamp` is the one the
//! delivering client supplied for THAT event, which the receipt clock never reaches, while
//! the `log_stream` instant beside it is the one the SERVICE measured when the batch
//! arrived, which no member of the request reaches. An event whose instant is years before
//! (or after) the moment its batch arrives is therefore reported by a window covering the
//! instant SUPPLIED and by no window that covers only the moment of receipt, two deliveries
//! of the one event report the one supplied `event_timestamp`, and every delivery's
//! `log_stream` is the moment that delivery arrived — never the instant any of its events
//! says it occurred at. The batch's own `BatchId` is pinned beside them, for the same
//! reason: it is the caller's value and is echoed, not minted.
//!
//! The last case states the same rule PER EVENT rather than per delivery: a client that
//! buffers a session's events and flushes them in ONE call delivers several events whose own
//! instants differ from each other and from the moment of the flush, so the instant is a
//! property of the EVENT and not of the batch it travelled in. Every event of one such flush
//! is reported at its own instant, each is selected by a window covering that instant alone,
//! none of them is selected by a window covering only the moment of the flush, and all of
//! them carry the ONE `log_stream` instant of the delivery that carried them.
//!
//! One table closes the gap those leave: they all deliver instants decades from any run's
//! clock, where the two instants of the document could not be confused, while the ordinary
//! web client uploads SECONDS after the interaction it reports. Its rows differ in that
//! distance alone — one second to an hour — and each is reported at the instant it was
//! supplied at, is selected by a window covering that instant, and is selected by NO window
//! that begins at the first instant its delivery can have been received at, however little
//! the two instants differ by.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_rum_rum::state::rum_event::receipt_instant;

use crate::authorization::{Emulator, ACCOUNT_KEY};

/// One instant a batch delivers, and what the stored (and reported, and copied) document
/// must then carry for it.
struct Row {
    case: &'static str,
    /// `RumEvent$timestamp` as the wire carries it: seconds since the epoch, which is the
    /// form restJson1 carries a `Timestamp` in. An unconstrained `@required` timestamp
    /// (`smithy_query(query="shape", shape="RumEvent")` gives its `timestamp` member no
    /// `@range`), so every value below is one a client may send.
    delivered: Value,
    /// The `event_timestamp` the stored document must carry: the delivered instant in
    /// MILLISECONDS since the epoch, saturated at the bound of the type that carries it
    /// where no `i64` holds that many milliseconds.
    stored_millis: i64,
    /// Whether the millisecond count saturated, which is the one case where a window can
    /// no longer be placed one millisecond outside the event: every instant past the
    /// bound lands on the same one.
    saturated: bool,
}

impl Row {
    /// This row's event id.
    fn event_id(&self, index: usize) -> String {
        event_id(index)
    }

    /// This row's event as `PutRumEvents` carries it.
    fn event(&self, index: usize) -> Value {
        event_at(&event_id(index), &self.delivered)
    }
}

/// The event id of the row at `index`: 36 characters matching `RumEvent$id`'s pattern
/// `^[a-fA-F0-9]{8}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{4}-[a-fA-F0-9]{12}$`. ONE
/// definition, so every table in this suite delivers ids of the one shape.
fn event_id(index: usize) -> String {
    format!("{index:08x}-1234-4234-8234-123456789012")
}

/// One event carrying `id` and the occurrence instant `timestamp`, as `PutRumEvents` carries
/// it: the ONE event builder this suite's tables deliver through, so a row differs from
/// another only in the instant under test.
fn event_at(id: &str, timestamp: &Value) -> Value {
    json!({
        "id": id,
        "timestamp": timestamp.clone(),
        "type": "com.amazon.rum.page_view_event",
        "details": "{\"pageId\":\"/home\"}",
    })
}

/// The instants every case delivers.
///
/// The bounds of the renderable range are the RFC 3339 grammar's own: `date-fullyear =
/// 4DIGIT` over a calendar whose first year is 0001, so the first instant it can spell is
/// `0001-01-01T00:00:00Z` and the last is `9999-12-31T23:59:59Z`. Each bound is a row, and
/// so is the second just outside it; the last rows are instants so far from the epoch that
/// their millisecond count saturates an `i64`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an ordinary instant",
            delivered: json!(1_704_067_200_i64),
            stored_millis: 1_704_067_200_000,
            saturated: false,
        },
        Row {
            case: "the epoch itself",
            delivered: json!(0_i64),
            stored_millis: 0,
            saturated: false,
        },
        Row {
            case: "the second before the epoch",
            delivered: json!(-1_i64),
            stored_millis: -1_000,
            saturated: false,
        },
        Row {
            case: "the first instant RFC 3339 can spell",
            delivered: json!(-62_135_596_800_i64),
            stored_millis: -62_135_596_800_000,
            saturated: false,
        },
        Row {
            case: "one second before the first instant RFC 3339 can spell",
            delivered: json!(-62_135_596_801_i64),
            stored_millis: -62_135_596_801_000,
            saturated: false,
        },
        Row {
            case: "the last instant RFC 3339 can spell",
            delivered: json!(253_402_300_799_i64),
            stored_millis: 253_402_300_799_000,
            saturated: false,
        },
        Row {
            case: "one second past the last instant RFC 3339 can spell",
            delivered: json!(253_402_300_800_i64),
            stored_millis: 253_402_300_800_000,
            saturated: false,
        },
        Row {
            case: "an instant far past every year RFC 3339 can spell",
            delivered: json!(99_999_999_999_999_i64),
            stored_millis: 99_999_999_999_999_000,
            saturated: false,
        },
        Row {
            case: "an instant far before every year RFC 3339 can spell",
            delivered: json!(-99_999_999_999_999_i64),
            stored_millis: -99_999_999_999_999_000,
            saturated: false,
        },
        Row {
            case: "an instant whose millisecond count saturates past the epoch",
            delivered: json!(10_000_000_000_000_000_i64),
            stored_millis: i64::MAX,
            saturated: true,
        },
        Row {
            case: "an instant whose millisecond count saturates before the epoch",
            delivered: json!(-10_000_000_000_000_000_i64),
            stored_millis: i64::MIN,
            saturated: true,
        },
        Row {
            case: "an instant carrying a subsecond part",
            delivered: json!(1_704_067_200.25_f64),
            stored_millis: 1_704_067_200_250,
            saturated: false,
        },
    ]
}

/// One batch carrying `events`, for the monitor whose minted id is `monitor_id`.
fn batch(batch_id: &str, monitor: &str, monitor_id: &str, events: Vec<Value>) -> Value {
    json!({
        "BatchId": batch_id,
        "AppMonitorDetails": {"name": monitor, "id": monitor_id, "version": "1.0.0"},
        "UserDetails": {
            "userId": "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee",
            "sessionId": SESSION,
        },
        "RumEvents": Value::Array(events),
    })
}

/// The one session every batch below is collected from, which is also the log stream its
/// copies accumulate in.
const SESSION: &str = "ffffffff-eeee-4ddd-8ccc-bbbbbbbbbbbb";

/// Deliver one batch, asserting the data plane accepted it.
async fn deliver(emulator: &Emulator, case: &str, monitor_id: &str, body: Value) {
    let reply = emulator
        .rum(
            ACCOUNT_KEY,
            "POST",
            &format!("/appmonitors/{monitor_id}/"),
            Some(body),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected PutRumEvents to answer 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
}

/// The events `GetAppMonitorData` reports for `monitor` over `time_range`, each as the
/// document it is reported as.
async fn collected(emulator: &Emulator, case: &str, monitor: &str, time_range: Value) -> Vec<Value> {
    let reply = emulator
        .rum(
            ACCOUNT_KEY,
            "POST",
            &format!("/appmonitor/{monitor}/data"),
            Some(json!({"TimeRange": time_range})),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected GetAppMonitorData to answer 200, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply.json(case)["Events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            let text = entry.as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a reported event must be a JSON string, got {entry}")
            });
            serde_json::from_str(text).unwrap_or_else(|error| {
                panic!("case {case:?}: a reported event must be a JSON document, got {text:?} ({error})")
            })
        })
        .collect()
}

/// The narrowest window that covers an event at `millis`.
///
/// Both of `TimeRange`'s bounds are inclusive, so a positive instant is asked for by the
/// single millisecond it falls in. `Before` is modelled `@default(0)` and documented "If
/// you omit this, the time range extends to the time that this operation is performed", so
/// an instant at or before the epoch is asked for by its `After` alone: a `Before` of zero
/// is that default, which stands for now.
fn window_covering(millis: i64) -> Value {
    if millis > 0 {
        json!({"After": millis, "Before": millis})
    } else {
        json!({"After": millis})
    }
}

/// A window that starts one millisecond AFTER an event at `millis`, which therefore covers
/// it nowhere.
fn window_after(millis: i64) -> Value {
    json!({"After": millis.saturating_add(1)})
}

#[tokio::test]
async fn every_delivered_instant_is_stored_and_reported_as_the_instant_delivered() {
    let emulator = Emulator::new();
    for (index, row) in rows().iter().enumerate() {
        // One monitor per row, so the window a row asks for selects from its own event
        // only: two rows' instants can be one second apart.
        let monitor = format!("instant-{index}");
        let monitor_id = emulator.create_monitor(&monitor).await;
        deliver(
            &emulator,
            row.case,
            &monitor_id,
            batch(
                "11111111-2222-4333-8444-555555555555",
                &monitor,
                &monitor_id,
                vec![row.event(index)],
            ),
        )
        .await;

        let reported = collected(
            &emulator,
            row.case,
            &monitor,
            window_covering(row.stored_millis),
        )
        .await;
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: the window covering the delivered instant must report the one \
             accepted event, got {reported:?}",
            row.case
        );
        assert_eq!(
            reported[0]["event_id"].as_str(),
            Some(row.event_id(index).as_str()),
            "case {:?}: expected the accepted event to be reported, got {:?}",
            row.case,
            reported[0]
        );
        assert_eq!(
            reported[0]["event_timestamp"].as_i64(),
            Some(row.stored_millis),
            "case {:?}: expected the reported document to carry the delivered instant as {} \
             milliseconds since the epoch, got {:?}",
            row.case,
            row.stored_millis,
            reported[0]["event_timestamp"]
        );

        // A window that starts past the event covers it nowhere — except for an instant
        // whose millisecond count saturated, where there IS no instant past it to ask
        // from.
        if !row.saturated {
            let outside =
                collected(&emulator, row.case, &monitor, window_after(row.stored_millis)).await;
            assert!(
                outside.is_empty(),
                "case {:?}: a window starting after the delivered instant must report \
                 nothing, got {outside:?}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn every_delivered_instant_reaches_the_cloudwatch_logs_copy() {
    let emulator = Emulator::new();
    let monitor = "instant-copies";
    let created = emulator
        .rum(
            ACCOUNT_KEY,
            "POST",
            "/appmonitor",
            Some(json!({
                "Name": monitor,
                "Domain": "example.com",
                "CwLogEnabled": true,
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case \"setup\": expected CreateAppMonitor to answer 200, got {} {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let monitor_id = created.json("setup")["Id"]
        .as_str()
        .expect("CreateAppMonitor must answer an Id")
        .to_string();

    // One batch carrying every row's instant: the copies are one log event per delivered
    // event, in delivery order.
    let rows = rows();
    let events: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| row.event(index))
        .collect();
    deliver(
        &emulator,
        "the copies",
        &monitor_id,
        batch(
            "22222222-2222-4333-8444-555555555555",
            monitor,
            &monitor_id,
            events,
        ),
    )
    .await;

    // The group the copies land in is the one RUM ADVERTISES for this monitor: part of
    // that name is chosen by the service, so it is read off the response rather than
    // rebuilt from the monitor's name.
    let read = emulator
        .rum(ACCOUNT_KEY, "GET", &format!("/appmonitor/{monitor}"), None)
        .await;
    let advertised = read.json("the copies");
    let log_group = advertised["AppMonitor"]["DataStorage"]["CwLog"]["CwLogGroup"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case \"the copies\": expected GetAppMonitor to advertise a CwLogGroup, got \
                 {advertised}"
            )
        })
        .to_string();

    let (status, body) = emulator
        .logs(
            "GetLogEvents",
            &json!({
                "logGroupName": log_group,
                "logStreamName": SESSION,
                "startFromHead": true,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"the copies\": expected GetLogEvents to answer 200, got {status} {body}"
    );
    let copies: Vec<Value> = body["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|event| {
            let message = event["message"].as_str().unwrap_or_else(|| {
                panic!("case \"the copies\": a log event must carry a message, got {event}")
            });
            serde_json::from_str(message).unwrap_or_else(|error| {
                panic!("case \"the copies\": a copy must be a JSON document, got {message:?} ({error})")
            })
        })
        .collect();
    assert_eq!(
        copies.len(),
        rows.len(),
        "case \"the copies\": expected one copy per delivered event, got {copies:?}"
    );
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(
            copies[index]["event_id"].as_str(),
            Some(row.event_id(index).as_str()),
            "case {:?}: expected the copies in delivery order, got {:?}",
            row.case,
            copies[index]
        );
        assert_eq!(
            copies[index]["event_timestamp"].as_i64(),
            Some(row.stored_millis),
            "case {:?}: expected the copy to carry the delivered instant as {} milliseconds \
             since the epoch, got {:?}",
            row.case,
            row.stored_millis,
            copies[index]["event_timestamp"]
        );
    }
}

/// How many milliseconds one second is: the scale `event_timestamp` is on, while the
/// `log_stream` instant beside it carries whole seconds.
const MILLIS_PER_SECOND: i64 = 1_000;

/// How far outside the pair of clock readings a case takes around its own delivery that
/// delivery's receipt instant may still fall, in seconds.
///
/// The readings come from the same clock the service stamps the batch from, so the instant
/// is between them whatever the host is doing; the slack only keeps a case off any boundary
/// (a reading taken in a different second from the stamp), and every occurrence instant a row
/// delivers sits decades away, so no amount of slack can make a case pass by accident.
const RECEIPT_SLACK_SECONDS: i64 = 600;

/// One event whose occurrence instant sits far from the moment its batch is received.
///
/// Its own table rather than more columns on [`Row`]: that one varies the VALUE of the
/// instant (the unit it is carried in and the bounds it saturates at), while these rows vary
/// the DIRECTION and distance from the moment of receipt, which is what tells the instant the
/// client supplied apart from the one the service received the batch at — and a saturated
/// instant, which `Row` needs, has no window past it to ask the exclusion question with.
struct BackDated {
    case: &'static str,
    /// `RumEvent$timestamp` as the wire carries it: the epoch seconds restJson1 carries a
    /// `Timestamp` as.
    delivered: Value,
    /// The document's `event_timestamp`: that instant in epoch milliseconds.
    millis: i64,
    /// The whole seconds that instant falls in, which the document must NOT report as the
    /// moment the batch was received.
    seconds: i64,
    /// Whether the instant is BEFORE the moment the batch is received. Every row below sits
    /// decades from any run's clock, so this is a property of the row rather than of when
    /// the suite runs.
    before_receipt: bool,
}

/// The occurrence instants the rows deliver: a decade before the batch is received, the
/// epoch, a day before it, one carrying a subsecond part, and one far after the batch is
/// received — so the rows span both directions away from the receipt moment and both sides
/// of the epoch.
fn back_dated() -> Vec<BackDated> {
    vec![
        BackDated {
            // 2015-01-01T00:00:00Z.
            case: "a decade before the batch is received",
            delivered: json!(1_420_070_400_i64),
            millis: 1_420_070_400_000,
            seconds: 1_420_070_400,
            before_receipt: true,
        },
        BackDated {
            case: "the epoch itself",
            delivered: json!(0_i64),
            millis: 0,
            seconds: 0,
            before_receipt: true,
        },
        BackDated {
            case: "a day before the epoch",
            delivered: json!(-86_400_i64),
            millis: -86_400_000,
            seconds: -86_400,
            before_receipt: true,
        },
        BackDated {
            case: "an instant carrying a subsecond part",
            delivered: json!(1_420_070_400.5_f64),
            millis: 1_420_070_400_500,
            seconds: 1_420_070_400,
            before_receipt: true,
        },
        BackDated {
            // 2100-01-01T00:00:00Z: a client whose own clock runs ahead of the service's.
            case: "an instant far after the batch is received",
            delivered: json!(4_102_444_800_i64),
            millis: 4_102_444_800_000,
            seconds: 4_102_444_800,
            before_receipt: false,
        },
    ]
}

/// A window that covers the moment the batch was received but NOT the instant the client
/// supplied for the event.
///
/// For an instant before that moment it is the window that starts one millisecond after the
/// event and extends to the instant the query runs at ([`window_after`]); for one after it,
/// it starts at the epoch and ends at that same instant, which is still before the event.
fn window_excluding(millis: i64, before_receipt: bool) -> Value {
    if before_receipt {
        window_after(millis)
    } else {
        json!({"After": 0})
    }
}

/// The whole seconds the `log_stream` instant of `document` carries, asserting it is the
/// `{seconds, nanos}` structure that field carries an instant as. A member the document does
/// not carry as an integer is no instant at all, so it fails the case rather than reading as
/// zero.
fn log_stream_seconds(case: &str, document: &Value) -> i64 {
    let half = |member: &str| {
        document["log_stream"][member].as_i64().unwrap_or_else(|| {
            panic!(
                "case {case:?}: the log_stream instant must carry {member} as an integer, got \
                 {}",
                document["log_stream"]
            )
        })
    };
    // Both halves are read, so a document carrying only one of them fails the case. The
    // subsecond half is zero: the recorded document reports the receipt instant at
    // whole-second resolution.
    assert_eq!(
        half("nanos"),
        0,
        "case {case:?}: expected the receipt instant at whole-second resolution, got {}",
        document["log_stream"]
    );
    half("seconds")
}

/// Now, in whole seconds since the epoch: a reading of the SAME clock the service stamps a
/// delivery's receipt instant from, taken either side of a delivery to bound it.
fn now_seconds() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("a clock at or after the epoch")
            .as_secs(),
    )
    .expect("an instant an i64 can hold")
}

#[tokio::test]
async fn the_reported_instants_are_the_supplied_occurrence_instant_not_the_receipt_clock() {
    let emulator = Emulator::new();
    let batch_id = "33333333-2222-4333-8444-555555555555";
    for (index, row) in back_dated().iter().enumerate() {
        // One monitor per row, so each window selects from that row's event alone.
        let monitor = format!("occurrence-{index}");
        let monitor_id = emulator.create_monitor(&monitor).await;
        let event_id = event_id(index);
        // The delivery is bracketed by two readings of the clock the service stamps its
        // receipt instant from, so the moment of receipt is known to the case without it
        // depending on how long anything takes.
        let received_from = now_seconds();
        deliver(
            &emulator,
            row.case,
            &monitor_id,
            batch(
                batch_id,
                &monitor,
                &monitor_id,
                vec![event_at(&event_id, &row.delivered)],
            ),
        )
        .await;
        let received_to = now_seconds();

        // The window covering the instant the CLIENT supplied reports the event, and the
        // document places it at that instant on both of the scales it carries it on.
        let reported = collected(&emulator, row.case, &monitor, window_covering(row.millis)).await;
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: the window covering the supplied instant must report the one \
             accepted event, got {reported:?}",
            row.case
        );
        let document = &reported[0];
        assert_eq!(
            document["event_id"].as_str(),
            Some(event_id.as_str()),
            "case {:?}: expected the accepted event to be reported, got {document}",
            row.case
        );
        assert_eq!(
            document["event_timestamp"].as_i64(),
            Some(row.millis),
            "case {:?}: expected event_timestamp to be the supplied instant as {} \
             milliseconds since the epoch, got {:?}",
            row.case,
            row.millis,
            document["event_timestamp"]
        );
        // And the OTHER instant the document carries is the service's own: the moment this
        // delivery arrived, which is inside the pair of clock readings around it and is not
        // the instant the client said the event occurred at.
        let receipt = log_stream_seconds(row.case, document);
        assert!(
            (received_from - RECEIPT_SLACK_SECONDS..=received_to + RECEIPT_SLACK_SECONDS)
                .contains(&receipt),
            "case {:?}: expected the log_stream instant to be the moment the batch was \
             received, inside {}..={}, got {} ({})",
            row.case,
            received_from - RECEIPT_SLACK_SECONDS,
            received_to + RECEIPT_SLACK_SECONDS,
            receipt,
            document["log_stream"]
        );
        assert_ne!(
            receipt, row.seconds,
            "case {:?}: the log_stream instant is the moment of RECEIPT, so it must not be \
             the instant the client supplied for the event, got {}",
            row.case, document["log_stream"]
        );
        assert_ne!(
            receipt.saturating_mul(MILLIS_PER_SECOND),
            document["event_timestamp"].as_i64().unwrap_or_default(),
            "case {:?}: the document's two instants come from two sources, so the receipt \
             instant must not be reported as the event's own, got {document}",
            row.case
        );
        // The batch's own identifier is the caller's too: echoed, not minted.
        assert_eq!(
            document["batch_id"].as_str(),
            Some(batch_id),
            "case {:?}: expected the document to carry the BatchId the call delivered, got \
             {document}",
            row.case
        );

        // And a window that covers the moment the batch was RECEIVED, but not the instant
        // the client supplied, reports nothing: the receipt clock stamped neither member.
        let outside = collected(
            &emulator,
            row.case,
            &monitor,
            window_excluding(row.millis, row.before_receipt),
        )
        .await;
        assert!(
            outside.is_empty(),
            "case {:?}: a window covering the moment of receipt but not the supplied \
             instant must report nothing, got {outside:?}",
            row.case
        );

        // Reading it again reports the same document: a read replays what was stored
        // instead of re-deriving any instant at the moment it runs.
        let again = collected(&emulator, row.case, &monitor, window_covering(row.millis)).await;
        assert_eq!(
            again, reported,
            "case {:?}: expected a second read to report the same document, got {again:?} \
             after {reported:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn two_deliveries_of_one_event_report_the_one_supplied_instant() {
    let emulator = Emulator::new();
    // 2015-01-01T00:00:00Z: decades from any run's clock, so neither delivery can be
    // mistaken for it.
    let supplied_seconds = 1_420_070_400_i64;
    let supplied = json!(supplied_seconds);
    let supplied_millis = supplied_seconds * MILLIS_PER_SECOND;
    let event_id = "0000beef-2234-4234-8234-123456789012";

    // The SAME event — one id, one instant — delivered twice: in a batch of its own to a
    // monitor of its own, created and written one after the other, so the two deliveries
    // are received at different moments.
    let mut reported: Vec<(&str, Value, i64, i64, i64)> = Vec::new();
    for (case, monitor, batch_id) in [
        (
            "the first delivery",
            "repeated-first",
            "44444444-2222-4333-8444-555555555555",
        ),
        (
            "the second delivery",
            "repeated-second",
            "55555555-2222-4333-8444-555555555555",
        ),
    ] {
        let monitor_id = emulator.create_monitor(monitor).await;
        let received_from = now_seconds();
        deliver(
            &emulator,
            case,
            &monitor_id,
            batch(
                batch_id,
                monitor,
                &monitor_id,
                vec![event_at(event_id, &supplied)],
            ),
        )
        .await;
        let received_to = now_seconds();
        let documents = collected(&emulator, case, monitor, window_covering(supplied_millis)).await;
        assert_eq!(
            documents.len(),
            1,
            "case {case:?}: the window covering the supplied instant must report the one \
             accepted event, got {documents:?}"
        );
        assert_eq!(
            documents[0]["event_timestamp"].as_i64(),
            Some(supplied_millis),
            "case {case:?}: expected event_timestamp to be the supplied instant as \
             {supplied_millis} milliseconds since the epoch, got {:?}",
            documents[0]["event_timestamp"]
        );
        reported.push((
            case,
            documents[0]["event_timestamp"].clone(),
            log_stream_seconds(case, &documents[0]),
            received_from,
            received_to,
        ));
    }

    let (first_case, first_millis, first_receipt, first_from, first_to) = &reported[0];
    let (second_case, second_millis, second_receipt, second_from, second_to) = &reported[1];
    assert_eq!(
        first_millis, second_millis,
        "case {first_case:?} vs {second_case:?}: the instant is the event's, so two \
         deliveries of it must report one event_timestamp, got {first_millis} and \
         {second_millis}"
    );
    // The OTHER instant is each delivery's own moment of receipt, so each is inside the
    // readings taken around THAT delivery rather than around the other one.
    for (case, receipt, from, to) in [
        (first_case, first_receipt, first_from, first_to),
        (second_case, second_receipt, second_from, second_to),
    ] {
        assert!(
            (from - RECEIPT_SLACK_SECONDS..=to + RECEIPT_SLACK_SECONDS).contains(receipt),
            "case {case:?}: expected the log_stream instant to be the moment THIS delivery \
             was received, inside {}..={}, got {receipt}",
            from - RECEIPT_SLACK_SECONDS,
            to + RECEIPT_SLACK_SECONDS
        );
        assert_ne!(
            *receipt, supplied_seconds,
            "case {case:?}: the log_stream instant is the moment of receipt, not the instant \
             the client supplied, got {receipt}"
        );
    }
}

/// One event of a buffered session, as the flush that delivers it carries it and as the
/// read must then report it.
///
/// Its own table rather than more rows on [`BackDated`]: those rows each travel in a
/// delivery of their own, while these all travel in ONE delivery, which is what tells an
/// instant carried per EVENT apart from one carried per batch.
struct Buffered {
    case: &'static str,
    /// `RumEvent$timestamp` as the wire carries it: the epoch seconds restJson1 carries a
    /// `Timestamp` as.
    delivered: Value,
    /// The document's `event_timestamp`: that instant in epoch milliseconds.
    millis: i64,
}

/// The events one flush of a buffered session carries: instants a decade and a year before
/// the flush, one of those carrying a subsecond part, one before the epoch, and one a
/// client's clock placed ahead of the flush — so the events of the one batch differ from
/// each other in distance, in direction and in the side of the epoch they fall on, and every
/// one of them is decades from any run's clock.
///
/// No instant here is the epoch itself: `TimeRange$Before` is modelled `@default(0)` and
/// documented "If you omit this, the time range extends to the time that this operation is
/// performed", so a window ENDING at the epoch cannot be asked for, and this table's rows are
/// each asked for by the one instant they fall on ([`only_covering`]).
fn buffered() -> Vec<Buffered> {
    vec![
        Buffered {
            // 2015-01-01T00:00:00Z.
            case: "the oldest event still in the buffer",
            delivered: json!(1_420_070_400_i64),
            millis: 1_420_070_400_000,
        },
        Buffered {
            // 2016-01-01T00:00:00Z.
            case: "an event a year later in the same session",
            delivered: json!(1_451_606_400_i64),
            millis: 1_451_606_400_000,
        },
        Buffered {
            case: "an event carrying a subsecond part",
            delivered: json!(1_451_606_400.75_f64),
            millis: 1_451_606_400_750,
        },
        Buffered {
            case: "an event from before the epoch",
            delivered: json!(-86_400_i64),
            millis: -86_400_000,
        },
        Buffered {
            // 2100-01-01T00:00:00Z: a client whose own clock runs ahead of the service's.
            case: "an event the client's clock placed ahead of the flush",
            delivered: json!(4_102_444_800_i64),
            millis: 4_102_444_800_000,
        },
    ]
}

/// The window covering the single instant `millis` and nothing else, for an instant that is
/// not the epoch: both of `TimeRange`'s bounds are inclusive, and a `Before` of zero is the
/// member's modelled default rather than a bound at the epoch.
fn only_covering(millis: i64) -> Value {
    json!({"After": millis, "Before": millis})
}

/// The documents of `reported` by the `event_id` each carries, so a case names the event it
/// is asserting about rather than a position in the page.
fn by_event_id(case: &str, reported: &[Value]) -> BTreeMap<String, Value> {
    reported
        .iter()
        .map(|document| {
            let id = document["event_id"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a reported document must carry an event_id, got {document}")
            });
            (id.to_string(), document.clone())
        })
        .collect()
}

#[tokio::test]
async fn one_flush_reports_every_buffered_event_at_its_own_instant() {
    let emulator = Emulator::new();
    let monitor = "buffered-session";
    let monitor_id = emulator.create_monitor(monitor).await;
    let batch_id = "66666666-2222-4333-8444-555555555555";
    let rows = buffered();

    // ONE call delivering every one of them: the flush a buffering client makes.
    let events: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| event_at(&event_id(index), &row.delivered))
        .collect();
    let received_from = now_seconds();
    deliver(
        &emulator,
        "the flush",
        &monitor_id,
        batch(batch_id, monitor, &monitor_id, events),
    )
    .await;
    let received_to = now_seconds();

    // A window spanning every instant the flush delivered reports all of them, each at its
    // OWN instant — so one delivery's events are placed at as many instants as they carry.
    let span = json!({
        "After": rows.iter().map(|row| row.millis).min().unwrap_or_default(),
        "Before": rows.iter().map(|row| row.millis).max().unwrap_or_default(),
    });
    let reported = collected(&emulator, "the flush", monitor, span).await;
    assert_eq!(
        reported.len(),
        rows.len(),
        "case \"the flush\": a window spanning every delivered instant must report every \
         event of the flush, got {reported:?}"
    );
    let documents = by_event_id("the flush", &reported);
    for (index, row) in rows.iter().enumerate() {
        let id = event_id(index);
        let document = documents.get(&id).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the flush to report the event {id}, got {reported:?}",
                row.case
            )
        });
        assert_eq!(
            document["event_timestamp"].as_i64(),
            Some(row.millis),
            "case {:?}: expected event_timestamp to be this event's own instant as {} \
             milliseconds since the epoch, got {:?}",
            row.case,
            row.millis,
            document["event_timestamp"]
        );
        // Every document of the flush carries the ONE instant the service measured for it,
        // whatever instant its own event says it occurred at.
        let receipt = log_stream_seconds(row.case, document);
        assert!(
            (received_from - RECEIPT_SLACK_SECONDS..=received_to + RECEIPT_SLACK_SECONDS)
                .contains(&receipt),
            "case {:?}: expected the log_stream instant to be the moment the flush arrived, \
             inside {}..={}, got {receipt}",
            row.case,
            received_from - RECEIPT_SLACK_SECONDS,
            received_to + RECEIPT_SLACK_SECONDS
        );
        assert_eq!(
            document["batch_id"].as_str(),
            Some(batch_id),
            "case {:?}: expected the document to carry the BatchId the flush delivered, got \
             {document}",
            row.case
        );

        // And the window covering that one instant reports that one event: the events of
        // one delivery are selected apart from each other by their own instants.
        let alone = collected(&emulator, row.case, monitor, only_covering(row.millis)).await;
        let selected: Vec<&str> = alone
            .iter()
            .filter_map(|document| document["event_id"].as_str())
            .collect();
        assert_eq!(
            selected,
            vec![id.as_str()],
            "case {:?}: the window covering this event's own instant must report it alone, \
             got {alone:?}",
            row.case
        );
    }

    // A window covering the moment of the FLUSH covers none of them: no buffered event is
    // re-dated to the instant it was uploaded at. Every instant in [`buffered`] sits decades
    // either side of the moment this window covers — the readings taken around the delivery,
    // widened by the slack — which is what keeps this window clear of them; an instant added
    // to that table nearer any run's clock than that slack would have to be excluded here.
    let flushed_at = json!({
        "After": received_from.saturating_mul(MILLIS_PER_SECOND),
        "Before": received_to
            .saturating_add(RECEIPT_SLACK_SECONDS)
            .saturating_mul(MILLIS_PER_SECOND),
    });
    let at_the_flush = collected(&emulator, "the moment of the flush", monitor, flushed_at).await;
    assert!(
        at_the_flush.is_empty(),
        "case \"the moment of the flush\": a window covering only the moment the batch was \
         uploaded must report nothing, got {at_the_flush:?}"
    );
}

/// One event whose occurrence instant sits only SECONDS before the moment its batch is
/// received — the case the two tables above leave open, since every instant they deliver
/// sits decades from any run's clock.
///
/// A client that uploads a handful of seconds after the interaction it reports is the
/// ordinary web client, and it is the case where the two instants of the document are nearly
/// the same number: a document stamped from the receipt clock still looks plausible beside
/// one carrying the instant the client supplied. The rows differ in that distance alone —
/// one second, a few seconds, a minute and a half, an hour — because the distance is what a
/// receipt-stamped document would be wrong by, and the rule holds however small it is.
struct NearReceipt {
    case: &'static str,
    /// How far BEFORE the delivery the client says the event occurred, in whole seconds.
    /// One second is the smallest distance a document reporting the receipt instant at
    /// whole-second resolution can be told apart at.
    seconds_before: i64,
}

/// The distances a row's occurrence instant sits before the delivery that carries it.
fn near_receipt() -> Vec<NearReceipt> {
    vec![
        NearReceipt {
            case: "one second before the delivery",
            seconds_before: 1,
        },
        NearReceipt {
            case: "a few seconds before the delivery",
            seconds_before: 5,
        },
        NearReceipt {
            case: "a minute and a half before the delivery",
            seconds_before: 90,
        },
        NearReceipt {
            case: "an hour before the delivery",
            seconds_before: 3_600,
        },
    ]
}

#[tokio::test]
async fn an_instant_seconds_before_the_delivery_is_still_the_instant_reported() {
    let emulator = Emulator::new();
    let batch_id = "77777777-2222-4333-8444-555555555555";
    for (index, row) in near_receipt().iter().enumerate() {
        // One monitor per row, so each window selects from that row's event alone.
        let monitor = format!("near-receipt-{index}");
        let monitor_id = emulator.create_monitor(&monitor).await;
        let id = event_id(index);
        // The reading taken BEFORE the delivery is both what this row's occurrence instant
        // is measured back from and the first instant the delivery can have been received
        // at, so the case needs no second reading to place the two apart and does not
        // depend on how long anything takes.
        let received_from = now_seconds();
        let supplied_seconds = received_from - row.seconds_before;
        let supplied_millis = supplied_seconds.saturating_mul(MILLIS_PER_SECOND);
        deliver(
            &emulator,
            row.case,
            &monitor_id,
            batch(
                batch_id,
                &monitor,
                &monitor_id,
                vec![event_at(&id, &json!(supplied_seconds))],
            ),
        )
        .await;
        let received_to = now_seconds();

        let reported = collected(&emulator, row.case, &monitor, window_covering(supplied_millis)).await;
        assert_eq!(
            reported.len(),
            1,
            "case {:?}: the window covering the supplied instant must report the one \
             accepted event, got {reported:?}",
            row.case
        );
        let document = &reported[0];
        assert_eq!(
            document["event_id"].as_str(),
            Some(id.as_str()),
            "case {:?}: expected the accepted event to be reported, got {document}",
            row.case
        );
        assert_eq!(
            document["event_timestamp"].as_i64(),
            Some(supplied_millis),
            "case {:?}: expected event_timestamp to be the supplied instant as \
             {supplied_millis} milliseconds since the epoch, got {:?}",
            row.case,
            document["event_timestamp"]
        );
        // The receipt instant is the service's own and is bracketed EXACTLY by the two
        // readings around the delivery: all three come from the one clock, and the stamp is
        // taken between them and reported at whole-second resolution, which is monotone. No
        // slack is given here, because the distance a row places its own instant at is
        // seconds rather than decades.
        let receipt = log_stream_seconds(row.case, document);
        assert!(
            (received_from..=received_to).contains(&receipt),
            "case {:?}: expected the log_stream instant to be the moment the batch was \
             received, inside {received_from}..={received_to}, got {receipt} ({})",
            row.case,
            document["log_stream"]
        );
        assert_ne!(
            receipt, supplied_seconds,
            "case {:?}: the log_stream instant is the moment of RECEIPT, so it must not be \
             the instant the client supplied {} seconds earlier, got {}",
            row.case,
            row.seconds_before,
            document["log_stream"]
        );
        assert_eq!(
            document["batch_id"].as_str(),
            Some(batch_id),
            "case {:?}: expected the document to carry the BatchId the call delivered, got \
             {document}",
            row.case
        );

        // And the window that begins at the first instant this delivery can have been
        // received at reports NOTHING: it covers every instant the receipt clock can have
        // read (`Before` is omitted, so the window runs to the moment the query is
        // performed) and none of the instant the client supplied, so an event re-dated to
        // its upload would be reported here and one carrying its own instant is not.
        let at_the_upload = collected(
            &emulator,
            row.case,
            &monitor,
            json!({"After": received_from.saturating_mul(MILLIS_PER_SECOND)}),
        )
        .await;
        assert!(
            at_the_upload.is_empty(),
            "case {:?}: a window covering the moment the batch was uploaded, and no earlier \
             instant, must report nothing, got {at_the_upload:?}",
            row.case
        );
    }
}

#[test]
fn the_receipt_instant_is_the_service_clock_in_whole_seconds() {
    // Each row: the case, the clock reading the service takes when a batch arrives as
    // signed milliseconds from the epoch, and the whole seconds the document must then
    // carry for it. The rows span what the reading can be — the epoch, an ordinary reading,
    // one carrying a subsecond part, one before the epoch and one before the epoch carrying
    // a subsecond part — because that is the whole input of this codec, and every row is
    // asserted to carry NO subsecond part, which is the resolution the recorded document
    // reports this instant at.
    let rows: [(&str, i64, i64); 5] = [
        ("the epoch itself", 0, 0),
        ("an ordinary reading", 1_704_067_200_000, 1_704_067_200),
        (
            "a reading carrying a subsecond part",
            1_704_067_200_500,
            1_704_067_200,
        ),
        ("a reading a day before the epoch", -86_400_000, -86_400),
        ("a reading 1.5 s before the epoch", -1_500, -1),
    ];

    for (case, millis, seconds) in rows {
        let epoch = std::time::SystemTime::UNIX_EPOCH;
        let reading = match u64::try_from(millis) {
            Ok(since_epoch) => epoch + Duration::from_millis(since_epoch),
            Err(_) => epoch - Duration::from_millis(millis.unsigned_abs()),
        };
        let instant = receipt_instant(reading);
        assert_eq!(
            instant.secs(),
            seconds,
            "case {case:?}: expected the receipt instant to carry {seconds} whole seconds, \
             got {}",
            instant.secs()
        );
        assert_eq!(
            instant.subsec_nanos(),
            0,
            "case {case:?}: the receipt instant is reported at whole-second resolution, got \
             {} nanoseconds",
            instant.subsec_nanos()
        );
    }
}
