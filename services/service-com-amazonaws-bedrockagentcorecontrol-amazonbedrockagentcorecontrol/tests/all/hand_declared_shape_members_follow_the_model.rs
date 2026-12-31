// SPDX-License-Identifier: CC0-1.0

//! The member list of every shape whose wire form this crate declares BY HAND, pinned
//! against the shipped model.
//!
//! RULE. A structure reports exactly the members the model declares for its shape — none of
//! them missing, none invented — plus the members the recorded service carries beyond the
//! model's list; and each timestamp member takes the form the model names for its target: an
//! RFC 3339 / ISO-8601 string where that target carries `@timestampFormat("date-time")`, and
//! restJson1's own default of an epoch-seconds number where it carries no format.
//!
//! WHY THESE ROWS. Most of this service's shapes get their member list from
//! `#[smithy_macros::smithy(shape = ...)]`, which reads the model, so for them the rule holds
//! by construction. The rows below are the shapes that CANNOT keep that derive — one carries
//! a `date-time` member, whose format the derive never puts on a member schema, another
//! reports a member the model declares on no shape at all — so their member lists are
//! hand-maintained in `src/ops/types/shared_types_wire.rs` and
//! `src/ops/types/memory_extraction_health.rs` (both explained by
//! `src/ops/types/date_time_wire.rs`). A hand-maintained list can fall behind the model, and
//! a MODEL REFRESH is exactly when it would: a member added upstream would simply stop being
//! reported, with the crate still compiling and every other suite still passing.
//!
//! So the expectation is read off the model file rather than copied here, and the structure is
//! written through the same restJson1 codec a response is serialized by. The rows differ along
//! what the rule generalises over: the shape, how many members it declares, whether it carries
//! a member beyond the model's list, and which timestamp target its instants have
//! (`DateTimestamp`, which the model marks `date-time`, for three of them; the prelude
//! `smithy.api#Timestamp`, which carries no format, for the memory shapes).
//!
//! The codec and the member lookup are `tests/all/date_time_member_wire_form.rs`'s, imported
//! rather than restated, so the two files cannot disagree about what the wire form is.

use std::collections::BTreeSet;

use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_schema::Schema;
use aws_smithy_types::DateTime;
use serde_json::Value;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    AgentRuntime, GatewayRateLimitDetail, HarnessEndpoint, IndexedKey, LimitEntry, Memory,
    MemoryRecordSchema, MemoryStrategy, NamespaceKeyEntry, StrategyConfiguration,
    StreamDeliveryResources,
};
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types_local::memory_extraction_health::ExtractionHealth;

use crate::date_time_member_wire_form::rendered;

/// The model this crate is generated from, parsed.
fn model() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/smithy-model/com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol.json"
    );
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("the model file reads back: {error}"));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("the model parses: {error}"))
}

/// The members the model declares for `shape`, by name. The comparison below is on the SET of
/// names, so nothing here depends on how the JSON reader happens to order an object.
fn modelled_members<'a>(model: &'a Value, shape: &str) -> &'a serde_json::Map<String, Value> {
    model["shapes"][shape]["members"]
        .as_object()
        .unwrap_or_else(|| panic!("the model declares {shape} with members"))
}

/// Whether `target` names a shape the protocol renders as a timestamp, and whether the model
/// marks it `@timestampFormat("date-time")`: `(is_timestamp, is_date_time)`.
///
/// A member of this service targets either one of the model's own timestamp shapes or the
/// prelude `smithy.api#Timestamp`, which the model does not restate and annotates nothing for.
fn timestamp_form(model: &Value, target: &str) -> (bool, bool) {
    if target == "smithy.api#Timestamp" {
        return (true, false);
    }
    let shape = &model["shapes"][target];
    let is_timestamp = shape["type"].as_str() == Some("timestamp");
    let format = shape["traits"]["smithy.api#timestampFormat"].as_str();
    (is_timestamp, format == Some("date-time"))
}

/// The instant every row below is written at. One value is enough here: what is under test is
/// the member LIST and the JSON type each member takes, not the rendering of an instant, which
/// `tests/all/shared_shape_wire_form.rs` drives over several instants.
fn instant() -> DateTime {
    DateTime::from_millis(1_700_000_123_456)
}

