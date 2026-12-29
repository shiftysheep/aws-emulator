// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SCALING CONFIGURATION an Amazon SQS event source mapping carries,
//! over both calls that state one.
//!
//! RULE: `ScalingConfig$MaximumConcurrency` is an integer held to the range the model
//! publishes for it, and the SAME reading of it decides every call that states one —
//! `CreateEventSourceMapping` and `UpdateEventSourceMapping` alike: a value outside that range
//! is refused `ValidationException` (HTTP 400) carrying the constraint clause built from the
//! request, and the mapping is left exactly as it was (no mapping created, no stored
//! configuration changed); a value inside it is stored and reported by every later reader; and
//! the configuration that limits nothing REMOVES it — "(Amazon SQS only) The scaling
//! configuration for the event source. To remove the configuration, pass an empty value" — so
//! the member is absent from the answer and from every later read rather than reported as a
//! structure holding nothing.
//!
//! An update is held to that reading in whichever state the mapping is available to take one
//! at all, which is the question [`crate::event_source_mapping_update_availability`] owns; what
//! is pinned here is the RANGE and the clearing, which neither that suite nor
//! [`crate::event_source_mapping_update_after_create`] states — they drive values inside the
//! range alone.
//!
//! The rows differ along what the rule generalises over: WHERE the stated value falls relative
//! to the published bounds (one short of the floor, the floor itself, a value inside, the
//! ceiling itself, one past the ceiling, and far past it), and the configuration that states no
//! value at all. Every row drives both call sites over real HTTP requests through the router,
//! over the ONE mapping harness this binary has ([`crate::event_source_mappings`]), and reads
//! the mapping back through `GetEventSourceMapping`, so a value that was answered but never
//! persisted — and a refusal that changed something anyway — fails here. Nothing sleeps: the
//! one state a row waits for is waited for by LOOKING until the mapping reports it.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_mapping_state, call, create_function, create_mapping, create_request, get_mapping,
    list_mappings, refusal_message, router_on, Answer, MAPPINGS_URI, QUEUE_SOURCE, STATE_DISABLED,
};

/// The error code a broken input constraint is answered with on this service's protocol.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The published range of `ScalingConfig$MaximumConcurrency`
/// (`smithy_query(query="shape", shape="ScalingConfig")`: its one member targets
/// `MaximumConcurrency`, `@range(min: 2, max: 1000)`), written as the published numbers rather
/// than as a crate constant so a wrong bound fails here.
const FLOOR: i64 = 2;
/// See [`FLOOR`].
const CEILING: i64 = 1000;

/// The member path a clause about that value names, as the service lower-camel-cases the
/// request's own member names.
const MEMBER_PATH: &str = "scalingConfig.maximumConcurrency";

/// The scaling configuration the baseline mapping of the update half is created with, so a
/// refused update has something to leave alone.
fn baseline() -> Value {
    json!({ "MaximumConcurrency": FLOOR })
}

