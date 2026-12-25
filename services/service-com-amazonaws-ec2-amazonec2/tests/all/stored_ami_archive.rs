// SPDX-License-Identifier: CC0-1.0

//! The AMI ARCHIVE in Amazon S3, end to end: `CreateStoreImageTask` writing one and
//! `CreateRestoreImageTask` reading it back, driven over the wires the three services really
//! speak — EC2's `ec2Query`, Amazon S3's REST and the EBS direct APIs' restJson1.
//!
//! All three are mounted on ONE shared engine, exactly as the assembled emulator mounts them,
//! so the bucket and the object are Amazon S3's own resources, the blocks are the EBS direct
//! APIs' own, and the AMI is EC2's.
//!
//! The rules under test are:
//!
//! 1. AN AMI IS ARCHIVED INTO ONE BUCKET ONCE: a store into a bucket that already SERVES that
//!    AMI's archive object is refused 400 `InvalidRequest` with the one sentence EC2 answers
//!    that with, the bucket's object list is unchanged and no second task is recorded for it —
//!    while the SAME AMI into another bucket, ANOTHER AMI into the same bucket, and the same
//!    AMI into the same bucket once the object has been DELETED are each accepted, the key
//!    being derived from the AMI's id either way;
//! 2. AN ARCHIVE CARRIES THE DATA OF THE AMI'S SNAPSHOTS: a store of an AMI whose snapshots
//!    hold no written block is refused 400 `InvalidRequest` with EC2's own sentence for that,
//!    nothing is written to the bucket, and the task the request started is reported `Failed`
//!    carrying that sentence as its `StoreTaskFailureReason` with a `ProgressPercentage` of 0;
//! 3. THE STORED OBJECT CARRIES THE OBJECT TAGS THE STORE ASKED FOR: `GetObjectTagging` on the
//!    archive reports exactly the `S3ObjectTags` the create named, whatever characters the tag
//!    text carries;
//! 4. A RESTORE READS THE ARCHIVE ITS OWN STORE WROTE: `CreateRestoreImageTask` over the
//!    bucket and key a Completed store task reported mints a new AMI that reaches `available`,
//!    whose devices restore from NEW snapshots of this account holding the very blocks the
//!    archived AMI's snapshot held;
//! 5. THE RESTORED AMI'S NAME IS UNIQUE IN THE REGION: a restore that names none takes the
//!    archived AMI's name, so one made while that AMI still holds the name is refused
//!    `InvalidAMIName.Duplicate` — and nothing is minted — while a free name, and the archived
//!    name once its holder is deregistered, are accepted.
//!
//! Each table row is a distinct input along what the rules generalise over — which bucket,
//! which AMI, whether the object is still there, how many blocks the AMI's snapshot holds,
//! which tag text the store names, and which name the restore asks for — so no row is the
//! specification.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use ec2::state::{
    AMI_ALREADY_IN_BUCKET_MESSAGE, AMI_NAME_TAKEN_MESSAGE, AMI_SNAPSHOTS_HOLD_NO_DATA_MESSAGE,
    INVALID_AMI_NAME_DUPLICATE, STORE_IMAGE_OBJECT_KEY_SUFFIX,
    STORE_IMAGE_TASK_NO_PROGRESS_PERCENTAGE, STORE_TASK_STATE_COMPLETED, STORE_TASK_STATE_FAILED,
    TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{Param, child_text, document, param, set_items};

/// The Region every call here is signed for, and the Region an Amazon S3 `CreateBucket` with no
/// `CreateBucketConfiguration` places a bucket in — so every bucket below is one the store task
/// writing in this Region can reach.
const REGION: &str = "us-east-1";

/// The code EC2 answers for a request it cannot carry out and has no member-specific code for.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The only block size the EBS direct APIs support: `PutSnapshotBlockRequest$DataLength`
/// documents "Currently, the only supported size is `524288` bytes".
const BLOCK_SIZE: usize = 524_288;

/// The one value the modelled EBS `ChecksumAlgorithm` enum declares.
const CHECKSUM_ALGORITHM: &str = "SHA256";

/// The root device every AMI below is registered with.
const ROOT_DEVICE: &str = "/dev/xvda";

