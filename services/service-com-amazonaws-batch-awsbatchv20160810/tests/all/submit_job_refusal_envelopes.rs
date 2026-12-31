// SPDX-License-Identifier: CC0-1.0

//! WHICH ENVELOPE and which ERROR each of `SubmitJob`'s refusals carries — end to end over the
//! restJson1 wire, so what is asserted is the pair a `batch` client branches on.
//!
//! # The rules under test
//!
//! 1. **A `containerOverrides.resourceRequirements` entry whose `type` is outside
//!    `ResourceType` is refused with the BARE sentence `<value> is not a supported type for
//!    resourceRequirement.`** — the modelled `ClientException` (HTTP 400) over that sentence
//!    alone, with neither the `Error executing request, Exception : ` opening nor the
//!    `, RequestId: <id>` close, which is the form this operation's other refusals of what the
//!    request named already carry (`JobQueue <name> not found.`). An entry whose type IS
//!    declared gets past this check, so the request is refused for what it names instead.
//! 2. **A `tags` map past what `TagrisTagsMap` admits is refused by the TAGGING layer**: its
//!    own `BadRequestException` (HTTP 400) over the one fixed sentence it states about the
//!    RESULTANT set, bare. A map AT the declared maximum passes that check, so the submit is
//!    refused for the job definition it could not resolve.
//! 3. **A `retryStrategy.attempts` outside the documented range is refused BEFORE the job
//!    definition is resolved**, with the sentence this service words that range in inside
//!    Batch's own frontend envelope — "you can specify between 1 and 10 attempts"
//!    (`smithy_query(query="doc", shape="RetryStrategy", member="attempts")`). A value ON
//!    either bound gets past the check and the submit is refused for its definition.
//!
//! Every rule is asserted over a TABLE: the rows vary the rejected value's form and its
//! position in the list for rule 1, how far past the maximum the map goes for rule 2, and each
//! published bound of the range plus one past each of them for rule 3. No row's verdict comes
//! from the one arrangement an issue recorded.

