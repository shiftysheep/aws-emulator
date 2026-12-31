// SPDX-License-Identifier: CC0-1.0

//! HOW a request validator words what the payload broke.
//!
//! The rule these cases assert, over a table of constraint classes rather than one recorded
//! call:
//!
//! > A method whose request validator checks the body reports its finding as a BRACKETED LIST
//! > — `[<finding>, <finding>]` — holding one finding per rule of the `Model`'s schema the
//! > payload broke, each worded for its own rule class and naming the values that rule was
//! > decided from: the bound, the type or the properties the schema declares, and the value
//! > the payload carried. The finding names neither the schema document nor where in the
//! > payload the node sits, and it is the same text whichever side drove the call.
//!
//! The rows differ along the rule class the payload breaks — a numeric bound either way,
//! either EXCLUSIVE numeric bound, a divisor, a required property, a declared type, a string
//! length either way, a regular expression, an enumerated value, an element count, a
//! property count either way, an excluded schema, a property no declaration or expression of
//! the schema admits, a property dependency, a
//! distinctness and a choice of schemas — because the wording is per class.
//!
//! The findings are the sentences `service_common`'s one writer of them states
//! (`service_common::validation_message`), which is where every emulated service that reports
//! a schema finding takes its wording from.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    integration_response, method_response, put_integration, put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_request_validation::{create_model, create_validator};
use crate::test_invoke_method::test_invoke;

/// The media type the method declares its model for and every request below sends.
const JSON: &str = "application/json";

/// The step an execution log states the validator's finding under, which names the content
/// type the model was resolved for.
const FINDING_STEP: &str = "Request body does not match model schema for content type ";

/// The schema every row's payload is validated against: one bounded number, two bounded
/// strings, a patterned string, an enumerated string and a bounded, distinct array, plus the
/// objects whose own rules the property-count, excluded-schema, undeclared-property and
/// dependency rows break — one property per rule class a row breaks, so a row's payload
/// breaks exactly one of them.
fn bounded_schema() -> Value {
    json!({
        "$schema": "http://json-schema.org/draft-04/schema#",
        "title": "Bounded",
        "type": "object",
        "required": ["price"],
        "properties": {
            "price": { "type": "number", "minimum": 1, "maximum": 100 },
            "name": { "type": "string", "minLength": 1, "maxLength": 3 },
            "sku": { "type": "string", "pattern": "^[0-9]+$" },
            "unit": { "type": "string", "enum": ["kg", "lb"] },
            "tags": { "type": "array", "maxItems": 2, "uniqueItems": true },
            // The bounds a schema declares EXCLUSIVE, which the bound's own value breaks.
            // Draft 4 spells an exclusive bound as a flag ON the bound it makes exclusive,
            // which is the dialect `CreateModel$schema` documents a model is written in.
            "over": { "type": "number", "minimum": 10, "exclusiveMinimum": true },
            "under": { "type": "number", "maximum": 10, "exclusiveMaximum": true },
            // A count the schema requires to be a multiple of a pack size.
            "quantity": { "type": "integer", "multipleOf": 6 },
            // A choice of schemas, which a value matching BOTH branches does not satisfy.
            "either": {
                "oneOf": [
                    { "type": "integer", "minimum": 0 },
                    { "type": "integer", "maximum": 100 }
                ],
            },
            // ...and a choice of THREE, so the counts a finding states are the choice's own
            // rather than another choice's.
            "any_of_three": {
                "oneOf": [
                    { "type": "integer", "minimum": 0 },
                    { "type": "integer", "maximum": 100 },
                    { "type": "integer" }
                ],
            },
            // An object the schema bounds by how many properties it carries, at both ends.
            "pair": { "type": "object", "minProperties": 2, "maxProperties": 3 },
            // A value the schema EXCLUDES a schema for: the `not` rule, whose whole content
            // is that the instance must not match what it names.
            "flag": { "not": { "type": "boolean" } },
            // An object that admits the properties it declares and nothing else.
            "strict": {
                "type": "object",
                "properties": { "a": { "type": "string" } },
                "additionalProperties": false,
            },
            // ...and one that admits the properties an EXPRESSION covers and nothing else,
            // which is what makes a member outside every pattern an undeclared one.
            "prefixed": {
                "type": "object",
                "patternProperties": { "^x-": { "type": "string" } },
                "additionalProperties": false,
            },
            // An object one of whose properties makes ANOTHER a requirement.
            "payment": {
                "type": "object",
                "dependencies": { "card": ["cvv"] },
            },
        },
    })
}

