// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a role ARN gets, over the `awsJson1_1` wire, and how a destination that
//! has to be built whole states the role it did not get.
//!
//! Two rules, each asserted over a SET of inputs rather than over one recorded request:
//!
//! 1. a `RoleARN` outside the `@length` bounds its member declares
//!    (`smithy_query(query="shape", shape="RoleARN")`: `@length` 1..512, `@pattern`
//!    `^arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+$`) is a REQUEST-SHAPE fault: the
//!    bound measures the value before anything reads its form, so the refusal is the
//!    `ValidationException` constraint report over every constraint that value broke —
//!    the bound, and the expression as well when the value is not a role ARN either — each
//!    clause naming the member's own wire path. Only a value WITHIN those bounds whose
//!    form is not an IAM role ARN is the service's own `InvalidParameterValueException`
//!    "Invalid role ARN." (the `argument_validation` suite owns that half of the rule and
//!    this suite keeps it as the contrast row). The measure is taken over the WHOLE
//!    request, so a refusal carrying a bound broken at ANY member is that report;
//! 2. an Amazon S3 destination configuration this operation has to build WHOLE — a
//!    destination of a new type merges no parameter, and an S3 backup a destination did
//!    not have yet holds none to merge into — that carries no `RoleARN` is refused with
//!    the sentence Firehose states for that one missing parameter, which names the
//!    parameter and the destination it is required for and nothing of the request.
//!
//! The harness (`Emulator`, `s3_configuration`, `error_code`, `error_message`) is the
//! lifecycle suite's, so every request here goes through the same real router.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, REGION, ROLE_ARN,
};
// The clause one `@pattern` constraint states is the `refusal_messages` suite's wording, so
// both suites state one constraint in one sentence.
use crate::refusal_messages::{must_match, splunk_configuration};

/// The code a request-shape refusal answers under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The code the service's own role check answers under.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The sentence that code carries.
const INVALID_ROLE_ARN: &str = "Invalid role ARN.";

/// The code a destination-argument fault answers under
/// (`smithy_query(query="operation", operation="UpdateDestination")`).
const INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// `RoleARN`'s `@length` bounds, read from the shape every role member targets
/// (`smithy_query(query="shape", shape="RoleARN")`).
const ROLE_ARN_MIN_LENGTH: usize = 1;
const ROLE_ARN_MAX_LENGTH: usize = 512;

/// `RoleARN`'s `@pattern` as a constraint clause reports it: the model's expression with
/// the anchoring normalised away (`crate::refusal_messages` owns that rendering rule).
const REPORTED_ROLE_ARN_PATTERN: &str = r"arn:.*:iam::\d{12}:role/[a-zA-Z_0-9+=,.@\-_/]+";

/// A role ARN of the modelled form that is one character PAST the length ceiling: the role
/// name is padded, so the only constraint it breaks is the bound.
fn over_long_role_arn() -> String {
    let prefix = "arn:aws:iam::000000000000:role/";
    format!(
        "{prefix}{}",
        "a".repeat(ROLE_ARN_MAX_LENGTH + 1 - prefix.len())
    )
}

/// A value past the length ceiling that is not a role ARN either: it breaks the bound and
/// the expression at once.
fn over_long_non_role() -> String {
    "x".repeat(ROLE_ARN_MAX_LENGTH + 1)
}

/// The clause a refusal states for the constraint `requirement` at `member`.
///
/// Built here rather than taken from `crate::refusal_messages::value_at`, which envelopes one
/// clause: a value outside its bound that is not a role ARN either breaks TWO constraints, and
/// the rows below assert the whole report over both clauses.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The whole message a refusal of `member` states, over the clauses `requirements` in the
/// order this service states them (the `@length` bound, then the expression).
fn report(member: &str, requirements: &[String]) -> String {
    let clauses: Vec<String> = requirements
        .iter()
        .map(|requirement| clause(member, requirement))
        .collect();
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!("{count} validation errors detected: {}", clauses.join("; ")),
    }
}

/// The requirement clause a `@length` floor, a `@length` ceiling and the role expression
/// each state.
fn length_floor() -> String {
    format!("Member must have length greater than or equal to {ROLE_ARN_MIN_LENGTH}")
}
fn length_ceiling() -> String {
    format!("Member must have length less than or equal to {ROLE_ARN_MAX_LENGTH}")
}
fn must_match_role_arn() -> String {
    must_match(REPORTED_ROLE_ARN_PATTERN)
}

