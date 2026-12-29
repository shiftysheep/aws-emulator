// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken by one of a MAP's VALUES is reported, driven over the real
//! `restJson1` front door on both operations that write a schedule.
//!
//! RULE: a constraint the model declares on a map's VALUE SHAPE is checked on each entry, and
//! the refusal states it ONCE at the MAP MEMBER — no key step — quoting the map the request
//! carried and nesting the value shape's WHOLE declared constraint set inside `Map value must
//! satisfy constraint: [ … ]`. One offending map is therefore ONE validation error however
//! many of its entries broke the constraint, and the member path a clause names is the map's,
//! which is the path a caller can point back at its own input with. The map is quoted in KEY
//! order, the same order the clause about this member's KEYS quotes it in.
//!
//! The map this model declares a constrained value shape on is
//! `Target$EventBridgePutRawEventsParameters$Metadata`, whose value targets
//! `EventBridgeMetadataValue` with `@length min 1` and nothing else
//! (`smithy_query(query="shape", shape="com.amazonaws.scheduler#EventBridgeMetadataMap")`),
//! so an entry whose value is the empty string is the one class of value constraint this
//! model can break.
//!
//! The rows span that class rather than the one recorded entry: they differ along how many
//! entries the map carries, along WHICH of them offends (and how many do at once), along the
//! order the request wrote them in, along the characters a key is spelled with (a dot, which
//! the key expression admits, and multi-byte text), and along the value beside an admitted
//! key. Every refused write stores nothing on a create and leaves the stored metadata
//! untouched on an update.

use serde_json::{json, Value};

use crate::raw_events_target_parameters::{
    assert_refusal, create, in_key_order, read, stored_metadata, update,
};
use crate::wire_harness::{account_id, error_code, scheduler_router};

/// The execution role every target below names. It is only SHAPED like one: this router
/// mounts no IAM, so nothing resolves it, and what is under test is the refusal's wording.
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

/// The member path a clause about those metadata names them by: the dotted lowerCamel path
/// from the root of the request.
const METADATA_PATH: &str = "target.eventBridgePutRawEventsParameters.metadata";

/// The payload a raw-events target publishes, which such a target states on every write.
const PAYLOAD: &str = "{\"order\":7}";

/// The metadata the schedule every refused update is written with, so an update that must
/// not apply is visibly unapplied.
const SEEDED_KEY: &str = "tenant";
const SEEDED_VALUE: &str = "blue";

/// The requirement a clause nests for this map: the value shape's whole declared set.
///
/// Spelled out rather than read off the implementation on purpose — a suite that took the
/// wording from what serves it would still pass if that wording moved.
const VALUE_SET: &str =
    "Map value must satisfy constraint: [Member must have length greater than or equal to 1]";

/// One row: the entries the write states, in the order it writes them, and the map a clause
/// quotes — `None` for a map this service takes.
struct Row {
    case: &'static str,
    entries: &'static [(&'static str, &'static str)],
    quoted: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "one entry whose value is the empty string",
        entries: &[("tenant", "")],
        quoted: Some("{tenant=}"),
    },
    Row {
        case: "the same entry carrying a value",
        entries: &[("tenant", "acme")],
        quoted: None,
    },
    Row {
        case: "an offending entry beside an admitted one, written after it",
        entries: &[("tier", "gold"), ("lane", "")],
        quoted: Some("{lane=, tier=gold}"),
    },
    Row {
        case: "an offending entry beside an admitted one, written before it",
        entries: &[("lane", ""), ("tier", "gold")],
        quoted: Some("{lane=, tier=gold}"),
    },
    Row {
        case: "two offending entries: one offending map is one validation error",
        entries: &[("zeta", ""), ("alpha", "")],
        quoted: Some("{alpha=, zeta=}"),
    },
    Row {
        case: "a key carrying a dot, which the key expression admits",
        entries: &[("run.id", "")],
        quoted: Some("{run.id=}"),
    },
    Row {
        case: "a key spelled in multi-byte characters",
        entries: &[("région", "")],
        quoted: Some("{région=}"),
    },
    Row {
        case: "three entries, the middle one offending",
        entries: &[("alpha", "a"), ("mid", ""), ("zeta", "z")],
        quoted: Some("{alpha=a, mid=, zeta=z}"),
    },
    Row {
        case: "a map with no entries at all",
        entries: &[],
        quoted: None,
    },
];

/// The sentence a row expects, or `None` for a write the rule admits.
fn expected_refusal(row: &Row) -> Option<String> {
    row.quoted.map(|quoted| {
        format!(
            "1 validation error detected: Value '{quoted}' at '{METADATA_PATH}' failed to \
             satisfy constraint: {VALUE_SET}"
        )
    })
}

