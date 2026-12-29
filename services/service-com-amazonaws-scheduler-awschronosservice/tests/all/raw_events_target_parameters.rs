// SPDX-License-Identifier: CC0-1.0

//! WHAT a RAW-EVENTS target's parameters have to state, driven over the real `restJson1` front
//! door on both operations that write a schedule.
//!
//! RULE: `Target$EventBridgePutRawEventsParameters` is "the templated target type for the
//! EventBridge event bus v2 `PutRawEvents` API operation"
//! (`smithy_query(query="shape", shape="com.amazonaws.scheduler#Target")`), which publishes
//! the event body a schedule states in `Target$Input` under the metadata that block carries.
//! Two things follow:
//!
//! * the block's `Metadata` map takes only keys its KEY SHAPE admits — `@length` 1..128 and
//!   `@pattern ^[^/]+$` (`smithy_query(query="shape",
//!   shape="com.amazonaws.scheduler#EventBridgeMetadataMap")`, which the member's own doc
//!   states as "keys must be 1-128 characters and must not contain /") — and a key outside
//!   either is refused 400 `ValidationException` in the constraint form this service states
//!   every broken constraint in, naming the map, the member and the whole set a key has to
//!   satisfy;
//! * a target carrying that block states the event body too: one carrying no `Target$Input`
//!   is refused 400 `ValidationException` naming the member it has to supply.
//!
//! Either refusal stores nothing on a create — the name resolves to nothing afterwards — and
//! leaves a stored schedule exactly as it was on an update.
//!
//! The table spans the class rather than the two recorded keys: the rows differ along the
//! key's LENGTH either side of each published bound (one character, the maximum, one past it,
//! and none at all), along WHERE the excluded character stands in the key (inside, at the
//! start, as the whole key), along the characters the key is spelled with (multi-byte, which
//! `@length` counts as the characters they are), along how many entries stand beside the
//! offending one, and along the payload the target states (an object, a top-level array, none
//! at all).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire_harness::{account_id, call, error_code, error_message, scheduler_router};

/// The execution role every target below names. It is only SHAPED like one: this router
/// mounts no IAM, so nothing resolves it, and what is under test is the parameter block.
fn role() -> String {
    format!("arn:aws:iam::{}:role/scheduled", account_id())
}

/// The event bus every target below publishes onto: one of the event bus V2 API, whose
/// `PutRawEvents` this parameter block templates, in the form that API's own `EventBusArn`
/// pattern pins (`event-busv2/<name>/[a-z0-9]{25}`).
fn bus() -> String {
    format!(
        "arn:aws:events:eu-west-2:{}:event-busv2/orders/abcdefghijklmnopqrstuvwxy",
        account_id()
    )
}

/// The member path a clause about those metadata names them by.
const METADATA_PATH: &str = "target.eventBridgePutRawEventsParameters.metadata";

/// The `@length` maximum `EventBridgeMetadataKey` declares.
const LONGEST_METADATA_KEY: usize = 128;

/// The payload the schedule every refused update is written against carries, so an update
/// that must not apply is visibly unapplied.
const SEEDED_INPUT: &str = "{\"seeded\":true}";

/// The metadata the schedule every refused update is written with, for the same reason.
const SEEDED_METADATA_KEY: &str = "tenant";
const SEEDED_METADATA_VALUE: &str = "blue";

/// The value every row's offending entry carries, so the clause's quoted map is the row's own
/// key and this one value.
const ENTRY_VALUE: &str = "west";

/// What a row expects of the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// Stored, and read back carrying exactly the metadata and payload it stated.
    Accepted,
    /// Refused for a key outside what the key shape admits.
    RefusedKey,
    /// Refused for a target of this kind that states no event body.
    RefusedBody,
}

/// One row: the metadata the write states, the payload beside it, and what the rule says.
struct Row {
    case: &'static str,
    /// The metadata entries, or `None` for a block stating no map at all.
    metadata: Option<&'static [(&'static str, &'static str)]>,
    /// Whether the key under test is spelled by repeating a character, and how often — the
    /// rows about the `@length` bound, which no literal would state readably.
    repeated_key: Option<(char, usize)>,
    /// The payload `Target$Input` states, or `None` for a target stating none.
    input: Option<&'static str>,
    expected: Expected,
}

