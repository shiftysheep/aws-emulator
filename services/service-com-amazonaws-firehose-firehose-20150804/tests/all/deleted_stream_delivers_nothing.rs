// SPDX-License-Identifier: CC0-1.0

//! What becomes of the records a stream had buffered when the stream is DELETED.
//!
//! The rule under test: `DeleteDeliveryStream` "deletes a Firehose stream and its data", and
//! from the instant it is accepted "the service might continue to accept records, but it
//! doesn't make any guarantees with respect to delivering the data" — so the records a
//! stream's destination buffer still holds when the delete lands reach no destination at all.
//! A producer that puts a record and deletes the stream inside the buffering window its
//! destination is on therefore leaves NOTHING in that destination: no object appears under the
//! automatic `YYYY/MM/DD/HH` prefix, and the destination bucket is still empty afterwards — so
//! the client can tear it down, which `DeleteBucket` answers 204 for a bucket that "holds no
//! objects (including all object versions and delete markers)" and refuses with the 409
//! `BucketNotEmpty` for one that does.
//!
//! The rows differ along what the rule generalises over: which destination member carries the
//! Amazon S3 location (the extended member, the plain one), how the buffering is spelled (the
//! member left out, the documented defaults stated, a minutes-long interval of the caller's
//! own), how many records of what lengths one buffer holds, and whether the delete is sent once
//! or twice. One row is NOT deleted and is the control: its buffer becomes the object every
//! other row would have written, which is what makes the empty readings of the other rows a
//! reading of the rule rather than of a destination nothing ever reaches.
//!
//! Nothing here waits out a window or reads the wall clock: after the delete every surviving
//! buffer has its own clock DRIVEN past the longest interval the member admits
//! ([`Emulator::bring_buffer_due`]), the control row is then POLLED until its object is listed,
//! and the deleted rows are read only once that delivery has been observed — an event, not an
//! instant.

use serde_json::{json, Value};

use crate::delivery_stream_lifecycle::ROLE_ARN;
use crate::destination_delivery::Emulator;

/// `BufferingHints$SizeInMBs` at its documented default: "The default value is 5"
/// (`smithy_query(query="shape", shape="BufferingHints,SizeInMBs,IntervalInSeconds")`).
const DEFAULT_SIZE: i64 = 5;

/// `BufferingHints$IntervalInSeconds` at its documented default: "The default value is 300."
const DEFAULT_INTERVAL: i64 = 300;

/// The largest `IntervalInSeconds` the member admits (its published range is 0..900), far
/// longer than the case runs: a row asking for it is still inside its window when it is
/// deleted.
const LONGEST_INTERVAL: i64 = 900;

/// The smallest `SizeInMBs` the member admits (its published range is 1..128), which the few
/// small records of a row never reach — so no row here is flushed by the size condition.
const SMALLEST_SIZE: i64 = 1;

/// The `Code` S3 publishes for the refusal of a delete of a bucket that still holds something.
const BUCKET_NOT_EMPTY: &str = "BucketNotEmpty";

/// Which `CreateDeliveryStreamInput` member carries this row's Amazon S3 location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    /// `S3DestinationConfiguration`, the plain Amazon S3 destination.
    PlainS3,
    /// `ExtendedS3DestinationConfiguration`.
    ExtendedS3,
}

impl Member {
    fn wire(self) -> &'static str {
        match self {
            Member::PlainS3 => "S3DestinationConfiguration",
            Member::ExtendedS3 => "ExtendedS3DestinationConfiguration",
        }
    }
}

/// What happens to the row's stream once its records have been accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delete {
    /// Deleted once, while its buffer still holds them.
    Once,
    /// Deleted twice: a repeated delete of a stream already marked for deletion is accepted
    /// and leaves the same nothing behind.
    Twice,
    /// Not deleted: the control, whose buffer becomes the object the rule keeps the others
    /// from writing.
    Never,
}

impl Delete {
    /// How many `DeleteDeliveryStream` calls this row sends.
    fn calls(self) -> usize {
        match self {
            Delete::Once => 1,
            Delete::Twice => 2,
            Delete::Never => 0,
        }
    }
}

/// One case.
struct Row {
    case: &'static str,
    member: Member,
    /// `BufferingHints` as `(SizeInMBs, IntervalInSeconds)`; `None` leaves the member out.
    hints: Option<(i64, i64)>,
    /// The records put, one `PutRecord` each, in arrival order.
    records: &'static [&'static str],
    delete: Delete,
}

/// The cases.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no BufferingHints member at all, one small record, deleted once",
            member: Member::ExtendedS3,
            hints: None,
            records: &["one record a producer put before deleting its stream"],
            delete: Delete::Once,
        },
        Row {
            case: "the plain Amazon S3 member with the documented defaults stated, three \
                   records of different lengths",
            member: Member::PlainS3,
            hints: Some((DEFAULT_SIZE, DEFAULT_INTERVAL)),
            records: &["a", "bb", "a considerably longer third record"],
            delete: Delete::Once,
        },
        Row {
            case: "a minutes-long interval of the caller's own, two records, deleted twice",
            member: Member::ExtendedS3,
            hints: Some((SMALLEST_SIZE, LONGEST_INTERVAL)),
            records: &["first", "second"],
            delete: Delete::Twice,
        },
        Row {
            case: "the control: the same buffer, never deleted",
            member: Member::ExtendedS3,
            hints: None,
            records: &["the record of a stream that is still there"],
            delete: Delete::Never,
        },
    ]
}