/// The whole sentence a refusal of ONE value carries: the count, the value as the request sent
/// it, the member it arrived in, and the requirement it broke.
fn validation_sentence(value: i64, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{MEMBER_PATH}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement clause a value below the published floor breaks.
fn below_the_floor() -> String {
    format!("Member must have value greater than or equal to {FLOOR}")
}

/// The requirement clause a value above the published ceiling breaks.
fn above_the_ceiling() -> String {
    format!("Member must have value less than or equal to {CEILING}")
}

/// What the service must do with the configuration a row states.
enum Outcome {
    /// It is inside the published range (or states no value at all): the mapping carries it,
    /// and every reader reports the `ScalingConfig` document stated here — `Value::Null` for
    /// the member being ABSENT, which is what a configuration limiting nothing leaves behind.
    Stored(Value),
    /// It is outside the published range: the call is refused with this whole sentence and
    /// changes nothing.
    Refused(String),
}

/// One row: the `ScalingConfig` a create and an update each state, and what must become of it.
struct Row {
    case: &'static str,
    /// How this row's two functions are named apart from every other row's.
    slug: &'static str,
    /// The `ScalingConfig` document the request states.
    stated: Value,
    outcome: Outcome,
}

/// The rows: each published bound, one short of the floor and one past the ceiling, a value
/// inside the range, a value far past the ceiling, and the configuration that states no value.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one short of the published floor",
            slug: "under-floor",
            stated: json!({ "MaximumConcurrency": FLOOR - 1 }),
            outcome: Outcome::Refused(validation_sentence(FLOOR - 1, &below_the_floor())),
        },
        Row {
            case: "no concurrency at all, which is below the floor too",
            slug: "zero",
            stated: json!({ "MaximumConcurrency": 0 }),
            outcome: Outcome::Refused(validation_sentence(0, &below_the_floor())),
        },
        Row {
            case: "the published floor itself",
            slug: "floor",
            stated: json!({ "MaximumConcurrency": FLOOR }),
            outcome: Outcome::Stored(json!({ "MaximumConcurrency": FLOOR })),
        },
        Row {
            case: "a value well inside the published range",
            slug: "inside",
            stated: json!({ "MaximumConcurrency": 777 }),
            outcome: Outcome::Stored(json!({ "MaximumConcurrency": 777 })),
        },
        Row {
            case: "the published ceiling itself",
            slug: "ceiling",
            stated: json!({ "MaximumConcurrency": CEILING }),
            outcome: Outcome::Stored(json!({ "MaximumConcurrency": CEILING })),
        },
        Row {
            case: "one past the published ceiling",
            slug: "over-ceiling",
            stated: json!({ "MaximumConcurrency": CEILING + 1 }),
            outcome: Outcome::Refused(validation_sentence(CEILING + 1, &above_the_ceiling())),
        },
        Row {
            case: "an order of magnitude past the published ceiling",
            slug: "far-over-ceiling",
            stated: json!({ "MaximumConcurrency": CEILING * 10 }),
            outcome: Outcome::Refused(validation_sentence(CEILING * 10, &above_the_ceiling())),
        },
        Row {
            case: "the configuration that limits nothing, which removes it",
            slug: "empty",
            stated: json!({}),
            outcome: Outcome::Stored(Value::Null),
        },
    ]
}

/// `UpdateEventSourceMapping` on the mapping `uuid` names.
async fn update_mapping(router: &MultiServiceRouter, uuid: &str, body: &Value) -> Answer {
    call(router, "PUT", &format!("{MAPPINGS_URI}/{uuid}"), body).await
}

/// The `ScalingConfig` a reading reports, as the document carries it — `Value::Null` stands for
/// the member being absent.
fn scaling_config(answer: &Answer) -> Value {
    answer
        .json()
        .get("ScalingConfig")
        .cloned()
        .unwrap_or(Value::Null)
}

/// Assert `answer` is the modelled constraint refusal carrying `sentence`.
fn assert_refused(case: &str, call_site: &str, answer: &Answer, sentence: &str) {
    assert_eq!(
        (answer.status, answer.error_code().contains(VALIDATION_EXCEPTION)),
        (400, true),
        "case {case:?}: {call_site} must be refused with {VALIDATION_EXCEPTION}, got {} {}",
        answer.status,
        answer.text()
    );
    assert_eq!(
        refusal_message(answer).as_deref(),
        Some(sentence),
        "case {case:?}: {call_site} must carry {sentence:?}, got {}",
        answer.text()
    );
}

