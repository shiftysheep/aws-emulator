// SPDX-License-Identifier: CC0-1.0

//! What a client can DO with a Firehose stream it has just created, read over the
//! `awsJson1_1` wire.
//!
//! The rule under test: **creating a Firehose stream is asynchronous — "This is an
//! asynchronous operation that immediately returns. The initial status of the Firehose stream
//! is CREATING. After the Firehose stream is created, its status is ACTIVE and it now accepts
//! data" (`CreateDeliveryStream`), and the server-side encryption a create asks for is
//! `ENABLING` "and then to ENABLED" — and the settled state is owed by the CLOCK alone, so a
//! client whose only further call is `DescribeDeliveryStream` reaches it and the
//! create-then-use sequence the service documents then completes: `UpdateDestination` is
//! served and its merge reads back, the stream keeps reporting `ACTIVE` across that update
//! ("The target Firehose stream remains active while the configurations are updated"), and a
//! direct put is accepted and reports the record `Encrypted` exactly when the settled
//! encryption is in force.**
//!
//! The sibling convergence suite pins that the reported STATUS settles on reads alone; this
//! one pins what that readiness is FOR — that every operation a client runs next is then
//! served, and answers from the stream's own settled state.
//!
//! The rows differ along what the rule generalises over: the destination kind a stream was
//! created with (a plain and an extended Amazon S3 destination, an Apache Iceberg Tables
//! destination), the encryption the create asked for (none, a service-owned CMK, a customer
//! managed one) and the destination parameter the update moves.
//!
//! Nothing here is asserted about how fast the host ran: each wait POLLS for the condition
//! through [`Emulator::await_reported`], whose deadline bounds nothing a case measures.
//!
//! The harness (`Emulator`, `at`, `s3_configuration`) is the lifecycle suite's, the CMK
//! fixture the encryption suite's, and the description reader with the two status paths the
//! convergence suite's: one copy of each.

use serde_json::{json, Value};

// The reader of a stream's description, and the paths of the two statuses it carries, live
// once in the suite that pins the convergence they are about.
use crate::created_stream_readiness_convergence::{
    described, ENCRYPTION_STATUS_PATH, STATUS_PATH,
};
use crate::delivery_stream_encryption::key_arn;
use crate::delivery_stream_lifecycle::{at, s3_configuration, Emulator, BUCKET_ARN, ROLE_ARN};

/// An `IcebergDestinationConfiguration` with every `@required` member of it
/// (`smithy_query(query="shape",shape="IcebergDestinationConfiguration",
/// model_path="services/service-com-amazonaws-firehose-firehose-20150804/smithy-model/\
/// com-amazonaws-firehose-firehose-20150804.json")`) and the one default destination table a
/// destination that routes no record per record has to name.
fn iceberg_configuration() -> Value {
    json!({
        "RoleARN": ROLE_ARN,
        "CatalogConfiguration": { "CatalogARN": "arn:aws:glue:us-west-2:000000000000:catalog" },
        "DestinationTableConfigurationList": [{
            "DestinationDatabaseName": "usable_db",
            "DestinationTableName": "events",
        }],
        "TableCreationConfiguration": { "Enabled": true },
        "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 60 },
        "S3Configuration": s3_configuration(),
    })
}

/// One just-created stream, and what its client does with it next.
struct UsableCase {
    case: &'static str,
    stream: &'static str,
    /// The request members beside `DeliveryStreamName`.
    create: Value,
    /// The settled `DeliveryStreamEncryptionConfiguration$Status` the stream reports, and
    /// whether a put into it is answered as encrypted.
    encryption: (&'static str, bool),
    /// The `*DestinationUpdate` member the client updates with, and the body it carries.
    update_member: &'static str,
    update: Value,
    /// Where the update's change reads back in `Destinations[0]`, and the value it leaves.
    updated: (&'static str, Value),
}

/// Every row, differing along the destination kind, the encryption asked for at create and
/// the parameter the update moves.
fn usable_cases() -> Vec<UsableCase> {
    vec![
        UsableCase {
            case: "an extended Amazon S3 destination, no encryption asked for",
            stream: "usable-extended-s3",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "flat/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
            }),
            encryption: ("DISABLED", false),
            update_member: "ExtendedS3DestinationUpdate",
            update: json!({ "CompressionFormat": "GZIP" }),
            updated: (
                "ExtendedS3DestinationDescription/CompressionFormat",
                json!("GZIP"),
            ),
        },
        UsableCase {
            case: "a plain Amazon S3 destination with SSE under a service-owned CMK",
            stream: "usable-s3-owned-cmk",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "S3DestinationConfiguration": s3_configuration(),
                "DeliveryStreamEncryptionConfigurationInput": { "KeyType": "AWS_OWNED_CMK" },
            }),
            encryption: ("ENABLED", true),
            update_member: "S3DestinationUpdate",
            update: json!({ "Prefix": "updated/" }),
            updated: ("S3DestinationDescription/Prefix", json!("updated/")),
        },
        UsableCase {
            case: "an extended Amazon S3 destination with SSE under a customer managed CMK",
            stream: "usable-extended-s3-customer-cmk",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "ExtendedS3DestinationConfiguration": {
                    "RoleARN": ROLE_ARN,
                    "BucketARN": BUCKET_ARN,
                    "Prefix": "sse/",
                    "BufferingHints": { "SizeInMBs": 1, "IntervalInSeconds": 60 },
                },
                "DeliveryStreamEncryptionConfigurationInput": {
                    "KeyType": "CUSTOMER_MANAGED_CMK",
                    "KeyARN": key_arn("usable-key"),
                },
            }),
            encryption: ("ENABLED", true),
            update_member: "ExtendedS3DestinationUpdate",
            update: json!({ "BufferingHints": { "SizeInMBs": 2, "IntervalInSeconds": 120 } }),
            updated: (
                "ExtendedS3DestinationDescription/BufferingHints/IntervalInSeconds",
                json!(120),
            ),
        },
        UsableCase {
            case: "a destination of another kind entirely, Apache Iceberg Tables",
            stream: "usable-iceberg",
            create: json!({
                "DeliveryStreamType": "DirectPut",
                "IcebergDestinationConfiguration": iceberg_configuration(),
            }),
            encryption: ("DISABLED", false),
            update_member: "IcebergDestinationUpdate",
            update: json!({ "BufferingHints": { "SizeInMBs": 5, "IntervalInSeconds": 120 } }),
            updated: (
                "IcebergDestinationDescription/BufferingHints/IntervalInSeconds",
                json!(120),
            ),
        },
    ]
}