/// How long a case waits for a state the clock owes before it concludes the lifecycle is stuck:
/// far above the span this crate gives one transition, room for a slow host rather than for
/// another order of magnitude. Every wait is driven off what the service REPORTS rather than
/// off a fixed sleep.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// EC2, Amazon S3 and the EBS direct APIs over ONE shared engine, as `core/router/src/lib.rs`
/// mounts them.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing here signs: the `Authorization` header carries only the credential scope,
        // which is what picks the service for a request.
        router.set_request_authentication(false);
        router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(service_com_amazonaws_ebs_ebs::EmulatedService::new(engine));
        Self { router }
    }

    /// A SigV4 `Authorization` whose credential scope names `service`, which is what routes the
    /// request. The signature is never checked.
    fn authorization(service: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDTESTEC2/20260101/{REGION}/{service}/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=00"
        )
    }

    /// One of EC2's own ec2Query actions.
    async fn ec2_call(&self, action: &str, params: &[Param]) -> (u16, String) {
        call(&self.router, REGION, action, params).await
    }

    /// One of EC2's own actions, requiring a 200, and the body it answered.
    async fn ec2_ok(&self, case: &str, action: &str, params: &[Param]) -> String {
        let (status, body) = self.ec2_call(action, params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
        );
        body
    }

    /// One Amazon S3 REST call, path style: the status and the body.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, String) {
        let request = ::http::Request::builder()
            .method(method)
            .uri(path.to_string())
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", Self::authorization("s3"))
            .body(Bytes::copy_from_slice(body))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(response.body()).to_string();
        (status, body)
    }

    /// One EBS direct-API call on its restJson1 wire: the status, the response headers and the
    /// body.
    async fn ebs(
        &self,
        method: &str,
        uri: &str,
        headers: &[(&str, String)],
        body: Vec<u8>,
    ) -> (u16, ::http::HeaderMap, Vec<u8>) {
        let mut builder = ::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("ebs.{REGION}.amazonaws.com"))
            .header("authorization", Self::authorization("ebs"));
        for (name, value) in headers {
            builder = builder.header(*name, value.as_str());
        }
        let request = builder
            .body(Bytes::from(body))
            .expect("a well-formed EBS direct-API request");
        let response = self.router.dispatch(request).await;
        let (parts, body) = response.into_parts();
        (parts.status.as_u16(), parts.headers, body.to_vec())
    }

    /// Create a bucket through Amazon S3's own wire.
    async fn given_bucket(&self, case: &str, name: &str) {
        let (status, body) = self.s3("PUT", &format!("/{name}"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateBucket({name}) must succeed, got {status} with {body}"
        );
    }

    /// A snapshot of the account holding one written block per index in `indices`, sealed and
    /// reported `completed` by EC2 — built through the plane that serves a block, so the data
    /// the archive below carries is data something really wrote.
    async fn given_snapshot(&self, case: &str, indices: &[i32]) -> String {
        let (status, _, body) = self
            .ebs(
                "POST",
                "/snapshots",
                &[("content-type", "application/json".to_string())],
                ::serde_json::to_vec(&::serde_json::json!({ "VolumeSize": 1 }))
                    .expect("a serializable StartSnapshot body"),
            )
            .await;
        assert_eq!(
            status,
            201,
            "case {case:?}: ebs:StartSnapshot must answer 201, got {status} with {}",
            String::from_utf8_lossy(&body)
        );
        let answered: ::serde_json::Value =
            ::serde_json::from_slice(&body).unwrap_or(::serde_json::Value::Null);
        let snapshot_id = answered
            .get("SnapshotId")
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: StartSnapshot reported no SnapshotId, got {}",
                    String::from_utf8_lossy(&body)
                )
            })
            .to_string();

        for index in indices {
            let payload = block_bytes(*index);
            let checksum = checksum(&payload);
            let (status, _, body) = self
                .ebs(
                    "PUT",
                    &format!("/snapshots/{snapshot_id}/blocks/{index}"),
                    &[
                        ("content-type", "application/octet-stream".to_string()),
                        ("x-amz-Data-Length", BLOCK_SIZE.to_string()),
                        ("x-amz-Checksum", checksum),
                        ("x-amz-Checksum-Algorithm", CHECKSUM_ALGORITHM.to_string()),
                    ],
                    payload,
                )
                .await;
            assert_eq!(
                status,
                201,
                "case {case:?}: the write at index {index} must answer 201, got {status} with {}",
                String::from_utf8_lossy(&body)
            );
        }

        let (status, _, body) = self
            .ebs(
                "POST",
                &format!("/snapshots/completion/{snapshot_id}"),
                &[("x-amz-ChangedBlocksCount", indices.len().to_string())],
                Vec::new(),
            )
            .await;
        assert_eq!(
            status,
            202,
            "case {case:?}: ebs:CompleteSnapshot must answer 202, got {status} with {}",
            String::from_utf8_lossy(&body)
        );

        // The snapshot's state is observed through the read that reports it, polled until the
        // seal has landed.
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let body = self
                .ec2_ok(
                    case,
                    "DescribeSnapshots",
                    &[param("SnapshotId.1", &snapshot_id)],
                )
                .await;
            let reported = element(&body, "status").unwrap_or_default();
            if reported == "completed" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the snapshot {snapshot_id} must reach \"completed\", last read \
                 {reported:?} in {body}"
            );
            ::tokio::time::sleep(TRANSITION_DELAY).await;
        }
        snapshot_id
    }

    /// Register one AMI of the account whose root device restores from `snapshot_id`, through
    /// EC2's own `RegisterImage`.
    async fn given_image(&self, case: &str, name: &str, snapshot_id: &str) -> String {
        let body = self
            .ec2_ok(
                case,
                "RegisterImage",
                &[
                    param("Name", name),
                    param("Architecture", "x86_64"),
                    param("VirtualizationType", "hvm"),
                    param("RootDeviceName", ROOT_DEVICE),
                    param("BlockDeviceMapping.1.DeviceName", ROOT_DEVICE),
                    param("BlockDeviceMapping.1.Ebs.SnapshotId", snapshot_id),
                ],
            )
            .await;
        element(&body, "imageId")
            .unwrap_or_else(|| panic!("case {case:?}: RegisterImage reported no imageId: {body}"))
    }

    /// One `CreateStoreImageTask` for `image_id` into `bucket`, carrying `tags` as its
    /// `S3ObjectTags`.
    async fn store(
        &self,
        image_id: &str,
        bucket: &str,
        tags: &[(&str, &str)],
    ) -> (u16, String) {
        let mut params = vec![param("ImageId", image_id), param("Bucket", bucket)];
        for (index, (key, value)) in tags.iter().enumerate() {
            let at = index + 1;
            params.push(param(&format!("S3ObjectTag.{at}.Key"), key));
            params.push(param(&format!("S3ObjectTag.{at}.Value"), value));
        }
        self.ec2_call("CreateStoreImageTask", &params).await
    }

    /// Every task `DescribeStoreImageTasks` reports for `image_id`, as
    /// `(storeTaskState, storeTaskFailureReason, progressPercentage, bucket, s3objectKey)`.
    async fn tasks_of(&self, case: &str, image_id: &str) -> Vec<TaskRow> {
        let body = self
            .ec2_ok(
                case,
                "DescribeStoreImageTasks",
                &[param("ImageId.1", image_id)],
            )
            .await;
        let parsed = document(case, &body);
        set_items(parsed.root_element(), "storeImageTaskResultSet")
            .into_iter()
            .map(|item| TaskRow {
                state: child_text(item, "storeTaskState").unwrap_or_default(),
                failure_reason: child_text(item, "storeTaskFailureReason"),
                progress: child_text(item, "progressPercentage").unwrap_or_default(),
                bucket: child_text(item, "bucket").unwrap_or_default(),
                object_key: child_text(item, "s3objectKey").unwrap_or_default(),
            })
            .collect()
    }

    /// The one task reported for `image_id` once it has reached `wanted`, polled until it does.
    async fn task_reaching(&self, case: &str, image_id: &str, wanted: &str) -> TaskRow {
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let reported = self.tasks_of(case, image_id).await;
            if let Some(task) = reported.iter().find(|task| task.state == wanted) {
                return task.clone();
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: a task for {image_id} must reach {wanted:?}, last read \
                 {reported:?}"
            );
            ::tokio::time::sleep(TRANSITION_DELAY).await;
        }
    }

    /// The keys Amazon S3 lists in `bucket`.
    async fn object_keys(&self, case: &str, bucket: &str) -> Vec<String> {
        let (status, body) = self.s3("GET", &format!("/{bucket}?list-type=2"), &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListObjectsV2({bucket}) must answer 200, got {status} with {body}"
        );
        elements(&body, "Key")
    }

    /// The tag set Amazon S3 reports for the object at `bucket`/`key`.
    async fn object_tags(&self, case: &str, bucket: &str, key: &str) -> Vec<(String, String)> {
        let (status, body) = self
            .s3("GET", &format!("/{bucket}/{key}?tagging"), &[])
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetObjectTagging({bucket}/{key}) must answer 200, got {status} \
             with {body}"
        );
        let parsed = document(case, &body);
        parsed
            .descendants()
            .filter(|node| node.is_element() && node.tag_name().name() == "Tag")
            .map(|tag| {
                (
                    child_text(tag, "Key").unwrap_or_default(),
                    child_text(tag, "Value").unwrap_or_default(),
                )
            })
            .collect()
    }

    /// One `CreateRestoreImageTask` over `bucket`/`key`, naming `name` where the row asks for
    /// one.
    async fn restore(&self, bucket: &str, key: &str, name: Option<&str>) -> (u16, String) {
        let mut params = vec![param("Bucket", bucket), param("ObjectKey", key)];
        if let Some(name) = name {
            params.push(param("Name", name));
        }
        self.ec2_call("CreateRestoreImageTask", &params).await
    }

    /// The `DescribeImages` body for `image_id` once its state is `available`, polled until it
    /// is.
    async fn image_reaching_available(&self, case: &str, image_id: &str) -> String {
        let deadline = Instant::now() + POLL_BUDGET;
        loop {
            let body = self
                .ec2_ok(case, "DescribeImages", &[param("ImageId.1", image_id)])
                .await;
            if element(&body, "imageState").as_deref() == Some("available") {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the AMI {image_id} must reach \"available\", last read {:?} in \
                 {body}",
                element(&body, "imageState")
            );
            ::tokio::time::sleep(TRANSITION_DELAY).await;
        }
    }

    /// The `BlockIndex` -> bytes map the EBS direct APIs serve for `snapshot_id`.
    async fn snapshot_blocks(&self, case: &str, snapshot_id: &str) -> Vec<(i32, Vec<u8>)> {
        let (status, _, body) = self
            .ebs(
                "GET",
                &format!("/snapshots/{snapshot_id}/blocks"),
                &[],
                Vec::new(),
            )
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: ebs:ListSnapshotBlocks({snapshot_id}) must answer 200, got {status} \
             with {}",
            String::from_utf8_lossy(&body)
        );
        let listing: ::serde_json::Value =
            ::serde_json::from_slice(&body).unwrap_or(::serde_json::Value::Null);
        let mut blocks = Vec::new();
        for block in listing
            .get("Blocks")
            .and_then(::serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let index = block
                .get("BlockIndex")
                .and_then(::serde_json::Value::as_i64)
                .map(|index| i32::try_from(index).unwrap_or(-1))
                .unwrap_or(-1);
            let token = block
                .get("BlockToken")
                .and_then(::serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let (status, _, bytes) = self
                .ebs(
                    "GET",
                    &format!("/snapshots/{snapshot_id}/blocks/{index}?blockToken={token}"),
                    &[],
                    Vec::new(),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: ebs:GetSnapshotBlock({snapshot_id}, {index}) must answer 200, \
                 got {status}"
            );
            blocks.push((index, bytes));
        }
        blocks.sort_by_key(|(index, _)| *index);
        blocks
    }
}

