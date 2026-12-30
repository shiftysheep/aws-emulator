// SPDX-License-Identifier: CC0-1.0

//! How large the DISK IMAGE an import task reads IS: `ImportSnapshot` sizes the disk by the
//! OBJECT the request names in Amazon S3.
//!
//! RULE: "Imports a disk into an EBS snapshot" (`ImportSnapshot`) reading "the Amazon S3 bucket
//! for the disk image" (`SnapshotDiskContainer$UserBucket`), so "the size of the disk in the
//! snapshot" (`SnapshotTaskDetail$DiskImageSize`) is the LENGTH OF THAT OBJECT in bytes — a
//! fact of the object store rather than of the request, whatever the uploader said about it —
//! and the snapshot the import mints is a volume large enough to hold it. The task reaches
//! `completed` carrying that size beside the format and the bucket the request named, and the
//! snapshot it created is one the account holds.
//!
//! The read goes through the in-process callback into this emulator's own object store, so the
//! suite mounts Amazon S3 beside this service on ONE shared engine, exactly as
//! `core/router/src/lib.rs` mounts them — this crate already takes that service as a test-only
//! dependency for the flow-log, guest-boot and route-export suites, which mount it for the same
//! reason. It lives HERE rather than in `core/router/tests/all/` because that crate's one
//! integration-test target links every service crate of the workspace and its compiled code has
//! to stay inside the link budget the merge gate measures.
//!
//! The rows span what the rule generalises over: the disk image FORMAT the container names, and
//! the SIZE of the object the bucket holds — a few bytes, half a kibibyte and a kibibyte, each
//! well under the GiB the volume the import mints is measured in (the rounding of a size PAST
//! that unit is held by the unit tests of `crate::state::imported_disk_volume_size`, which need
//! no gibibyte of object to prove).

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_query::form_encode;

/// The Region every call here is signed for, which is where the bucket is created and the Region
/// the import addresses the object store in.
const REGION: &str = "us-west-2";

/// The bucket the disk images are read out of.
const BUCKET: &str = "vm-import-disks";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The bytes one GiB holds, which is the unit the EBS volume an import mints is measured in.
const BYTES_PER_GIBIBYTE: usize = 1 << 30;

/// Amazon S3 and Amazon EC2 over ONE shared engine, as `router/src/lib.rs` mounts them — so the
/// import's in-process callback reaches this very object store.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(ec2::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A SigV4 `Authorization` header scoped to `service` in [`REGION`], which is what routes the
/// request and what a service reads the caller's Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One raw request to the emulator's Amazon S3 front door: path-style, so the bucket and key
/// live in the URI. Answers the status and the body.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .header("content-type", "application/octet-stream")
        .body(Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.into_body().as_ref()).to_string(),
    )
}

/// One ec2Query action: an `application/x-www-form-urlencoded` POST answered with XML.
async fn ec2_call(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.into_body().as_ref()).to_string(),
    )
}

/// The same call, which must be served, answered with its XML body.
async fn ec2_ok(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = ec2_call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: EC2 {action} must succeed, got {status} with {body}"
    );
    body
}

