// SPDX-License-Identifier: CC0-1.0

//! What a refused guardrail REQUEST states: the subject of a clause about a member the
//! request omitted, the order an enum clause lists the content-filter strengths in, and the
//! quota a topic's example phrases are bounded by. Driven end to end through the same
//! `MultiServiceRouter` the emulator boots.
//!
//! # The rules
//!
//! 1. A clause about a member the request OMITTED fills the envelope's value slot with the
//!    serialization of what the request held AT THE MEMBER THE SERVICE READ: a member of the
//!    request's own top level that is absent serializes as the literal `null` — `Value null at
//!    '<member path>' failed to satisfy constraint: Member must not be null` — while a member
//!    omitted from INSIDE a structure the request did carry is stated by its position alone,
//!    `Value at '<member path>' …`, the structure being what the service read there. The member
//!    path is the request's own either way, however deeply the member is nested. An OPERATION
//!    whose refusals this service words by the member's position alone states an absence that
//!    way too, there being no slot it fills with a value for any member of that operation;
//!    `tests/all/refusal_subject_follows_the_operation.rs` is the suite for that half.
//! 2. An enum clause lists the admitted values in the order the SERVICE publishes that enum
//!    in; for `GuardrailFilterStrength` that is `[HIGH, LOW, MEDIUM, NONE]`, not the order the
//!    model declares them in (`NONE, LOW, MEDIUM, HIGH`, weakest to strongest). The order is
//!    a fact about the ENUM, so it is the same wherever that enum is reached;
//!    `tests/all/enum_value_set_listing.rs` is the suite for that half.
//! 3. The example phrases of ONE topic are bounded by a service QUOTA, so a topic carrying
//!    more than the five `GuardrailTopicExamples` admits is refused with that quota's fixed
//!    sentence — "Number of examples in topic policy exceeds quota limit." — rather than
//!    through the member-length clause a modelled `@length` is worded with, exactly as the
//!    entry counts of the policy blocks themselves are
//!    (`tests/all/refusal_message_fidelity.rs`). What a malformed example PHRASE earns is
//!    still the member-length clause: too many entries and a bad entry are different faults.
//!
//! # What the tables below generalise over
//!
//! [`a_clause_about_an_omitted_member_states_what_the_request_held`] drives the omitted members
//! a guardrail request can leave out — each of the three `CreateGuardrail` requires, and each
//! required member of a content filter nested in a list — plus the same fault on another
//! operation of this service, so the subject is a fact about absence rather than about one
//! member. [`the_example_phrases_of_a_topic_are_bounded_by_a_quota`] drives the counts around
//! the bound (the bound itself, one past it, and well past it) and, beside them, an example
//! phrase outside its own `@length`, which keeps the constraint clause.

use serde_json::{json, Value};

use crate::support::{emulator, Reply};

/// The envelope AWS states one clause in.
const ONE_VIOLATION: &str = "1 validation error detected: ";

/// The requirement a clause about an omitted member states
/// (`aws_smithy_schema_server::constraints` reports the member as missing; the words are
/// AWS's).
const MUST_NOT_BE_NULL: &str = "Member must not be null";

/// The subject a clause about an absence opens with where what the service read at the member
/// is the absence itself: the `null` a member of the request's own top level serializes as.
const NULL_SUBJECT: &str = "Value null";

/// The subject a clause opens with where there is no serialization to state at the member the
/// service read: one omitted from INSIDE a structure the request carried, and every clause of
/// an operation this service words by the member's position alone.
const POSITION_SUBJECT: &str = "Value";

/// The sentence a topic carrying more example phrases than the quota admits is refused with.
/// Spelled out here rather than read off the crate, so a re-wording of it fails this suite
/// instead of following it.
const EXAMPLES_OVER_QUOTA: &str = "Number of examples in topic policy exceeds quota limit.";

/// The most example phrases one topic may carry: `GuardrailTopicExamples` is
/// `@length(min: 0, max: 5)` (`smithy_query(query="shape",shape="GuardrailTopicConfig")`).
const MAX_EXAMPLES: usize = 5;

/// The longest example phrase the model admits: `GuardrailTopicExample` is
/// `@length(min: 1, max: 100)` (`smithy_query(query="shape",shape="GuardrailTopicExamples")`).
const MAX_EXAMPLE_LENGTH: usize = 100;