/// One place a request carries a role ARN: the request that carries it there, and the wire
/// path a refusal names it at.
struct RoleMember {
    case: &'static str,
    operation: &'static str,
    /// The lower-camel dotted path the member is submitted at.
    path: &'static str,
    /// Builds the request carrying `role_arn` in this member, for the stream `stream`.
    request: fn(&str, &str) -> Value,
}

/// A stream the update rows are applied to, with the version and destination id an update
/// has to present.
struct Updatable {
    stream: String,
    version: String,
    destination_id: String,
}

/// Every member below targets the one `RoleARN` shape, so the rule has to hold for all of
/// them — the members the issue cited (an HTTP endpoint update's own role, the role of an
/// Apache Iceberg update's nested Amazon S3 configuration, the role of an extended Amazon
/// S3 update's backup) and the ones it did not (a create's destination role, a create's
/// source role).
fn role_members() -> Vec<RoleMember> {
    vec![
        RoleMember {
            case: "the role of an HTTP endpoint update",
            operation: "UpdateDestination",
            path: "httpEndpointDestinationUpdate.roleARN",
            request: |_stream, role_arn| {
                json!({ "HttpEndpointDestinationUpdate": { "RoleARN": role_arn } })
            },
        },
        RoleMember {
            case: "the role of an Apache Iceberg update's nested S3 configuration",
            operation: "UpdateDestination",
            path: "icebergDestinationUpdate.s3Configuration.roleARN",
            request: |_stream, role_arn| {
                json!({
                    "IcebergDestinationUpdate": {
                        "S3Configuration": { "RoleARN": role_arn, "BucketARN": BUCKET_ARN },
                    },
                })
            },
        },
        RoleMember {
            case: "the role of an extended S3 update's backup destination",
            operation: "UpdateDestination",
            path: "extendedS3DestinationUpdate.s3BackupUpdate.roleARN",
            request: |_stream, role_arn| {
                json!({
                    "ExtendedS3DestinationUpdate": {
                        "S3BackupUpdate": { "RoleARN": role_arn, "BucketARN": BUCKET_ARN },
                    },
                })
            },
        },
        RoleMember {
            case: "the role of a create's Amazon S3 destination",
            operation: "CreateDeliveryStream",
            path: "s3DestinationConfiguration.roleARN",
            request: |stream, role_arn| {
                json!({
                    "DeliveryStreamName": format!("{stream}-created"),
                    "S3DestinationConfiguration": {
                        "RoleARN": role_arn,
                        "BucketARN": BUCKET_ARN,
                    },
                })
            },
        },
        RoleMember {
            case: "the role a Kinesis-sourced create reads its source with",
            operation: "CreateDeliveryStream",
            path: "kinesisStreamSourceConfiguration.roleARN",
            request: |stream, role_arn| {
                json!({
                    "DeliveryStreamName": format!("{stream}-sourced"),
                    "DeliveryStreamType": "KinesisStreamAsSource",
                    "KinesisStreamSourceConfiguration": {
                        "KinesisStreamARN":
                            format!("arn:aws:kinesis:{REGION}:000000000000:stream/{stream}"),
                        "RoleARN": role_arn,
                    },
                    "S3DestinationConfiguration": s3_configuration(),
                })
            },
        },
    ]
}

/// A stream created with the smallest valid Amazon S3 destination, settled, and read back
/// for the version and destination id its updates present.
async fn updatable(emulator: &Emulator, stream: &str) -> Updatable {
    emulator.create_stream(stream, None).await;
    emulator.await_active(stream).await;
    updatable_of(emulator, stream).await
}

/// `member`'s request for `role_arn`, with the members an `UpdateDestination` always
/// carries filled in from `target`.
fn request_for(member: &RoleMember, target: &Updatable, role_arn: &str) -> Value {
    let mut request = (member.request)(&target.stream, role_arn);
    if member.operation == "UpdateDestination" {
        request["DeliveryStreamName"] = json!(target.stream);
        request["CurrentDeliveryStreamVersionId"] = json!(target.version);
        request["DestinationId"] = json!(target.destination_id);
    }
    request
}

