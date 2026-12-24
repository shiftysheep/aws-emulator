// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service states the clauses of one `ValidationException` in, end to end
//! over the `awsJson1_1` wire (`POST /` with `X-Amz-Target: Firehose_20150804.<Operation>`)
//! through the real `MultiServiceRouter`.
//!
//! The RULE asserted here: when ONE request breaks several modelled constraints, the refusal
//! states every clause about a value outside a `@length` bound its member declares (the
//! ceiling first, then the floor) BEFORE every clause about a value outside the expression its
//! member admits (a `@pattern`), and every other requirement behind both — whichever members
//! carried them, however deep in the request they sit and whichever order the model declares
//! them in. The clauses of one class keep the order the validating walk collected them in,
//! which is the order the input shape declares its members.
//!
//! Nothing but the order is this suite's subject: the status (400), the error code
//! (`ValidationException`), the envelope (`1 validation error detected: ` for one clause,
//! `<n> validation errors detected: ` over clauses joined with `; `), the member path and
//! each requirement sentence are asserted as they already stand, so a change of order cannot
//! quietly reword a clause.
//!
//! The rows span the class rather than one case: they differ along the OPERATION
//! (`CreateDeliveryStream` and `TagDeliveryStream`), along the MEMBER (a stream name, a
//! Snowflake account URL, a nested secrets-manager role, a tag value inside a list), along
//! the DEPTH the offending member sits at (top level, nested, nested twice, a list element),
//! along the DECLARATION ORDER of the two members (the ceiling's member declared after the
//! expression's and before it), along the bound VALUE (64, 256, 512, 2048) and along the
//! NUMBER of clauses one request produces. The controls pin what the order must leave
//! alone: a single-clause refusal and a refusal whose clauses are all of one class.
//!
//! The harness (`Emulator`, `s3_configuration`, …) is the lifecycle suite's.

use serde_json::{json, Value};

use super::delivery_stream_lifecycle::{
    error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN,
};

/// The error code every input-constraint refusal of this service answers under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `DeliveryStreamName`'s modelled bounds and expression
/// (`smithy_query(query="shape", shape="DeliveryStreamName")`: `@length 1..64`,
/// `@pattern ^[a-zA-Z0-9_.-]+$`).
const DELIVERY_STREAM_NAME_MAX_LENGTH: usize = 64;
const DELIVERY_STREAM_NAME_MIN_LENGTH: usize = 1;
const DELIVERY_STREAM_NAME_PATTERN: &str = r"[a-zA-Z0-9_.-]+";

/// `RoleARN`'s modelled `@length` ceiling, which every member taking an IAM role targets
/// (`smithy_query(query="shape", shape="RoleARN")`: `@length 1..512`).
const ROLE_ARN_MAX_LENGTH: usize = 512;

/// `SnowflakeAccountUrl`'s modelled bounds and expression
/// (`smithy_query(query="shape", shape="SnowflakeAccountUrl")`: `@length 24..2048`,
/// `@pattern ^.+?\.snowflakecomputing\.com$`).
const ACCOUNT_URL_MAX_LENGTH: usize = 2048;
const ACCOUNT_URL_PATTERN: &str = r".+?\.snowflakecomputing\.com";

/// `TagValue`'s modelled `@length` ceiling
/// (`smithy_query(query="shape", shape="TagValue")`: `@length 0..256`).
const TAG_VALUE_MAX_LENGTH: usize = 256;

/// The prefix a well-formed IAM role ARN opens with, which
/// [`role_arn_past_its_ceiling`] extends past the ceiling.
const ROLE_ARN_PREFIX: &str = "arn:aws:iam::000000000000:role/";

/// A role ARN one character PAST `RoleARN`'s `@length` ceiling that still satisfies that
/// shape's expression, so the only constraint it breaks is the bound: a value failing the
/// expression as well is answered under this service's own role-ARN refusal instead, which
/// is another rule and another suite (`argument_validation`).
fn role_arn_past_its_ceiling() -> String {
    format!(
        "{ROLE_ARN_PREFIX}{}",
        "a".repeat(ROLE_ARN_MAX_LENGTH + 1 - ROLE_ARN_PREFIX.len())
    )
}

/// An account URL outside `SnowflakeAccountUrl`'s expression but inside its bounds, so the
/// only constraint it breaks is the expression.
fn account_url_outside_its_expression() -> String {
    "https://sim2real.example.com/warehouse".to_string()
}