use serde_json::{json, Map, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{error_code, error_message, Batch};
use crate::refusal_contract::{enveloped, ENVELOPE_REQUEST_ID};

/// The only client error Batch's own plane declares on this operation
/// (`smithy_query(query="operation", operation="SubmitJob")`).
const CLIENT_EXCEPTION: &str = "ClientException";

/// The code the TAGGING layer answers its own refusals under, written out as the literal a
/// client sees rather than taken from the crate's constant.
const TAGGING_BAD_REQUEST: &str = "BadRequestException";

/// The job definition no row registers, so every request that gets past the check it is about
/// is refused for THIS reference — which is how a row shows the check it tests was passed.
const ABSENT_DEFINITION: &str = "jd-envelope-absent";

/// A submit of `body`'s members beside the identity every row carries.
async fn submit(batch: &Batch, members: Value) -> (u16, Value) {
    let mut body = json!({
        "jobName": "j-envelopes",
        "jobQueue": "jq-envelopes",
        "jobDefinition": ABSENT_DEFINITION,
    });
    for (member, value) in members.as_object().cloned().unwrap_or_default() {
        body[member] = value;
    }
    batch.call("/v1/submitjob", body).await
}

/// Assert the answer is the modelled `ClientException` (HTTP 400) whose message is `detail`
/// ALONE: no frontend envelope, and so no request id inside the sentence.
fn assert_bare(case: &str, status: u16, body: &Value, detail: &str) {
    assert_eq!(
        status, 400,
        "case {case}: expected HTTP 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        CLIENT_EXCEPTION,
        "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    let message = error_message(body);
    assert_eq!(
        message, detail,
        "case {case}: expected the sentence alone, got {message:?}"
    );
    assert!(
        !message.contains(ENVELOPE_REQUEST_ID),
        "case {case}: expected no request id inside the sentence, got {message:?}"
    );
}

/// The refusal every row that gets PAST the check it is about draws: the job definition it
/// names is one no row registered, so the submit is refused for that reference, bare.
fn assert_refused_for_its_definition(case: &str, status: u16, body: &Value) {
    assert_bare(
        case,
        status,
        body,
        &state::job_definition_unresolved_message(ABSENT_DEFINITION),
    );
}

/// One row of the resource-requirement table: the case, the `(type, value)` pairs the override
/// carries, and the type the refusal must name (`None` for a row every entry of which names a
/// declared type).
struct RequirementRow {
    case: &'static str,
    requirements: &'static [(&'static str, &'static str)],
    refused: Option<&'static str>,
}

/// RULE 1: a resource-requirement type outside `ResourceType` is refused with the bare
/// sentence naming the rejected type; a declared type on the same member gets past the check.
#[tokio::test]
async fn a_submit_states_its_resource_requirement_refusal_bare() {
    let batch = Batch::new();

    let rows: &[RequirementRow] = &[
        RequirementRow {
            case: "a type no enum declares, at the head of the list",
            requirements: &[("DISK", "20"), ("MEMORY", "512")],
            refused: Some("DISK"),
        },
        RequirementRow {
            case: "a declared type in the other case",
            requirements: &[("MEMORY", "512"), ("vcpu", "1")],
            refused: Some("vcpu"),
        },
        RequirementRow {
            case: "a declared type with a suffix, in a later entry",
            requirements: &[("VCPU", "1"), ("MEMORY", "512"), ("GPU_EXTRA", "1")],
            refused: Some("GPU_EXTRA"),
        },
        // The accept side: every entry names a declared type, so the submit reaches what it
        // named and is refused for the definition instead.
        RequirementRow {
            case: "the declared types alone",
            requirements: &[("VCPU", "1"), ("MEMORY", "512")],
            refused: None,
        },
    ];

    for RequirementRow {
        case,
        requirements,
        refused,
    } in rows
    {
        let listed: Vec<Value> = requirements
            .iter()
            .map(|(kind, value)| json!({"type": kind, "value": value}))
            .collect();
        let (status, body) = submit(
            &batch,
            json!({"containerOverrides": {"resourceRequirements": listed}}),
        )
        .await;
        match refused {
            Some(value) => assert_bare(
                case,
                status,
                &body,
                &format!("{value} is not a supported type for resourceRequirement."),
            ),
            None => assert_refused_for_its_definition(case, status, &body),
        }
    }
}

/// `count` distinct tags, as the `tags` member of a request.
fn many_tags(count: usize) -> Value {
    let mut map = Map::new();
    for index in 0..count {
        map.insert(format!("key-{index}"), json!(index.to_string()));
    }
    Value::Object(map)
}

/// RULE 2: a submit's `tags` map past the declared maximum is refused by the tagging layer —
/// its own code over the resultant-set sentence, bare — while a map AT the maximum passes that
/// check and the submit is refused for the definition it names.
#[tokio::test]
async fn a_submit_past_the_tag_ceiling_is_refused_by_the_tagging_layer() {
    let batch = Batch::new();
    let ceiling = state::limits::MAX_TAGS_PER_RESOURCE;

    for over in [1, 2, ceiling] {
        let count = ceiling + over;
        let case = format!("SubmitJob carrying {count} tags");
        let (status, body) = submit(&batch, json!({"tags": many_tags(count)})).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            TAGGING_BAD_REQUEST,
            "case {case}: expected the tagging layer's {TAGGING_BAD_REQUEST}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            state::tag_set_limit_message(),
            "case {case}: expected the resultant-set sentence {:?}, got {:?}",
            state::tag_set_limit_message(),
            error_message(&body)
        );
    }

    // At the declared maximum the map passes the tagging layer, so the submit is refused for
    // the definition it names instead — which is how far the request got.
    let case = format!("SubmitJob carrying {ceiling} tags");
    let (status, body) = submit(&batch, json!({"tags": many_tags(ceiling)})).await;
    assert_refused_for_its_definition(&case, status, &body);
}

/// RULE 3: `retryStrategy.attempts` outside the documented range is refused with the range
/// sentence inside Batch's frontend envelope, BEFORE the job definition is resolved; a value on
/// either published bound gets past the check and the submit is refused for its definition.
#[tokio::test]
async fn a_submit_applies_the_documented_retry_attempts_range() {
    let batch = Batch::new();
    let minimum = state::MIN_RETRY_ATTEMPTS;
    let maximum = state::MAX_RETRY_ATTEMPTS;

    // (case, the attempts stated, whether it is inside the range)
    let rows: Vec<(String, i32, bool)> = vec![
        ("one below the minimum".to_string(), minimum - 1, false),
        ("far below the minimum".to_string(), -5, false),
        ("one above the maximum".to_string(), maximum + 1, false),
        ("far above the maximum".to_string(), maximum * 10, false),
        ("at the minimum".to_string(), minimum, true),
        ("at the maximum".to_string(), maximum, true),
        ("inside the range".to_string(), (minimum + maximum) / 2, true),
    ];

    for (case, attempts, inside) in rows {
        let (status, body) = submit(&batch, json!({"retryStrategy": {"attempts": attempts}})).await;
        if inside {
            assert_refused_for_its_definition(&case, status, &body);
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            CLIENT_EXCEPTION,
            "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
        );
        let (stated, _request_id) = enveloped(&case, &error_message(&body));
        assert_eq!(
            stated,
            state::retry_attempts_range_message(),
            "case {case}: expected the range sentence {:?}, got {stated:?}",
            state::retry_attempts_range_message()
        );
    }
}