/// The `message` a refused answer carries, asserting it IS the modelled refusal first.
fn refusal_message(case: &str, reply: &Reply) -> String {
    assert_eq!(
        (reply.status, reply.error.as_deref()),
        (400, Some("ValidationException")),
        "case {case:?}: expected 400 ValidationException, got {} {:?}",
        reply.status,
        reply.body
    );
    reply
        .get("message")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the refusal carries no message: {:?}", reply.body))
        .to_string()
}

/// A `CreateGuardrail` body carrying the three members the model requires, with `extra`
/// merged over it.
fn guardrail(extra: Value) -> Value {
    let mut body = json!({
        "name": "request-sentences",
        "blockedInputMessaging": "blocked in",
        "blockedOutputsMessaging": "blocked out",
    });
    for (member, value) in extra.as_object().expect("an object") {
        body[member] = value.clone();
    }
    body
}

/// The same body with `member` taken OUT of it, which is how a row leaves a required member
/// of the request itself absent.
fn guardrail_without(member: &str) -> Value {
    let mut body = guardrail(json!({}));
    body.as_object_mut().expect("an object").remove(member);
    body
}

/// A content filter with `member` left out of it: the other required members
/// (`GuardrailContentFilterConfig$type`, `$inputStrength`, `$outputStrength`) are present and
/// valid, so the absence is the request's only fault.
fn filter_without(member: &str) -> Value {
    let mut filter = json!({
        "type": "HATE",
        "inputStrength": "HIGH",
        "outputStrength": "HIGH",
    });
    filter.as_object_mut().expect("an object").remove(member);
    guardrail(json!({ "contentPolicyConfig": { "filtersConfig": [filter] } }))
}

/// One row: a request with one `@required` member left out, the member path the clause names,
/// and the subject that clause opens with.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The member path the clause is reported at.
    member: String,
    /// The subject the clause opens with: the absence's serialization, or the position alone.
    subject: &'static str,
}