#[tokio::test]
async fn the_validators_finding_words_the_rule_the_payload_broke() {
    // `(case, payload, the finding the validator must state)`.
    let rows: &[(&str, &str, &str)] = &[
        (
            "a number above the schema's maximum",
            r#"{"price":101}"#,
            "[numeric instance is greater than the required maximum (maximum: 100, found: 101)]",
        ),
        (
            "a number below the schema's minimum",
            r#"{"price":0}"#,
            "[numeric instance is lower than the required minimum (minimum: 1, found: 0)]",
        ),
        (
            "a property the schema requires and the payload omits",
            r#"{"name":"ab"}"#,
            r#"[object has missing required properties (["price"])]"#,
        ),
        (
            "a value of a type the schema does not admit",
            r#"{"price":"ten"}"#,
            "[instance type (string) does not match any allowed primitive type \
             (allowed: [\"number\"])]",
        ),
        (
            "a string longer than the schema admits",
            r#"{"price":10,"name":"abcd"}"#,
            r#"[string "abcd" is too long (length: 4, maximum allowed: 3)]"#,
        ),
        (
            "a string shorter than the schema admits",
            r#"{"price":10,"name":""}"#,
            r#"[string "" is too short (length: 0, required minimum: 1)]"#,
        ),
        (
            "a string outside the schema's regular expression",
            r#"{"price":10,"sku":"xx"}"#,
            r#"[ECMA 262 regex "^[0-9]+$" does not match input string "xx"]"#,
        ),
        (
            "a value outside the set the schema enumerates",
            r#"{"price":10,"unit":"furlong"}"#,
            r#"[instance value ("furlong") not found in enum (possible values: ["kg","lb"])]"#,
        ),
        (
            "an array carrying more elements than the schema admits",
            r#"{"price":10,"tags":["a","b","c"]}"#,
            "[array is too long: must have at most 2 elements but instance has 3 elements]",
        ),
        (
            "an array carrying the same element twice",
            r#"{"price":10,"tags":["a","a"]}"#,
            "[array must not contain duplicate elements]",
        ),
        // An exclusive bound is a rule of its own: the bound's own value breaks it, and the
        // finding names the bound the value had to clear rather than how far it missed.
        (
            "the exclusive minimum's own value",
            r#"{"price":10,"over":10}"#,
            "[numeric instance is not strictly greater than the required minimum 10]",
        ),
        (
            "a number below the exclusive minimum",
            r#"{"price":10,"over":9}"#,
            "[numeric instance is not strictly greater than the required minimum 10]",
        ),
        (
            "the exclusive maximum's own value",
            r#"{"price":10,"under":10}"#,
            "[numeric instance is not strictly lower than the required maximum 10]",
        ),
        // A divisor rule is stated as the DIVISION it is decided by.
        (
            "a count that is no multiple of the schema's divisor",
            r#"{"price":10,"quantity":20}"#,
            "[remainder of division is not zero (20 / 6)]",
        ),
        (
            "another count that is no multiple of it",
            r#"{"price":10,"quantity":7}"#,
            "[remainder of division is not zero (7 / 6)]",
        ),
        // A CHOICE states its own outcome: how many of the alternatives the value matched, of
        // how many the schema offers.
        (
            "a value matching both branches of a choice",
            r#"{"price":10,"either":50}"#,
            "[instance failed to match exactly one schema (matched 2 out of 2)]",
        ),
        (
            "a value matching every branch of a choice of three",
            r#"{"price":10,"any_of_three":50}"#,
            "[instance failed to match exactly one schema (matched 3 out of 3)]",
        ),
        (
            "a value matching two branches of a choice of three",
            r#"{"price":10,"any_of_three":200}"#,
            "[instance failed to match exactly one schema (matched 2 out of 3)]",
        ),
        // A count of PROPERTIES is stated as the two counts and nothing else, at either end.
        (
            "an object carrying fewer properties than the schema requires",
            r#"{"price":10,"pair":{"one":1}}"#,
            "[object has too few properties (found 1 but schema requires at least 2)]",
        ),
        (
            "an object carrying no property at all",
            r#"{"price":10,"pair":{}}"#,
            "[object has too few properties (found 0 but schema requires at least 2)]",
        ),
        (
            "an object carrying more properties than the schema admits",
            r#"{"price":10,"pair":{"a":1,"b":2,"c":3,"d":4}}"#,
            "[object has too many properties (found 4 but schema requires at most 3)]",
        ),
        // An EXCLUDED schema the instance matched states the match and nothing about the
        // value.
        (
            "a value matching the schema its own schema excludes",
            r#"{"price":10,"flag":true}"#,
            "[instance matched a schema which it should not have]",
        ),
        (
            "another value matching that excluded schema",
            r#"{"price":10,"flag":false}"#,
            "[instance matched a schema which it should not have]",
        ),
        // A property the schema admits no place for is named as the instance carried it.
        (
            "a property the object's schema does not declare",
            r#"{"price":10,"strict":{"team":"x"}}"#,
            r#"[object instance has properties which are not allowed by the schema: ["team"]]"#,
        ),
        (
            "a property outside every expression the object's schema admits",
            r#"{"price":10,"prefixed":{"team":"x"}}"#,
            r#"[object instance has properties which are not allowed by the schema: ["team"]]"#,
        ),
        // A property an EXPRESSION covers is checked against what that expression declares,
        // and the finding names the instance's own JSON type: an integral number is the
        // `integer` of JSON Schema's type vocabulary, a fractional one a `number`.
        (
            "a pattern-covered property of the wrong type",
            r#"{"price":10,"prefixed":{"x-team":12}}"#,
            "[instance type (integer) does not match any allowed primitive type \
             (allowed: [\"string\"])]",
        ),
        (
            "an integral number where the schema admits a string",
            r#"{"price":10,"name":5}"#,
            "[instance type (integer) does not match any allowed primitive type \
             (allowed: [\"string\"])]",
        ),
        (
            "a fractional number where the schema admits a string",
            r#"{"price":10,"name":5.5}"#,
            "[instance type (number) does not match any allowed primitive type \
             (allowed: [\"string\"])]",
        ),
        // A property whose presence makes another a requirement states the property that
        // carries the requirement, what it requires, and what is missing.
        (
            "a property whose dependency the object leaves out",
            r#"{"price":10,"payment":{"card":"4111"}}"#,
            "[property \"card\" of object has missing property dependencies \
             (schema requires [\"cvv\"]; missing: [\"cvv\"])]",
        ),
    ];

    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "validator-finding-wording").await;
    create_model(&gateway, &api, "Bounded", bounded_schema()).await;
    let validator = create_validator(&gateway, &api, "body", true, false).await;
    let resource = resource_under(&gateway, &api, &root, "orders").await;
    put_method(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({
            "authorizationType": "NONE",
            "requestValidatorId": validator,
            "requestModels": { JSON: "Bounded" },
        }),
    )
    .await;
    put_integration(
        &gateway,
        &api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(&gateway, &api, &resource, "POST", "200", json!({})).await;
    integration_response(
        &gateway,
        &api,
        &resource,
        "POST",
        "200",
        json!({ "responseTemplates": { JSON: r#"{"integration":"ran"}"# } }),
    )
    .await;

    for (case, payload, finding) in rows {
        let simulated = test_invoke(
            &gateway,
            &api,
            &resource,
            "POST",
            json!({
                "pathWithQueryString": "/orders",
                "headers": { "Content-Type": JSON },
                "body": payload,
            }),
        )
        .await;
        assert_eq!(
            simulated.status(),
            400,
            "case {case:?}: expected the payload to be refused 400, got {} with {:?}",
            simulated.status(),
            simulated.simulated_body()
        );
        let log = simulated
            .body
            .get("log")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        // The finding the step states, which is the step's own text after the content type it
        // names: one line of the log, so a client reads the findings off it.
        let opening = format!("{FINDING_STEP}{JSON}: ");
        let stated: Vec<&str> = log
            .lines()
            .filter_map(|line| line.split_once(" : ").map(|(_stamp, step)| step))
            .filter_map(|step| step.strip_prefix(opening.as_str()))
            .collect();
        assert_eq!(
            stated.len(),
            1,
            "case {case:?}: expected exactly one validation finding step, got {stated:?} in \
             {log:?}"
        );
        assert_eq!(
            stated[0], *finding,
            "case {case:?}: expected the finding {finding:?}, got {:?}",
            stated[0]
        );
    }
}
