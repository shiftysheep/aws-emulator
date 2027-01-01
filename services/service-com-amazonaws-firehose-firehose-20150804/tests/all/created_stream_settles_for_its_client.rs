// SPDX-License-Identifier: CC0-1.0

//! The window `CreateDeliveryStream` leaves open, and what a client that acts inside it is
//! answered, read over the `awsJson1_1` wire.
//!
//! The rule under test: **a resource whose creation a service reports asynchronously is
//! answered in its transient state and stays there for a window the creating client's own
//! next call lands inside — "This is an asynchronous operation that immediately returns.
//! The initial status of the Firehose stream is CREATING ... To check the state of a
//! Firehose stream, use DescribeDeliveryStream" — so every call that client makes in that
//! window is judged against the transient state, and the settled state is reached by
//! looking again rather than by the service collapsing the window before the first read.**
//!
//! Two halves, one per test below:
//!
//! 1. The window exists: a create answers with the stream `CREATING` (and the SSE it asked
//!    for `ENABLING`), the activation it still owes is owed for a span long enough for a
//!    client to act inside it ([`OBSERVABLE_WINDOW_FLOOR`]), and the client's own FIRST
//!    read lands inside it. The span itself is the one thing about a create that cannot be
//!    read off the wire, so it is read from the register.
//! 2. The window is what the calls made in it are judged against: a delete, a destination
//!    update and the two encryption changes are refused `ResourceInUseException`, a put and
//!    a batch are refused `ResourceNotFoundException` and ingest nothing, and a tag is taken
//!    with the stream still `CREATING` — and once the creation has settled the SAME call is
//!    served, so each refusal was the state and not the request.
//!
//! The rows span what each rule generalises over: the destination kind a stream is created
//! with and the encryption a create asks for (first test), and the operation the client
//! calls inside the window (second test).
//!
//! The harness (`Emulator`, `at`, `error_code`, `error_message`, `s3_configuration`) is the
//! lifecycle suite's and the CMK fixture the encryption suite's: one copy of each.

use std::time::Duration;

use serde_json::{json, Value};

use crate::created_stream_readiness_convergence::{
    described, ENCRYPTION_STATUS_PATH, STATUS_PATH,
};
use crate::delivery_stream_encryption::key_arn;
use crate::delivery_stream_lifecycle::{
    at, error_code, error_message, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN,
};

/// The least a created stream may still owe its activation for: a bound on the CLASS of
/// span, not a copy of the emulator's own constant.
///
/// What the span has to outlast is the work the creating client does before it looks at the
/// stream again — a handful of control-plane calls — because a transient status no client
/// can land inside is a status this service never shows, and every refusal keyed on it is
/// then unreachable. A whole second is far more than the milliseconds a call costs here and
/// well inside the emulator's own span, so it bounds nothing a case measures.
const OBSERVABLE_WINDOW_FLOOR: Duration = Duration::from_secs(1);

/// The `VersionId` a stream a create has just minted carries, which is what an update of
/// its destination has to state as `CurrentDeliveryStreamVersionId`: Firehose numbers a
/// configuration from one and the destination ids of a stream likewise
/// (`DeliveryStreamDescription$VersionId`, `DestinationDescription$DestinationId`), both
/// asserted against a described stream by the lifecycle suite.
const CREATED_VERSION: &str = "1";
/// See [`CREATED_VERSION`].
const CREATED_DESTINATION: &str = "destinationId-000000000001";

/// One created stream: the request members beside `DeliveryStreamName`, and the SSE state
/// its create asks for, as reported while the creation is in flight.
struct CreateCase {
    case: &'static str,
    stream: &'static str,
    create: Value,
    /// The `DeliveryStreamEncryptionConfiguration$Status` reported inside the window.
    in_flight_encryption: &'static str,
}

