// SPDX-License-Identifier: CC0-1.0

//! WHEN a destination that partitions its objects dynamically writes them.
//!
//! The rule under test: dynamic partitioning "creates smaller data sets from the streaming data
//! by partitioning it based on partition keys" (`DynamicPartitioningConfiguration`), and the key
//! substituted into the delivered object's own key is the only thing a client can observe of it
//! — so such a buffer is written within the span this emulator holds a buffer it splits per
//! partition key for, whichever window the destination's `BufferingHints` ask for. The hints are
//! hints ("These options are treated as hints, and therefore Firehose might choose to use
//! different values when it is optimal" — `BufferingHints`), and a partitioned destination
//! cannot ask for a short one at all: dynamic partitioning floors `IntervalInSeconds` at a
//! minute, so every window such a destination can be configured with is longer than any wait a
//! producer would have asked for.
//!
//! Each row below is one window the rule generalises over. No case drives the buffer's clock and
//! no case asserts on the wall clock: each polls its own destination until the objects its
//! partitions owe are listed, on a deadline many times the span under test.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::ROLE_ARN;
use crate::destination_delivery::Emulator;

/// How long a row's objects are waited for before the case fails: many times the span a
/// partitioned buffer is held for, so a loaded machine does not fail a delivery the clock would
/// have made. It bounds nothing the case measures.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);

/// How often the destination is polled while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The partition values the records of every row derive, one object each.
const TENANTS: &[&str] = &["acme", "globex"];

/// One row: how the destination's buffering is spelled.
struct Row {
    case: &'static str,
    /// `BufferingHints` as `(SizeInMBs, IntervalInSeconds)`; `None` leaves the member out.
    hints: Option<(i64, i64)>,
}

/// The rows, differing along the window the destination asks for: the smallest pair dynamic
/// partitioning admits (its floors, 64 MiB and 60 seconds), the largest pair the two members'
/// published ranges admit (`smithy_query(query="shape", shape="BufferingHints")`: `SizeInMBs`
/// 1..128, `IntervalInSeconds` 0..900), a size of the caller's own beside the default interval,
/// and no buffering member at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the smallest buffering dynamic partitioning admits",
            hints: Some((64, 60)),
        },
        Row {
            case: "the largest buffering the members admit",
            hints: Some((128, 900)),
        },
        Row {
            case: "a size of the caller's own beside the interval the service applies",
            hints: Some((64, 300)),
        },
        Row {
            case: "no buffering member at all",
            hints: None,
        },
    ]
}

/// The destination of a row: dynamic partitioning on, the partition key derived by a
/// `MetadataExtraction` processor, and the prefix that names each object by that key.
fn destination(bucket: &str, hints: Option<(i64, i64)>) -> Value {
    let mut config = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": format!("arn:aws:s3:::{bucket}"),
        "Prefix": "tenants/!{partitionKeyFromQuery:tenant}/",
        "ErrorOutputPrefix": "errors/!{firehose:error-output-type}/",
        "DynamicPartitioningConfiguration": { "Enabled": true },
        "ProcessingConfiguration": {
            "Enabled": true,
            "Processors": [{
                "Type": "MetadataExtraction",
                "Parameters": [
                    {
                        "ParameterName": "MetadataExtractionQuery",
                        "ParameterValue": "{tenant:.tenant}",
                    },
                    { "ParameterName": "JsonParsingEngine", "ParameterValue": "JQ-1.6" },
                ],
            }],
        },
    });
    if let Some((size_in_m_bs, interval_in_seconds)) = hints {
        config["BufferingHints"] = json!({
            "SizeInMBs": size_in_m_bs,
            "IntervalInSeconds": interval_in_seconds,
        });
    }
    config
}

#[tokio::test]
async fn a_dynamically_partitioned_buffer_is_written_whatever_window_its_hints_ask_for() {
    let emulator = Emulator::new();

    // Every stream is created before any of them is awaited, so the suite spends ONE clock-owed
    // CREATING -> ACTIVE span rather than one per row.
    let legs: Vec<(String, String, Row)> = rows()
        .into_iter()
        .enumerate()
        .map(|(ordinal, row)| {
            (
                format!("partitioned-window-bucket-{ordinal}"),
                format!("partitioned-window-stream-{ordinal}"),
                row,
            )
        })
        .collect();
    for (bucket, stream, row) in &legs {
        emulator.create_bucket(bucket).await;
        emulator
            .firehose_ok(
                "CreateDeliveryStream",
                json!({
                    "DeliveryStreamName": stream,
                    "DeliveryStreamType": "DirectPut",
                    "ExtendedS3DestinationConfiguration": destination(bucket, row.hints),
                }),
            )
            .await;
    }
    for (_, stream, _) in &legs {
        emulator.await_active(stream).await;
    }

    for (_, stream, row) in &legs {
        let records: Vec<Vec<u8>> = TENANTS
            .iter()
            .map(|tenant| format!("{{\"tenant\":\"{tenant}\",\"n\":1}}").into_bytes())
            .collect();
        let (status, put) = emulator.put_batch(stream, &records).await;
        assert_eq!(status, 200, "case {:?}: the put got {put:?}", row.case);
    }

    // One object per partition key the records derived, under the prefix that key was
    // substituted into — written by the clock alone, with nothing of this case driving it.
    for (bucket, _, row) in &legs {
        let deadline = Instant::now() + DELIVERY_DEADLINE;
        let keys = loop {
            let keys = emulator.keys_under(bucket, "tenants/").await;
            if keys.len() >= TENANTS.len() {
                break keys;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: expected {} partitioned object(s) in {bucket}, got {keys:?}",
                row.case,
                TENANTS.len()
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            keys.len(),
            TENANTS.len(),
            "case {:?}: one object per partition key, got {keys:?}",
            row.case
        );
        for tenant in TENANTS {
            let under = format!("tenants/{tenant}/");
            assert!(
                keys.iter().any(|key| key.starts_with(&under)),
                "case {:?}: expected an object under {under:?}, got {keys:?}",
                row.case
            );
        }
        // And nothing was diverted: the keys the prefix names were all derived.
        let errors = emulator.keys_under(bucket, "errors/").await;
        assert!(
            errors.is_empty(),
            "case {:?}: every record's partition key was derived, got {errors:?}",
            row.case
        );
    }
}
