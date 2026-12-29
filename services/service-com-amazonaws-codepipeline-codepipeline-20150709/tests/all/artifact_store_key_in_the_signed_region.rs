// SPDX-License-Identifier: CC0-1.0

//! What an artifact store's ENCRYPTION KEY does to an execution of a pipeline that lives
//! outside the Region an unsigned request defaults to — over the wire each service speaks,
//! with request authentication ON, so every call the execution plane makes for an action's
//! work is signed and judged the way the assembled emulator signs and judges it.
//!
//! RULE: every call a pipeline execution makes into another emulated service for an
//! action's work — the read of the source object, the data key the artifact is encrypted
//! under, the write of the artifact and the read that delivers it again — is addressed at
//! the endpoint of the REGION it is signed for, so a pipeline whose artifact store declares
//! an encryption key runs its actions in whatever Region it lives in and the artifact they
//! produce is server-side encrypted under the key that applies to it: the key the store
//! declares, and otherwise this account's AWS managed key for Amazon S3. A SigV4 credential
//! scope names the Region whose endpoint a request was built for, so a call signed for one
//! Region and addressed at another Region's endpoint presents a scope that endpoint does not
//! sign under and is refused for its authorization header rather than served (Amazon S3
//! answers `AuthorizationHeaderMalformed` for exactly that) — which is a refusal of this
//! emulator's own call, and would leave the action `Failed` with no artifact written under
//! any key.
//!
//! The rows differ along the two things the rule generalises over: the Region everything
//! lives in — the default one and two others — and whether the artifact store declares a
//! key of its own, which decides the key the written artifact reports.
//!
//! The harness is the one the `reported_failure_and_source_read_in_the_signed_region` suite
//! builds (signed requests in any Region, with CodePipeline, Amazon S3 and AWS KMS on one
//! engine), so these rows drive the same emulator rather than a second copy of it.

use serde_json::{json, Value};

use crate::reported_failure_and_source_read_in_the_signed_region::{
    action_execution, settled_action, settled_execution, Emulator, DEFAULT_REGION, ROLE_ARN,
};

/// The artifact the source action of every pipeline here produces.
const ARTIFACT: &str = "Feed";

/// The stage and the action that produce it.
const STAGE: &str = "Ingest";
/// See [`STAGE`].
const ACTION: &str = "Fetch";

/// The stage and the action that DELIVER it again, and the object they deliver it as: an
/// Amazon S3 deploy action reads the artifact back out of the store, so a store whose
/// objects an execution cannot read has nothing to deliver.
const DELIVERY_STAGE: &str = "Publish";
/// See [`DELIVERY_STAGE`].
const DELIVERY_ACTION: &str = "Dep";
/// See [`DELIVERY_STAGE`].
const DELIVERED_KEY: &str = "out/delivered.zip";

/// The bytes the source object carries, which the delivered object carries again.
const SOURCE_BYTES: &[u8] = b"the source bytes";

/// The object every pipeline here sources, under a prefix as a client lays a feed out.
const SOURCE_KEY: &str = "in/source.zip";

/// The header Amazon S3 reports an object's server-side encryption algorithm in.
const SSE_HEADER: &str = "x-amz-server-side-encryption";

/// The header Amazon S3 reports the KMS key an object is encrypted under in.
const SSE_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The `ServerSideEncryption` value an object encrypted under a KMS key carries
/// (`smithy_query query="shape" shape="ServerSideEncryption"` of the Amazon S3 model ->
/// `AES256`, `aws:kms`, `aws:kms:dsse`, `AES256-HMAC-SHA256`).
const SSE_KMS: &str = "aws:kms";

/// The predefined Amazon Web Services alias of this account's AWS managed key for Amazon S3
/// — the key a write that names none of its own is encrypted under.
const AWS_MANAGED_KEY_ALIAS: &str = "alias/aws/s3";