#[tokio::test]
async fn a_role_arn_outside_its_length_bounds_is_reported_as_a_constraint_violation() {
    let emulator = Emulator::new();
    let target = updatable(&emulator, "role-bounds").await;

    // (case, the value, the requirements the refusal states for it) — the floor, the
    // ceiling, and a value breaking a bound and the expression together.
    let values: Vec<(&str, String, Vec<String>)> = vec![
        (
            "below the length floor (the empty value)",
            String::new(),
            vec![length_floor(), must_match_role_arn()],
        ),
        (
            "past the length ceiling, otherwise a role ARN",
            over_long_role_arn(),
            vec![length_ceiling()],
        ),
        (
            "past the length ceiling and not a role ARN",
            over_long_non_role(),
            vec![length_ceiling(), must_match_role_arn()],
        ),
    ];

    for member in role_members() {
        for (value_case, role_arn, requirements) in &values {
            let case = format!("{} / {value_case}", member.case);
            let (status, refused) = emulator
                .call(member.operation, request_for(&member, &target, role_arn))
                .await;
            assert_eq!(status, 400, "case {case:?}: got {status} {refused:?}");
            let code = error_code(&refused);
            assert_eq!(
                code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the request-shape code, got {code:?} in {refused:?}"
            );
            let expected = report(member.path, requirements);
            let message = error_message(&refused);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // The rejected value is the caller's own and this service quotes none of it.
            assert!(
                role_arn.is_empty() || !message.contains(role_arn.as_str()),
                "case {case:?}: the rejected value must not be echoed, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_role_arn_inside_its_length_bounds_keeps_the_services_own_role_refusal() {
    let emulator = Emulator::new();
    let target = updatable(&emulator, "role-form").await;

    // Values the bounds admit whose FORM is not an IAM role ARN: the service validates the
    // role itself, so the answer is its own code and sentence, at the same members.
    let values = [
        ("not an ARN at all", "firehose-delivery".to_string()),
        (
            "an ARN naming another IAM entity type",
            "arn:aws:iam::000000000000:user/delivery".to_string(),
        ),
        (
            "the longest value the ceiling admits, still not a role ARN",
            "x".repeat(ROLE_ARN_MAX_LENGTH),
        ),
    ];

    for member in role_members() {
        for (value_case, role_arn) in &values {
            let case = format!("{} / {value_case}", member.case);
            let (status, refused) = emulator
                .call(member.operation, request_for(&member, &target, role_arn))
                .await;
            assert_eq!(status, 400, "case {case:?}: got {status} {refused:?}");
            let code = error_code(&refused);
            assert_eq!(
                code, INVALID_PARAMETER_VALUE,
                "case {case:?}: expected the service's own role code, got {code:?} in \
                 {refused:?}"
            );
            let message = error_message(&refused);
            assert_eq!(
                message, INVALID_ROLE_ARN,
                "case {case:?}: expected {INVALID_ROLE_ARN:?}, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_length_bound_broken_anywhere_in_the_request_is_the_boundarys_report() {
    let emulator = Emulator::new();

    // `DeliveryStreamName` is `@length(1..64)` (`smithy_query(query="shape",
    // shape="DeliveryStreamName")`), so a name one character past its ceiling breaks a
    // bound while the role beside it breaks only its expression: the measure is taken over
    // the whole request, so the refusal is the boundary's report over both clauses — the
    // ceiling first, then the expression — and not the service's own role sentence.
    let over_long_name = "n".repeat(65);
    let (status, refused) = emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": over_long_name,
                "S3DestinationConfiguration": {
                    "RoleARN": "not-an-arn",
                    "BucketARN": BUCKET_ARN,
                },
            }),
        )
        .await;
    assert_eq!(status, 400, "got {status} {refused:?}");
    let code = error_code(&refused);
    assert_eq!(
        code, VALIDATION_EXCEPTION,
        "expected the request-shape code, got {code:?} in {refused:?}"
    );
    let expected = format!(
        "2 validation errors detected: {}; {}",
        clause("deliveryStreamName", "Member must have length less than or equal to 64"),
        clause("s3DestinationConfiguration.roleARN", &must_match_role_arn())
    );
    let message = error_message(&refused);
    assert_eq!(
        message, expected,
        "expected {expected:?}, got {message:?}"
    );
}

/// One row of the required-role table: the destination the stream is created with, and the
/// update whose Amazon S3 destination configuration carries no role.
struct RequiredRoleCase {
    case: &'static str,
    /// The `CreateDeliveryStream` member the stream is created with; `None` for the
    /// smallest Amazon S3 destination the harness creates.
    created: Option<(&'static str, Value)>,
    update: Value,
}

#[tokio::test]
async fn an_s3_destination_built_whole_without_a_role_names_the_parameter_it_needs() {
    // The sentence Firehose states for the one missing parameter: fixed text naming the
    // parameter and the destination it is required for, with nothing of the request in it.
    const REQUIRED_S3_ROLE_ARN: &str = "Role ARN is required for S3 destination";

    // Every row builds an Amazon S3 destination configuration from scratch — as the
    // destination itself, as the nested `S3Update` of another destination, and as a backup
    // the stored destination did not have — so every row states that one parameter.
    let rows: Vec<RequiredRoleCase> = vec![
        RequiredRoleCase {
            case: "a backup destination added to the stored Amazon S3 destination",
            created: None,
            update: json!({
                "ExtendedS3DestinationUpdate": {
                    "S3BackupMode": "Enabled",
                    "S3BackupUpdate": { "BucketARN": BUCKET_ARN },
                },
            }),
        },
        RequiredRoleCase {
            case: "the Amazon S3 destination of a type change",
            created: Some(("SplunkDestinationConfiguration", splunk_configuration())),
            update: json!({ "S3DestinationUpdate": { "BucketARN": BUCKET_ARN } }),
        },
        RequiredRoleCase {
            case: "the extended Amazon S3 destination of a type change",
            created: Some(("SplunkDestinationConfiguration", splunk_configuration())),
            update: json!({ "ExtendedS3DestinationUpdate": { "BucketARN": BUCKET_ARN } }),
        },
        RequiredRoleCase {
            case: "the nested Amazon S3 configuration of a type change",
            created: Some(("SplunkDestinationConfiguration", splunk_configuration())),
            update: json!({
                "RedshiftDestinationUpdate": {
                    "RoleARN": ROLE_ARN,
                    "ClusterJDBCURL": "jdbc:redshift://cluster.example.com:5439/warehouse",
                    "CopyCommand": { "DataTableName": "events" },
                    "S3Update": { "BucketARN": BUCKET_ARN },
                },
            }),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let stream = format!("required-role-{index}");
        let case = row.case;
        match row.created {
            Some((member, config)) => {
                let mut request = json!({ "DeliveryStreamName": stream });
                request[member] = config;
                let (status, answered) = emulator.call("CreateDeliveryStream", request).await;
                assert_eq!(status, 200, "case {case:?}: create got {answered:?}");
            }
            None => emulator.create_stream(&stream, None).await,
        }
        emulator.await_active(&stream).await;
        let target = updatable_of(&emulator, &stream).await;
        let mut request = row.update;
        request["DeliveryStreamName"] = json!(target.stream);
        request["CurrentDeliveryStreamVersionId"] = json!(target.version);
        request["DestinationId"] = json!(target.destination_id);

        let (status, refused) = emulator.call("UpdateDestination", request).await;
        assert_eq!(status, 400, "case {case:?}: got {status} {refused:?}");
        let code = error_code(&refused);
        assert_eq!(
            code, INVALID_ARGUMENT,
            "case {case:?}: expected the argument code, got {code:?} in {refused:?}"
        );
        let message = error_message(&refused);
        assert_eq!(
            message, REQUIRED_S3_ROLE_ARN,
            "case {case:?}: expected {REQUIRED_S3_ROLE_ARN:?}, got {message:?}"
        );
    }
}

/// The version and destination id of a stream that is already created and settled.
async fn updatable_of(emulator: &Emulator, stream: &str) -> Updatable {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "describe {stream}: got {described:?}");
    let description = &described["DeliveryStreamDescription"];
    Updatable {
        stream: stream.to_string(),
        version: description["VersionId"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        destination_id: description["Destinations"][0]["DestinationId"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    }
}
