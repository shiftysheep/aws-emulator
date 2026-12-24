// SPDX-License-Identifier: CC0-1.0

//! What a call gated by a `JSON_SCHEMA` validator is TOLD when the candidate configuration
//! holds a value the schema's `enum` does not list.
//!
//! The rule under test, in one sentence: the `BadRequestException` such a call is refused
//! with embeds the report of the json-schema validator the check ran, so the bracketed
//! finding names the instance value that failed the keyword beside what the keyword
//! required — for `enum`, the rejected value and the possibilities the schema lists, each
//! rendered as the JSON value it is with its quotes escaped, at the json pointer of the
//! failing member — rather than a sentence this emulator wrote about it.
//!
//! Every row drives real HTTP requests through the router the emulator's front door uses,
//! and each is asserted on BOTH calls a profile's validators gate: the deployment the
//! validator refuses, and `ValidateConfiguration`, which reports the same verdict.
//!
//! The rows span what the rule generalises over rather than one recorded schema: the JSON
//! type of the rejected value, how many possibilities the schema lists and of which types,
//! and where in the document the failing node sits — a member, a nested member, an array
//! item and the document root.

use crate::appconfig_workflow::{create_application, create_environment, router, Answer};
use crate::configuration_profile_validators::{
    deployment_numbers, given_profile, given_strategy, given_version, start_deployment,
    validate_configuration, validator,
};
use crate::json_schema_validator_gate::schema_refusal;

/// The node a violation of the candidate document as a whole is reported at.
const ROOT_NODE: &str = "/";

/// The `Type` of the validators every profile below carries.
const JSON_SCHEMA: &str = "JSON_SCHEMA";

/// One row: the validator's schema, the candidate configuration, and the report the refusal
/// of both gated calls has to carry for it.
struct Row {
    case: &'static str,
    schema: &'static str,
    content: &'static str,
    node: &'static str,
    finding: &'static str,
}

/// Assert `answer` is the modelled 400 refusal carrying exactly `expected` as its `Message`.
fn assert_schema_refusal(case: &str, operation: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.status,
        400,
        "case {case:?}: {operation} must answer the modelled 400, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert!(
        answer.error_code().contains("BadRequestException"),
        "case {case:?}: {operation} must answer BadRequestException, got {:?}",
        answer.error_code()
    );
    let message = answer.string("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case:?}: {operation} must embed the validator's own report, expected \
         {expected:?}, got {message:?}"
    );
}

/// A value the schema's `enum` does not list refuses the calls the profile's validator
/// gates, and the refusal embeds the json-schema validator's own report of it: the rejected
/// value, the possibilities, and the node.
#[tokio::test]
async fn an_enum_violation_is_refused_with_the_validators_own_report() {
    let router = router();
    let application = create_application(&router, "enum-gated").await;
    let strategy = given_strategy(&router, "enum-gate-instant").await;

    let rows = [
        Row {
            case: "a string outside a two-entry enum at a member",
            schema: r#"{"$schema": "http://json-schema.org/draft-04/schema#", "type": "object", "properties": {"tier": {"type": "string", "enum": ["standard", "premium"]}}, "required": ["tier"]}"#,
            content: r#"{"tier": "platinum"}"#,
            node: "/tier",
            finding: r#"instance value (\"platinum\") not found in enum (possible values: [\"standard\",\"premium\"])"#,
        },
        Row {
            case: "a number outside a numeric enum",
            schema: r#"{"type":"object","properties":{"replicas":{"enum":[1,3,5]}}}"#,
            content: r#"{"replicas":4}"#,
            node: "/replicas",
            finding: r#"instance value (4) not found in enum (possible values: [1,3,5])"#,
        },
        Row {
            case: "a nested member outside its enum",
            schema: r#"{"type":"object","properties":{"db":{"type":"object","properties":{"engine":{"enum":["postgres","mysql"]}}}}}"#,
            content: r#"{"db":{"engine":"sqlite"}}"#,
            node: "/db/engine",
            finding: r#"instance value (\"sqlite\") not found in enum (possible values: [\"postgres\",\"mysql\"])"#,
        },
        Row {
            case: "an array item outside its enum",
            schema: r#"{"type":"object","properties":{"zones":{"type":"array","items":{"enum":["a","b"]}}}}"#,
            content: r#"{"zones":["a","c"]}"#,
            node: "/zones/1",
            finding: r#"instance value (\"c\") not found in enum (possible values: [\"a\",\"b\"])"#,
        },
        Row {
            case: "a value the enum on the document root does not admit",
            schema: r#"{"enum":["on","off"]}"#,
            content: r#""paused""#,
            node: ROOT_NODE,
            finding: r#"instance value (\"paused\") not found in enum (possible values: [\"on\",\"off\"])"#,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        // One environment and one profile per row, so no row's deployment history depends on
        // another's. Names are indexed because `Name` is `length 1..64`.
        let environment = create_environment(&router, &application, &format!("env-{index}")).await;
        let profile = given_profile(
            &router,
            &application,
            &format!("enum-gated-{index}"),
            &[validator(JSON_SCHEMA, row.schema)],
        )
        .await;
        let version = given_version(
            &router,
            &application,
            &profile,
            case,
            row.content.as_bytes(),
        )
        .await;

        let expected = schema_refusal(row.schema, row.finding, row.node);
        let refused = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            &version,
        )
        .await;
        assert_schema_refusal(case, "StartDeployment", &refused, &expected);

        let reported = validate_configuration(&router, &application, &profile, &version).await;
        assert_schema_refusal(case, "ValidateConfiguration", &reported, &expected);

        // The refusal leaves nothing behind: no deployment was recorded for it.
        let recorded = deployment_numbers(&router, &application, &environment).await;
        assert!(
            recorded.is_empty(),
            "case {case:?}: the refused deployment must not be recorded, the history holds \
             {recorded:?}"
        );
    }
}

/// A value the schema's `enum` DOES list is admitted, so the same profile deploys it and
/// `ValidateConfiguration` answers the modelled 204: the report above is a verdict about the
/// value, not about the keyword being present.
#[tokio::test]
async fn a_value_the_enum_lists_deploys() {
    let router = router();
    let application = create_application(&router, "enum-admitted").await;
    let strategy = given_strategy(&router, "enum-admit-instant").await;
    let environment = create_environment(&router, &application, "admitted").await;
    let schema = r#"{"type":"object","properties":{"tier":{"type":"string","enum":["standard","premium"]}},"required":["tier"]}"#;
    let profile = given_profile(
        &router,
        &application,
        "enum-admitting",
        &[validator(JSON_SCHEMA, schema)],
    )
    .await;
    let version = given_version(
        &router,
        &application,
        &profile,
        "a listed value",
        br#"{"tier":"premium"}"#,
    )
    .await;

    let reported = validate_configuration(&router, &application, &profile, &version).await;
    assert_eq!(
        reported.status,
        204,
        "case \"a listed value\": ValidateConfiguration must answer 204, got {} / {}",
        reported.status,
        String::from_utf8_lossy(&reported.body)
    );

    let accepted = start_deployment(
        &router,
        &application,
        &environment,
        &profile,
        &strategy,
        &version,
    )
    .await;
    assert_eq!(
        accepted.status,
        201,
        "case \"a listed value\": StartDeployment must answer 201, got {} / {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
    assert_eq!(
        deployment_numbers(&router, &application, &environment).await,
        vec![1],
        "case \"a listed value\": the deployment that proceeded belongs in the history"
    );
}
