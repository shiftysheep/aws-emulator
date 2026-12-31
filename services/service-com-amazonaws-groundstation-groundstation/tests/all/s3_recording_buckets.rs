// SPDX-License-Identifier: CC0-1.0

//! An `s3RecordingConfig`'s bucket, resolved against the emulator's OWN S3.
//!
//! The RULE under test: Ground Station resolves the bucket an `s3RecordingConfig` names
//! before it will store the config, and refuses ONLY when that bucket cannot be resolved — a
//! bucket the account actually holds is accepted (HTTP 200, `configType` `s3-recording`)
//! and reads back, while a `bucketArn` naming no bucket is refused with
//! `InvalidParameterException` (HTTP 431). The same holds of an update.
//!
//! So this suite mounts the S3 service beside Ground Station on ONE engine — what the
//! assembled emulator does — and creates its buckets through S3's own front door, so what
//! the refusal is grounded in is S3's answer rather than anything this test seeded.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_groundstation_groundstation::state::{
    expand_access_check_prefix, RECORDING_BUCKET_ABSENT, RECORDING_BUCKET_UNWRITABLE,
};
use service_com_amazonaws_groundstation_groundstation::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::scheduling_loop::{send, Reply, REGION};

/// A SigV4 `Authorization` header in the `s3` scope — the routing signal that picks the
/// S3 service for a request to the bucket front door.
const S3_AUTH: &str = "AWS4-HMAC-SHA256 Credential=AKIDTESTS3/20260101/us-east-1/s3/\
                       aws4_request, SignedHeaders=host, Signature=abcdef";

/// A router holding Ground Station AND S3 over one shared engine, with no bucket and no
/// config in it yet.
///
/// `pub(crate)` here and on the three helpers below: the sibling suite
/// `tests/all/recording_bucket_refusal_message.rs` resolves buckets through the same two
/// front doors, so this plumbing is written once rather than stood up twice.
pub(crate) fn harness_with_object_storage() -> MultiServiceRouter {
    harness_with_object_storage_and_engine().0
}

/// As [`harness_with_object_storage`], handing back the shared engine as well, for a suite
/// that has to read this service's store to observe something no modelled read reports
/// (`tests/all/agent_task_response_url.rs`).
pub(crate) fn harness_with_object_storage_and_engine(
) -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// `PUT /<bucket>` against the emulator's S3 front door — `CreateBucket`, path-style
/// because the emulator serves one endpoint per region. Answers the HTTP status.
///
/// No `LocationConstraint`, so the bucket lands in `us-east-1`, the region the Ground
/// Station requests in this suite are signed for.
pub(crate) async fn create_bucket(router: &MultiServiceRouter, bucket: &str) -> u16 {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{bucket}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("content-type", "application/xml")
        .header("authorization", S3_AUTH)
        .body(bytes::Bytes::new())
        .expect("build the CreateBucket request");
    router.dispatch(request).await.status().as_u16()
}

/// `PUT /<bucket>?policy` against the emulator's S3 front door — `PutBucketPolicy`, with
/// `document` as the body. Answers the HTTP status.
///
/// A bucket policy is how a test puts S3 in the one state that makes it ANSWER about a
/// bucket while withholding it: a statement denying the read of the bucket earns the
/// access denial, which is the condition Ground Station reports as the bucket's location
/// not being obtainable.
pub(crate) async fn put_bucket_policy(
    router: &MultiServiceRouter,
    bucket: &str,
    document: &str,
) -> u16 {
    let request = http::Request::builder()
        .method("PUT")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{bucket}?policy"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", S3_AUTH)
        .body(bytes::Bytes::from(document.to_string()))
        .expect("build the PutBucketPolicy request");
    router.dispatch(request).await.status().as_u16()
}

/// The role every `s3RecordingConfig` in this suite names — the one Ground Station takes on
/// to reach the bucket, and so the principal a bucket policy decides the recording write for.
pub(crate) const RECORDING_ROLE: &str = "arn:aws:iam::000000000000:role/GroundStationS3Role";