#[tokio::test]
async fn a_clause_about_an_omitted_member_states_what_the_request_held() {
    let emu = emulator();
    let rows: Vec<Row> = vec![
        Row {
            case: "CreateGuardrail without its required name",
            method: "POST",
            path: "/guardrails".to_string(),
            body: Some(guardrail_without("name")),
            member: "name".to_string(),
            subject: NULL_SUBJECT,
        },
        Row {
            case: "CreateGuardrail without blockedInputMessaging",
            method: "POST",
            path: "/guardrails".to_string(),
            body: Some(guardrail_without("blockedInputMessaging")),
            member: "blockedInputMessaging".to_string(),
            subject: NULL_SUBJECT,
        },
        Row {
            case: "CreateGuardrail without blockedOutputsMessaging",
            method: "POST",
            path: "/guardrails".to_string(),
            body: Some(guardrail_without("blockedOutputsMessaging")),
            member: "blockedOutputsMessaging".to_string(),
            subject: NULL_SUBJECT,
        },
        Row {
            case: "CreateGuardrail with a content filter carrying no inputStrength",
            method: "POST",
            path: "/guardrails".to_string(),
            body: Some(filter_without("inputStrength")),
            member: "contentPolicyConfig.filtersConfig.1.member.inputStrength".to_string(),
            subject: POSITION_SUBJECT,
        },
        Row {
            case: "CreateGuardrail with a content filter carrying no outputStrength",
            method: "POST",
            path: "/guardrails".to_string(),
            body: Some(filter_without("outputStrength")),
            member: "contentPolicyConfig.filtersConfig.1.member.outputStrength".to_string(),
            subject: POSITION_SUBJECT,
        },
        Row {
            case: "CreateGuardrail with a content filter carrying no type",
            method: "POST",
            path: "/guardrails".to_string(),
            body: Some(filter_without("type")),
            member: "contentPolicyConfig.filtersConfig.1.member.type".to_string(),
            subject: POSITION_SUBJECT,
        },
        // Another operation of this service, whose refusals it words by the member's POSITION
        // alone whatever the member held: an absence of its own top level is stated that way
        // too.
        Row {
            case: "CreateAdvancedPromptOptimizationJob without its outputConfig",
            method: "POST",
            path: "/advanced-prompt-optimization-jobs".to_string(),
            body: Some(json!({
                "jobName": "no-output-config",
                "inputConfig": { "s3Uri": "s3://prompts/input.jsonl" },
                "modelConfigurations": [{ "modelId": "amazon.nova-lite-v1:0" }],
            })),
            member: "outputConfig".to_string(),
            subject: POSITION_SUBJECT,
        },
    ];

    for row in rows {
        let case = row.case;
        let reply = emu.call(row.method, &row.path, row.body).await;
        let stated = refusal_message(case, &reply);
        let (member, subject) = (row.member, row.subject);
        let expected = format!(
            "{ONE_VIOLATION}{subject} at '{member}' failed to satisfy constraint: \
             {MUST_NOT_BE_NULL}"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn an_enum_clause_lists_the_filter_strengths_in_the_order_the_service_publishes() {
    let emu = emulator();
    // The value a request offends with says nothing about the set the clause lists, so the
    // rows differ along it: a strength-looking word, a lowercased admitted value, and a value
    // of another enum entirely.
    for value in ["EXTREME", "high", "GROUNDING"] {
        let case = format!("CreateGuardrail with inputStrength {value:?}");
        let reply = emu
            .call(
                "POST",
                "/guardrails",
                Some(guardrail(json!({
                    "contentPolicyConfig": {
                        "filtersConfig": [{
                            "type": "HATE",
                            "inputStrength": value,
                            "outputStrength": "HIGH",
                        }],
                    },
                }))),
            )
            .await;
        let stated = refusal_message(&case, &reply);
        let expected = format!(
            "{ONE_VIOLATION}Value at \
             'contentPolicyConfig.filtersConfig.1.member.inputStrength' failed to satisfy \
             constraint: Member must satisfy enum value set: [HIGH, LOW, MEDIUM, NONE]"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// A `topicPolicyConfig` whose one topic carries `examples`.
fn topic_with_examples(examples: Vec<String>) -> Value {
    guardrail(json!({
        "topicPolicyConfig": {
            "topicsConfig": [{
                "name": "elections",
                "definition": "questions about how to vote",
                "type": "DENY",
                "examples": examples,
            }],
        },
    }))
}

/// `count` distinct example phrases, each inside `GuardrailTopicExample`'s own `@length`.
fn phrases(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("phrase {index}")).collect()
}

#[tokio::test]
async fn the_example_phrases_of_a_topic_are_bounded_by_a_quota() {
    let emu = emulator();

    // At the bound and below it the topic is served, and the examples are read back.
    for count in [0, 1, MAX_EXAMPLES] {
        let case = format!("a topic carrying {count} example phrases");
        let created = emu.create(topic_with_examples(phrases(count))).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: inside the quota the guardrail is created, got {} {:?}",
            created.status, created.body
        );
        let read = emu.get(&created.text("guardrailId"), None).await;
        let policy = read.get("topicPolicy");
        let reported = policy
            .get("topics")
            .and_then(|topics| topics.as_array())
            .and_then(|topics| topics.first())
            .and_then(|topic| topic.get("examples"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(
            reported, count,
            "case {case:?}: the stored topic reports the phrases it was created with, got {:?}",
            read.body
        );
        emu.delete(&created.text("guardrailId"), None).await;
    }

    // Past the bound the refusal is the QUOTA, whatever the count past it is.
    for count in [MAX_EXAMPLES + 1, MAX_EXAMPLES + 4, MAX_EXAMPLES + 20] {
        let case = format!("a topic carrying {count} example phrases");
        let reply = emu.create(topic_with_examples(phrases(count))).await;
        let stated = refusal_message(&case, &reply);
        assert_eq!(
            stated, EXAMPLES_OVER_QUOTA,
            "case {case:?}: expected {EXAMPLES_OVER_QUOTA:?}, got {stated:?}"
        );
    }

    // An example PHRASE outside its own `@length` is a malformed entry rather than too many
    // of them, so it keeps the clause the model's constraint words.
    let over_long = "a".repeat(MAX_EXAMPLE_LENGTH + 1);
    let case = "a topic carrying one example phrase past its own length";
    let reply = emu.create(topic_with_examples(vec![over_long])).await;
    let stated = refusal_message(case, &reply);
    assert!(
        stated.contains("topicPolicyConfig.topicsConfig") && stated.contains("length"),
        "case {case:?}: expected the member-length clause, got {stated:?}"
    );
    assert_ne!(
        stated, EXAMPLES_OVER_QUOTA,
        "case {case:?}: a malformed phrase is not the entry quota, got {stated:?}"
    );
}
