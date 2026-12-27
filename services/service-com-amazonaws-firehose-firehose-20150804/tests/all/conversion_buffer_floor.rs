// SPDX-License-Identifier: CC0-1.0

//! The buffer a destination whose records Firehose CONVERTS is held in, over the real
//! `awsJson1_1` wire.
//!
//! The rule under test: a destination whose records Firehose converts to Parquet or ORC
//! assembles its delivered object out of the whole buffer, so the size that buffer is hinted
//! at has a floor of its OWN ([`SIZE_FLOOR`]) above the 1 MiB
//! `BufferingHints$SizeInMBs`' modelled range admits (1..128, so the floor is no modelled
//! constraint). A configuration that names a smaller size while the conversion is in force is
//! refused `InvalidArgumentException` (HTTP 400) by every path that writes a destination — so
//! the create carrying one registers no stream at all and the update carrying one leaves the
//! destination it had — and nothing of the request is interpolated into the sentence.
//!
//! The rows differ along what the rule generalises over: the size (each side of the floor,
//! both bounds of the member's own modelled range, the member left out so the size Firehose
//! applies stands), the form of `DataFormatConversionConfiguration$Enabled` (stated on,
//! stated off, left out — "Defaults to `true`"), and the serializer the conversion writes
//! with (`ParquetSerDe` and `OrcSerDe`, the two `Serializer` declares). The recorded cases —
//! a create at 63 MiB and an update that enables the conversion at 5 MiB — are two rows of
//! them.
//!
//! The harness is the lifecycle suite's.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::{
    at, error_code, error_message, Emulator, BUCKET_ARN, REGION, ROLE_ARN,
};

/// The smallest `BufferingHints$SizeInMBs` a destination whose records Firehose converts is
/// buffered to. Read here by every suite of this crate that configures a converting
/// destination, so one value is stated once.
pub(crate) const SIZE_FLOOR: i64 = 64;

/// The largest size the member's own modelled range admits
/// (`smithy_query(query="shape", shape="SizeInMBs")`: range 1..128).
const SIZE_CEILING: i64 = 128;

/// The smallest size that range admits, which a conversion in force refuses.
const SMALLEST_MODELLED_SIZE: i64 = 1;

/// The documented default of the member ("The default value is 5."), which is also the size
/// the recorded `UpdateDestination` asked for.
const DOCUMENTED_DEFAULT_SIZE: i64 = 5;

/// The sentence Firehose states over a converting destination buffered below the floor.
///
/// Wholly fixed text: it names the member and the floor the combination needs of it, and
/// interpolates nothing the request carried.
const BELOW_THE_FLOOR: &str =
    "BufferingHints.SizeInMBs must be at least 64 when data format conversion is enabled.";

/// A `DataFormatConversionConfiguration` writing `serializer`, with `enabled` as its
/// `Enabled` member (left out altogether for `None`).
fn conversion(serializer: Value, enabled: Option<bool>) -> Value {
    let mut configuration = json!({
        "SchemaConfiguration": {
            "RoleARN": ROLE_ARN,
            "DatabaseName": "analytics",
            "TableName": "events",
            "Region": REGION,
            "VersionId": "LATEST",
        },
        "InputFormatConfiguration": { "Deserializer": { "OpenXJsonSerDe": {} } },
        "OutputFormatConfiguration": { "Serializer": serializer },
    });
    if let Some(enabled) = enabled {
        configuration["Enabled"] = json!(enabled);
    }
    configuration
}

/// An extended Amazon S3 destination carrying `conversion` and, where `size` names one, a
/// `BufferingHints` whose `SizeInMBs` is it.
fn destination(size: Option<i64>, conversion: Option<Value>) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": BUCKET_ARN,
        "Prefix": "raw/",
    });
    if let Some(size) = size {
        config["BufferingHints"] = json!({ "SizeInMBs": size, "IntervalInSeconds": 60 });
    }
    if let Some(conversion) = conversion {
        config["DataFormatConversionConfiguration"] = conversion;
    }
    config
}

/// Create a stream whose sole destination is the extended Amazon S3 `config`.
async fn create(emulator: &Emulator, stream: &str, config: Value) -> (u16, Value) {
    emulator
        .call(
            "CreateDeliveryStream",
            json!({
                "DeliveryStreamName": stream,
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": config,
            }),
        )
        .await
}