/// Every create shape the first rule is asserted over: the destination kind, and the
/// encryption the create asked for.
fn create_cases() -> Vec<CreateCase> {
    vec![
        CreateCase {
            case: "a plain Amazon S3 destination, no encryption asked for",
            stream: "window-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
            }),
            in_flight_encryption: "DISABLED",
        },
        CreateCase {
            case: "an extended Amazon S3 destination, no encryption asked for",
            stream: "window-extended-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "settled/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
            }),
            in_flight_encryption: "DISABLED",
        },
        CreateCase {
            case: "server-side encryption under a service-owned CMK",
            stream: "window-sse-owned",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
                "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
            }),
            in_flight_encryption: "ENABLING",
        },
        CreateCase {
            case: "server-side encryption under a customer managed CMK",
            stream: "window-sse-customer",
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
            in_flight_encryption: "ENABLING",
        },
    ]
}

/// RULE, first half: a create answers with the stream in its transient state and leaves the
/// activation owed for a window the creating client's own first read lands inside.
#[tokio::test]
async fn a_create_leaves_a_creating_window_its_own_client_lands_inside() {
    for case in create_cases() {
        let emulator = Emulator::new();
        let mut request = case.create.clone();
        request["DeliveryStreamName"] = json!(case.stream);
        let (status, created) = emulator.call("CreateDeliveryStream", request).await;
        assert_eq!(
            status, 200,
            "case {:?}: create got {status} {created:?}",
            case.case
        );

        // The span the create itself left owed, read from the register: how long a window
        // the client has to act in is not something a call of its own reports.
        let owed = emulator
            .creation_owed_for(case.stream)
            .unwrap_or_else(|| panic!("case {:?}: the create owes an activation", case.case));
        assert!(
            owed >= OBSERVABLE_WINDOW_FLOOR,
            "case {:?}: the creation is owed long enough for the client to act inside it \
             (at least {OBSERVABLE_WINDOW_FLOOR:?}), got {owed:?}",
            case.case
        );

        // And the client's own first call lands inside it: nothing is held here, so this is
        // the window itself and not a fixture of it.
        let described = described(&emulator, case.stream, case.case).await;
        let reported = at(&described, STATUS_PATH);
        assert_eq!(
            reported,
            &json!("CREATING"),
            "case {:?}: the client's first read after the create reports it creating, got \
             {reported:?}",
            case.case
        );
        let sse = at(&described, ENCRYPTION_STATUS_PATH);
        assert_eq!(
            sse,
            &json!(case.in_flight_encryption),
            "case {:?}: that read reports the encryption the create asked for as {:?}, got \
             {sse:?}",
            case.case,
            case.in_flight_encryption
        );
    }
}

/// How a call made inside the creating window is answered.
enum InsideTheWindow {
    /// Refused with this wire error code and this message, built from the stream the
    /// request named and the account it was scoped to.
    Refused {
        code: &'static str,
        message: fn(&str, &str) -> String,
    },
    /// Served — "TagDeliveryStream ... Each Firehose stream can have up to 50 tags" is not
    /// gated on the stream having finished being created.
    Served,
}

/// One call a client makes inside the window, how it is answered there, and how many
/// records the stream holds after it — zero while the stream is not active, whatever the
/// call tried to put.
struct WindowCase {
    case: &'static str,
    stream: &'static str,
    operation: &'static str,
    /// Builds the request for a stream of that name.
    request: fn(&str) -> Value,
    /// Whether the stream is created with server-side encryption already asked for, which
    /// is what a row about turning SSE OFF needs there to be something to turn off.
    sse_at_create: bool,
    inside: InsideTheWindow,
    /// Records buffered after the SAME call is made once the creation has settled.
    ingested_once_settled: usize,
}