/// One row under test: its stream, the bucket it was pointed at, and what its producer put.
struct Leg {
    case: &'static str,
    stream: String,
    /// Its own bucket, so "the destination holds nothing" is read per case.
    bucket: String,
    records: Vec<Vec<u8>>,
    delete: Delete,
}

#[tokio::test]
async fn a_deleted_stream_leaves_its_destination_bucket_empty_and_deletable() {
    let emulator = Emulator::new();

    // Every stream is created before any of them is awaited, so the suite spends ONE
    // clock-owed CREATING -> ACTIVE span rather than one per row.
    let mut legs: Vec<Leg> = Vec::new();
    for (ordinal, row) in rows().into_iter().enumerate() {
        let bucket = format!("deleted-stream-bucket-{ordinal}");
        let stream = format!("deleted-stream-{ordinal}");
        emulator.create_bucket(&bucket).await;
        let mut request = json!({
            "DeliveryStreamName": &stream,
            "DeliveryStreamType": "DirectPut",
        });
        request[row.member.wire()] = destination(&bucket, row.hints);
        emulator.firehose_ok("CreateDeliveryStream", request).await;
        legs.push(Leg {
            case: row.case,
            stream,
            bucket,
            records: row
                .records
                .iter()
                .map(|record| record.as_bytes().to_vec())
                .collect(),
            delete: row.delete,
        });
    }
    for leg in &legs {
        emulator.await_active(&leg.stream).await;
    }

    // The puts, then the deletes: each row's records are accepted while its stream is still
    // ACTIVE and its destination's window is still running.
    for leg in &legs {
        for record in &leg.records {
            let (status, answered) = emulator.put_record(&leg.stream, record).await;
            assert_eq!(
                status, 200,
                "case {:?}: the put must be accepted, got {answered:?}",
                leg.case
            );
        }
        for attempt in 0..leg.delete.calls() {
            let (status, answered) = emulator
                .firehose(
                    "DeleteDeliveryStream",
                    json!({ "DeliveryStreamName": &leg.stream }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: delete {} of {} must be accepted, got {answered:?}",
                leg.case,
                attempt + 1,
                leg.delete.calls()
            );
        }
        if leg.delete != Delete::Never {
            let buffered = emulator.buffered(&leg.stream);
            assert!(
                buffered.is_empty(),
                "case {:?}: the delete takes the stream's data with it, it still holds {} \
                 record(s)",
                leg.case,
                buffered.len()
            );
        }
    }

    // Whatever buffer survived has its own clock driven past the longest window its member
    // admits, so no row is left merely waiting for one: a delivery the emulator still owes is
    // owed NOW, and the read below is what materialises it.
    for leg in &legs {
        emulator.bring_buffer_due(&leg.stream);
    }

    // The control delivers, which is the event the other rows are read after: once its object
    // is listed, every delivery this store owed at that instant has been made.
    for leg in legs.iter().filter(|leg| leg.delete == Delete::Never) {
        let keys = emulator.delivered_keys(leg.case, &leg.bucket, 1).await;
        assert_eq!(
            keys.len(),
            1,
            "case {:?}: one flushed buffer is one object, got {keys:?}",
            leg.case
        );
    }

    // And no deleted row's destination holds anything at all.
    for leg in legs.iter().filter(|leg| leg.delete != Delete::Never) {
        let keys = emulator.keys_under(&leg.bucket, "").await;
        assert!(
            keys.is_empty(),
            "case {:?}: a deleted stream delivers nothing, {} holds {keys:?}",
            leg.case,
            leg.bucket
        );
    }

    // So the client's own teardown of the bucket it pointed the stream at succeeds, while the
    // control's bucket is refused for the object it really does hold.
    for leg in &legs {
        let answer = emulator.s3("DELETE", &format!("/{}", leg.bucket)).await;
        let body = String::from_utf8_lossy(&answer.body).to_string();
        match leg.delete {
            Delete::Never => {
                assert_eq!(
                    answer.status, 409,
                    "case {:?}: a bucket holding the delivered object is refused, got \
                     {body:?}",
                    leg.case
                );
                assert!(
                    body.contains(BUCKET_NOT_EMPTY),
                    "case {:?}: expected the {BUCKET_NOT_EMPTY} code, got {body:?}",
                    leg.case
                );
            }
            Delete::Once | Delete::Twice => {
                assert_eq!(
                    answer.status, 204,
                    "case {:?}: the emptied destination bucket deletes, got {body:?}",
                    leg.case
                );
                assert!(
                    body.is_empty(),
                    "case {:?}: a successful bucket delete answers an empty body, got {body:?}",
                    leg.case
                );
            }
        }
    }
}

/// The destination configuration one row is created with: an Amazon S3 location in `bucket`
/// carrying `hints`, which both members under test take as written.
fn destination(bucket: &str, hints: Option<(i64, i64)>) -> Value {
    let mut s3 = json!({
        "RoleARN": ROLE_ARN,
        "BucketARN": format!("arn:aws:s3:::{bucket}"),
        "CompressionFormat": "UNCOMPRESSED",
    });
    if let Some((size, interval)) = hints {
        s3["BufferingHints"] = json!({
            "SizeInMBs": size,
            "IntervalInSeconds": interval,
        });
    }
    s3
}
