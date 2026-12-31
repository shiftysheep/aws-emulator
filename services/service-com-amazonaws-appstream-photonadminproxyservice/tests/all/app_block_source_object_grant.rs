// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 objects an app block is created FROM, driven end to end with the service
//! that owns those objects mounted beside this one.
//!
//! RULE: an `S3Location` on `CreateAppBlock` REFERENCES an object rather than describing one
//! — the virtual hard disk the app block "stores the details about" and the script that says
//! how to mount it both live in a bucket of the caller's own — so the create resolves every
//! object it references where Amazon S3 holds it, before anything is stored, and refuses,
//! HTTP 400 `InvalidParameterValueException`, an object the account does not own or one whose
//! bucket policy does not allow the WorkSpaces Applications service principal `s3:GetObject`
//! on it. A refused create stores nothing: the name stays unknown to `DescribeAppBlocks`.
//!
//! The rows differ along what the rule generalises over: WHAT the bucket's policy says —
//! nothing at all, the object read granted to this service over the whole bucket, over the
//! prefix the object lives under, over exactly that object, by an `s3:*` wildcard, over
//! ANOTHER prefix, to another service, denied beside the grant, and conditioned on another
//! account — whether the account holds the bucket at all, and WHICH of the objects a create
//! references is the ungranted one (the source, or the setup script's own). The pure reading
//! of a document is pinned beside the service's own code
//! (`src/state/app_block_source_object.rs`); what this suite adds is that the document a real
//! `PutBucketPolicy` stored is the one a create is judged against.
//!
//! An object is an Amazon S3 resource, so Amazon S3 is mounted beside this service on ONE
//! engine and every bucket and policy a row rests on was written through Amazon S3's own
//! front door: nothing reaches into either store.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::refusal_messages::error_message;
use crate::stack_fleet_lifecycle::error_code;

/// The Region every request below is signed for, and the one the buckets are created in.
const REGION: &str = "us-west-2";

/// The `__type` AppStream answers a member value it cannot act on with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The service principal a bucket's policy has to grant for this service's reads to reach it.
const SERVICE_PRINCIPAL: &str = "appstream.amazonaws.com";

/// The key of the virtual hard disk every row's app block is created from, and of the setup
/// script beside it — both under the same prefix, so a policy that grants the prefix grants
/// them both.
const DISK_KEY: &str = "pkg/disk.vhdx";
const SCRIPT_KEY: &str = "pkg/setup.ps1";

/// AWS's sentence for a source object this service cannot read. Written out here,
/// independently of the service, so the assertion pins the text a client reads: everything
/// but the quoted key and bucket is fixed.
fn unreadable_object_sentence(bucket: &str, key: &str) -> String {
    format!(
        "Your AWS account does not own the S3 object '{key}' in bucket '{bucket}', or the \
         WorkSpaces Applications service does not have s3:GetObject permission to access this \
         object. For more details, please refer \
         https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html"
    )
}

/// One emulator: a shared engine with this service and the owner of objects mounted on it,
/// and no signature checking (these cases assert service behaviour, not SigV4).
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_appstream_photonadminproxyservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// An Amazon S3 client over the in-process callback, built by the same shared
    /// construction this service's own probe uses — so a bucket created here is created
    /// exactly where a create will look for it.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        let callback = EmbeddedEmulator::from_router(self.router.clone());
        ::service_common::s3_client::s3_client(&callback, REGION)
    }

    /// Send one AppStream operation through the awsJson1_1 front door.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header(
                "x-amz-target",
                format!("PhotonAdminProxyService.{operation}"),
            )
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20260101/{REGION}/appstream/\
                     aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&payload).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Send an AppStream operation that must succeed, returning its body.
    async fn ok(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, payload) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} must succeed, got {status} {payload}"
        );
        payload
    }
}