/// Every operation whose answer the stream's status decides, one row each: the two the
/// documentation names (a put and a batch "to a delivery stream that is not in the ACTIVE
/// state cause an exception"), the four control-plane changes the model binds
/// `ResourceInUseException` to, and the tagging it does not.
fn window_cases() -> Vec<WindowCase> {
    vec![
        WindowCase {
            case: "a delete",
            stream: "inside-delete",
            operation: "DeleteDeliveryStream",
            request: |name| json!({ "DeliveryStreamName": name }),
            sse_at_create: false,
            inside: InsideTheWindow::Refused {
                code: "ResourceInUseException",
                message: |name, account| {
                    format!(
                        "Firehose {name} under account {account} cannot be deleted in CREATING \
                         state"
                    )
                },
            },
            ingested_once_settled: 0,
        },
        WindowCase {
            case: "an update of the destination",
            stream: "inside-update",
            operation: "UpdateDestination",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "CurrentDeliveryStreamVersionId": CREATED_VERSION,
                    "DestinationId": CREATED_DESTINATION,
                    "S3DestinationUpdate": { "Prefix": "moved/" },
                })
            },
            sse_at_create: false,
            inside: InsideTheWindow::Refused {
                code: "ResourceInUseException",
                message: |name, _| format!("Cannot update firehose: {name} when it is in CREATING status"),
            },
            ingested_once_settled: 0,
        },
        WindowCase {
            case: "enabling server-side encryption",
            stream: "inside-start-encryption",
            operation: "StartDeliveryStreamEncryption",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
                })
            },
            sse_at_create: false,
            inside: InsideTheWindow::Refused {
                code: "ResourceInUseException",
                message: |name, _| {
                    format!(
                        "Cannot enable encryption on firehose: {name} when it is in CREATING \
                         status"
                    )
                },
            },
            ingested_once_settled: 0,
        },
        WindowCase {
            case: "disabling server-side encryption the create asked for",
            stream: "inside-stop-encryption",
            operation: "StopDeliveryStreamEncryption",
            request: |name| json!({ "DeliveryStreamName": name }),
            sse_at_create: true,
            inside: InsideTheWindow::Refused {
                code: "ResourceInUseException",
                message: |name, _| {
                    format!(
                        "Cannot disable encryption on firehose: {name} when it is in CREATING \
                         status"
                    )
                },
            },
            ingested_once_settled: 0,
        },
        WindowCase {
            case: "a put",
            stream: "inside-put",
            operation: "PutRecord",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "Record": { "Data": aws_smithy_types::base64::encode("inside") },
                })
            },
            sse_at_create: false,
            inside: InsideTheWindow::Refused {
                code: "ResourceNotFoundException",
                message: |name, account| format!("Firehose {name} is not active in {account} account."),
            },
            ingested_once_settled: 1,
        },
        WindowCase {
            case: "a batch",
            stream: "inside-batch",
            operation: "PutRecordBatch",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "Records": [
                        { "Data": aws_smithy_types::base64::encode("inside-one") },
                        { "Data": aws_smithy_types::base64::encode("inside-two") },
                    ],
                })
            },
            sse_at_create: false,
            inside: InsideTheWindow::Refused {
                code: "ResourceNotFoundException",
                message: |name, account| format!("Firehose {name} is not active in {account} account."),
            },
            ingested_once_settled: 2,
        },
        WindowCase {
            case: "a tag",
            stream: "inside-tag",
            operation: "TagDeliveryStream",
            request: |name| {
                json!({
                    "DeliveryStreamName": name,
                    "Tags": [{ "Key": "team", "Value": "data" }],
                })
            },
            sse_at_create: false,
            inside: InsideTheWindow::Served,
            ingested_once_settled: 0,
        },
    ]
}