/// The declaration each row creates: an Amazon S3 source stage reading
/// `bucket`/[`SOURCE_KEY`] into [`ARTIFACT`], with the artifact store in that same bucket
/// and carrying `key` as its `encryptionKey` where the row declares one.
fn declaration(name: &str, bucket: &str, key: Option<&str>) -> Value {
    let mut store = json!({"type": "S3", "location": bucket});
    if let Some(key) = key {
        // `EncryptionKey$type` is an `EncryptionKeyType`, whose only modelled value is `KMS`
        // (`smithy_query query="shape" shape="EncryptionKeyType"`).
        store["encryptionKey"] = json!({"id": key, "type": "KMS"});
    }
    json!({"pipeline": {
        "name": name,
        "roleArn": ROLE_ARN,
        "artifactStore": store,
        "stages": [
            {
                "name": STAGE,
                "actions": [{
                    "name": ACTION,
                    "actionTypeId": {
                        "category": "Source",
                        "owner": "AWS",
                        "provider": "S3",
                        "version": "1",
                    },
                    "configuration": {
                        "S3Bucket": bucket,
                        "S3ObjectKey": SOURCE_KEY,
                        "PollForSourceChanges": "false",
                    },
                    "outputArtifacts": [{"name": ARTIFACT}],
                }],
            },
            {
                "name": DELIVERY_STAGE,
                "actions": [{
                    "name": DELIVERY_ACTION,
                    "actionTypeId": {
                        "category": "Deploy",
                        "owner": "AWS",
                        "provider": "S3",
                        "version": "1",
                    },
                    "configuration": {
                        "BucketName": bucket,
                        "ObjectKey": DELIVERED_KEY,
                        "Extract": "false",
                    },
                    "inputArtifacts": [{"name": ARTIFACT}],
                }],
            },
        ],
    }})
}

/// The ARN KMS reports for the key `reference` names in `region`.
///
/// For a predefined Amazon Web Services alias this is also what ASSOCIATES it with a key:
/// "if you specify a predefined Amazon Web Services alias (an Amazon Web Services alias with
/// no key ID), KMS associates the alias with an Amazon Web Services managed key and returns
/// its KeyId and Arn in the response"
/// (`smithy_query query="doc" shape="DescribeKeyRequest" member="KeyId"`).
async fn described_key_arn(emulator: &Emulator, region: &str, reference: &str) -> String {
    let described = emulator
        .kms(region, "DescribeKey", &json!({"KeyId": reference}))
        .await;
    described["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("the key {reference} in {region} reports its ARN, got {described}"))
        .to_string()
}

/// Create a customer managed key in `region` and answer its ARN.
async fn customer_managed_key(emulator: &Emulator, region: &str) -> String {
    let created = emulator
        .kms(region, "CreateKey", &json!({"Description": "a pipeline artifact store"}))
        .await;
    created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("a key created in {region} reports its ARN, got {created}"))
        .to_string()
}

/// The `(bucket, key)` the source action's output artifact was written to, read back from
/// the action execution that produced it.
async fn produced_artifact(
    emulator: &Emulator,
    region: &str,
    pipeline: &str,
    case: &str,
) -> (String, String) {
    let detail = action_execution(emulator, region, pipeline, ACTION).await;
    let location = detail["output"]["outputArtifacts"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|artifact| artifact["name"] == json!(ARTIFACT))
        .map(|artifact| artifact["s3location"].clone())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the produced artifact reports its location, got {detail}")
        });
    (
        location["bucket"].as_str().unwrap_or_default().to_string(),
        location["key"].as_str().unwrap_or_default().to_string(),
    )
}