/// An agent runtime with every member filled.
fn agent_runtime() -> AgentRuntime {
    AgentRuntime {
        agent_runtime_arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:runtime/\
                            Runtime_one-0123456789"
            .to_string(),
        agent_runtime_id: "Runtime_one-0123456789".to_string(),
        agent_runtime_version: "1".to_string(),
        agent_runtime_name: "Runtime_one".to_string(),
        description: "every member filled".to_string(),
        last_updated_at: instant(),
        status: "READY".to_string(),
    }
}

/// A gateway rate limit with every member filled, `description` included.
fn gateway_rate_limit() -> GatewayRateLimitDetail {
    GatewayRateLimitDetail {
        rate_limit_id: "per-tool".to_string(),
        gateway_identifier: "my-gateway-0123456789".to_string(),
        description: Some("every member filled".to_string()),
        dimension_keys: vec!["toolName".to_string()],
        entries: vec![LimitEntry::default()],
        status: "READY".to_string(),
        created_at: instant(),
        updated_at: instant(),
    }
}

/// A harness endpoint with every member filled, the four optional ones included.
fn harness_endpoint() -> HarnessEndpoint {
    HarnessEndpoint {
        harness_id: "Harness_one-0123456789".to_string(),
        harness_name: "Harness_one".to_string(),
        endpoint_name: "DEFAULT".to_string(),
        arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:harness/Harness_one-0123456789/\
              harness-endpoint/DEFAULT"
            .to_string(),
        status: "READY".to_string(),
        created_at: instant(),
        updated_at: instant(),
        live_version: Some("1".to_string()),
        target_version: Some("2".to_string()),
        description: Some("every member filled".to_string()),
        failure_reason: Some("none".to_string()),
    }
}

/// A memory strategy with every member filled, the one beyond the model's list included.
fn memory_strategy() -> MemoryStrategy {
    MemoryStrategy {
        strategy_id: "Semantic-0123456789".to_string(),
        name: "Semantic".to_string(),
        description: Some("every member filled".to_string()),
        configuration: Some(StrategyConfiguration::default()),
        r#type: "SEMANTIC".to_string(),
        namespaces: vec!["/strategies/Semantic".to_string()],
        namespace_templates: vec!["/strategies/Semantic".to_string()],
        created_at: Some(instant()),
        updated_at: Some(instant()),
        status: Some("ACTIVE".to_string()),
        memory_record_schema: Some(MemoryRecordSchema::default()),
        record_expiry_duration_days: Some(31),
        extraction_health: Some(ExtractionHealth {
            failed_memory_extraction_job_count: 0,
        }),
    }
}

/// A memory with every member filled, the one beyond the model's list included.
fn memory() -> Memory {
    Memory {
        arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:memory/Mem-0123456789".to_string(),
        id: "Mem-0123456789".to_string(),
        name: "Mem".to_string(),
        description: Some("every member filled".to_string()),
        encryption_key_arn: Some(
            "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-4000-8000-000000000000"
                .to_string(),
        ),
        memory_execution_role_arn: Some(
            "arn:aws:iam::000000000000:role/MemoryExecution".to_string(),
        ),
        event_expiry_duration: 90,
        status: "ACTIVE".to_string(),
        failure_reason: Some("none".to_string()),
        created_at: instant(),
        updated_at: instant(),
        strategies: Some(vec![memory_strategy()]),
        indexed_keys: Some(vec![IndexedKey::default()]),
        namespace_keys: Some(vec![NamespaceKeyEntry::default()]),
        stream_delivery_resources: Some(StreamDeliveryResources::default()),
        managed_by_resource_arn: Some(
            "arn:aws:bedrock-agentcore:us-east-1:000000000000:harness/Harness_one-0123456789"
                .to_string(),
        ),
        extraction_health: Some(ExtractionHealth {
            failed_memory_extraction_job_count: 0,
        }),
    }
}

/// One row: the shape as the model keys it, its schema, an instance with every member filled,
/// and the members the RECORDED service carries that the model declares on no shape.
struct Row {
    shape: &'static str,
    schema: &'static Schema,
    value: Box<dyn SerializableStruct>,
    beyond_the_model: &'static [&'static str],
}