/// The status `DescribeDeliveryStream` reports for `stream`, read off the description the
/// readiness suite's [`described`] has already checked against the model's own status
/// catalogs — one copy of that read, not a second.
async fn reported_status(emulator: &Emulator, stream: &str, case: &str) -> String {
    at(&described(emulator, stream, case).await, STATUS_PATH)
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// RULE, second half: the call a client makes inside the window is judged against the
/// transient state, and the same call is served once the creation has settled.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_made_inside_the_creating_window_is_judged_against_it() {
    let account = engine::emulator_account_id();

    for case in window_cases() {
        let emulator = Emulator::new();
        if case.sse_at_create {
            // "To create a Firehose stream with server-side encryption (SSE) enabled,
            // include DeliveryStreamEncryptionConfigurationInput in your request": the
            // encryption settles with the creation it rode along with, so the row about
            // turning it off finds it in force once the stream is active.
            let (status, created) = emulator
                .call(
                    "CreateDeliveryStream",
                    json!({
                        "DeliveryStreamName": case.stream,
                        "DeliveryStreamType": "DirectPut",
                        "S3DestinationConfiguration": s3_configuration(),
                        "DeliveryStreamEncryptionConfigurationInput": {
                            "KeyType": "AWS_OWNED_CMK",
                        },
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: create with SSE got {status} {created:?}",
                case.case
            );
        } else {
            emulator.create_stream(case.stream, None).await;
        }

        // The client's own next calls land inside the window the create left open: nothing
        // here holds the stream there.
        let status = reported_status(&emulator, case.stream, case.case).await;
        assert_eq!(
            status, "CREATING",
            "case {:?}: the read before the call reports the stream creating, got \
             {status:?}",
            case.case
        );

        let (http, answered) = emulator
            .call(case.operation, (case.request)(case.stream))
            .await;
        match &case.inside {
            InsideTheWindow::Refused { code, message } => {
                assert_eq!(
                    http, 400,
                    "case {:?}: {} inside the window is refused, got {http} {answered:?}",
                    case.case, case.operation
                );
                let reported = error_code(&answered);
                assert_eq!(
                    &reported, code,
                    "case {:?}: expected {code}, got {reported:?} ({answered:?})",
                    case.case
                );
                let expected = message(case.stream, account);
                let reported = error_message(&answered);
                assert_eq!(
                    reported, expected,
                    "case {:?}: expected {expected:?}, got {reported:?}",
                    case.case
                );
            }
            InsideTheWindow::Served => {
                assert_eq!(
                    http, 200,
                    "case {:?}: {} is served inside the window, got {http} {answered:?}",
                    case.case, case.operation
                );
                // Taken, and readable straight away: the write landed on the stream the
                // create registered rather than being deferred with it.
                let (http, tags) = emulator
                    .call(
                        "ListTagsForDeliveryStream",
                        json!({ "DeliveryStreamName": case.stream }),
                    )
                    .await;
                assert_eq!(
                    http, 200,
                    "case {:?}: the tags are readable, got {http} {tags:?}",
                    case.case
                );
                assert_eq!(
                    tags["Tags"],
                    json!([{ "Key": "team", "Value": "data" }]),
                    "case {:?}: the tag taken inside the window is readable, got {tags:?}",
                    case.case
                );
            }
        }

        // Whatever the call tried, a stream that is not active holds no data: a refusal
        // that still ingested the record would be a refusal in name only.
        let buffered = emulator.buffered(case.stream);
        assert!(
            buffered.is_empty(),
            "case {:?}: a stream that is still being created ingests nothing, it holds \
             {buffered:?}",
            case.case
        );

        // The status the read above reported is unchanged by the call that was judged
        // against it — a refusal moves nothing, and the tag left the stream creating.
        let status = reported_status(&emulator, case.stream, case.case).await;
        assert_eq!(
            status, "CREATING",
            "case {:?}: the call leaves the stream creating, got {status:?}",
            case.case
        );

        // Then the creation the emulator's own clock owed comes due — waiting for THAT is
        // not a call of the client's — and the identical call is served.
        emulator.await_creation_due(case.stream).await;
        emulator.await_active(case.stream).await;
        if case.sse_at_create {
            // The SSE the create asked for settles with the creation, and it is what the
            // row's call then turns off.
            emulator
                .await_reported(case.stream, ENCRYPTION_STATUS_PATH, "ENABLED")
                .await;
        }
        let (http, answered) = emulator
            .call(case.operation, (case.request)(case.stream))
            .await;
        assert_eq!(
            http, 200,
            "case {:?}: {} is served once the creation has settled, got {http} {answered:?}",
            case.case, case.operation
        );
        let buffered = emulator.buffered(case.stream);
        assert_eq!(
            buffered.len(),
            case.ingested_once_settled,
            "case {:?}: the settled stream holds {} record(s), it holds {buffered:?}",
            case.case,
            case.ingested_once_settled
        );
    }
}