/// An account URL one character PAST that shape's ceiling that is also outside its
/// expression, so one member breaks both constraints at once.
fn account_url_past_its_ceiling() -> String {
    "x".repeat(ACCOUNT_URL_MAX_LENGTH + 1)
}

/// A Snowflake destination configuration carrying every member the model marks `@required`
/// (`smithy_query(query="shape", shape="SnowflakeDestinationConfiguration")`), so the only
/// violations a row produces are the ones it asks for. `account_url` and the nested
/// secrets-manager role are the members the rows vary.
fn snowflake_configuration(account_url: &str, secret_role_arn: Option<&str>) -> Value {
    let mut configuration = json!({
        "AccountUrl": account_url,
        "Database": "analytics",
        "Schema": "public",
        "Table": "events",
        "RoleARN": ROLE_ARN,
        "S3Configuration": s3_configuration(),
    });
    if let Some(role_arn) = secret_role_arn {
        configuration["SecretsManagerConfiguration"] = json!({
            "Enabled": true,
            "RoleARN": role_arn,
        });
    }
    configuration
}

/// The requirement sentence a `@length` ceiling states.
fn length_ceiling(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement sentence a `@length` floor states.
fn length_floor(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement sentence a `@pattern` states, over the expression as a clause REPORTS it:
/// the model's expression without the anchors it spells a whole-value match with.
fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// One clause of a refusal: the member path and the requirement it broke, stated the way
/// this service states one — with nothing of the value that was rejected.
fn clause(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The AWS envelope over the clauses of one refusal, counting them the way it states them.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!("{count} validation errors detected: {}", clauses.join("; ")),
    }
}

/// One request that breaks several modelled constraints, and the clauses its refusal states
/// IN ORDER.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// `(member path, requirement sentence)` per clause, in the order the refusal states
    /// them.
    clauses: Vec<(String, String)>,
}

