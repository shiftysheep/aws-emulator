// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon S3 destination a flow log would publish to can RECEIVE the records at
//! all, given the DEFAULT ENCRYPTION the destination bucket applies.
//!
//! The rule under test: every object written into a bucket is encrypted with whatever that
//! bucket's default encryption names, the log delivery service's own writes included, and the
//! delivery resolves an AWS KMS key by its Amazon Resource Name. So a `CreateFlowLogs` towards
//! a bucket whose default SSE-KMS rule names its key ANY OTHER WAY — a bare key id, an alias —
//! names a key the delivery cannot resolve: the destination is undeliverable, and the create
//! is answered the partial-success way this operation reports what it could not create (HTTP
//! 200, an EMPTY `flowLogIdSet`, one `unsuccessful` item per monitored resource with error code
//! `400` and message `LogDestination: <the bucket> is undeliverable`, the echoed
//! `clientToken`), storing nothing — while the identical call towards a bucket whose rule names
//! that same key by its ARN is served.
//!
//! The rows span what the rule generalises over rather than the one recorded request: which
//! `SSEAlgorithm` the rule applies (`AES256` — SSE-S3 — beside both KMS algorithms Amazon S3
//! publishes), the FORM the key is named in (a key ARN, a bare single-Region key id, a bare
//! multi-Region key id, an alias name, no key at all), a bucket that configured no default
//! encryption whatsoever, and how many resources one call monitors.
//!
//! The harness is the one [`super::flow_log_destination_existence`] mounts: EC2 beside the
//! services that own a flow-log destination, over ONE shared engine, so the bucket is
//! configured through Amazon S3's own wire and resolved through the state Amazon S3 serves its
//! own reads from.

use bytes::Bytes;

use super::flow_log_destination_existence::{
    created_ids, unsuccessful_items, Emulator, UNSUCCESSFUL_CODE,
};
use super::wire::{self, param, Param};

/// The `LogDestinationType` member an Amazon S3 destination is named by, spelled as the model
/// spells it (`smithy_query(query="shape",shape="LogDestinationType")`).
const S3: &str = "s3";

/// The `SSEAlgorithm` values Amazon S3 publishes
/// (`smithy_query(query="shape",shape="ServerSideEncryption")` of the object store's model):
/// `AES256` is server-side encryption with Amazon S3 managed keys, the other two encrypt with
/// an AWS KMS key.
const AES256: &str = "AES256";
const AWS_KMS: &str = "aws:kms";
const AWS_KMS_DSSE: &str = "aws:kms:dsse";

/// One AWS KMS key, named in each of the forms AWS KMS accepts for it: the key ARN, the bare
/// key id, and an alias pointing at it.
const KEY_ID: &str = "1234abcd-12ab-34cd-56ef-1234567890ab";
const KEY_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
const MULTI_REGION_KEY_ID: &str = "mrk-1234abcd12ab34cd56ef1234567890ab";
const ALIAS_NAME: &str = "alias/ec2-flow-logs";

/// The sentence a create answers for a destination that is there but cannot receive the
/// records.
fn undeliverable_message(bucket: &str) -> String {
    format!("LogDestination: {bucket} is undeliverable")
}