/// One row of a `DescribeStoreImageTasks` report, reduced to what this suite asserts on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TaskRow {
    state: String,
    failure_reason: Option<String>,
    progress: String,
    bucket: String,
    object_key: String,
}

/// `BLOCK_SIZE` bytes that differ for every index, so a block read back from the wrong index
/// cannot pass as the right one.
fn block_bytes(index: i32) -> Vec<u8> {
    let seed = u64::from(u32::try_from(index.rem_euclid(251)).unwrap_or_default());
    (0..BLOCK_SIZE)
        .map(|offset| {
            let mixed = (u64::try_from(offset).unwrap_or_default())
                .wrapping_mul(2_654_435_761)
                .wrapping_add(seed.wrapping_mul(1_099_511_628_211));
            u8::try_from(mixed % 251).expect("a value below 251 fits a u8")
        })
        .collect()
}

/// Base64 SHA-256, the form the EBS direct APIs' `Checksum` carries on the wire.
fn checksum(data: &[u8]) -> String {
    ::aws_smithy_types::base64::encode(Sha256::digest(data))
}

/// The key the archive of `image_id` is held under.
fn archive_key(image_id: &str) -> String {
    format!("{image_id}{STORE_IMAGE_OBJECT_KEY_SUFFIX}")
}

/// The root device's snapshot id of the AMI a `DescribeImages` body reports.
fn root_snapshot_of(case: &str, body: &str) -> String {
    let parsed = document(case, body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "ebs")
        .filter_map(|node| child_text(node, "snapshotId"))
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the AMI reports no root snapshot: {body}"))
}