/// `arn:aws:s3:::<bucket>` — the resource a bucket-level action is taken on.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// Create `bucket` through Amazon S3's own front door, in [`REGION`].
async fn create_bucket(s3: &::aws_sdk_s3::Client, bucket: &str) {
    s3.create_bucket()
        .bucket(bucket)
        .create_bucket_configuration(
            ::aws_sdk_s3::types::CreateBucketConfiguration::builder()
                .location_constraint(::aws_sdk_s3::types::BucketLocationConstraint::from(REGION))
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon S3 must create {bucket:?}: {error:?}"));
}

/// Put `statements` on `bucket` as its whole policy, through Amazon S3's own front door.
async fn put_bucket_policy(s3: &::aws_sdk_s3::Client, bucket: &str, statements: Vec<Value>) {
    let document = json!({ "Version": "2012-10-17", "Statement": statements });
    s3.put_bucket_policy()
        .bucket(bucket)
        .policy(document.to_string())
        .send()
        .await
        .unwrap_or_else(|error| panic!("Amazon S3 must store the policy of {bucket:?}: {error:?}"));
}

/// A grant of `action` on `resource` to the WorkSpaces Applications service principal.
fn grant(action: Value, resource: Value) -> Value {
    json!({
        "Effect": "Allow",
        "Principal": { "Service": SERVICE_PRINCIPAL },
        "Action": action,
        "Resource": resource,
    })
}

/// One row: the bucket the app block's objects live in, and what the create must answer —
/// `None` for one it must accept, or the sentence it must refuse with.
struct Row {
    case: String,
    bucket: String,
    /// The key the setup script's own location names, so a row can make the SCRIPT the
    /// ungranted object rather than the source.
    script_key: String,
    refusal: Option<String>,
}

/// The rows, over buckets Amazon S3 created and policies `PutBucketPolicy` stored.
async fn rows(emulator: &Emulator) -> Vec<Row> {
    let s3 = emulator.s3();

    let whole_bucket = "packages-whole-bucket";
    let prefix = "packages-prefix";
    let exact = "packages-exact-object";
    let wildcarded = "packages-wildcarded";
    let unpolicied = "packages-unpolicied";
    let other_prefix = "packages-other-prefix";
    let other_service = "packages-other-service";
    let other_account = "packages-other-account";
    let denied = "packages-denied";
    for bucket in [
        whole_bucket,
        prefix,
        exact,
        wildcarded,
        unpolicied,
        other_prefix,
        other_service,
        other_account,
        denied,
    ] {
        create_bucket(&s3, bucket).await;
    }
    put_bucket_policy(
        &s3,
        whole_bucket,
        vec![grant(
            json!("s3:GetObject"),
            json!(format!("{}/*", bucket_arn(whole_bucket))),
        )],
    )
    .await;
    put_bucket_policy(
        &s3,
        prefix,
        vec![grant(
            json!(["s3:GetObject", "s3:GetObjectVersion"]),
            json!(format!("{}/pkg/*", bucket_arn(prefix))),
        )],
    )
    .await;
    put_bucket_policy(
        &s3,
        exact,
        vec![
            grant(
                json!("s3:GetObject"),
                json!(format!("{}/{DISK_KEY}", bucket_arn(exact))),
            ),
            grant(
                json!("s3:GetObject"),
                json!(format!("{}/{SCRIPT_KEY}", bucket_arn(exact))),
            ),
        ],
    )
    .await;
    put_bucket_policy(
        &s3,
        wildcarded,
        vec![grant(json!("s3:*"), json!("*"))],
    )
    .await;
    put_bucket_policy(
        &s3,
        other_prefix,
        vec![grant(
            json!("s3:GetObject"),
            json!(format!("{}/other/*", bucket_arn(other_prefix))),
        )],
    )
    .await;
    put_bucket_policy(
        &s3,
        other_service,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": "config.amazonaws.com" },
            "Action": "s3:GetObject",
            "Resource": format!("{}/*", bucket_arn(other_service)),
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        other_account,
        vec![json!({
            "Effect": "Allow",
            "Principal": { "Service": SERVICE_PRINCIPAL },
            "Action": "s3:GetObject",
            "Resource": format!("{}/*", bucket_arn(other_account)),
            "Condition": { "StringEquals": { "aws:SourceAccount": "123456789012" } },
        })],
    )
    .await;
    put_bucket_policy(
        &s3,
        denied,
        vec![
            grant(
                json!("s3:GetObject"),
                json!(format!("{}/*", bucket_arn(denied))),
            ),
            json!({
                "Effect": "Deny",
                "Principal": { "Service": SERVICE_PRINCIPAL },
                "Action": "s3:GetObject",
                "Resource": format!("{}/*", bucket_arn(denied)),
            }),
        ],
    )
    .await;

    // A bucket nothing created, so the account holds no object under it at all.
    let never_created = "packages-never-created";

    let accepted = |case: &str, bucket: &str| Row {
        case: case.to_string(),
        bucket: bucket.to_string(),
        script_key: SCRIPT_KEY.to_string(),
        refusal: None,
    };
    let refused = |case: &str, bucket: &str| Row {
        case: case.to_string(),
        bucket: bucket.to_string(),
        script_key: SCRIPT_KEY.to_string(),
        refusal: Some(unreadable_object_sentence(bucket, DISK_KEY)),
    };

    vec![
        accepted("the read granted over the whole bucket", whole_bucket),
        accepted("the read granted over the object's prefix", prefix),
        accepted("the read granted over exactly those objects", exact),
        accepted("every Amazon S3 action granted by wildcard", wildcarded),
        refused("a bucket carrying no policy at all", unpolicied),
        refused("the read granted over another prefix only", other_prefix),
        refused("the read granted to another service", other_service),
        refused("the read granted for another account", other_account),
        refused("the read denied beside the grant", denied),
        refused("a bucket the account does not hold", never_created),
        Row {
            // The SCRIPT's own object is the ungranted one here: the source is inside the
            // granted prefix and the script is not, so the sentence names the script.
            case: "the setup script outside the granted prefix".to_string(),
            bucket: prefix.to_string(),
            script_key: "other/setup.ps1".to_string(),
            refusal: Some(unreadable_object_sentence(prefix, "other/setup.ps1")),
        },
    ]
}

/// The `CreateAppBlock` request for `name`, reading its disk and its setup script out of
/// `bucket`.
fn create(name: &str, bucket: &str, script_key: &str) -> Value {
    json!({
        "Name": name,
        "PackagingType": "CUSTOM",
        "SourceS3Location": { "S3Bucket": bucket, "S3Key": DISK_KEY },
        "SetupScriptDetails": {
            "ScriptS3Location": { "S3Bucket": bucket, "S3Key": script_key },
            "ExecutablePath": "C:\\scripts\\setup.ps1",
            "TimeoutInSeconds": 60,
        },
    })
}

/// Which app blocks the account holds, by name.
async fn held(emulator: &Emulator, case: &str) -> Vec<String> {
    let answered = emulator.ok(case, "DescribeAppBlocks", json!({})).await;
    answered["AppBlocks"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|block| block["Name"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn create_app_block_stores_only_source_objects_this_service_can_read() {
    let emulator = Emulator::new();
    let mut expected: Vec<String> = Vec::new();

    for (index, row) in rows(&emulator).await.into_iter().enumerate() {
        let name = format!("block-{index}");
        let body = create(&name, &row.bucket, &row.script_key);

        match &row.refusal {
            None => {
                let created = emulator.ok(&row.case, "CreateAppBlock", body).await;
                assert_eq!(
                    created["AppBlock"]["SourceS3Location"]["S3Bucket"].as_str(),
                    Some(row.bucket.as_str()),
                    "case {:?}: the create must report the source it accepted, got {created}",
                    row.case
                );
                expected.push(name);
            }
            Some(sentence) => {
                let (status, payload) = emulator.call("CreateAppBlock", body).await;
                assert_eq!(
                    status, 400,
                    "case {:?}: the create must be refused with HTTP 400, got {status} \
                     {payload}",
                    row.case
                );
                assert_eq!(
                    error_code(&payload),
                    INVALID_PARAMETER_VALUE,
                    "case {:?}: expected {INVALID_PARAMETER_VALUE}, got {payload}",
                    row.case
                );
                assert_eq!(
                    error_message(&payload),
                    *sentence,
                    "case {:?}: expected AWS's sentence for that refusal, got {payload}",
                    row.case
                );
            }
        }
    }

    let mut stored = held(&emulator, "every row").await;
    stored.sort();
    expected.sort();
    assert_eq!(
        stored, expected,
        "expected only the accepted creates to leave an app block, got {stored:?}"
    );
}
