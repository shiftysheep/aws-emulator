// SPDX-License-Identifier: CC0-1.0

//! What `CreateDeliveryStream` leaves behind, and what the client's own NEXT call then
//! finds, read over the `awsJson1_1` wire.
//!
//! The rule under test: **a resource whose creation a service reports asynchronously is
//! answered in its transient state — "This is an asynchronous operation that immediately
//! returns. The initial status of the Firehose stream is CREATING" — and the creation it
//! still owes is settled within a span SHORTER than the call the client reads it back with,
//! because every call that client makes next is refused until it settles ("After the
//! Firehose stream is created, its status is ACTIVE and it now accepts data ... Attempts to
//! send data to a delivery stream that is not in the ACTIVE state cause an exception"). So
//! the create-then-poll-then-use sequence the service documents completes for a client that
//! paces it by its own clock, whatever this host's clock did.**
//!
//! Two halves, one per test below:
//!
//! 1. What a create leaves: the stream is `CREATING` with its activation owed (the SSE a
//!    create asked for `ENABLING` with it), and the span it is owed is non-zero and well
//!    inside one control-plane call ([`WITHIN_ONE_CALL`]). That span is the one thing about
//!    a create a client cannot read off the wire — by the time a call of the client's is
//!    answered the creation has settled — so it is read from the register.
//! 2. What the client's next call finds: whichever call a client makes after the create is
//!    served as on a settled stream — the description reports `ACTIVE` (and `ENABLED`), a
//!    put and a batch are taken and report the settled encryption, a destination update is
//!    served, and a delete is accepted. Each row makes exactly ONE call after its create;
//!    the wait before it is on the owed creation coming due and not on a duration, and it
//!    is not a call of the client's.
//!
//! The rows span what the rule generalises over: the destination kind a stream is created
//! with (a plain and an extended Amazon S3 destination), the encryption a create asks for
//! (none, a service-owned CMK, a customer managed one), and the operation the client calls
//! next (describe, put, batch, update, delete).
//!
//! The harness (`Emulator`, `at`, `s3_configuration`) is the lifecycle suite's and the CMK
//! fixture the encryption suite's: one copy of each.

use std::time::Duration;

use serde_json::{json, Value};

use crate::delivery_stream_encryption::key_arn;
use crate::delivery_stream_lifecycle::{at, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN};

/// The most a created stream may still owe its activation for: a bound on the CLASS of
/// span, not the emulator's own constant.
///
/// What the span has to be shorter than is the call a client reads the stream back with. A
/// control-plane call of this suite's own client — in-process, no socket — costs
/// milliseconds on a loaded machine, and a client reaching the emulator over the wire pays
/// more still, so a span inside this bound is one no client's next call lands before.
const WITHIN_ONE_CALL: Duration = Duration::from_millis(100);

/// The `VersionId` a stream a create has just minted carries, which is what an update of
/// its destination has to state as `CurrentDeliveryStreamVersionId`: Firehose numbers a
/// configuration from one and the destination ids of a stream likewise
/// (`DeliveryStreamDescription$VersionId`, `DestinationDescription$DestinationId`), both
/// asserted against a described stream by the lifecycle suite.
const CREATED_VERSION: &str = "1";
/// See [`CREATED_VERSION`].
const CREATED_DESTINATION: &str = "destinationId-000000000001";

/// Where the stream's own status and its SSE status sit in a `DescribeDeliveryStream` body.
const STATUS_PATH: &str = "DeliveryStreamDescription/DeliveryStreamStatus";
/// See [`STATUS_PATH`].
const ENCRYPTION_STATUS_PATH: &str =
    "DeliveryStreamDescription/DeliveryStreamEncryptionConfiguration/Status";

/// One created stream: the request members beside `DeliveryStreamName`, and the SSE state
/// its create asks for, reported while the create is in flight and once it has settled.
struct CreateCase {
    case: &'static str,
    stream: &'static str,
    create: Value,
    /// `(the status reported while the create is in flight, the settled one)`.
    encryption: (&'static str, &'static str),
}

/// Every create shape the rule is asserted over: the destination kind, and the encryption
/// the create asks for.
fn create_cases() -> Vec<CreateCase> {
    vec![
        CreateCase {
            case: "a plain Amazon S3 destination, no encryption asked for",
            stream: "settles-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
            }),
            encryption: ("DISABLED", "DISABLED"),
        },
        CreateCase {
            case: "an extended Amazon S3 destination, no encryption asked for",
            stream: "settles-extended-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "settled/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
            }),
            encryption: ("DISABLED", "DISABLED"),
        },
        CreateCase {
            case: "server-side encryption under a service-owned CMK",
            stream: "settles-sse-owned",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
                "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
            }),
            encryption: ("ENABLING", "ENABLED"),
        },
        CreateCase {
            case: "server-side encryption under a customer managed CMK",
            stream: "settles-sse-customer",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "settled-sse/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
                "DeliveryStreamEncryptionConfigurationInput": {
                    "KeyType": "CUSTOMER_MANAGED_CMK",
                    "KeyARN": key_arn("settles-key"),
                },
            }),
            encryption: ("ENABLING", "ENABLED"),
        },
    ]
}

/// Create `case`'s stream and answer what it was named.
async fn create(emulator: &Emulator, case: &CreateCase) {
    let mut request = case.create.clone();
    request["DeliveryStreamName"] = json!(case.stream);
    let (status, created) = emulator.call("CreateDeliveryStream", request).await;
    assert_eq!(
        status, 200,
        "case {:?}: create got {status} {created:?}",
        case.case
    );
}