/// RULE: a pipeline whose artifact store declares an encryption key performs its actions'
/// work at the endpoint of the Region its calls are signed for — so the source action
/// reaches `Succeeded` with no `errorDetails`, the artifact it wrote is encrypted with KMS
/// under the key that applies to it (the one the store declares, and otherwise this
/// account's AWS managed key for Amazon S3), and the deploy action after it reads that
/// artifact back out of the store and delivers its bytes, which settles the execution
/// `Succeeded`.
#[tokio::test]
async fn an_artifact_store_key_encrypts_the_artifact_in_the_region_it_is_signed_for() {
    // (case, the Region everything lives in, the store declares a key of its own)
    let rows: [(&str, &str, bool); 6] = [
        ("the default Region, no key declared", DEFAULT_REGION, false),
        ("the default Region, the store's own key", DEFAULT_REGION, true),
        ("another Region of the same partition, no key declared", "us-west-2", false),
        ("another Region of the same partition, the store's own key", "us-west-2", true),
        ("a Region on another continent, no key declared", "eu-central-1", false),
        ("a Region on another continent, the store's own key", "eu-central-1", true),
    ];

    let emulator = Emulator::new();
    for (index, (case, region, declares_key)) in rows.into_iter().enumerate() {
        let bucket = format!("feed-store-{index}");
        let pipeline = format!("keyed-source-{index}");
        emulator
            .source_object(region, &bucket, SOURCE_KEY, SOURCE_BYTES)
            .await;
        // The key the store declares is a key of THIS Region: a customer managed key the
        // row created, or none at all — in which case the write names no key and the
        // account's AWS managed key for Amazon S3 is what encrypts it.
        let declared = if declares_key {
            Some(customer_managed_key(&emulator, region).await)
        } else {
            None
        };
        emulator
            .cp_ok(
                region,
                "CreatePipeline",
                &declaration(&pipeline, &bucket, declared.as_deref()),
            )
            .await;

        // The source action READ its object and WROTE its artifact: it reports the outcome
        // of that work rather than a refusal of this emulator's own call, so it carries no
        // error details at all.
        let reported = settled_action(&emulator, case, region, &pipeline, STAGE, ACTION).await;
        let latest = &reported["latestExecution"];
        assert_eq!(
            (latest["status"].clone(), latest["errorDetails"].clone()),
            (json!("Succeeded"), Value::Null),
            "case {case:?}: the source action performs its work in this Region, got {reported}"
        );

        // And the execution it belongs to ran to the end: the deploy action after it read
        // that artifact back out of the store and delivered its bytes, which an artifact no
        // run could read or decrypt could not have been.
        let (_, status) = settled_execution(&emulator, case, region, &pipeline).await;
        assert_eq!(
            status, "Succeeded",
            "case {case:?}: the execution settles on what its actions did"
        );
        let delivered = settled_action(
            &emulator,
            case,
            region,
            &pipeline,
            DELIVERY_STAGE,
            DELIVERY_ACTION,
        )
        .await;
        assert_eq!(
            delivered["latestExecution"]["status"].clone(),
            json!("Succeeded"),
            "case {case:?}: the delivery reads the artifact back out of the store, got \
             {delivered}"
        );
        let (status, body) = emulator.get_object(region, &bucket, DELIVERED_KEY).await;
        assert_eq!(
            (status, body.as_slice()),
            (200, SOURCE_BYTES),
            "case {case:?}: the delivered object carries the source bytes"
        );

        // The artifact really is in the store, encrypted under the key that applies to it.
        let (stored_bucket, stored_key) =
            produced_artifact(&emulator, region, &pipeline, case).await;
        assert_eq!(
            stored_bucket, bucket,
            "case {case:?}: the artifact is written into the pipeline's own store"
        );
        let (status, headers) = emulator
            .head_object(region, &stored_bucket, &stored_key)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: s3://{stored_bucket}/{stored_key} must exist, got {status}"
        );
        let reported_header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string)
        };
        let expected = match &declared {
            Some(key) => key.clone(),
            None => described_key_arn(&emulator, region, AWS_MANAGED_KEY_ALIAS).await,
        };
        assert_eq!(
            (
                reported_header(SSE_HEADER),
                reported_header(SSE_KEY_HEADER)
            ),
            (Some(SSE_KMS.to_string()), Some(expected.clone())),
            "case {case:?}: the artifact is encrypted with KMS under {expected}, got \
             {headers:?}"
        );
    }
}