/// An `s3RecordingConfig` recording to `bucket_arn`.
pub(crate) fn recording_config(bucket_arn: &str) -> Value {
    recording_config_under(bucket_arn, Some("data/{satellite_id}/{year}/{month}/{day}"))
}

/// An `s3RecordingConfig` recording to `bucket_arn` under `prefix` — and under no prefix at
/// all when it is `None`, which the member being optional admits.
pub(crate) fn recording_config_under(bucket_arn: &str, prefix: Option<&str>) -> Value {
    let mut recording = json!({"bucketArn": bucket_arn, "roleArn": RECORDING_ROLE});
    if let Some(prefix) = prefix {
        recording["prefix"] = json!(prefix);
    }
    json!({ "s3RecordingConfig": recording })
}

/// `POST /config`.
pub(crate) async fn create(router: &MultiServiceRouter, name: &str, config_data: &Value) -> Reply {
    send(
        router,
        "POST",
        "/config",
        Some(json!({"name": name, "configData": config_data})),
    )
    .await
}

/// One raw call against the emulator's S3 front door, path-style, answering the status and
/// the response body as text.
async fn s3_call(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: &str,
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://s3.{REGION}.amazonaws.com{path_and_query}"
        ))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", S3_AUTH)
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the S3 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, text)
}

/// `DELETE /<bucket>?policy` — `DeleteBucketPolicy`. Answers the HTTP status.
async fn delete_bucket_policy(router: &MultiServiceRouter, bucket: &str) -> u16 {
    s3_call(router, "DELETE", &format!("/{bucket}?policy"), "")
        .await
        .0
}

/// The text between `open` and the next `close` after it, or `None` when either is absent.
fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let after = &text[text.find(open)? + open.len()..];
    Some(&after[..after.find(close)?])
}

/// `GET /<bucket>?list-type=2` — `ListObjectsV2`. Answers the key and the byte size of every
/// object the bucket holds.
///
/// The listing is read out of S3's own XML answer: what Ground Station wrote is observed
/// through object storage's own front door, not through anything this test seeded.
async fn list_objects(router: &MultiServiceRouter, bucket: &str) -> Vec<(String, u64)> {
    let (status, body) = s3_call(router, "GET", &format!("/{bucket}?list-type=2"), "").await;
    assert_eq!(
        status, 200,
        "ListObjectsV2 on {bucket}: expected 200, got {status} {body}"
    );
    body.split("<Contents>")
        .skip(1)
        .filter_map(|entry| {
            let key = between(entry, "<Key>", "</Key>")?;
            let size = between(entry, "<Size>", "</Size>")?.parse().ok()?;
            Some((key.to_string(), size))
        })
        .collect()
}

/// `GET /<bucket>/<key>` — `GetObject`. Answers the status and the body's byte length.
async fn get_object(router: &MultiServiceRouter, bucket: &str, key: &str) -> (u16, usize) {
    let (status, body) = s3_call(router, "GET", &format!("/{bucket}/{key}"), "").await;
    (status, body.len())
}

/// The FIXED part of the access-check object's name, written out here rather than imported,
/// so a drift in the crate's own rendering fails this suite instead of passing unnoticed. Only
/// the epoch second that follows it varies.
const ACCESS_CHECK_MARKER: &str =
    "test-contact-id_YYYYMMDDThhmmssZ_test-data-Uuid.pcap.groundstation_access_check_";

/// The refusal text a recording destination the permissions in force will not take earns,
/// spelled out in full because the whole point of the rule is that it is FIXED text.
const UNWRITABLE_BUCKET_MESSAGE: &str = "Unable to create new S3 endpoint config - unable to \
     write to the given bucket. Ensure that Ground Station has s3:PutObject permissions for \
     the given bucket and prefix.";

/// `expanded` as the access-check key's leading part: the path, followed by the separator
/// where it names one at all.
fn under(expanded: &str) -> String {
    if expanded.is_empty() || expanded.ends_with('/') {
        return expanded.to_string();
    }
    format!("{expanded}/")
}