/// The destination of `stream` as `DescribeDeliveryStream` reports it, with the id the next
/// update has to name.
async fn described_destination(emulator: &Emulator, stream: &str) -> (String, Value) {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "the describe of {stream:?} got {described:?}");
    let destinations = at(&described, "DeliveryStreamDescription/Destinations");
    let destination = destinations[0].clone();
    let id = destination["DestinationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    (id, destination["ExtendedS3DestinationDescription"].clone())
}

/// Update the destination of `stream` with the extended Amazon S3 `update`.
async fn update_destination(emulator: &Emulator, stream: &str, update: Value) -> (u16, Value) {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(status, 200, "the describe of {stream:?} got {described:?}");
    let version = at(&described, "DeliveryStreamDescription/VersionId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (id, _) = described_destination(emulator, stream).await;
    emulator
        .call(
            "UpdateDestination",
            json!({
                "DeliveryStreamName": stream,
                "CurrentDeliveryStreamVersionId": version,
                "DestinationId": id,
                "ExtendedS3DestinationUpdate": update,
            }),
        )
        .await
}

/// That the name `stream` is registered nowhere: the describe of it resolves no stream.
async fn registers_nothing(emulator: &Emulator, stream: &str, case: &str) {
    let (status, described) = emulator
        .call(
            "DescribeDeliveryStream",
            json!({ "DeliveryStreamName": stream }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: the describe of the refused name must be refused, got {described:?}"
    );
    assert_eq!(
        error_code(&described),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {described:?}"
    );
}

/// One create case: the size the request names, the conversion it carries, and whether the
/// configuration is refused.
struct CreateCase {
    case: &'static str,
    size: Option<i64>,
    /// `None` carries no `DataFormatConversionConfiguration` at all; `Some((serializer,
    /// enabled))` carries one writing that serializer, with that `Enabled`.
    conversion: Option<(&'static str, Option<bool>)>,
    refused: bool,
}

/// The create rows.
fn create_cases() -> Vec<CreateCase> {
    let mut rows = vec![
        CreateCase {
            case: "the smallest size the member admits, with no conversion at all",
            size: Some(SMALLEST_MODELLED_SIZE),
            conversion: None,
            refused: false,
        },
        CreateCase {
            case: "the documented default size beside a conversion carried but disabled",
            size: Some(DOCUMENTED_DEFAULT_SIZE),
            conversion: Some(("ParquetSerDe", Some(false))),
            refused: false,
        },
    ];
    // Every serializer `Serializer` declares (`smithy_query(query="shape",
    // shape="Serializer")`: `ParquetSerDe` and `OrcSerDe`), under each form of `Enabled` the
    // conversion is in force with.
    for serializer in ["ParquetSerDe", "OrcSerDe"] {
        for enabled in [None, Some(true)] {
            rows.extend([
                CreateCase {
                    case: "one MiB below the floor",
                    size: Some(SIZE_FLOOR - 1),
                    conversion: Some((serializer, enabled)),
                    refused: true,
                },
                CreateCase {
                    case: "the documented default size, which is below the floor",
                    size: Some(DOCUMENTED_DEFAULT_SIZE),
                    conversion: Some((serializer, enabled)),
                    refused: true,
                },
                CreateCase {
                    case: "the smallest size the member's own range admits",
                    size: Some(SMALLEST_MODELLED_SIZE),
                    conversion: Some((serializer, enabled)),
                    refused: true,
                },
                CreateCase {
                    case: "the floor itself",
                    size: Some(SIZE_FLOOR),
                    conversion: Some((serializer, enabled)),
                    refused: false,
                },
                CreateCase {
                    case: "the largest size the member admits",
                    size: Some(SIZE_CEILING),
                    conversion: Some((serializer, enabled)),
                    refused: false,
                },
                CreateCase {
                    case: "no buffering member at all, so the size Firehose applies",
                    size: None,
                    conversion: Some((serializer, enabled)),
                    refused: false,
                },
            ]);
        }
    }
    rows
}

/// RULE: a create whose converting destination is buffered below the floor is refused and
/// registers no stream; one at or above it is served.
#[tokio::test]
async fn a_create_that_converts_out_of_too_small_a_buffer_is_refused() {
    let emulator = Emulator::new();

    for (ordinal, row) in create_cases().into_iter().enumerate() {
        let stream = format!("conversion-floor-{ordinal}");
        let named = format!(
            "{:?} (size {:?}, conversion {:?})",
            row.case, row.size, row.conversion
        );
        let config = destination(
            row.size,
            row.conversion
                .map(|(serializer, enabled)| conversion(json!({ serializer: {} }), enabled)),
        );
        let (status, answered) = create(&emulator, &stream, config).await;
        if row.refused {
            assert_eq!(
                status, 400,
                "case {named}: the create must be refused, got {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "InvalidArgumentException",
                "case {named}: expected InvalidArgumentException, got {answered:?}"
            );
            assert_eq!(
                error_message(&answered),
                BELOW_THE_FLOOR,
                "case {named}: expected {BELOW_THE_FLOOR:?}, got {answered:?}"
            );
            registers_nothing(&emulator, &stream, &named).await;
        } else {
            assert_eq!(
                status, 200,
                "case {named}: the create must be served, got {answered:?}"
            );
        }
    }
}

/// RULE: the same floor is answered over the configuration an UPDATE leaves in force —
/// whether the update brings the small buffer, the conversion, or both — and a refused update
/// leaves the destination it had.
#[tokio::test]
async fn an_update_answers_the_floor_over_the_merged_configuration() {
    let emulator = Emulator::new();

    // A destination that converts nothing, buffered below the floor: the stored half of the
    // pair the update completes.
    let plain = "conversion-floor-update-plain";
    let (status, created) = create(
        &emulator,
        plain,
        destination(Some(DOCUMENTED_DEFAULT_SIZE), None),
    )
    .await;
    assert_eq!(status, 200, "the plain create got {created:?}");
    emulator.await_active(plain).await;

    // The recorded case: an update that turns the conversion ON while the stored buffer is
    // the one the create named.
    let (status, answered) = update_destination(
        &emulator,
        plain,
        json!({
            "RoleARN": ROLE_ARN,
            "BucketARN": BUCKET_ARN,
            "DataFormatConversionConfiguration": conversion(json!({ "ParquetSerDe": {} }), Some(true)),
        }),
    )
    .await;
    let named = "an update that enables the conversion over a stored 5 MiB buffer";
    assert_eq!(
        status, 400,
        "case {named:?}: the update must be refused, got {answered:?}"
    );
    assert_eq!(
        error_message(&answered),
        BELOW_THE_FLOOR,
        "case {named:?}: expected {BELOW_THE_FLOOR:?}, got {answered:?}"
    );
    let (_, reported) = described_destination(&emulator, plain).await;
    assert_eq!(
        reported["DataFormatConversionConfiguration"],
        Value::Null,
        "case {named:?}: the refused update must leave the destination it had, got {reported:?}"
    );

    // A destination that converts out of a buffer at the floor: the update that SHRINKS it
    // below the floor is the same fault reached from the other member.
    let converting = "conversion-floor-update-converting";
    let (status, created) = create(
        &emulator,
        converting,
        destination(
            Some(SIZE_FLOOR),
            Some(conversion(json!({ "OrcSerDe": {} }), None)),
        ),
    )
    .await;
    assert_eq!(status, 200, "the converting create got {created:?}");
    emulator.await_active(converting).await;

    let (status, answered) = update_destination(
        &emulator,
        converting,
        json!({
            "RoleARN": ROLE_ARN,
            "BucketARN": BUCKET_ARN,
            "BufferingHints": { "SizeInMBs": SIZE_FLOOR - 1, "IntervalInSeconds": 60 },
        }),
    )
    .await;
    let named = "an update that shrinks a converting destination's buffer below the floor";
    assert_eq!(
        status, 400,
        "case {named:?}: the update must be refused, got {answered:?}"
    );
    assert_eq!(
        error_message(&answered),
        BELOW_THE_FLOOR,
        "case {named:?}: expected {BELOW_THE_FLOOR:?}, got {answered:?}"
    );
    let (_, reported) = described_destination(&emulator, converting).await;
    assert_eq!(
        reported["BufferingHints"]["SizeInMBs"],
        json!(SIZE_FLOOR),
        "case {named:?}: the refused update must leave the buffer it had, got {reported:?}"
    );

    // And an update that raises the buffer to the floor while the conversion stays in force
    // is served, which is what the floor admits.
    let (status, answered) = update_destination(
        &emulator,
        converting,
        json!({
            "RoleARN": ROLE_ARN,
            "BucketARN": BUCKET_ARN,
            "BufferingHints": { "SizeInMBs": SIZE_CEILING, "IntervalInSeconds": 60 },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an update to the largest size the member admits\": got {answered:?}"
    );
    let (_, reported) = described_destination(&emulator, converting).await;
    assert_eq!(
        reported["BufferingHints"]["SizeInMBs"],
        json!(SIZE_CEILING),
        "case \"an update to the largest size the member admits\": got {reported:?}"
    );
}
