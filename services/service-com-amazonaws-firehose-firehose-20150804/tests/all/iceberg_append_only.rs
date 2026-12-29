// SPDX-License-Identifier: CC0-1.0

//! Which way `UpdateDestination` may move the append-only delivery of an Apache Iceberg
//! Tables destination, read over the real `awsJson1_1` wire.
//!
//! The rule under test: **append-only delivery — "whether all incoming data for this delivery
//! stream will be append only (inserts only and not for updates and deletes) for Iceberg
//! delivery" (`IcebergDestinationConfiguration$AppendOnly`) — is settled when the destination
//! is CREATED, and `UpdateDestination` moves it in neither direction. An update of a
//! destination already delivering append-only has to STATE THE SETTING AS IN FORCE: unlike a
//! parameter the merge inherits, an `AppendOnly` the update leaves out is read as the member's
//! own default ("The default value is false") rather than as the stored value, so an update
//! that states the setting `false` and an update that omits it ask for the same change and are
//! both refused with `InvalidArgumentException` and the sentence Firehose states for it,
//! leaving the destination's configuration — its buffering among it — and the stream's
//! `VersionId` exactly as they were. Any other update is served and moves the version counter
//! by one, and the stored setting stays in force whatever that update states.**
//!
//! The rows differ along what the rule generalises over: the setting the destination was
//! created with (asked for, refused explicitly, left out), the FORM the update states it in
//! (false, omitted, true), and what else the update carries beside it (nothing, a buffering
//! change, a whole replaced Amazon S3 configuration) — so neither the refusal nor the
//! acceptance can depend on the one request the defect was reported for.
//!
//! The harness (`Emulator`, `at`, `error_code`, `error_message`, `s3_configuration`) is the
//! lifecycle suite's: one copy for the whole test crate.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    at, error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN,
};

/// What Firehose answers an update that would take append-only delivery away: the modelled
/// client-side fault of this operation, with the sentence stating the field whose setting
/// cannot be moved back.
const REFUSED_CODE: &str = "InvalidArgumentException";
const REFUSED_MESSAGE: &str = "AppendOnly field cannot be disabled once set to true.";

/// Where the destination's own append-only setting and buffering sit in a
/// `DescribeDeliveryStream` body's sole destination.
const APPEND_ONLY_PATH: &str = "IcebergDestinationDescription/AppendOnly";
const BUFFERING_INTERVAL_PATH: &str =
    "IcebergDestinationDescription/BufferingHints/IntervalInSeconds";

/// The buffering the destinations below are created with, so a row can tell a buffering the
/// update moved from the one the create asked for.
const CREATED_INTERVAL: i64 = 60;

/// One attempted move of the setting: a destination created one way and updated another.
struct AppendOnlyCase {
    case: &'static str,
    stream: &'static str,
    /// The `AppendOnly` the CREATE states, or `None` to leave the member out.
    created: Option<bool>,
    /// The members the `IcebergDestinationUpdate` carries.
    update: Value,
    /// Whether Firehose refuses the update.
    refused: bool,
    /// The `AppendOnly` the destination reports afterwards, refused or served.
    reported: bool,
    /// The `BufferingHints$IntervalInSeconds` it reports afterwards.
    interval: i64,
}

/// Every row, differing along the stored setting, the form the update states it in, and what
/// else the update carries.
fn append_only_cases() -> Vec<AppendOnlyCase> {
    vec![
        AppendOnlyCase {
            case: "the update states the setting off on a destination delivering append-only",
            stream: "append-only-cleared",
            created: Some(true),
            update: json!({ "AppendOnly": false }),
            refused: true,
            reported: true,
            interval: CREATED_INTERVAL,
        },
        AppendOnlyCase {
            case: "the update omits the setting and moves the buffering instead",
            stream: "append-only-omitted",
            created: Some(true),
            update: json!({ "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 120 } }),
            refused: true,
            reported: true,
            interval: CREATED_INTERVAL,
        },
        AppendOnlyCase {
            case: "the update omits the setting while replacing the whole S3 configuration",
            stream: "append-only-omitted-s3",
            created: Some(true),
            update: json!({
                "S3Configuration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "repointed/",
                },
            }),
            refused: true,
            reported: true,
            interval: CREATED_INTERVAL,
        },
        AppendOnlyCase {
            case: "the update carries the setting forward and moves the buffering",
            stream: "append-only-restated",
            created: Some(true),
            update: json!({
                "AppendOnly": true,
                "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 120 },
            }),
            refused: false,
            reported: true,
            interval: 120,
        },
        AppendOnlyCase {
            case: "the update asks to turn the setting on for a destination created without it",
            stream: "append-only-enabled",
            created: None,
            update: json!({ "AppendOnly": true }),
            refused: false,
            // Settled at create: the update is SERVED and the setting it asked for is not
            // taken up — recorded behaviour of this operation, which this suite pins because
            // the alternatives (merging the member, or refusing the move) answer the same
            // request differently.
            reported: false,
            interval: CREATED_INTERVAL,
        },
        AppendOnlyCase {
            case: "the update asks to turn the setting on while moving the buffering",
            stream: "append-only-enabled-with-buffering",
            created: Some(false),
            update: json!({
                "AppendOnly": true,
                "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 120 },
            }),
            refused: false,
            reported: false,
            interval: 120,
        },
        AppendOnlyCase {
            case: "the update omits the setting on a destination that never delivered \
                   append-only",
            stream: "append-only-absent",
            created: Some(false),
            update: json!({ "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 120 } }),
            refused: false,
            reported: false,
            interval: 120,
        },
        AppendOnlyCase {
            case: "the update states the setting off on a destination that never delivered \
                   append-only",
            stream: "append-only-still-off",
            created: Some(false),
            update: json!({ "AppendOnly": false }),
            refused: false,
            reported: false,
            interval: CREATED_INTERVAL,
        },
    ]
}

/// An `IcebergDestinationConfiguration` with every member its type requires, the one default
/// destination table a destination that routes no record per record has to name, and
/// `append_only` as the row asks for it.
fn iceberg_configuration(append_only: Option<bool>) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "CatalogConfiguration": { "CatalogARN": "arn:aws:glue:us-west-2:000000000000:catalog" },
        "DestinationTableConfigurationList": [{
            "DestinationDatabaseName": "append_db",
            "DestinationTableName": "events",
        }],
        // Firehose creates the destination table itself, so this suite needs no Data Catalog
        // target of its own.
        "TableCreationConfiguration": { "Enabled": true },
        "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": CREATED_INTERVAL },
        "S3Configuration": s3_configuration(),
    });
    if let Some(append_only) = append_only {
        config["AppendOnly"] = json!(append_only);
    }
    config
}