/// RULE, at the CREATE: a stated concurrency outside the published range is refused with the
/// constraint clause and NO mapping is created, while one inside it — and the configuration
/// that limits nothing — is stored and reported by a later read.
#[tokio::test]
async fn a_create_holds_the_stated_concurrency_to_its_published_range() {
    for row in rows() {
        let case = row.case;
        // One store per row, so what the listing reports is this row's own doing.
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("esm-scaling-create-{}", row.slug);
        create_function(&router, &function).await;

        let created = create_mapping(
            &router,
            &create_request(
                &function,
                Some(QUEUE_SOURCE),
                &json!({ "Enabled": false, "ScalingConfig": row.stated }),
            ),
        )
        .await;

        match &row.outcome {
            Outcome::Refused(sentence) => {
                assert_refused(case, "CreateEventSourceMapping", &created, sentence);
                // A refused create left nothing behind: the function has no mapping at all.
                let listed = list_mappings(&router, &format!("FunctionName={function}")).await;
                assert_eq!(
                    (listed.status, listed.mappings().len()),
                    (200, 0),
                    "case {case:?}: a refused create must leave no mapping, got {} {}",
                    listed.status,
                    listed.text()
                );
            }
            Outcome::Stored(reported) => {
                assert_eq!(
                    created.status,
                    202,
                    "case {case:?}: CreateEventSourceMapping must be accepted, got {} {}",
                    created.status,
                    created.text()
                );
                assert_eq!(
                    &scaling_config(&created),
                    reported,
                    "case {case:?}: the create must answer ScalingConfig as {reported}, got {} \
                     in {}",
                    scaling_config(&created),
                    created.text()
                );
                let uuid = created.string("UUID").unwrap_or_else(|| {
                    panic!("case {case:?}: the create answers a UUID, got {}", created.text())
                });
                // The round trip: what the create answered came out of the store.
                let reading = get_mapping(&router, &uuid).await;
                assert_eq!(
                    (reading.status, &scaling_config(&reading)),
                    (200, reported),
                    "case {case:?}: the read must report ScalingConfig as {reported}, got {} {}",
                    reading.status,
                    reading.text()
                );
            }
        }
    }
}

/// RULE, at the UPDATE: the same range decides an update of a mapping that is available to take
/// one — a value outside it is refused with the same clause and the stored configuration stands,
/// while one inside it replaces that configuration and the configuration that limits nothing
/// removes the member from the answer and from every later read.
#[tokio::test]
async fn an_update_holds_the_stated_concurrency_to_that_same_published_range() {
    for row in rows() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("esm-scaling-update-{}", row.slug);
        create_function(&router, &function).await;

        // The baseline: a mapping created with polling paused on a queue, which stands no poller
        // up, carrying the floor of the range. Its settled state is waited for by LOOKING for
        // it, so every update below meets a mapping that is available to take one.
        let created = create_mapping(
            &router,
            &create_request(
                &function,
                Some(QUEUE_SOURCE),
                &json!({ "Enabled": false, "BatchSize": 4, "ScalingConfig": baseline() }),
            ),
        )
        .await;
        assert_eq!(
            created.status,
            202,
            "case {case:?}: the baseline mapping must be created, got {} {}",
            created.status,
            created.text()
        );
        let uuid = created.string("UUID").unwrap_or_else(|| {
            panic!("case {case:?}: the create answers a UUID, got {}", created.text())
        });
        await_mapping_state(&router, case, &uuid, STATE_DISABLED).await;

        let answer = update_mapping(&router, &uuid, &json!({ "ScalingConfig": row.stated })).await;

        let expected = match &row.outcome {
            Outcome::Refused(sentence) => {
                assert_refused(case, "UpdateEventSourceMapping", &answer, sentence);
                // A refused update changes nothing: the configuration the create stated stands.
                baseline()
            }
            Outcome::Stored(reported) => {
                assert_eq!(
                    answer.status,
                    202,
                    "case {case:?}: UpdateEventSourceMapping must be accepted, got {} {}",
                    answer.status,
                    answer.text()
                );
                assert_eq!(
                    &scaling_config(&answer),
                    reported,
                    "case {case:?}: the update must answer ScalingConfig as {reported}, got {} \
                     in {}",
                    scaling_config(&answer),
                    answer.text()
                );
                reported.clone()
            }
        };

        // The round trip, either way: what the mapping ends up carrying came out of the store,
        // and the rest of it is where the create left it.
        let reading = get_mapping(&router, &uuid).await;
        assert_eq!(
            (reading.status, scaling_config(&reading)),
            (200, expected.clone()),
            "case {case:?}: the read must report ScalingConfig as {expected}, got {} {}",
            reading.status,
            reading.text()
        );
        assert_eq!(
            reading.json().get("BatchSize").cloned(),
            Some(json!(4)),
            "case {case:?}: the batch size the create stated must stand, got {}",
            reading.text()
        );
    }
}