/// A bucket policy denying the recording role's ACCOUNT the write of every object under
/// `resource`.
///
/// The account's own root, rather than the role's ARN: a statement that DENIES an account
/// refuses each of its principals, the role among them
/// (`service_common::iam_authorization::account_principals`), and it is a principal this
/// account resolves without an IAM record — the role a recording config names is routinely
/// provisioned out of band, which is what the sibling router suite
/// `core/router/tests/all/groundstation_recording_access_check.rs` drives with a role IAM
/// really holds.
fn deny_object_write(resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": {"AWS": format!("arn:aws:iam::{}:root", engine::emulator_account_id())},
            "Action": "s3:PutObject",
            "Resource": resource,
        }],
    })
    .to_string()
}

/// Every config name the account holds, from `ListConfigs`.
async fn listed_config_names(router: &MultiServiceRouter) -> Vec<String> {
    let listed = send(router, "GET", "/config", None).await;
    listed
        .field("configList")
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn creating_a_recording_config_writes_the_access_check_object_under_its_prefix() {
    let router = harness_with_object_storage();

    // Rows: the `prefix` the config is created with, differing along what the rule
    // generalises over — the template keys it carries, how many and where they stand, a plain
    // path, a path written with the trailing separator, a path of keys alone, and no prefix at
    // all (the member is optional, so the check object then stands at the bucket root).
    let rows: &[(&str, Option<&str>)] = &[
        (
            "the recorded templated prefix",
            Some("passes/{config-name}/{year}/{month}/{day}/{satellite_id}"),
        ),
        ("a plain path", Some("quarantine")),
        ("a path written with its separator", Some("open/")),
        ("keys alone", Some("{satellite_id}/{year}")),
        ("the calendar keys adjacent", Some("raw/{year}{month}{day}")),
        ("no prefix at all", None),
    ];

    for (index, (case, prefix)) in rows.iter().enumerate() {
        // One bucket per row, so "the bucket holds exactly one object" is a statement about
        // this row's own create.
        let bucket = format!("gs-access-check-{index}");
        assert_eq!(
            create_bucket(&router, &bucket).await,
            200,
            "case {case:?}: the destination bucket must be created"
        );
        let bucket_arn = format!("arn:aws:s3:::{bucket}");

        // The expansion of the calendar keys is read at both ends of the call, so a row whose
        // prefix carries a date is judged against the date the create could have seen even if
        // the UTC day turns over while it runs.
        let before = under(&expand_access_check_prefix(*prefix, SystemTime::now()));
        let reply = create(
            &router,
            &format!("recording {index}"),
            &recording_config_under(&bucket_arn, *prefix),
        )
        .await;
        let after = under(&expand_access_check_prefix(*prefix, SystemTime::now()));
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected CreateConfig 200, got {} {}",
            reply.status, reply.body
        );

        let objects = list_objects(&router, &bucket).await;
        assert_eq!(
            objects.len(),
            1,
            "case {case:?}: expected exactly one access-check object in {bucket}, got {objects:?}"
        );
        let (key, size) = &objects[0];
        assert_eq!(
            *size, 0,
            "case {case:?}: the access-check object carries no content, got size {size} for \
             {key:?}"
        );
        let (path, second) = key.rsplit_once(ACCESS_CHECK_MARKER).unwrap_or_else(|| {
            panic!("case {case:?}: the key {key:?} does not carry the access-check marker")
        });
        assert!(
            path == before || path == after,
            "case {case:?}: expected the object under {before:?}, got {path:?} (key {key:?})"
        );
        assert!(
            second.parse::<u64>().is_ok(),
            "case {case:?}: the key must end in the epoch second of the create, got {second:?} \
             (key {key:?})"
        );

        // And it reads back through object storage's own reader as the empty object it is.
        let (status, length) = get_object(&router, &bucket, key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetObject 200 for {key:?}, got {status}"
        );
        assert_eq!(
            length, 0,
            "case {case:?}: expected an empty object at {key:?}, got {length} bytes"
        );
    }
}