const ROWS: &[Row] = &[
    Row {
        case: "a one-character key",
        metadata: Some(&[("t", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "a key carrying a dot, which the expression admits",
        metadata: Some(&[("tenant.region", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "several admitted keys at once",
        metadata: Some(&[("tenant", "acme"), ("lane", "blue")]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "a block stating no metadata at all",
        metadata: None,
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "an empty metadata map",
        metadata: Some(&[]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "a payload that is a top-level array rather than an object",
        metadata: Some(&[("lane", "blue")]),
        repeated_key: None,
        input: Some("[{\"order\":7}]"),
        expected: Expected::Accepted,
    },
    Row {
        case: "a key at the maximum length",
        metadata: None,
        repeated_key: Some(('m', LONGEST_METADATA_KEY)),
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "a key one past the maximum length",
        metadata: None,
        repeated_key: Some(('m', LONGEST_METADATA_KEY + 1)),
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "the maximum length in multi-byte characters",
        metadata: None,
        repeated_key: Some(('é', LONGEST_METADATA_KEY)),
        input: Some("{\"order\":7}"),
        expected: Expected::Accepted,
    },
    Row {
        case: "one multi-byte character past the maximum length",
        metadata: None,
        repeated_key: Some(('é', LONGEST_METADATA_KEY + 1)),
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "a key carrying the excluded character",
        metadata: Some(&[("tenant/region", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "a key opening with the excluded character",
        metadata: Some(&[("/tenant", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "a key that is nothing but the excluded character",
        metadata: Some(&[("/", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "a key of no characters at all",
        metadata: Some(&[("", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "an offending key beside admitted ones",
        metadata: Some(&[("alpha", "a"), ("team/blue", "east"), ("zeta", "z")]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    },
    Row {
        case: "a target of this kind stating no payload at all",
        metadata: Some(&[("lane", "blue")]),
        repeated_key: None,
        input: None,
        expected: Expected::RefusedBody,
    },
    Row {
        case: "a target of this kind stating no payload and no metadata",
        metadata: None,
        repeated_key: None,
        input: None,
        expected: Expected::RefusedBody,
    },
];

/// The metadata a row states, as the (key, value) pairs the request carries.
fn entries(row: &Row) -> Option<Vec<(String, String)>> {
    if let Some((character, count) ) = row.repeated_key {
        return Some(vec![(
            std::iter::repeat_n(character, count).collect(),
            ENTRY_VALUE.to_string(),
        )]);
    }
    row.metadata.map(|pairs| {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    })
}

/// Those entries as the JSON object the request states them in.
fn metadata_body(entries: &[(String, String)]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in entries {
        map.insert(key.clone(), json!(value));
    }
    Value::Object(map)
}

/// The map as a clause quotes it: `{<key>=<value>, …}`, entries in KEY order.
fn rendered_map(entries: &[(String, String)]) -> String {
    let mut ordered: Vec<&(String, String)> = entries.iter().collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));
    let rendered: Vec<String> = ordered
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect();
    format!("{{{}}}", rendered.join(", "))
}

/// The sentence a row expects, or `None` for a write the rule admits.
///
/// Spelled here rather than read from the implementation ON PURPOSE: a suite that took the
/// wording from what serves it would still pass if that wording moved.
fn expected_refusal(row: &Row) -> Option<String> {
    match row.expected {
        Expected::Accepted => None,
        Expected::RefusedKey => {
            let quoted = rendered_map(&entries(row).unwrap_or_default());
            Some(format!(
                "1 validation error detected: Value '{quoted}' at '{METADATA_PATH}' failed to \
                 satisfy constraint: Map keys must satisfy constraint: [Member must have length \
                 less than or equal to {LONGEST_METADATA_KEY}, Member must have length greater \
                 than or equal to 1, Member must satisfy regular expression pattern: [^/]+]"
            ))
        }
        Expected::RefusedBody => Some(
            "Parameters not valid due to the following reason: Parameters Input must be \
             specified."
                .to_string(),
        ),
    }
}

/// A write body whose target publishes onto the bus with the row's parameters and payload.
fn write_body(row: &Row) -> Value {
    let mut parameters = json!({});
    if let Some(entries) = entries(row) {
        parameters["Metadata"] = metadata_body(&entries);
    }
    let mut target = json!({
        "Arn": bus(),
        "RoleArn": role(),
        "EventBridgePutRawEventsParameters": parameters,
    });
    if let Some(input) = row.input {
        target["Input"] = json!(input);
    }
    json!({
        "ScheduleExpression": "rate(1 day)",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        // DISABLED: what is under test is what the write ACCEPTS, and nothing here watches
        // for an occurrence.
        "State": "DISABLED",
        "Target": target
    })
}

/// The write body a refused update is judged against: a raw-events target this service takes.
fn seeded_body() -> Value {
    json!({
        "ScheduleExpression": "rate(1 day)",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": {
            "Arn": bus(),
            "RoleArn": role(),
            "Input": SEEDED_INPUT,
            "EventBridgePutRawEventsParameters": {
                "Metadata": { SEEDED_METADATA_KEY: SEEDED_METADATA_VALUE }
            }
        }
    })
}

/// `POST /schedules/{name}`. `pub(crate)` for the reason [`stored_metadata`] is.
pub(crate) async fn create(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "POST", &format!("/schedules/{name}"), Some(body)).await
}

/// `PUT /schedules/{name}`. `pub(crate)` for the reason [`stored_metadata`] is.
pub(crate) async fn update(router: &MultiServiceRouter, name: &str, body: Value) -> (u16, Value) {
    call(router, "PUT", &format!("/schedules/{name}"), Some(body)).await
}

/// `GET /schedules/{name}`. `pub(crate)` for the reason [`stored_metadata`] is.
pub(crate) async fn read(router: &MultiServiceRouter, name: &str) -> (u16, Value) {
    call(router, "GET", &format!("/schedules/{name}"), None).await
}

/// The `Metadata` the stored target reports, as the (key, value) pairs it holds.
///
/// `pub(crate)` because the sibling suite about this same block's map VALUES states the same
/// reading of the same member (`tests/all/map_value_constraint_clauses.rs`), and the two may
/// not disagree about what "the stored metadata" is.
pub(crate) fn stored_metadata(read: &Value) -> Option<Vec<(String, String)>> {
    let map = read
        .get("Target")?
        .get("EventBridgePutRawEventsParameters")?
        .get("Metadata")?
        .as_object()?;
    Some(
        map.iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value.as_str().unwrap_or_default().to_string(),
                )
            })
            .collect(),
    )
}

/// Both pair lists in one order, so a comparison does not depend on an order a map never
/// promises. `pub(crate)` for the reason [`stored_metadata`] is.
pub(crate) fn in_key_order(mut pairs: Vec<(String, String)>) -> Vec<(String, String)> {
    pairs.sort_by(|left, right| left.0.cmp(&right.0));
    pairs
}

/// A refusal: the status, the code and the whole sentence. `pub(crate)` for the reason
/// [`stored_metadata`] is: one statement of what a refusal of a write of this block is.
pub(crate) fn assert_refusal(
    case: &str,
    operation: &str,
    status: u16,
    answer: &Value,
    expected: &str,
) {
    let message = error_message(answer);
    assert_eq!(
        (status, error_code(answer).as_str(), message.as_str()),
        (400, "ValidationException", expected),
        "case {case:?}: expected {operation} refused with {expected:?}, got {status} {answer}"
    );
}

/// Every row, through `CreateSchedule`: a target this service takes is stored and reads back
/// carrying exactly the metadata and payload it stated; one it does not is refused with the
/// rule's own sentence and stores nothing at all.
#[tokio::test]
async fn a_raw_events_targets_parameters_are_judged_on_create() {
    let router = scheduler_router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("created-{index}");
        let (status, answer) = create(&router, &name, write_body(row)).await;
        let (read_status, stored) = read(&router, &name).await;

        match expected_refusal(row) {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the write must be accepted, got {status} {answer}"
                );
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: the schedule must be stored, got {read_status} {stored}"
                );
                assert_eq!(
                    stored_metadata(&stored).map(in_key_order),
                    entries(row).map(in_key_order),
                    "case {case:?}: expected the metadata read back unchanged, got {stored}"
                );
                assert_eq!(
                    stored["Target"].get("Input").and_then(Value::as_str),
                    row.input,
                    "case {case:?}: expected the payload read back verbatim, got {stored}"
                );
            }
            Some(expected) => {
                assert_refusal(case, "CreateSchedule", status, &answer, &expected);
                assert_eq!(
                    (read_status, error_code(&stored).as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: a refused create must store nothing, got {read_status} \
                     {stored}"
                );
            }
        }
    }
}

/// Every row, through `UpdateSchedule`: an update cannot move a stored schedule onto
/// parameters a create would have refused, and the refused update leaves the stored metadata
/// and payload exactly as they were.
#[tokio::test]
async fn a_raw_events_targets_parameters_are_judged_on_update() {
    let router = scheduler_router();
    let seeded = vec![(
        SEEDED_METADATA_KEY.to_string(),
        SEEDED_METADATA_VALUE.to_string(),
    )];

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("updated-{index}");
        let (status, answer) = create(&router, &name, seeded_body()).await;
        assert_eq!(
            status, 200,
            "setup for case {case:?}: the seeded create must succeed, got {status} {answer}"
        );

        let (status, answer) = update(&router, &name, write_body(row)).await;
        let (read_status, stored) = read(&router, &name).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: the seeded schedule must still be readable, got {read_status} \
             {stored}"
        );

        match expected_refusal(row) {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the update must be applied, got {status} {answer}"
                );
                assert_eq!(
                    stored_metadata(&stored).map(in_key_order),
                    entries(row).map(in_key_order),
                    "case {case:?}: expected the applied metadata read back, got {stored}"
                );
            }
            Some(expected) => {
                assert_refusal(case, "UpdateSchedule", status, &answer, &expected);
                assert_eq!(
                    stored_metadata(&stored).map(in_key_order),
                    Some(in_key_order(seeded.clone())),
                    "case {case:?}: a refused update must leave the stored metadata alone, got \
                     {stored}"
                );
                assert_eq!(
                    stored["Target"].get("Input").and_then(Value::as_str),
                    Some(SEEDED_INPUT),
                    "case {case:?}: a refused update must leave the stored payload alone, got \
                     {stored}"
                );
            }
        }
    }
}

/// A refused write touches no OTHER schedule: a sibling written with metadata of its own keeps
/// it while the refused twin leaves nothing behind.
#[tokio::test]
async fn a_refused_write_leaves_a_sibling_schedules_metadata_alone() {
    let router = scheduler_router();

    let (status, answer) = create(&router, "sibling", seeded_body()).await;
    assert_eq!(status, 200, "setup: the sibling create got {status} {answer}");

    let refused = Row {
        case: "a key carrying the excluded character",
        metadata: Some(&[("tenant/region", ENTRY_VALUE)]),
        repeated_key: None,
        input: Some("{\"order\":7}"),
        expected: Expected::RefusedKey,
    };
    let (status, answer) = create(&router, "twin", write_body(&refused)).await;
    assert_refusal(
        refused.case,
        "CreateSchedule",
        status,
        &answer,
        &expected_refusal(&refused).unwrap_or_default(),
    );

    let (read_status, stored) = read(&router, "sibling").await;
    assert_eq!(
        (read_status, stored_metadata(&stored).map(in_key_order)),
        (
            200,
            Some(vec![(
                SEEDED_METADATA_KEY.to_string(),
                SEEDED_METADATA_VALUE.to_string()
            )])
        ),
        "case {:?}: expected the sibling's metadata untouched, got {read_status} {stored}",
        "a refused twin beside a stored sibling"
    );
}
