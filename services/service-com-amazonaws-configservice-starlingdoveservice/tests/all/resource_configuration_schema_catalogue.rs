// SPDX-License-Identifier: CC0-1.0

//! The schema check `StartResourceEvaluation` runs holds for EVERY resource type whose
//! CloudFormation schema this emulator records, not only the ones a suite spells out.
//!
//! `StartResourceEvaluation` evaluates `ResourceDetails$ResourceConfiguration` "as per the
//! resource configuration schema type", whose only published value is a CloudFormation
//! resource schema; such a schema states the JSON type of every property's value, so a
//! definition carrying a value of another JSON type under one of those properties is no
//! resource of the type and the call is refused with nothing recorded.
//!
//! `resource_configuration_schema_match` pins that rule over a hand-written table of rows.
//! This suite pins the SAME rule over the recorded catalogue itself
//! (`state::resource_configuration_schema::RESOURCE_SCHEMA_PROPERTIES`, the source the
//! handler reads): every type it records, every property of every type, each submitted once
//! with a value of another JSON type than the catalogue states and once with a value of
//! that type. So a type or property added to the catalogue is held to the rule here without
//! a row being written for it, and a property mapped to the wrong JSON type shows up as a
//! definition the service refuses or accepts against its own schema.
//!
//! The harness (`Emulator`) is the one `config_setup_and_rule_loop` already builds.

use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::resource_configuration_schema::{
    PropertyType, RESOURCE_SCHEMA_PROPERTIES,
};

use crate::config_setup_and_rule_loop::Emulator;

/// The only `EvaluationMode` `StartResourceEvaluation` runs, from
/// `smithy_query(query="shape", shape="EvaluationMode")`.
const PROACTIVE: &str = "PROACTIVE";

/// The only published `ResourceConfigurationSchemaType` value, from
/// `smithy_query(query="shape", shape="ResourceConfigurationSchemaType")`.
const CFN_RESOURCE_SCHEMA: &str = "CFN_RESOURCE_SCHEMA";

/// The published maximum of `ListResourceEvaluationsPageItemLimit` (range 0..100), so one
/// page holds every evaluation a context can hold here.
const LIMIT_MAX: i64 = 100;

/// A value OF the JSON type a schema states for a property — the content is arbitrary,
/// because what the check judges is the value's JSON type and never what it says.
fn value_of_type(declared: PropertyType) -> Value {
    match declared {
        PropertyType::Boolean => json!(false),
        PropertyType::Integer => json!(1),
        PropertyType::Number => json!(1.5),
        PropertyType::String => json!("a-value"),
        PropertyType::Array => json!([]),
        PropertyType::Object => json!({}),
    }
}

/// A value of ANOTHER JSON type than `declared`: for each stated type, a JSON type the
/// schema does not admit there — the text of a boolean under a boolean (the form the
/// recorded flow sends), the text of a number under a number, a boolean under a string,
/// an object under an array and an array under an object.
fn value_of_another_type(declared: PropertyType) -> Value {
    match declared {
        PropertyType::Boolean => json!("false"),
        PropertyType::Integer => json!("1"),
        PropertyType::Number => json!("1.5"),
        PropertyType::String => json!(true),
        PropertyType::Array => json!({ "Key": "owner" }),
        PropertyType::Object => json!(["Enabled"]),
    }
}

/// The `StartResourceEvaluation` body submitting `configuration` for `resource_type` under
/// `context`.
fn start_body(resource_type: &str, configuration: &Value, context: &str) -> Value {
    json!({
        "EvaluationMode": PROACTIVE,
        "EvaluationContext": { "EvaluationContextIdentifier": context },
        "ResourceDetails": {
            "ResourceId": "catalogue-row",
            "ResourceType": resource_type,
            "ResourceConfiguration": configuration.to_string(),
            "ResourceConfigurationSchemaType": CFN_RESOURCE_SCHEMA,
        },
    })
}