/// The `DeliveryStreamDescription` of `stream`.
async fn describe(emulator: &Emulator, stream: &str, case: &str) -> Value {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: describe got {status} {described:?}"
    );
    described["DeliveryStreamDescription"].clone()
}

/// RULE: the append-only delivery of an Apache Iceberg Tables destination is settled at
/// create and this operation moves it in neither direction — an update of a destination
/// already delivering append-only that does not state the setting as in force is refused, in
/// the same words whether it states the setting off or leaves it out, and changes neither the
/// destination's configuration nor the stream's version; every other update is served, moves
/// the version by one, and leaves the stored setting standing.
#[tokio::test(flavor = "multi_thread")]
async fn append_only_delivery_is_settled_when_the_destination_is_created() {
    let emulator = Emulator::new();
    let cases = append_only_cases();

    // Every row's stream is created before any is waited on, so the rows share ONE clock-owed
    // `CREATING` -> `ACTIVE` span instead of spending one apiece.
    for case in &cases {
        let (status, created) = emulator
            .call(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": case.stream,
                    "DeliveryStreamType": "DirectPut",
                    "IcebergDestinationConfiguration": iceberg_configuration(case.created),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: create got {status} {created:?}",
            case.case
        );
    }

    for case in &cases {
        // Only an `ACTIVE` stream's destination can be updated, and the settled state is the
        // clock's: the harness looks again until the description reports it.
        emulator.await_active(case.stream).await;
        let before = describe(&emulator, case.stream, case.case).await;
        let destination_id = before["Destinations"][0]["DestinationId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let version = before["VersionId"].as_str().unwrap_or_default().to_string();
        assert!(
            !destination_id.is_empty() && !version.is_empty(),
            "case {:?}: expected a version and a destination id, got {before:?}",
            case.case
        );

        let (status, answered) = emulator
            .call(
                "UpdateDestination",
                json!({
                    "DeliveryStreamName": case.stream,
                    "CurrentDeliveryStreamVersionId": version,
                    "DestinationId": destination_id,
                    "IcebergDestinationUpdate": case.update,
                }),
            )
            .await;
        if case.refused {
            assert_eq!(
                status, 400,
                "case {:?}: expected the update refused, got {status} {answered:?}",
                case.case
            );
            assert_eq!(
                error_code(&answered),
                REFUSED_CODE,
                "case {:?}: expected {REFUSED_CODE}, got {answered:?}",
                case.case
            );
            assert_eq!(
                error_message(&answered),
                REFUSED_MESSAGE,
                "case {:?}: expected {REFUSED_MESSAGE:?}, got {answered:?}",
                case.case
            );
        } else {
            assert_eq!(
                status, 200,
                "case {:?}: expected the update served, got {status} {answered:?}",
                case.case
            );
        }

        // What the stream reports afterwards: the setting itself, the buffering the update
        // carried or kept, and the version counter — which a refused update leaves alone and
        // a served one moves by exactly one.
        let after = describe(&emulator, case.stream, case.case).await;
        let destination = &after["Destinations"][0];
        assert_eq!(
            at(destination, APPEND_ONLY_PATH),
            &json!(case.reported),
            "case {:?}: expected {APPEND_ONLY_PATH} {}, got {destination:?}",
            case.case,
            case.reported
        );
        assert_eq!(
            at(destination, BUFFERING_INTERVAL_PATH),
            &json!(case.interval),
            "case {:?}: expected {BUFFERING_INTERVAL_PATH} {}, got {destination:?}",
            case.case,
            case.interval
        );
        let expected_version = if case.refused {
            version.clone()
        } else {
            let moved: u64 = version.parse::<u64>().expect("the version is a number") + 1;
            moved.to_string()
        };
        assert_eq!(
            after["VersionId"],
            json!(expected_version),
            "case {:?}: expected VersionId {expected_version:?}, got {after:?}",
            case.case
        );
    }
}