/// The row's entries as the JSON object the request states them in, in the order the row
/// writes them.
fn metadata_body(entries: &[(&str, &str)]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in entries {
        map.insert((*key).to_string(), json!(value));
    }
    Value::Object(map)
}

/// A write body whose raw-events target carries `entries` as its metadata.
fn write_body(entries: &[(&str, &str)]) -> Value {
    json!({
        "ScheduleExpression": "rate(1 day)",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        // DISABLED: what is under test is what the write ACCEPTS, and nothing here watches
        // for an occurrence.
        "State": "DISABLED",
        "Target": {
            "Arn": bus(),
            "RoleArn": role(),
            "Input": PAYLOAD,
            "EventBridgePutRawEventsParameters": { "Metadata": metadata_body(entries) }
        }
    })
}

/// The write body a refused update is judged against: a raw-events target this service takes.
fn seeded_body() -> Value {
    write_body(&[(SEEDED_KEY, SEEDED_VALUE)])
}

/// The row's entries as the pairs the stored map reads back as, in key order.
fn stated_entries(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    in_key_order(
        entries
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect(),
    )
}


/// Every row, through `CreateSchedule`: a map whose values the value shape admits is stored
/// and reads back entry for entry; one it does not is refused with the clause stated at the
/// map member and stores nothing at all.
#[tokio::test]
async fn a_map_values_broken_constraint_is_stated_at_the_map_member_on_create() {
    let router = scheduler_router();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("value-created-{index}");
        let (status, answer) = create(&router, &name, write_body(row.entries)).await;
        let (read_status, stored) = read(&router, &name).await;

        match expected_refusal(row) {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the write must be accepted, got {status} {answer}"
                );
                assert_eq!(
                    (read_status, stored_metadata(&stored).map(in_key_order)),
                    (200, Some(stated_entries(row.entries))),
                    "case {case:?}: expected the metadata read back unchanged, got \
                     {read_status} {stored}"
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

/// Every row, through `UpdateSchedule`: the same clause, and a refused update leaves the
/// stored metadata exactly as the create wrote it.
#[tokio::test]
async fn a_map_values_broken_constraint_is_stated_at_the_map_member_on_update() {
    let router = scheduler_router();
    let seeded = vec![(SEEDED_KEY.to_string(), SEEDED_VALUE.to_string())];

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("value-updated-{index}");
        let (status, answer) = create(&router, &name, seeded_body()).await;
        assert_eq!(
            status, 200,
            "setup for case {case:?}: the seeded create must succeed, got {status} {answer}"
        );

        let (status, answer) = update(&router, &name, write_body(row.entries)).await;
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
                    Some(stated_entries(row.entries)),
                    "case {case:?}: expected the applied metadata read back, got {stored}"
                );
            }
            Some(expected) => {
                assert_refusal(case, "UpdateSchedule", status, &answer, &expected);
                assert_eq!(
                    stored_metadata(&stored).map(in_key_order),
                    Some(seeded.clone()),
                    "case {case:?}: a refused update must leave the stored metadata alone, \
                     got {stored}"
                );
            }
        }
    }
}

/// The clause about a map's VALUES and the clause about its KEYS are stated in the same
/// place and the same form: at the map member, quoting the whole map, with the offending
/// shape's set nested — and the value constraint, which the request boundary applies, is
/// answered before the key constraint, which the handler applies.
#[tokio::test]
async fn the_value_clause_and_the_key_clause_are_stated_at_the_same_member() {
    let router = scheduler_router();
    // An entry whose KEY carries the character the key expression excludes AND whose value is
    // empty breaks both; the boundary's own constraint is answered first.
    let both = [("tenant/region", "")];
    let (status, answer) = create(&router, "value-before-key", write_body(&both)).await;
    let expected = format!(
        "1 validation error detected: Value '{{tenant/region=}}' at '{METADATA_PATH}' failed \
         to satisfy constraint: {VALUE_SET}"
    );
    assert_refusal(
        "an entry breaking the value constraint and the key constraint",
        "CreateSchedule",
        status,
        &answer,
        &expected,
    );

    // The same key with a value the shape admits reaches the key constraint, stated at the
    // same member and in the same form.
    let key_only = [("tenant/region", "west")];
    let (status, answer) = create(&router, "key-only", write_body(&key_only)).await;
    let expected = format!(
        "1 validation error detected: Value '{{tenant/region=west}}' at '{METADATA_PATH}' \
         failed to satisfy constraint: Map keys must satisfy constraint: [Member must have \
         length less than or equal to 128, Member must have length greater than or equal to \
         1, Member must satisfy regular expression pattern: [^/]+]"
    );
    assert_refusal(
        "an entry breaking the key constraint alone",
        "CreateSchedule",
        status,
        &answer,
        &expected,
    );
}