// ---------------------------------------------------------------------------
// RULE 1: an AMI is archived into one bucket once
// ---------------------------------------------------------------------------

/// A bucket that already serves an AMI's archive takes no second copy of it — and every other
/// store of that AMI is admitted.
#[tokio::test]
async fn an_ami_is_archived_into_one_bucket_once() {
    let emulator = Emulator::new();
    let case = "an AMI archived into one bucket once";
    let snapshot_id = emulator.given_snapshot(case, &[0]).await;
    let first = emulator
        .given_image(case, "archive-duplicates-first", &snapshot_id)
        .await;
    let second_snapshot = emulator.given_snapshot(case, &[1]).await;
    let second = emulator
        .given_image(case, "archive-duplicates-second", &second_snapshot)
        .await;
    for bucket in ["ami-archive-one", "ami-archive-two"] {
        emulator.given_bucket(case, bucket).await;
    }

    // The first store of the first AMI into the first bucket: accepted, and the object it
    // names is in the bucket once the task has Completed.
    let (status, body) = emulator.store(&first, "ami-archive-one", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the first store must be accepted, got {status} with {body}"
    );
    assert_eq!(
        element(&body, "objectKey").unwrap_or_default(),
        archive_key(&first),
        "case {case:?}: the key is derived from the AMI's id, got {body}"
    );
    emulator
        .task_reaching(case, &first, STORE_TASK_STATE_COMPLETED)
        .await;

    // (case, the AMI, the bucket, whether the store is admitted)
    let rows: Vec<(&str, &String, &str, bool)> = vec![
        (
            "the same AMI into the same bucket again",
            &first,
            "ami-archive-one",
            false,
        ),
        (
            "the same AMI into the same bucket a third time",
            &first,
            "ami-archive-one",
            false,
        ),
        (
            "the same AMI into another bucket",
            &first,
            "ami-archive-two",
            true,
        ),
        (
            "another AMI into the first bucket",
            &second,
            "ami-archive-one",
            true,
        ),
    ];

    for (row, image_id, bucket, admitted) in rows {
        let keys_before = emulator.object_keys(row, bucket).await;
        let tasks_before = emulator.tasks_of(row, image_id).await.len();
        let (status, body) = emulator.store(image_id, bucket, &[]).await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {row:?}: expected the store to be admitted, got {status} with {body}"
            );
            assert_eq!(
                element(&body, "objectKey").unwrap_or_default(),
                archive_key(image_id),
                "case {row:?}: the key is the AMI's own whichever bucket it is stored into, \
                 got {body}"
            );
            emulator
                .task_reaching(row, image_id, STORE_TASK_STATE_COMPLETED)
                .await;
            continue;
        }
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST,
            "case {row:?}: expected {INVALID_REQUEST}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            AMI_ALREADY_IN_BUCKET_MESSAGE,
            "case {row:?}: expected EC2's own sentence for a second copy, got {:?}",
            error_message(&body)
        );
        assert!(
            element(&body, "objectKey").is_none(),
            "case {row:?}: a refused store names no object key, got {body}"
        );
        assert_eq!(
            emulator.object_keys(row, bucket).await,
            keys_before,
            "case {row:?}: a refused store leaves the bucket's object list unchanged"
        );
        assert_eq!(
            emulator.tasks_of(row, image_id).await.len(),
            tasks_before,
            "case {row:?}: a refused store records no task"
        );
    }

    // ...and once the object has been DELETED, the bucket holds that AMI's archive no more, so
    // a store into it is admitted again.
    let deleted = emulator
        .s3(
            "DELETE",
            &format!("/ami-archive-one/{}", archive_key(&first)),
            &[],
        )
        .await;
    assert_eq!(
        deleted.0, 204,
        "case {case:?}: DeleteObject must answer 204, got {} with {}",
        deleted.0, deleted.1
    );
    let (status, body) = emulator.store(&first, "ami-archive-one", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a store into a bucket the object was deleted out of must be admitted, \
         got {status} with {body}"
    );
}