/// RULE, first half: a create answers with the stream in its transient state and the
/// creation still owed, and the span it is owed is non-zero and inside one control-plane
/// call of the client's.
#[tokio::test]
async fn a_create_leaves_the_creation_owed_for_less_than_one_call() {
    for case in create_cases() {
        let emulator = Emulator::new();
        create(&emulator, &case).await;

        // Held, so what is read below is what the create left rather than what a call of
        // this test's has since settled.
        emulator.hold_creation(case.stream);
        let (status, described) = emulator
            .call(
                "DescribeDeliveryStream",
                json!({ "DeliveryStreamName": case.stream }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: describe got {status} {described:?}",
            case.case
        );
        let reported = at(&described, STATUS_PATH);
        assert_eq!(
            reported,
            &json!("CREATING"),
            "case {:?}: a create leaves the stream creating, got {reported:?}",
            case.case
        );
        let sse = at(&described, ENCRYPTION_STATUS_PATH);
        assert_eq!(
            sse,
            &json!(case.encryption.0),
            "case {:?}: a create leaves the encryption it asked for {:?}, got {sse:?}",
            case.case,
            case.encryption.0
        );

        // And the span the create itself left owed: the hold above moved that instant, so
        // the span is read from a stream created for this assertion alone.
        let emulator = Emulator::new();
        create(&emulator, &case).await;
        let owed = emulator
            .creation_owed_for(case.stream)
            .unwrap_or_else(|| panic!("case {:?}: the create owes an activation", case.case));
        assert!(
            owed > Duration::ZERO,
            "case {:?}: the creation is owed a span, not applied by the create itself, got \
             {owed:?}",
            case.case
        );
        assert!(
            owed <= WITHIN_ONE_CALL,
            "case {:?}: the creation is owed for less than one call of the client's \
             ({WITHIN_ONE_CALL:?}), got {owed:?}",
            case.case
        );
    }
}

/// What the client calls after its create, and what that one call has to be answered.
struct NextCall {
    case: &'static str,
    operation: &'static str,
    /// Builds the request for a stream of that name.
    request: fn(&str) -> Value,
    /// Members the answer has to carry, each as a path under the response body and the
    /// value it must hold. `encrypted` is filled from the row's own create.
    checks: fn(&CreateCase) -> Vec<(&'static str, Value)>,
}

/// Every operation a client's documented create-then-use sequence goes on with, one row
/// each: a read of the stream, the two ingestion calls, the destination update, and the
/// delete — all of which a stream that is still being created refuses.
fn next_calls() -> Vec<NextCall> {
    vec![
        NextCall {
            case: "a describe",
            operation: "DescribeDeliveryStream",
            request: |name| json!({ "DeliveryStreamName": name }),
            checks: |case| {
                vec![
                    (STATUS_PATH, json!("ACTIVE")),
                    (ENCRYPTION_STATUS_PATH, json!(case.encryption.1)),
                ]
            },
        },
        NextCall {
            case: "a put",
            operation: "PutRecord",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "Record": { "Data": aws_smithy_types::base64::encode("settled") },
                })
            },
            checks: |case| vec![("Encrypted", json!(case.encryption.1 == "ENABLED"))],
        },
        NextCall {
            case: "a batch",
            operation: "PutRecordBatch",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "Records": [{ "Data": aws_smithy_types::base64::encode("settled") }],
                })
            },
            checks: |case| {
                vec![
                    ("Encrypted", json!(case.encryption.1 == "ENABLED")),
                    ("FailedPutCount", json!(0)),
                ]
            },
        },
        NextCall {
            case: "an update of the destination",
            operation: "UpdateDestination",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "CurrentDeliveryStreamVersionId": CREATED_VERSION,
                    "DestinationId": CREATED_DESTINATION,
                    "S3DestinationUpdate": { "Prefix": "moved/" },
                })
            },
            checks: |_| Vec::new(),
        },
        NextCall {
            case: "a delete",
            operation: "DeleteDeliveryStream",
            request: |name| json!({ "DeliveryStreamName": name }),
            checks: |_| Vec::new(),
        },
    ]
}

/// RULE, second half: whichever call a client makes next after its create is served as on a
/// settled stream — the readiness the create owed was reached without the client waiting
/// out a span of this host's clock.
#[tokio::test(flavor = "multi_thread")]
async fn the_call_a_client_makes_next_is_served_on_the_settled_stream() {
    for case in create_cases() {
        for next in next_calls() {
            let emulator = Emulator::new();
            create(&emulator, &case).await;

            // The creation the create owed comes due; waiting for THAT is not a call of
            // the client's, so the call below really is the next one it makes.
            emulator.await_creation_due(case.stream).await;

            let (status, answered) = emulator
                .call(next.operation, (next.request)(case.stream))
                .await;
            assert_eq!(
                status, 200,
                "case {:?} then {:?}: the client's next call is served, got {status} \
                 {answered:?}",
                case.case, next.case
            );
            for (path, expected) in (next.checks)(&case) {
                let actual = at(&answered, path);
                assert_eq!(
                    actual, &expected,
                    "case {:?} then {:?}: {path} is {expected:?}, got {actual:?}",
                    case.case, next.case
                );
            }
        }
    }
}