#[tokio::test]
async fn a_destination_the_bucket_policy_denies_the_write_of_is_refused_and_writes_nothing() {
    let bucket = "aws-groundstation-policed";
    let bucket_arn = format!("arn:aws:s3:::{bucket}");

    // Rows: the resource a Deny of the account's `s3:PutObject` is scoped to, the prefix the
    // config is created under, and whether the config is taken. They differ along what the
    // rule generalises over — a deny over one prefix, over the whole bucket, over a deeper
    // path, and over a prefix the config does not write under. A statement whose `Resource`
    // lies outside the bucket is not among them: S3 refuses such a document outright.
    let rows: &[(&str, String, &str, bool)] = &[
        (
            "a deny over the prefix the config writes under",
            format!("arn:aws:s3:::{bucket}/quarantine/*"),
            "quarantine",
            false,
        ),
        (
            "a deny over the whole bucket",
            format!("arn:aws:s3:::{bucket}/*"),
            "anywhere",
            false,
        ),
        (
            "a deny over a deeper path the config writes under",
            format!("arn:aws:s3:::{bucket}/locked/*"),
            "locked/{year}/{month}",
            false,
        ),
        (
            "a deny over another prefix of the same bucket",
            format!("arn:aws:s3:::{bucket}/elsewhere/*"),
            "open",
            true,
        ),
    ];

    for (case, resource, prefix, taken) in rows {
        // A fresh router per row: the policy in force is the row's own, and so is the store.
        let router = harness_with_object_storage();
        assert_eq!(
            create_bucket(&router, bucket).await,
            200,
            "case {case:?}: the destination bucket must be created"
        );
        let attached = put_bucket_policy(&router, bucket, &deny_object_write(resource)).await;
        assert!(
            (200..300).contains(&attached),
            "case {case:?}: PutBucketPolicy must attach the denial, got {attached}"
        );

        let name = format!("recording {case}");
        let reply = create(
            &router,
            &name,
            &recording_config_under(&bucket_arn, Some(prefix)),
        )
        .await;
        let objects = list_objects(&router, bucket).await;
        let listed = listed_config_names(&router).await;
        if *taken {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a deny that is not about this write takes the config, got {} {}",
                reply.status, reply.body
            );
            assert_eq!(
                objects.len(),
                1,
                "case {case:?}: the access check must have written its object, got {objects:?}"
            );
            assert!(
                listed.contains(&name),
                "case {case:?}: the created config must be listed, got {listed:?}"
            );
            continue;
        }
        assert_eq!(
            reply.status, 431,
            "case {case:?}: expected 431, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidParameterException",
            "case {case:?}: expected InvalidParameterException, got {}",
            reply.body
        );
        assert_eq!(
            reply.string("message"),
            UNWRITABLE_BUCKET_MESSAGE,
            "case {case:?}: wrong refusal text, got {}",
            reply.body
        );
        assert_eq!(
            reply.string("message"),
            RECORDING_BUCKET_UNWRITABLE,
            "case {case:?}: the crate's exported sentence must be the one answered, got {}",
            reply.body
        );
        assert!(
            objects.is_empty(),
            "case {case:?}: a refused create writes no object, got {objects:?}"
        );
        assert!(
            !listed.contains(&name),
            "case {case:?}: a refused create stores no config, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn removing_the_bucket_policy_lets_the_same_recording_config_through() {
    let router = harness_with_object_storage();
    let bucket = "aws-groundstation-unpoliced";
    let bucket_arn = format!("arn:aws:s3:::{bucket}");
    assert_eq!(
        create_bucket(&router, bucket).await,
        200,
        "case setup: the destination bucket must be created"
    );
    let denial = deny_object_write(&format!("arn:aws:s3:::{bucket}/quarantine/*"));
    assert!(
        (200..300).contains(&put_bucket_policy(&router, bucket, &denial).await),
        "case setup: PutBucketPolicy must attach the denial"
    );

    let config_data = recording_config_under(&bucket_arn, Some("quarantine"));
    let refused = create(&router, "recording denied", &config_data).await;
    assert_eq!(
        refused.status, 431,
        "case policy-in-force: expected 431, got {} {}",
        refused.status, refused.body
    );
    assert!(
        list_objects(&router, bucket).await.is_empty(),
        "case policy-in-force: nothing is written under a denied prefix"
    );

    // The very same request, once the policy that denied it is gone.
    let removed = delete_bucket_policy(&router, bucket).await;
    assert!(
        (200..300).contains(&removed),
        "case policy-removed: DeleteBucketPolicy must succeed, got {removed}"
    );
    let taken = create(&router, "recording allowed", &config_data).await;
    assert_eq!(
        taken.status, 200,
        "case policy-removed: expected 200, got {} {}",
        taken.status, taken.body
    );
    let objects = list_objects(&router, bucket).await;
    assert_eq!(
        objects.len(),
        1,
        "case policy-removed: the access check must have written its object, got {objects:?}"
    );
    assert!(
        objects[0].0.starts_with("quarantine/"),
        "case policy-removed: the object stands under the config's prefix, got {:?}",
        objects[0].0
    );

    // And the destination of an UPDATE is held to the same check: a move onto the denied
    // prefix is refused and leaves the stored config where it was.
    assert!(
        (200..300).contains(&put_bucket_policy(&router, bucket, &denial).await),
        "case update-onto-a-denied-prefix: the denial must be attached again"
    );
    let path = format!("/config/s3-recording/{}", taken.string("configId"));
    let refused_update = send(
        &router,
        "PUT",
        &path,
        Some(json!({
            "name": "recording allowed",
            "configData": recording_config_under(&bucket_arn, Some("quarantine")),
        })),
    )
    .await;
    assert_eq!(
        refused_update.status, 431,
        "case update-onto-a-denied-prefix: expected 431, got {} {}",
        refused_update.status, refused_update.body
    );
    assert_eq!(
        refused_update.string("message"),
        UNWRITABLE_BUCKET_MESSAGE,
        "case update-onto-a-denied-prefix: wrong refusal text, got {}",
        refused_update.body
    );
    assert_eq!(
        list_objects(&router, bucket).await.len(),
        1,
        "case update-onto-a-denied-prefix: a refused update writes no further object"
    );
}

#[tokio::test]
async fn a_recording_config_is_created_for_a_bucket_the_account_holds() {
    let router = harness_with_object_storage();

    // Bucket names differing along what the rule generalises over: length (one at the
    // published three-character minimum), and the characters S3 allows in a name (hyphens,
    // digits, dots). Each is created through S3, so Ground Station's acceptance is grounded
    // in S3 holding it.
    for bucket in ["gs1", "aws-groundstation-downlink", "my.recording-bucket-01"] {
        let created = create_bucket(&router, bucket).await;
        assert_eq!(
            created, 200,
            "bucket {bucket}: expected CreateBucket 200, got {created}"
        );
    }

    // Rows: the bucket ARN as written, and the bucket it names. The last row carries a
    // key after the bucket, which still names its bucket, so the ARN's form is varied too.
    let rows = [
        ("short name", "arn:aws:s3:::gs1"),
        ("hyphenated name", "arn:aws:s3:::aws-groundstation-downlink"),
        ("dotted name", "arn:aws:s3:::my.recording-bucket-01"),
        ("a key under an existing bucket", "arn:aws:s3:::gs1/downlink/key"),
    ];
    for (case, bucket_arn) in rows {
        let config_data = recording_config(bucket_arn);
        let reply = create(&router, &format!("recording {case}"), &config_data).await;
        assert_eq!(
            reply.status, 200,
            "case {case}: expected CreateConfig 200, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.field("configType"),
            &json!("s3-recording"),
            "case {case}: expected configType s3-recording, got {}",
            reply.field("configType")
        );

        let config_id = reply.string("configId");
        let read_back = send(
            &router,
            "GET",
            &format!("/config/s3-recording/{config_id}"),
            None,
        )
        .await;
        assert_eq!(
            read_back.status, 200,
            "case {case}: expected GetConfig 200, got {} {}",
            read_back.status, read_back.body
        );
        assert_eq!(
            read_back.field("configData"),
            &config_data,
            "case {case}: GetConfig must return the configData that was created, got {}",
            read_back.field("configData")
        );
    }
}

#[tokio::test]
async fn a_recording_config_is_refused_only_for_a_bucket_that_does_not_exist() {
    let router = harness_with_object_storage();
    assert_eq!(
        create_bucket(&router, "aws-groundstation-downlink").await,
        200,
        "the one bucket this account holds must be created"
    );

    // Rows: buckets S3 does not hold. They differ along the rule — a name nothing
    // resembles, a NEAR MISS of the held bucket's name (so acceptance cannot be a prefix
    // match), a name that differs only in case, and a key under a bucket that does not
    // exist.
    for (case, bucket_arn) in [
        ("a name nothing holds", "arn:aws:s3:::absent-bucket"),
        (
            "a near miss of the held bucket",
            "arn:aws:s3:::aws-groundstation-downlinks",
        ),
        (
            "the held bucket's name in another case",
            "arn:aws:s3:::AWS-Groundstation-Downlink",
        ),
        (
            "a key under a bucket nothing holds",
            "arn:aws:s3:::absent-bucket/downlink/key",
        ),
    ] {
        let reply = create(&router, "recording refused", &recording_config(bucket_arn)).await;
        assert_eq!(
            reply.status, 431,
            "case {case}: expected 431, got {} {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidParameterException",
            "case {case}: expected InvalidParameterException, got {}",
            reply.body
        );
        assert_eq!(
            reply.string("message"),
            RECORDING_BUCKET_ABSENT,
            "case {case}: wrong refusal text, got {}",
            reply.body
        );
    }

    // The listing is the store: only the config whose bucket exists was kept.
    let held = create(
        &router,
        "recording held",
        &recording_config("arn:aws:s3:::aws-groundstation-downlink"),
    )
    .await;
    assert_eq!(
        held.status, 200,
        "the config whose bucket exists is created, got {} {}",
        held.status, held.body
    );

    // An UPDATE is held to the same rule, and a refused one changes nothing.
    let config_id = held.string("configId");
    let path = format!("/config/s3-recording/{config_id}");
    let refused = send(
        &router,
        "PUT",
        &path,
        Some(json!({
            "name": "recording held",
            "configData": recording_config("arn:aws:s3:::absent-bucket"),
        })),
    )
    .await;
    assert_eq!(
        refused.status, 431,
        "case update-to-an-absent-bucket: expected 431, got {} {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.string("message"),
        RECORDING_BUCKET_ABSENT,
        "case update-to-an-absent-bucket: wrong refusal text, got {}",
        refused.body
    );
    let unchanged = send(&router, "GET", &path, None).await;
    assert_eq!(
        unchanged.field("configData"),
        &recording_config("arn:aws:s3:::aws-groundstation-downlink"),
        "case update-to-an-absent-bucket: a refused update must change nothing, got {}",
        unchanged.field("configData")
    );

    // And an update to another bucket the account DOES hold goes through.
    assert_eq!(
        create_bucket(&router, "second-downlink-bucket").await,
        200,
        "the second bucket must be created"
    );
    let moved_data = recording_config("arn:aws:s3:::second-downlink-bucket");
    let moved = send(
        &router,
        "PUT",
        &path,
        Some(json!({"name": "recording moved", "configData": moved_data})),
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "case update-to-an-existing-bucket: expected 200, got {} {}",
        moved.status, moved.body
    );
    let read_back = send(&router, "GET", &path, None).await;
    assert_eq!(
        read_back.field("configData"),
        &recording_config("arn:aws:s3:::second-downlink-bucket"),
        "case update-to-an-existing-bucket: the stored config records to the new bucket, \
         got {}",
        read_back.field("configData")
    );

    // And an update addressed to a config that is not there is answered as a missing
    // resource, whatever its body says about a bucket: the config the URI addresses is
    // resolved before the body is judged.
    let dead = send(
        &router,
        "PUT",
        "/config/s3-recording/00000000-0000-0000-0000-000000000000",
        Some(json!({
            "name": "nothing to rename",
            "configData": recording_config("arn:aws:s3:::absent-bucket"),
        })),
    )
    .await;
    assert_eq!(
        dead.status, 434,
        "case update-a-dead-config-to-an-absent-bucket: expected 434, got {} {}",
        dead.status, dead.body
    );
    assert_eq!(
        dead.error_code(),
        "ResourceNotFoundException",
        "case update-a-dead-config-to-an-absent-bucket: wrong error shape, got {}",
        dead.body
    );
}
