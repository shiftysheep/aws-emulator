// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal says about a value nested inside a STREAMING TABLE destination's
//! table configuration.
//!
//! RULE: a clause of this service's `ValidationException` names the member's dotted path and
//! the requirement it failed, and for a member reached INSIDE a streaming table destination's
//! table configurations it states NO value at all — the configuration describes a table this
//! service creates in another service (the table bucket it goes in, the namespace and name it
//! is created under, and the source column each partition field is built from), and a refusal
//! of any of it names the member, the bound or the expression, all from the model, and never
//! what the caller spelled there. Which half a clause states follows the MEMBER, so the rule
//! holds at every depth the configuration nests and for every constraint class a nested value
//! can break, while the list ITSELF and a member of the OTHER destination keep the value half
//! every other clause of this service carries.
//!
//! The recorded case this was derived from is one row below (a `SourceName` one character past
//! its length ceiling). The other rows differ along what the rule generalises over: which
//! nested member carried the value, how deep the configuration nests it, which element of each
//! nested list it sat in, and which constraint class it broke (past the ceiling, below the
//! floor, outside the expression).
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>` through `MultiServiceRouter::dispatch`), so the statuses,
//! codes and messages asserted here are the ones a client sees.

use serde_json::{json, Value};

use crate::channel_lifecycle::{
    dead_letter_queue, role_arn, schema_arn, storage_configuration, stream_configuration,
    table_bucket_arn,
};
use crate::constraint_refusal_wording::envelope;
use crate::stream_tags::{error_code, error_message, stream_arn, Emulator, REGION};

/// The error code every constraint refusal of this service answers with.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `@length` ceiling a partition field's source name, the destination table's name and its
/// namespace all state (`smithy_query(query="shape",shape="PartitionField,S3TablesConfiguration")`
/// -> `@length(min: 1, max: 255)` on each).
const NAME_MAX_LENGTH: usize = 255;

/// The expression a partition field's source name has to match, as a clause quotes one: the
/// model's `^[a-zA-Z0-9\.\_]+$` without the anchors a whole-value match is written with.
const SOURCE_NAME_PATTERN: &str = r"[a-zA-Z0-9\.\_]+";

/// The expression a destination table's namespace and its name have to match, quoted the same
/// way (the model's `^[0-9a-z_]+$`).
const TABLE_NAME_PATTERN: &str = "[0-9a-z_]+";

/// The expression a table bucket's ARN has to match, quoted the same way.
const TABLE_BUCKET_ARN_PATTERN: &str =
    r"arn:aws[-a-z0-9]*:s3tables:[-a-z0-9]+:\d{12}:bucket/[a-z0-9_-]{3,63}";

/// The clause a member whose value is WITHHELD earns: the path and the requirement alone.
fn withheld(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The clause every other member earns: the value as submitted, then the path and the
/// requirement.
fn echoed(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement a value longer than its `@length` ceiling failed.
fn above_the_ceiling(maximum: usize) -> String {
    format!("Member must have length less than or equal to {maximum}")
}

/// The requirement a value shorter than its `@length` floor failed.
fn below_the_floor(minimum: usize) -> String {
    format!("Member must have length greater than or equal to {minimum}")
}

/// The requirement a value outside its member's `@pattern` failed.
fn outside_the_expression(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// Where a member of the `position`th table configuration sits in a clause, as the validating
/// walk spells a path: lowerCamel members with a `<1-based index>.member` step into each
/// element.
fn configuration_path(position: usize, member: &str) -> String {
    format!(
        "s3TablesDestinationConfiguration.s3TablesConfigurationList.{position}.member.{member}"
    )
}

/// Where the source name of the `field`th partition field of the `position`th table
/// configuration sits.
fn source_name_path(position: usize, field: usize) -> String {
    configuration_path(
        position,
        &format!("partitionSpec.partitionFields.{field}.member.sourceName"),
    )
}

/// One partition field naming the source column `source`.
fn partition_field(source: &str) -> Value {
    json!({ "Transform": "TIME_HOUR", "SourceName": source })
}

/// One table configuration, partitioned by the fields given.
fn table_configuration(namespace: &str, table: &str, fields: Vec<Value>) -> Value {
    json!({
        "TableBucketARN": table_bucket_arn("withholding-tables"),
        "Namespace": namespace,
        "TableName": table,
        "CompressionType": "ZSTD",
        "PartitionSpec": { "PartitionFields": fields },
    })
}

/// A `CreateChannel` request whose streaming table destination carries the configurations
/// given, valid in every other member so a refusal of it holds exactly the clauses the case is
/// about.
fn create_to_tables(configurations: Vec<Value>) -> Value {
    create_channel(json!({
        "S3TablesDestinationConfiguration": {
            "DeadLetterQueueS3Configuration": dead_letter_queue("withholding-dlq", "errors/"),
            "S3TablesConfigurationList": configurations,
        },
    }))
}

/// A `CreateChannel` request that is valid apart from the destination handed in.
fn create_channel(destination: Value) -> Value {
    let mut body = json!({
        "ChannelName": "tables-withholding",
        "ServiceExecutionRoleARN": role_arn("channel-delivery"),
        "StreamConfigurationList": [stream_configuration(
            &stream_arn(REGION, "tables-withholding-source"),
            "GSR_JSON",
            Some(schema_arn("records", "iceberg")),
        )],
    });
    if let (Some(members), Some(named)) = (body.as_object_mut(), destination.as_object()) {
        for (member, value) in named {
            members.insert(member.clone(), value.clone());
        }
    }
    body
}

/// The one refusal `CreateChannel` answers `body` with: its message, once its status and code
/// are the ones a constraint failure earns.
async fn refusal(emulator: &Emulator, case: &str, body: &Value) -> String {
    let (status, response) = emulator.call("CreateChannel", body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the constraint refusal, got {status} with body {response}"
    );
    assert_eq!(
        error_code(&response),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {response}"
    );
    error_message(&response)
}

/// Every member nested inside a streaming table destination's table configuration states no
/// value, whichever constraint it broke and however deep the configuration nests it.
#[tokio::test]
async fn a_nested_table_configuration_member_is_never_echoed_into_a_refusal() {
    let emulator = Emulator::new();
    let too_long = "t".repeat(NAME_MAX_LENGTH + 1);
    let valid_field = partition_field("written_at");

    // (case, the request, the clauses the refusal must carry in order — the EXPRESSION a
    // member's value has to match before that member's other requirements).
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        (
            // The recorded case: a source name one character past its ceiling.
            "a source name past its length ceiling",
            create_to_tables(vec![table_configuration(
                "events",
                "records",
                vec![partition_field(&too_long)],
            )]),
            vec![withheld(
                &source_name_path(1, 1),
                &above_the_ceiling(NAME_MAX_LENGTH),
            )],
        ),
        (
            // The SECOND partition field of the configuration: the element position changes
            // the path and nothing else.
            "the second partition field's source name",
            create_to_tables(vec![table_configuration(
                "events",
                "records",
                vec![valid_field.clone(), partition_field(&too_long)],
            )]),
            vec![withheld(
                &source_name_path(1, 2),
                &above_the_ceiling(NAME_MAX_LENGTH),
            )],
        ),
        (
            "a source name outside its expression",
            create_to_tables(vec![table_configuration(
                "events",
                "records",
                vec![partition_field("written at")],
            )]),
            vec![withheld(
                &source_name_path(1, 1),
                &outside_the_expression(SOURCE_NAME_PATTERN),
            )],
        ),
        (
            // A value of no characters breaks both the expression and the floor, so the
            // refusal holds two clauses about one member and neither states a value.
            "a source name of no characters at all",
            create_to_tables(vec![table_configuration(
                "events",
                "records",
                vec![partition_field("")],
            )]),
            vec![
                withheld(
                    &source_name_path(1, 1),
                    &outside_the_expression(SOURCE_NAME_PATTERN),
                ),
                withheld(&source_name_path(1, 1), &below_the_floor(1)),
            ],
        ),
        (
            "the destination table's namespace, outside its expression",
            create_to_tables(vec![table_configuration(
                "Events",
                "records",
                vec![valid_field.clone()],
            )]),
            vec![withheld(
                &configuration_path(1, "namespace"),
                &outside_the_expression(TABLE_NAME_PATTERN),
            )],
        ),
        (
            "the destination table's name, past its length ceiling",
            create_to_tables(vec![table_configuration(
                "events",
                &"r".repeat(NAME_MAX_LENGTH + 1),
                vec![valid_field.clone()],
            )]),
            vec![withheld(
                &configuration_path(1, "tableName"),
                &above_the_ceiling(NAME_MAX_LENGTH),
            )],
        ),
        (
            "the table bucket's ARN, outside its expression",
            {
                let mut configuration =
                    table_configuration("events", "records", vec![valid_field.clone()]);
                configuration["TableBucketARN"] = json!("not-a-table-bucket-arn");
                create_to_tables(vec![configuration])
            },
            vec![withheld(
                &configuration_path(1, "tableBucketARN"),
                &outside_the_expression(TABLE_BUCKET_ARN_PATTERN),
            )],
        ),
        (
            // The contrast at the OTHER destination: a general purpose bucket's own ARN sits
            // in no withheld configuration, so it is echoed as submitted — what a clause
            // withholds follows the member, not the operation or the constraint class.
            "the general purpose destination's bucket ARN, which is echoed",
            {
                let mut storage = storage_configuration("withholding-bucket");
                storage["BucketARN"] = json!("not-a-bucket-arn");
                create_channel(json!({
                    "S3DestinationConfiguration": { "StorageConfiguration": storage },
                }))
            },
            vec![echoed(
                "not-a-bucket-arn",
                "s3DestinationConfiguration.storageConfiguration.bucketARN",
                // The model's own expression without its anchors
                // (`smithy_query(query="shape",shape="com.amazonaws.kinesis#S3StorageConfiguration")`
                // -> `BucketARN`).
                &outside_the_expression(r"arn:aws[-a-z0-9]*:s3:::[a-z0-9._-]{3,63}"),
            )],
        ),
    ];

    for (case, body, clauses) in rows {
        let stated = refusal(&emulator, case, &body).await;
        let expected = envelope(
            &clauses
                .iter()
                .map(String::as_str)
                .collect::<Vec<&str>>(),
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// No refusal of a request carrying such a value holds that value anywhere in its message —
/// not in a clause, not in the envelope, whatever else the request got wrong.
#[tokio::test]
async fn no_part_of_a_refusal_holds_the_submitted_nested_value() {
    let emulator = Emulator::new();
    // One recognisable value of each class the nested members can break, every one of which
    // must not come back: past the ceiling, outside the expression on a space, and outside it
    // on a character the charset leaves out.
    let values = [
        "t".repeat(NAME_MAX_LENGTH + 1),
        "written at".to_string(),
        "written-at".to_string(),
    ];
    for value in values {
        let case = format!("a source name {value:?} beside a channel name that is also refused");
        // A second broken member, so the refusal carries clauses about both and still echoes
        // nothing of the nested value.
        let mut body = create_to_tables(vec![table_configuration(
            "events",
            "records",
            vec![partition_field(&value)],
        )]);
        body["ChannelName"] = json!("not a channel name!!");
        let stated = refusal(&emulator, &case, &body).await;
        assert!(
            !stated.contains(&value),
            "case {case:?}: no part of the refusal states the submitted value, got {stated:?}"
        );
        assert!(
            stated.contains("sourceName"),
            "case {case:?}: the refusal still names the member at fault, got {stated:?}"
        );
    }
}