/// The rows: every combination of classes, depths and declaration orders this rule spans.
fn rows() -> Vec<Row> {
    let long_name = "a".repeat(DELIVERY_STREAM_NAME_MAX_LENGTH + 1);
    vec![
        Row {
            // The ceiling's member is declared AFTER the expression's member and sits one
            // level deeper, so the walk reports the expression first and the refusal states
            // it second.
            case: "a nested ceiling and an expression on the enclosing structure",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "snowflake-stream",
                "SnowflakeDestinationConfiguration": snowflake_configuration(
                    &account_url_outside_its_expression(),
                    Some(&role_arn_past_its_ceiling()),
                ),
            }),
            clauses: vec![
                (
                    "snowflakeDestinationConfiguration.secretsManagerConfiguration.roleARN"
                        .to_string(),
                    length_ceiling(ROLE_ARN_MAX_LENGTH),
                ),
                (
                    "snowflakeDestinationConfiguration.accountUrl".to_string(),
                    must_match(ACCOUNT_URL_PATTERN),
                ),
            ],
        },
        Row {
            // The mirror: the ceiling's member is declared BEFORE the expression's, so the
            // order the classes decide is the order the walk already found them in.
            case: "a top-level ceiling and a nested expression",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": long_name,
                "SnowflakeDestinationConfiguration": snowflake_configuration(
                    &account_url_outside_its_expression(),
                    None,
                ),
            }),
            clauses: vec![
                (
                    "deliveryStreamName".to_string(),
                    length_ceiling(DELIVERY_STREAM_NAME_MAX_LENGTH),
                ),
                (
                    "snowflakeDestinationConfiguration.accountUrl".to_string(),
                    must_match(ACCOUNT_URL_PATTERN),
                ),
            ],
        },
        Row {
            // ONE member past its ceiling and outside its expression: the two clauses are
            // about the same path, and the bound is stated first.
            case: "one member over its ceiling and outside its expression",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "snowflake-stream",
                "SnowflakeDestinationConfiguration": snowflake_configuration(
                    &account_url_past_its_ceiling(),
                    None,
                ),
            }),
            clauses: vec![
                (
                    "snowflakeDestinationConfiguration.accountUrl".to_string(),
                    length_ceiling(ACCOUNT_URL_MAX_LENGTH),
                ),
                (
                    "snowflakeDestinationConfiguration.accountUrl".to_string(),
                    must_match(ACCOUNT_URL_PATTERN),
                ),
            ],
        },
        Row {
            // Another operation, and a ceiling broken by a LIST ELEMENT's member: the
            // element's clause is still stated ahead of the expression clause about the
            // member the model declares first.
            case: "a tag value over its ceiling and a stream name outside its expression",
            operation: "TagDeliveryStream",
            request: json!({
                "DeliveryStreamName": "bad*name",
                "Tags": [{ "Key": "env", "Value": "v".repeat(TAG_VALUE_MAX_LENGTH + 1) }],
            }),
            clauses: vec![
                (
                    "tags.1.member.value".to_string(),
                    length_ceiling(TAG_VALUE_MAX_LENGTH),
                ),
                (
                    "deliveryStreamName".to_string(),
                    must_match(DELIVERY_STREAM_NAME_PATTERN),
                ),
            ],
        },
        Row {
            // The FLOOR of a member, beside the expression the same value also misses: the
            // bound opens that member's clauses here too, so both `@length` bounds are stated
            // ahead of the expression they are a measure of.
            case: "one member under its floor and outside its expression",
            operation: "DeleteDeliveryStream",
            request: json!({ "DeliveryStreamName": "" }),
            clauses: vec![
                (
                    "deliveryStreamName".to_string(),
                    length_floor(DELIVERY_STREAM_NAME_MIN_LENGTH),
                ),
                (
                    "deliveryStreamName".to_string(),
                    must_match(DELIVERY_STREAM_NAME_PATTERN),
                ),
            ],
        },
        Row {
            // A CONTROL: every clause is of one class, so the refusal keeps the order the
            // walk collected them in — the order the input shape declares the members.
            case: "two expressions, which the order must leave alone",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "bad*name",
                "SnowflakeDestinationConfiguration": snowflake_configuration(
                    &account_url_outside_its_expression(),
                    None,
                ),
            }),
            clauses: vec![
                (
                    "deliveryStreamName".to_string(),
                    must_match(DELIVERY_STREAM_NAME_PATTERN),
                ),
                (
                    "snowflakeDestinationConfiguration.accountUrl".to_string(),
                    must_match(ACCOUNT_URL_PATTERN),
                ),
            ],
        },
        Row {
            // A CONTROL: one clause has no order to it, and the envelope counts it in the
            // singular.
            case: "a single clause, which the order cannot move",
            operation: "CreateDeliveryStream",
            request: json!({
                "DeliveryStreamName": "snowflake-stream",
                "SnowflakeDestinationConfiguration": snowflake_configuration(
                    &account_url_outside_its_expression(),
                    None,
                ),
            }),
            clauses: vec![(
                "snowflakeDestinationConfiguration.accountUrl".to_string(),
                must_match(ACCOUNT_URL_PATTERN),
            )],
        },
    ]
}

#[tokio::test]
async fn a_multi_clause_refusal_states_a_length_bound_before_an_expression() {
    let emulator = Emulator::new();

    for row in rows() {
        let (status, refused) = emulator.call(row.operation, row.request.clone()).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} {refused:?}",
            row.case
        );
        let code = error_code(&refused);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {:?}: expected {VALIDATION_EXCEPTION}, got {code:?}",
            row.case
        );
        let clauses: Vec<String> = row
            .clauses
            .iter()
            .map(|(path, requirement)| clause(path, requirement))
            .collect();
        let expected = envelope(&clauses);
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_refused_request_carrying_several_faults_writes_nothing() {
    let emulator = Emulator::new();
    let stream = "ordered-refusal-stream";

    // A create breaking two constraints at once is refused as a whole: the name it asked for
    // is still free afterwards, so the ordering seam cannot have let a half-built stream
    // through.
    let (status, refused) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "SnowflakeDestinationConfiguration": snowflake_configuration(
                    &account_url_outside_its_expression(),
                    Some(&role_arn_past_its_ceiling()),
                ),
            }),
        )
        .await;
    assert_eq!(status, 400, "the refused create: got {refused:?}");

    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        status, 400,
        "a refused create holds no stream: got {status} {described:?}"
    );

    // The same name then creates normally, which is what says nothing was reserved.
    let (status, created) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "S3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                },
            }),
        )
        .await;
    assert_eq!(status, 200, "the create that follows it: got {created:?}");
}