/// The ids of every evaluation `ListResourceEvaluations` reports under `context`.
async fn listed_under(case: &str, emulator: &Emulator, context: &str) -> Vec<String> {
    let response = emulator
        .ok(
            "ListResourceEvaluations",
            &json!({
                "Limit": LIMIT_MAX,
                "Filters": { "EvaluationContextIdentifier": context },
            }),
        )
        .await;
    response["ResourceEvaluations"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a ResourceEvaluations list, got {response}")
        })
        .iter()
        .filter_map(|evaluation| {
            evaluation["ResourceEvaluationId"]
                .as_str()
                .map(str::to_string)
        })
        .collect()
}

/// Config's sentence for a definition that is not an instance of the schema of
/// `resource_type`, which names that type and nothing else.
fn mismatch_message(resource_type: &str) -> String {
    format!(
        "The provided resource configuration doesn't match the CloudFormation Schema for \
         {resource_type} resource type."
    )
}

/// The error code of a refusal body, as the `awsJson1_1` `__type` carries it.
fn error_code(parsed: &Value) -> String {
    parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        .unwrap_or_else(|| format!("<no __type in {parsed}>"))
}

#[tokio::test]
async fn every_recorded_property_sent_as_another_json_type_is_refused() {
    let emulator = Emulator::new();

    for schema in RESOURCE_SCHEMA_PROPERTIES {
        let resource_type = schema.resource_type;
        for (row, (property, declared)) in schema.properties.iter().enumerate() {
            let case = format!("{resource_type} {property} as another JSON type than {declared:?}");
            // One context per row, so what the row started — nothing — is the whole of
            // what its context holds.
            let context = format!("cfn-stack/{resource_type}-{row}-mismatch");
            let mut definition = serde_json::Map::new();
            definition.insert((*property).to_string(), value_of_another_type(*declared));
            let configuration = Value::Object(definition);
            let (status, parsed) = emulator
                .call(
                    "StartResourceEvaluation",
                    &start_body(resource_type, &configuration, &context),
                )
                .await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "InvalidParameterValueException"),
                "case {case:?}: expected 400 InvalidParameterValueException, got \
                 {status} {parsed}"
            );
            assert_eq!(
                parsed["message"].as_str(),
                Some(mismatch_message(resource_type).as_str()),
                "case {case:?}: expected Config's schema-mismatch sentence naming \
                 {resource_type:?}, got {parsed}"
            );
            let listed = listed_under(&case, &emulator, &context).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: a refused start records nothing under its context, got \
                 {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_definition_whose_every_recorded_property_is_of_the_stated_type_is_accepted() {
    let emulator = Emulator::new();

    for schema in RESOURCE_SCHEMA_PROPERTIES {
        let resource_type = schema.resource_type;
        let case = format!("{resource_type} with every property of the type stated for it");
        let context = format!("cfn-stack/{resource_type}-match");
        let configuration = Value::Object(
            schema
                .properties
                .iter()
                .map(|(property, declared)| ((*property).to_string(), value_of_type(*declared)))
                .collect(),
        );

        let started = emulator
            .ok(
                "StartResourceEvaluation",
                &start_body(resource_type, &configuration, &context),
            )
            .await;
        let id = started["ResourceEvaluationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: a start must answer a ResourceEvaluationId, got {started}")
            });

        // Read back through the summary: the evaluation that was started is the one the
        // definition was submitted for.
        let summary = emulator
            .ok(
                "GetResourceEvaluationSummary",
                &json!({ "ResourceEvaluationId": id }),
            )
            .await;
        assert_eq!(
            summary["ResourceDetails"]["ResourceConfiguration"].as_str(),
            Some(configuration.to_string().as_str()),
            "case {case:?}: the summary must report the definition evaluated, got {summary}"
        );
        assert_eq!(
            summary["ResourceDetails"]["ResourceType"].as_str(),
            Some(resource_type),
            "case {case:?}: the summary must report the type submitted, got {summary}"
        );

        let listed = listed_under(&case, &emulator, &context).await;
        assert_eq!(
            listed,
            vec![id.to_string()],
            "case {case:?}: the started evaluation is the one its context holds, got \
             {listed:?}"
        );
    }
}