/// Every shape of this service whose member list is hand-maintained.
///
/// Source: the `agentcore_schema_and_codec!` blocks of
/// `src/ops/types/shared_types_wire.rs` and `src/ops/types/memory_extraction_health.rs` —
/// the shapes those two modules declare a schema and codec for, which are exactly the shapes
/// `src/ops/types/shared_types.rs` renders without the derive.
fn rows() -> Vec<Row> {
    vec![
        Row {
            shape: "com.amazonaws.bedrockagentcorecontrol#AgentRuntime",
            schema: &AgentRuntime::SCHEMA,
            value: Box::new(agent_runtime()),
            beyond_the_model: &[],
        },
        Row {
            shape: "com.amazonaws.bedrockagentcorecontrol#GatewayRateLimitDetail",
            schema: &GatewayRateLimitDetail::SCHEMA,
            value: Box::new(gateway_rate_limit()),
            beyond_the_model: &[],
        },
        Row {
            shape: "com.amazonaws.bedrockagentcorecontrol#HarnessEndpoint",
            schema: &HarnessEndpoint::SCHEMA,
            value: Box::new(harness_endpoint()),
            beyond_the_model: &[],
        },
        Row {
            shape: "com.amazonaws.bedrockagentcorecontrol#Memory",
            schema: &Memory::SCHEMA,
            value: Box::new(memory()),
            beyond_the_model: &["extractionHealth"],
        },
        Row {
            shape: "com.amazonaws.bedrockagentcorecontrol#MemoryStrategy",
            schema: &MemoryStrategy::SCHEMA,
            value: Box::new(memory_strategy()),
            beyond_the_model: &["extractionHealth"],
        },
    ]
}

/// RULE, the member list: a hand-declared shape reports the model's members and the recorded
/// ones, and nothing else.
#[test]
fn a_hand_declared_shape_reports_the_models_members_and_the_recorded_ones() {
    let model = model();

    for row in rows() {
        let case = row.shape;
        let mut expected: BTreeSet<String> = modelled_members(&model, row.shape)
            .keys()
            .cloned()
            .collect();
        for member in row.beyond_the_model {
            assert!(
                !expected.contains(*member),
                "case {case:?}: the model now declares {member} itself: drop the local member \
                 from the hand-written list and let the derive render the shape again, got \
                 {expected:?}"
            );
            expected.insert((*member).to_string());
        }

        let body = rendered(case, row.schema, row.value.as_ref());
        let written: BTreeSet<String> = body
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the codec writes an object, got {body}"))
            .keys()
            .cloned()
            .collect();

        assert_eq!(
            written, expected,
            "case {case:?}: the shape reports the model's members and the recorded ones; \
             missing {:?}, unexpected {:?}",
            expected.difference(&written).collect::<Vec<_>>(),
            written.difference(&expected).collect::<Vec<_>>()
        );
    }
}

/// RULE, the form of each timestamp member: a member whose target the model marks
/// `date-time` is written as a STRING, and one whose target carries no format keeps
/// restJson1's epoch-seconds NUMBER. Which members those are is read off the model, so a
/// refresh that changes a member's target is what this fails on.
///
/// `tests/all/shared_shape_wire_form.rs` asserts the same forms for these shapes from a
/// hand-written member table; this one exists to drive that assertion off the MODEL, which is
/// what a refresh changes, so a member that changes target fails here rather than passing a
/// table nobody updated.
#[test]
fn each_timestamp_member_of_a_hand_declared_shape_takes_the_form_its_target_names() {
    let model = model();
    let mut checked = 0usize;

    for row in rows() {
        let case = row.shape;
        let body = rendered(case, row.schema, row.value.as_ref());

        for (member, declaration) in modelled_members(&model, row.shape) {
            let target = declaration["target"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: member {member} declares a target, got {declaration}")
            });
            let (is_timestamp, is_date_time) = timestamp_form(&model, target);
            if !is_timestamp {
                continue;
            }
            checked += 1;
            let value = body
                .get(member)
                .unwrap_or_else(|| panic!("case {case:?}: {member} is written, got {body}"));
            if is_date_time {
                assert!(
                    value.is_string(),
                    "case {case:?}: {member} targets {target}, which the model marks \
                     @timestampFormat(date-time), so it is written as a string, got {value}"
                );
            } else {
                assert!(
                    value.is_number(),
                    "case {case:?}: {member} targets {target}, which the model names no format \
                     for, so it keeps restJson1's epoch-seconds number, got {value}"
                );
            }
        }
    }

    // Five date-time members (one on the runtime, two each on the rate limit and the endpoint)
    // and four plain ones (two on each memory shape) — the count the rows determine exactly, so
    // a row that stops rendering a timestamp member fails here.
    assert_eq!(
        checked, 9,
        "the rows cover every timestamp member of the hand-declared shapes, got {checked}"
    );
}