/// One row: the default encryption the destination bucket is configured with, and whether a
/// flow log towards it is created.
struct Row {
    case: &'static str,
    /// The bucket this row configures and delivers to — one per row, so no row reads the
    /// configuration of another.
    bucket: &'static str,
    /// The `SSEAlgorithm` of the bucket's default encryption rule, and the `KMSMasterKeyID`
    /// it names — `None` for the row that configures no default encryption at all.
    encryption: Option<(&'static str, Option<&'static str>)>,
    /// Whether the delivery can resolve what that rule names.
    deliverable: bool,
    /// How many monitored resources one call names.
    resources: usize,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bucket that configured no default encryption",
            bucket: "ec2-flow-logs-unconfigured",
            encryption: None,
            deliverable: true,
            resources: 1,
        },
        Row {
            case: "a bucket encrypted with Amazon S3 managed keys",
            bucket: "ec2-flow-logs-sse-s3",
            encryption: Some((AES256, None)),
            deliverable: true,
            resources: 1,
        },
        Row {
            case: "a bucket whose SSE-KMS rule names its key by ARN",
            bucket: "ec2-flow-logs-key-arn",
            encryption: Some((AWS_KMS, Some(KEY_ARN))),
            deliverable: true,
            resources: 1,
        },
        Row {
            case: "a bucket whose SSE-KMS rule names no key, so the delivery resolves none",
            bucket: "ec2-flow-logs-no-key",
            encryption: Some((AWS_KMS, None)),
            deliverable: true,
            resources: 1,
        },
        Row {
            case: "a bucket whose SSE-KMS rule names its key by key id",
            bucket: "ec2-flow-logs-key-id",
            encryption: Some((AWS_KMS, Some(KEY_ID))),
            deliverable: false,
            resources: 1,
        },
        Row {
            case: "a bucket whose SSE-KMS rule names a multi-Region key by key id",
            bucket: "ec2-flow-logs-multi-region-key-id",
            encryption: Some((AWS_KMS, Some(MULTI_REGION_KEY_ID))),
            deliverable: false,
            resources: 1,
        },
        Row {
            case: "a bucket whose SSE-KMS rule names its key by alias",
            bucket: "ec2-flow-logs-key-alias",
            encryption: Some((AWS_KMS, Some(ALIAS_NAME))),
            deliverable: false,
            resources: 1,
        },
        Row {
            case: "a bucket whose dual-layer SSE-KMS rule names its key by ARN",
            bucket: "ec2-flow-logs-dsse-key-arn",
            encryption: Some((AWS_KMS_DSSE, Some(KEY_ARN))),
            deliverable: true,
            resources: 1,
        },
        Row {
            case: "a bucket whose dual-layer SSE-KMS rule names its key by key id",
            bucket: "ec2-flow-logs-dsse-key-id",
            encryption: Some((AWS_KMS_DSSE, Some(KEY_ID))),
            deliverable: false,
            resources: 1,
        },
        Row {
            case: "a bucket named by key id, for two monitored resources",
            bucket: "ec2-flow-logs-key-id-two-resources",
            encryption: Some((AWS_KMS, Some(KEY_ID))),
            deliverable: false,
            resources: 2,
        },
    ]
}

/// The `ServerSideEncryptionConfiguration` payload for one default rule, spelled the way a
/// client's XML writer spells it: `ServerSideEncryptionConfiguration$Rules` is `xmlFlattened`
/// with `xmlName` `Rule`
/// (`smithy_query(query="shape",shape="ServerSideEncryptionConfiguration")` of the object
/// store's model).
fn configuration_payload(sse_algorithm: &str, kms_master_key_id: Option<&str>) -> String {
    let key = kms_master_key_id
        .map(|key| format!("<KMSMasterKeyID>{key}</KMSMasterKeyID>"))
        .unwrap_or_default();
    format!(
        "<ServerSideEncryptionConfiguration><Rule>\
         <ApplyServerSideEncryptionByDefault><SSEAlgorithm>{sse_algorithm}</SSEAlgorithm>{key}\
         </ApplyServerSideEncryptionByDefault></Rule></ServerSideEncryptionConfiguration>"
    )
}

/// Configure `bucket`'s default encryption through Amazon S3's own wire —
/// `PUT /<bucket>?encryption`, `PutBucketEncryption`.
async fn put_bucket_encryption(
    emulator: &Emulator,
    case: &str,
    bucket: &str,
    sse_algorithm: &str,
    kms_master_key_id: Option<&str>,
) {
    let payload = configuration_payload(sse_algorithm, kms_master_key_id);
    let (status, answer) = emulator
        .s3_request(
            "PUT",
            &format!("/{bucket}?encryption"),
            Bytes::from(payload),
        )
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: PutBucketEncryption({bucket}) must be served, got {status} with {answer}"
    );
}

/// The `KMSMasterKeyID` Amazon S3 reports for `bucket`, read back through
/// `GET /<bucket>?encryption` — so what the rows are judged against is the configuration the
/// object store itself holds, down to the spelling of the identifier.
async fn reported_default_key(emulator: &Emulator, case: &str, bucket: &str) -> Option<String> {
    let (status, body) = emulator
        .s3_request("GET", &format!("/{bucket}?encryption"), Bytes::new())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetBucketEncryption({bucket}) must answer 200, got {status} with {body}"
    );
    let document = wire::document(case, &body);
    document
        .descendants()
        .filter(|node| node.is_element())
        .find_map(|node| wire::child_text(node, "KMSMasterKeyID"))
}

/// The create's members, beyond the monitored resources, for a flow log publishing to `bucket`.
fn params(bucket: &str, client_token: &str) -> Vec<Param> {
    vec![
        param("ResourceType", "VPC"),
        param("TrafficType", "ALL"),
        param("LogDestinationType", S3),
        param("LogDestination", &format!("arn:aws:s3:::{bucket}")),
        param("ClientToken", client_token),
    ]
}