/// One form field.
fn param(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// `PUT /<bucket>` with the location constraint a bucket outside `us-east-1` carries.
async fn given_bucket(router: &MultiServiceRouter) {
    let configuration = format!(
        "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = s3(router, "PUT", &format!("/{BUCKET}"), configuration.as_bytes()).await;
    assert_eq!(
        status, 200,
        "setup: the disk image bucket must be created, got {status} with {body:?}"
    );
}

/// One disk image object of `size` bytes, stored under `key`.
async fn given_disk_image(router: &MultiServiceRouter, key: &str, size: usize) {
    let (status, body) = s3(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}"),
        &vec![b'd'; size],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the disk image {key} must be stored, got {status} with {body:?}"
    );
}

/// The one import snapshot task `DescribeImportSnapshotTasks` reports for `import_task_id`, as
/// (status, format, bucket, key, disk image size, snapshot id).
#[derive(Debug, Clone, PartialEq)]
struct ReportedTask {
    status: Option<String>,
    format: Option<String>,
    bucket: Option<String>,
    key: Option<String>,
    disk_image_size: Option<f64>,
    snapshot_id: Option<String>,
}

/// The `diskImageSize` a body reports, read as the NUMBER it is rather than as the decimal
/// rendering the wire happens to use.
fn reported_size(body: &str) -> Option<f64> {
    crate::ec2_query::element(body, "diskImageSize")?
        .parse::<f64>()
        .ok()
}

/// Read that task out of the body of a describe.
fn reported_task(case: &str, body: &str) -> ReportedTask {
    let read = |name: &str| crate::ec2_query::element(body, name);
    assert!(
        read("importTaskId").is_some(),
        "case {case:?}: no import task reported in {body}"
    );
    ReportedTask {
        status: read("status"),
        format: read("format"),
        bucket: read("s3Bucket"),
        key: read("s3Key"),
        disk_image_size: reported_size(body),
        snapshot_id: read("snapshotId"),
    }
}

/// The task as of now, polled until the clock has finished the import or the deadline passes.
async fn completed_task(case: &str, router: &MultiServiceRouter, import_task_id: &str) -> ReportedTask {
    // A generous deadline: the import's own span is the service's `TRANSITION_DELAY` twice over
    // (the snapshot it mints is itself owed a move), and the loop waits for the CONDITION rather
    // than for a fixed time.
    let deadline = std::time::Instant::now() + ec2::state::TRANSITION_DELAY * 8;
    loop {
        let body = ec2_ok(
            case,
            router,
            "DescribeImportSnapshotTasks",
            &[param("ImportTaskId.1", import_task_id)],
        )
        .await;
        let task = reported_task(case, &body);
        if task.status.as_deref() == Some("completed") {
            return task;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the import {import_task_id} must complete, last read {task:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// RULE: the size an import task reports is the length of the object it reads, and the snapshot
/// it mints is a volume large enough to hold that disk.
///
/// The rows are the format the container names against the size of the object it names.
#[tokio::test]
async fn an_import_sizes_its_disk_by_the_object_it_reads() {
    // (case, the format the container names, the key, the bytes the object holds)
    let cases: [(&str, &str, &str, usize); 3] = [
        ("a raw disk of a few bytes", "RAW", "tiny.raw", 7),
        ("a vhd disk of a kibibyte", "VHD", "small.vhd", 1024),
        ("a vmdk disk named in lower case", "vmdk", "small.vmdk", 512),
    ];

    for (case, format, key, size) in cases {
        let (router, _engine) = emulator();
        given_bucket(&router).await;
        given_disk_image(&router, key, size).await;

        let body = ec2_ok(
            case,
            &router,
            "ImportSnapshot",
            &[
                param("DiskContainer.Format", format),
                param("DiskContainer.UserBucket.S3Bucket", BUCKET),
                param("DiskContainer.UserBucket.S3Key", key),
                param("Description", "a disk read out of the object store"),
            ],
        )
        .await;
        let import_task_id = crate::ec2_query::element(&body, "importTaskId")
            .unwrap_or_else(|| panic!("case {case:?}: no import task in {body}"));
        // The create answers the size it read: one record, so the create and every later read
        // of the task cannot disagree about how large the disk is.
        assert_eq!(
            reported_size(&body),
            Some(size as f64),
            "case {case:?}: expected the object's {size} bytes, got {body}"
        );

        let task = completed_task(case, &router, &import_task_id).await;
        assert_eq!(
            (
                task.disk_image_size,
                task.format.as_deref(),
                task.bucket.as_deref(),
                task.key.as_deref(),
            ),
            (
                Some(size as f64),
                Some(format.to_uppercase().as_str()),
                Some(BUCKET),
                Some(key),
            ),
            "case {case:?}: expected the completed task to report the disk it read, got \
             {reported:?}",
            reported = task.clone(),
        );

        // The snapshot the import minted is one the account holds, and its volume is large
        // enough to hold the disk: the next whole GiB at or above the object's size.
        let snapshot_id = task
            .snapshot_id
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: the completed import minted no snapshot"));
        let body = ec2_ok(
            case,
            &router,
            "DescribeSnapshots",
            &[param("SnapshotId.1", &snapshot_id)],
        )
        .await;
        let expected_volume_size = size.div_ceil(BYTES_PER_GIBIBYTE).max(1);
        assert_eq!(
            crate::ec2_query::element(&body, "volumeSize").as_deref(),
            Some(expected_volume_size.to_string().as_str()),
            "case {case:?}: expected a {expected_volume_size} GiB volume for {size} bytes, got \
             {body}"
        );
    }
}