// ---------------------------------------------------------------------------
// RULE 2: an archive carries the data of the AMI's snapshots
// ---------------------------------------------------------------------------

/// An AMI whose snapshots hold no written block has nothing to archive, and the task the
/// request started says exactly that.
#[tokio::test]
async fn an_ami_whose_snapshots_hold_no_data_has_nothing_to_archive() {
    let emulator = Emulator::new();
    let bucket = "ami-archive-data";
    emulator.given_bucket("the destination bucket", bucket).await;

    // The rows differ along HOW MANY blocks the AMI's snapshot holds — none, one, and several
    // at scattered indices — which is what the rule generalises over.
    let rows: [(&str, &[i32], bool); 4] = [
        ("a snapshot sealed with no block written", &[], false),
        ("a snapshot holding one block", &[0], true),
        ("a snapshot holding three scattered blocks", &[0, 2, 7], true),
        ("another snapshot sealed empty", &[], false),
    ];

    for (index, (case, written, archivable)) in rows.iter().enumerate() {
        let snapshot_id = emulator.given_snapshot(case, written).await;
        let image_id = emulator
            .given_image(case, &format!("archive-data-{index}"), &snapshot_id)
            .await;
        let (status, body) = emulator.store(&image_id, bucket, &[]).await;

        if *archivable {
            assert_eq!(
                status, 200,
                "case {case:?}: an AMI whose snapshot holds data is archivable, got {status} \
                 with {body}"
            );
            let task = emulator
                .task_reaching(case, &image_id, STORE_TASK_STATE_COMPLETED)
                .await;
            assert_eq!(
                (task.failure_reason.as_deref(), task.object_key.as_str()),
                (None, archive_key(&image_id).as_str()),
                "case {case:?}: a completed task names the object it wrote and no failure, got \
                 {task:?}"
            );
            assert!(
                emulator
                    .object_keys(case, bucket)
                    .await
                    .contains(&archive_key(&image_id)),
                "case {case:?}: the archive must be in the bucket"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_REQUEST,
            "case {case:?}: expected {INVALID_REQUEST}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            AMI_SNAPSHOTS_HOLD_NO_DATA_MESSAGE,
            "case {case:?}: expected EC2's own sentence for an AMI with no data, got {:?}",
            error_message(&body)
        );
        // ONE task is reported for that AMI, and it reports the store that carried out nothing.
        let reported = emulator.tasks_of(case, &image_id).await;
        assert_eq!(
            reported,
            vec![TaskRow {
                state: STORE_TASK_STATE_FAILED.to_string(),
                failure_reason: Some(AMI_SNAPSHOTS_HOLD_NO_DATA_MESSAGE.to_string()),
                progress: STORE_IMAGE_TASK_NO_PROGRESS_PERCENTAGE.to_string(),
                bucket: bucket.to_string(),
                object_key: archive_key(&image_id),
            }],
            "case {case:?}: expected one Failed task carrying the refusal and no progress"
        );
        assert!(
            !emulator
                .object_keys(case, bucket)
                .await
                .contains(&archive_key(&image_id)),
            "case {case:?}: nothing is written to the bucket for an AMI with no data"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 3: the stored object carries the object tags the store asked for
// ---------------------------------------------------------------------------

/// `GetObjectTagging` on the archive reports exactly the `S3ObjectTags` the store named.
#[tokio::test]
async fn the_archive_carries_the_object_tags_the_store_asked_for() {
    let emulator = Emulator::new();
    let bucket = "ami-archive-tags";
    emulator.given_bucket("the destination bucket", bucket).await;

    // The rows differ along HOW MANY tags the store names and WHAT TEXT they carry — the
    // characters a tag may hold beside letters and digits are the published class Amazon S3
    // states ("letters, whitespace, and numbers representable in UTF-8, plus the following
    // special characters: + - = . _ : / @", Amazon S3 User Guide, "Tag restrictions"), and
    // several of them are characters the tag-set header's own grammar would otherwise read as
    // its own punctuation.
    let rows: [(&str, &[(&str, &str)]); 5] = [
        ("no object tag at all", &[]),
        ("one tag", &[("archive-of", "nightly")]),
        (
            "two tags",
            &[("archive-of", "nightly"), ("owner", "platform")],
        ),
        (
            "a tag whose value carries spaces and an equals sign",
            &[("archive-of", "build 42 = final")],
        ),
        (
            "tag text carrying the rest of the published punctuation",
            &[
                ("cost:center", "team/platform+eu"),
                ("release.channel", "beta_2@eu-west"),
            ],
        ),
    ];

    for (index, (case, tags)) in rows.iter().enumerate() {
        let snapshot_id = emulator.given_snapshot(case, &[0]).await;
        let image_id = emulator
            .given_image(case, &format!("archive-tags-{index}"), &snapshot_id)
            .await;
        let (status, body) = emulator.store(&image_id, bucket, tags).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the store must be accepted, got {status} with {body}"
        );
        emulator
            .task_reaching(case, &image_id, STORE_TASK_STATE_COMPLETED)
            .await;

        let reported = emulator
            .object_tags(case, bucket, &archive_key(&image_id))
            .await;
        let expected: Vec<(String, String)> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stored object to carry {expected:?}, got {reported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 4: a restore reads the archive its own store wrote
// ---------------------------------------------------------------------------

/// The round trip: the AMI the restore mints carries the blocks the archived AMI's snapshot
/// held, served by the plane that serves a block.
#[tokio::test]
async fn an_archived_ami_is_restored_as_a_new_ami_carrying_the_archived_blocks() {
    let emulator = Emulator::new();
    let bucket = "ami-archive-round-trip";
    emulator.given_bucket("the destination bucket", bucket).await;

    // The rows differ along WHICH blocks the archived AMI's snapshot holds, which is the data
    // the restored AMI has to carry.
    let rows: [(&str, &[i32]); 3] = [
        ("one block at the first index", &[0]),
        ("two blocks at scattered indices", &[0, 3]),
        ("a block at a high index alone", &[9]),
    ];

    for (index, (case, written)) in rows.iter().enumerate() {
        let snapshot_id = emulator.given_snapshot(case, written).await;
        let source_name = format!("archive-round-trip-{index}");
        let image_id = emulator.given_image(case, &source_name, &snapshot_id).await;
        let (status, body) = emulator.store(&image_id, bucket, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the store must be accepted, got {status} with {body}"
        );
        let task = emulator
            .task_reaching(case, &image_id, STORE_TASK_STATE_COMPLETED)
            .await;

        // The restore reads exactly the bucket and the key the Completed task reported.
        let restored_name = format!("{source_name}-restored");
        let (status, body) = emulator
            .restore(&task.bucket, &task.object_key, Some(&restored_name))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the restore of the object the store task reported must be \
             accepted, got {status} with {body}"
        );
        let restored = element(&body, "imageId")
            .unwrap_or_else(|| panic!("case {case:?}: the restore reported no imageId: {body}"));
        assert_ne!(
            restored, image_id,
            "case {case:?}: a restore mints a NEW AMI, got the archived one back"
        );

        // It reaches `available`, and reports what the archive described.
        let described = emulator.image_reaching_available(case, &restored).await;
        for (member, expected) in [
            ("name", restored_name.as_str()),
            ("architecture", "x86_64"),
            ("rootDeviceName", ROOT_DEVICE),
            ("rootDeviceType", "ebs"),
            ("virtualizationType", "hvm"),
        ] {
            assert_eq!(
                element(&described, member).as_deref(),
                Some(expected),
                "case {case:?}: expected the restored AMI's {member} to be {expected:?}, got \
                 {described}"
            );
        }

        // Its root device restores from a snapshot of its OWN, holding the very blocks the
        // archived AMI's snapshot held.
        let restored_snapshot = root_snapshot_of(case, &described);
        assert_ne!(
            restored_snapshot, snapshot_id,
            "case {case:?}: the restored AMI restores from a snapshot of its own"
        );
        let blocks = emulator.snapshot_blocks(case, &restored_snapshot).await;
        let expected: Vec<(i32, Vec<u8>)> = {
            let mut expected: Vec<(i32, Vec<u8>)> = written
                .iter()
                .map(|index| (*index, block_bytes(*index)))
                .collect();
            expected.sort_by_key(|(index, _)| *index);
            expected
        };
        assert_eq!(
            blocks.iter().map(|(index, _)| *index).collect::<Vec<i32>>(),
            expected.iter().map(|(index, _)| *index).collect::<Vec<i32>>(),
            "case {case:?}: the restored snapshot must hold the archived indices"
        );
        for ((index, served), (_, written)) in blocks.iter().zip(expected.iter()) {
            assert_eq!(
                served, written,
                "case {case:?}: the block at index {index} must hold the archived bytes, got \
                 {} byte(s) whose checksum is {:?}",
                served.len(),
                checksum(served)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 5: the restored AMI's name is unique in the Region
// ---------------------------------------------------------------------------

/// A restore that names no AMI takes the archived AMI's name, so it is refused for the NAME
/// while that AMI still holds it — and accepted with a free one, or once the holder is gone.
#[tokio::test]
async fn a_restore_is_refused_for_a_name_an_ami_of_the_region_already_carries() {
    let emulator = Emulator::new();
    let case = "a restore whose name is taken";
    let bucket = "ami-archive-names";
    emulator.given_bucket(case, bucket).await;

    let snapshot_id = emulator.given_snapshot(case, &[0]).await;
    let source_name = "archive-name-source";
    let image_id = emulator.given_image(case, source_name, &snapshot_id).await;
    // A second AMI of the account, so a row can ask for a name that is taken by an AMI OTHER
    // than the archived one.
    let other_snapshot = emulator.given_snapshot(case, &[1]).await;
    let other_name = "archive-name-other";
    emulator
        .given_image(case, other_name, &other_snapshot)
        .await;

    let (status, body) = emulator.store(&image_id, bucket, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the store must be accepted, got {status} with {body}"
    );
    let task = emulator
        .task_reaching(case, &image_id, STORE_TASK_STATE_COMPLETED)
        .await;

    // The rows differ along WHICH name the restore resolves to and WHO holds it: the archived
    // AMI's own name (taken by the AMI the archive was made of), another AMI's name, and a name
    // nothing carries.
    let rows: Vec<(&str, Option<&str>, Option<&str>)> = vec![
        (
            "no name at all, while the archived AMI still holds its own",
            None,
            Some(source_name),
        ),
        (
            "the archived AMI's name, named outright",
            Some(source_name),
            Some(source_name),
        ),
        (
            "a name another AMI of the Region carries",
            Some(other_name),
            Some(other_name),
        ),
    ];

    for (row, requested, taken) in rows {
        let images_before = elements(
            &emulator.ec2_ok(row, "DescribeImages", &[param("Owner.1", "self")]).await,
            "imageId",
        )
        .len();
        let (status, body) = emulator
            .restore(&task.bucket, &task.object_key, requested)
            .await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_AMI_NAME_DUPLICATE,
            "case {row:?}: expected {INVALID_AMI_NAME_DUPLICATE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("{AMI_NAME_TAKEN_MESSAGE}{}", taken.unwrap_or_default()),
            "case {row:?}: expected the refusal to name the AMI name that is taken, got {:?}",
            error_message(&body)
        );
        assert!(
            element(&body, "imageId").is_none(),
            "case {row:?}: a refused restore mints no AMI, got {body}"
        );
        let images_after = elements(
            &emulator.ec2_ok(row, "DescribeImages", &[param("Owner.1", "self")]).await,
            "imageId",
        )
        .len();
        assert_eq!(
            images_after, images_before,
            "case {row:?}: a refused restore mints no AMI"
        );
    }

    // A name nothing carries is accepted.
    let (status, body) = emulator
        .restore(&task.bucket, &task.object_key, Some("archive-name-free"))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a restore under a free name must be accepted, got {status} with {body}"
    );
    let freely_named = element(&body, "imageId").unwrap_or_default();
    assert!(
        !freely_named.is_empty(),
        "case {case:?}: the restore must report the AMI it minted, got {body}"
    );

    // And once the archived AMI no longer holds its name, a restore that names none takes it.
    let deregistered = emulator
        .ec2_ok(case, "DeregisterImage", &[param("ImageId", &image_id)])
        .await;
    assert_eq!(
        element(&deregistered, "return").as_deref(),
        Some("true"),
        "case {case:?}: DeregisterImage must report success, got {deregistered}"
    );
    let (status, body) = emulator.restore(&task.bucket, &task.object_key, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a nameless restore must be accepted once the name is free, got \
         {status} with {body}"
    );
    let restored = element(&body, "imageId").unwrap_or_default();
    let described = emulator.image_reaching_available(case, &restored).await;
    assert_eq!(
        element(&described, "name").as_deref(),
        Some(source_name),
        "case {case:?}: a restore that names no AMI takes the archived AMI's name, got \
         {described}"
    );
}