#[tokio::test]
async fn a_create_resolves_the_destination_buckets_default_encryption_key() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        emulator.given_bucket(row.bucket).await;
        if let Some((sse_algorithm, kms_master_key_id)) = row.encryption {
            put_bucket_encryption(&emulator, case, row.bucket, sse_algorithm, kms_master_key_id)
                .await;
            // The object store keeps the spelling it was given, which is the whole point of
            // the rule: the create reads the identifier as configured.
            let reported = reported_default_key(&emulator, case, row.bucket).await;
            assert_eq!(
                reported.as_deref(),
                kms_master_key_id,
                "case {case:?}: expected GetBucketEncryption to report the key as configured, \
                 got {reported:?}"
            );
        }

        let mut resource_ids: Vec<String> = Vec::with_capacity(row.resources);
        for resource in 0..row.resources {
            resource_ids.push(
                emulator
                    .given_vpc(&format!("10.{index}.{resource}.0/24"))
                    .await,
            );
        }

        let client_token = format!("encryption-token-{index}");
        let mut request = params(row.bucket, &client_token);
        for (at, resource_id) in resource_ids.iter().enumerate() {
            request.push(param(&format!("ResourceId.{}", at + 1), resource_id));
        }

        let (status, body) = emulator.ec2_call("CreateFlowLogs", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateFlowLogs is a partial-success API, so it must answer 200, got \
             {status} with body {body}"
        );

        let created = created_ids(case, &body);
        let unsuccessful = unsuccessful_items(case, &body);
        if row.deliverable {
            assert_eq!(
                created.len(),
                row.resources,
                "case {case:?}: the delivery can resolve what the bucket names, so each \
                 monitored resource gets a flow log, got {created:?} in {body}"
            );
            assert!(
                unsuccessful.is_empty(),
                "case {case:?}: every flow log was created, so nothing failed, got \
                 {unsuccessful:?}"
            );
        } else {
            assert!(
                created.is_empty(),
                "case {case:?}: the destination cannot receive the records, so no flow log may \
                 be created, got {created:?} in {body}"
            );
            let expected: Vec<(String, String, String)> = resource_ids
                .iter()
                .map(|resource_id| {
                    (
                        UNSUCCESSFUL_CODE.to_string(),
                        undeliverable_message(row.bucket),
                        resource_id.clone(),
                    )
                })
                .collect();
            assert_eq!(
                unsuccessful, expected,
                "case {case:?}: expected one unsuccessful item per monitored resource, got \
                 {unsuccessful:?} in {body}"
            );
        }

        // What the store holds, read back through the implemented reader: an undeliverable
        // destination leaves the monitored resource with no flow log at all.
        for resource_id in &resource_ids {
            let described = emulator.described_for_resource(case, resource_id).await;
            let expected = usize::from(row.deliverable);
            assert_eq!(
                described.len(),
                expected,
                "case {case:?}: expected {expected} flow log(s) reported for {resource_id}, got \
                 {described:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_same_create_is_served_once_the_bucket_names_its_key_by_arn() {
    let emulator = Emulator::new();
    let bucket = "ec2-flow-logs-key-id-then-arn";
    let case = "one bucket, reconfigured";
    emulator.given_bucket(bucket).await;
    put_bucket_encryption(&emulator, case, bucket, AWS_KMS, Some(KEY_ID)).await;

    let vpc_id = emulator.given_vpc("10.90.0.0/24").await;
    let mut refused = params(bucket, "key-id");
    refused.push(param("ResourceId.1", &vpc_id));
    let (status, body) = emulator.ec2_call("CreateFlowLogs", &refused).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateFlowLogs must answer 200, got {status} with body {body}"
    );
    assert_eq!(
        unsuccessful_items(case, &body),
        vec![(
            UNSUCCESSFUL_CODE.to_string(),
            undeliverable_message(bucket),
            vpc_id.clone(),
        )],
        "case {case:?}: a key named by key id is undeliverable, got {body}"
    );

    // The identical call, once the bucket's default key is given as the key ARN.
    put_bucket_encryption(&emulator, case, bucket, AWS_KMS, Some(KEY_ARN)).await;
    let mut served = params(bucket, "key-arn");
    served.push(param("ResourceId.1", &vpc_id));
    let (status, body) = emulator.ec2_call("CreateFlowLogs", &served).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateFlowLogs must answer 200, got {status} with body {body}"
    );
    assert!(
        unsuccessful_items(case, &body).is_empty(),
        "case {case:?}: the key ARN is resolvable, so nothing failed, got {body}"
    );
    let created = created_ids(case, &body);
    assert_eq!(
        created.len(),
        1,
        "case {case:?}: expected the flow log to be created, got {created:?} in {body}"
    );
    assert_eq!(
        emulator.described_for_resource(case, &vpc_id).await,
        created,
        "case {case:?}: expected the created flow log to be reported for {vpc_id}"
    );
}