/// RULE: once the clock has settled a created stream, the create-then-use sequence the
/// service documents completes — the update a client came for is served and reads back, the
/// stream stays `ACTIVE` across it, and a put is accepted and reports the settled encryption.
#[tokio::test(flavor = "multi_thread")]
async fn a_settled_stream_serves_the_calls_its_client_came_for() {
    let emulator = Emulator::new();
    let cases = usable_cases();

    // Every row is created before any is waited on, so the rows share ONE clock-owed
    // `CREATING` -> `ACTIVE` span instead of spending one apiece.
    for case in &cases {
        let mut request = case.create.clone();
        request["DeliveryStreamName"] = json!(case.stream);
        let (status, created) = emulator.call("CreateDeliveryStream", request).await;
        assert_eq!(
            status, 200,
            "case {:?}: create got {status} {created:?}",
            case.case
        );
    }

    for case in &cases {
        // A client whose only call is the read reaches the settled state: no write, no
        // second control-plane call, nothing but looking again.
        emulator.await_active(case.stream).await;
        emulator
            .await_reported(case.stream, ENCRYPTION_STATUS_PATH, case.encryption.0)
            .await;

        let body = described(&emulator, case.stream, case.case).await;
        let description = &body["DeliveryStreamDescription"];
        let version = description["VersionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let destination_id = description["Destinations"][0]["DestinationId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // 1. The update the client came for is served on the settled stream, and the merge it
        //    asked for is what a later read reports.
        let mut request = json!({
            "DeliveryStreamName": case.stream,
            "CurrentDeliveryStreamVersionId": version,
            "DestinationId": destination_id,
        });
        request[case.update_member] = case.update.clone();
        let (status, updated) = emulator.call("UpdateDestination", request).await;
        assert_eq!(
            status, 200,
            "case {:?}: the update of a settled stream is served, got {status} {updated:?}",
            case.case
        );

        let body = described(&emulator, case.stream, case.case).await;
        let description = &body["DeliveryStreamDescription"];
        let destination = &description["Destinations"][0];
        let (path, expected) = &case.updated;
        let reported = at(destination, path);
        assert_eq!(
            reported, expected,
            "case {:?}: the merged configuration reports {path} as {expected:?}, got \
             {reported:?}",
            case.case
        );
        // "The target Firehose stream remains active while the configurations are updated."
        let status_after = at(&body, STATUS_PATH);
        assert_eq!(
            status_after,
            &json!("ACTIVE"),
            "case {:?}: the stream stays active across the update, got {status_after:?}",
            case.case
        );

        // 2. And the data plane takes records, reporting them encrypted exactly when the
        //    settled encryption is in force: "You can continue to read and write data to your
        //    Firehose stream while the encryption status is ENABLING, but the data is not
        //    encrypted."
        let (status, put) = emulator
            .call(
                "PutRecord",
                json!({
                    "DeliveryStreamName": case.stream,
                    "Record": { "Data": aws_smithy_types::base64::encode("once settled") },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: a put into the settled stream is accepted, got {status} {put:?}",
            case.case
        );
        assert_eq!(
            put["Encrypted"],
            json!(case.encryption.1),
            "case {:?}: the put reports the settled encryption, got {put:?}",
            case.case
        );
        assert!(
            put["RecordId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {:?}: the put answers the record's id, got {put:?}",
            case.case
        );

        let (status, batch) = emulator
            .call(
                "PutRecordBatch",
                json!({
                    "DeliveryStreamName": case.stream,
                    "Records": [
                        { "Data": aws_smithy_types::base64::encode("batched one") },
                        { "Data": aws_smithy_types::base64::encode("batched two") },
                    ],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: a batch put into the settled stream is accepted, got {status} \
             {batch:?}",
            case.case
        );
        assert_eq!(
            batch["FailedPutCount"],
            json!(0),
            "case {:?}: every record of the batch is taken, got {batch:?}",
            case.case
        );
        assert_eq!(
            batch["Encrypted"],
            json!(case.encryption.1),
            "case {:?}: the batch reports the settled encryption, got {batch:?}",
            case.case
        );
    }
}
