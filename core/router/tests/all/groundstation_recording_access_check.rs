// SPDX-License-Identifier: CC0-1.0

//! The synchronous ACCESS CHECK Ground Station makes into an `s3RecordingConfig`'s destination
//! before it will store that config, across the three services that question spans.
//!
//! RULE: a config that records downlinked data into a bucket is accepted only once Ground
//! Station has WRITTEN there itself. Before storing it the service puts one empty object under
//! the config's own key prefix — the prefix's template keys expanded — as the role the config
//! names, so the account sees that object in a listing of the bucket; and when the permissions
//! in force on that write do not allow it, the config is refused with the modelled
//! `InvalidParameterException` (HTTP 431) and the fixed sentence naming the `s3:PutObject`
//! permission the write needs, with no object written under that prefix and no config in the
//! store.
//!
//! TWO documents are in force on that write and they are weighed together: the identity-based
//! policies of the role the config names, and the destination bucket's OWN policy. An explicit
//! `Deny` from either refuses — including a bucket policy that denies the role while the role's
//! own policy allows it — and a write neither allows falls to the implicit deny.
//!
//! This suite lives here because the rule spans three services over one engine: the role and
//! its permissions are created through IAM's own `CreateRole` and `PutRolePolicy`, the bucket
//! and its policy through S3's own `CreateBucket` and `PutBucketPolicy`, and what Ground
//! Station writes is read back out of S3's own `ListObjectsV2`. The three front doors are the
//! ones `all/groundstation_recording_bucket_role.rs` stands up, rather than a second copy of
//! that wiring; the rows here hold the bucket and the role's trust FIXED and vary only what the
//! two documents say about the write.

use serde_json::{json, Value};
use service_com_amazonaws_groundstation_groundstation::state::{
    GROUNDSTATION_SERVICE_PRINCIPAL, RECORDING_BUCKET_UNWRITABLE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::groundstation_recording_bucket_location_read::{error_code_of, put_bucket_policy};
use crate::groundstation_recording_bucket_role::{
    create_bucket, emulator, groundstation, iam, message_of, trust_allowing, REGION,
};
use crate::query_wire::element;

/// The error shape the refusal carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence a destination the permissions in force will not take is refused with. Written
/// out here as well as imported, so these rows expect AWS's wording rather than whatever the
/// crate happens to carry.
const WRITE_DENIED: &str = "Unable to create new S3 endpoint config - unable to write to the \
     given bucket. Ensure that Ground Station has s3:PutObject permissions for the given bucket \
     and prefix.";

/// The FIXED part of the name Ground Station gives the object its access check writes; only the
/// epoch second that follows it varies.
const ACCESS_CHECK_MARKER: &str =
    "test-contact-id_YYYYMMDDThhmmssZ_test-data-Uuid.pcap.groundstation_access_check_";

/// The one bucket every row below records to.
const BUCKET: &str = "aws-groundstation-access-check";

/// The role every row below records through.
const ROLE_NAME: &str = "gs-recording-access-check";

/// The IAM action the recording write needs.
const WRITE_ACTION: &str = "s3:PutObject";

/// An identity policy granting the recording write on `resource`, and one granting nothing at
/// all when `resource` is `None`.
fn role_policy(resource: Option<&str>) -> String {
    let statements: Vec<Value> = match resource {
        Some(resource) => vec![json!({
            "Effect": "Allow",
            "Action": WRITE_ACTION,
            "Resource": resource,
        })],
        None => Vec::new(),
    };
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// A bucket policy denying `role_arn` the recording write on `resource` — the document the
/// recorded case attaches while the role's own policy allows the write.
fn deny_role_write(role_arn: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": {"AWS": role_arn},
            "Action": WRITE_ACTION,
            "Resource": resource,
        }],
    })
    .to_string()
}

/// `GET /<bucket>?list-type=2` — `ListObjectsV2`, answering every key the bucket holds.
async fn object_keys(router: &MultiServiceRouter, bucket: &str) -> Vec<String> {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://s3.{REGION}.amazonaws.com/{bucket}?list-type=2"
        ))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "ListObjectsV2 {bucket:?}: expected the listing to be answered, got {status}: {body}"
    );
    body.split("<Key>")
        .skip(1)
        .filter_map(|entry| entry.split("</Key>").next())
        .map(str::to_string)
        .collect()
}

/// One emulator holding the bucket, and a role trusted by Ground Station whose own policy
/// grants the recording write on `grant` (nothing at all for `None`). Hands back the router and
/// the role's ARN.
async fn harness(grant: Option<&str>) -> (MultiServiceRouter, String) {
    let router = emulator();
    create_bucket(&router, BUCKET).await;
    let (status, created) = iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", ROLE_NAME),
            (
                "AssumeRolePolicyDocument",
                &trust_allowing(GROUNDSTATION_SERVICE_PRINCIPAL),
            ),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup: the recording role must be persisted, got {status}: {created}"
    );
    let role_arn = element(&created, "Arn");
    let (status, answer) = iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", ROLE_NAME),
            ("PolicyName", "gs-recording-write"),
            ("PolicyDocument", &role_policy(grant)),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case setup: the role's own policy must be attached, got {status}: {answer}"
    );
    (router, role_arn)
}

/// An `s3RecordingConfig` recording to this suite's bucket under `prefix`.
fn recording_under(role_arn: &str, prefix: &str) -> Value {
    json!({"s3RecordingConfig": {
        "bucketArn": format!("arn:aws:s3:::{BUCKET}"),
        "roleArn": role_arn,
        "prefix": prefix,
    }})
}

/// `CreateConfig` for a recording config under `prefix`.
async fn create_recording_config(
    router: &MultiServiceRouter,
    name: &str,
    role_arn: &str,
    prefix: &str,
) -> (u16, Value) {
    groundstation(
        router,
        "POST",
        "/config",
        Some(json!({"name": name, "configData": recording_under(role_arn, prefix)})),
    )
    .await
}

/// What one row expects of the write.
#[derive(Clone, Copy, Debug)]
enum Expected {
    /// The config is stored and the access check's object stands under its prefix.
    Stored,
    /// The config is refused and nothing is written.
    Refused,
}

/// One row: the grant the role's own policy carries, whether the bucket denies the role the
/// write under `quarantine/`, the prefix the config records under, and what that earns.
struct Row {
    case: &'static str,
    grant: Option<String>,
    bucket_denies_quarantine: bool,
    prefix: &'static str,
    expected: Expected,
}

/// Every row, built once: the two documents in force are what varies.
fn rows() -> Vec<Row> {
    let every_object = format!("arn:aws:s3:::{BUCKET}/*");
    let one_prefix = format!("arn:aws:s3:::{BUCKET}/allowed/*");
    vec![
        Row {
            case: "the role allows the write and the bucket says nothing",
            grant: Some(every_object.clone()),
            bucket_denies_quarantine: false,
            prefix: "open/",
            expected: Expected::Stored,
        },
        Row {
            case: "the role allows the write and the bucket denies it under this prefix",
            grant: Some(every_object.clone()),
            bucket_denies_quarantine: true,
            prefix: "quarantine",
            expected: Expected::Refused,
        },
        Row {
            case: "the role allows the write and the bucket denies another prefix",
            grant: Some(every_object.clone()),
            bucket_denies_quarantine: true,
            prefix: "open/",
            expected: Expected::Stored,
        },
        Row {
            case: "the role's own policy grants nothing",
            grant: None,
            bucket_denies_quarantine: false,
            prefix: "open/",
            expected: Expected::Refused,
        },
        Row {
            case: "the role allows the write only under another prefix",
            grant: Some(one_prefix.clone()),
            bucket_denies_quarantine: false,
            prefix: "elsewhere",
            expected: Expected::Refused,
        },
        Row {
            case: "the role allows the write under the prefix the config records to",
            grant: Some(one_prefix),
            bucket_denies_quarantine: false,
            prefix: "allowed/{year}/{month}/{day}",
            expected: Expected::Stored,
        },
        Row {
            case: "the role allows every object and the config records under a templated prefix",
            grant: Some(every_object),
            bucket_denies_quarantine: false,
            prefix: "passes/{config-name}/{year}/{month}/{day}/{satellite_id}",
            expected: Expected::Stored,
        },
    ]
}

/// The crate's exported sentence and the one this suite expects are the same text, so a drift
/// in either fails here rather than travelling unnoticed.
#[test]
fn the_sentence_this_suite_expects_is_the_one_the_service_answers() {
    assert_eq!(
        RECORDING_BUCKET_UNWRITABLE, WRITE_DENIED,
        "case exported-constant: expected the unwritable-bucket sentence, got \
         {RECORDING_BUCKET_UNWRITABLE:?}"
    );
    assert!(
        RECORDING_BUCKET_UNWRITABLE.contains(WRITE_ACTION),
        "case exported-constant: the refusal must name the permission the write needs, got \
         {RECORDING_BUCKET_UNWRITABLE:?}"
    );
}

#[tokio::test]
async fn the_permissions_in_force_decide_whether_a_recording_config_is_stored() {
    for row in rows() {
        let case = row.case;
        // A fresh emulator per row: the documents in force are the row's own, and so is the
        // bucket's content.
        let (router, role_arn) = harness(row.grant.as_deref()).await;
        if row.bucket_denies_quarantine {
            put_bucket_policy(
                &router,
                BUCKET,
                &deny_role_write(&role_arn, &format!("arn:aws:s3:::{BUCKET}/quarantine/*")),
            )
            .await;
        }

        let name = "recording";
        let (status, payload) = create_recording_config(&router, name, &role_arn, row.prefix).await;
        let keys = object_keys(&router, BUCKET).await;
        let (listed_status, listed) = groundstation(&router, "GET", "/config", None).await;
        assert_eq!(
            listed_status, 200,
            "case {case:?}: expected ListConfigs to answer, got {listed_status} with {listed}"
        );
        let stored_names: Vec<&str> = listed["configList"]
            .as_array()
            .map(|configs| {
                configs
                    .iter()
                    .filter_map(|config| config["name"].as_str())
                    .collect()
            })
            .unwrap_or_default();

        match row.expected {
            Expected::Stored => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a permitted write must store the config, got {status} with \
                     {payload}"
                );
                assert_eq!(
                    keys.len(),
                    1,
                    "case {case:?}: expected the access check's one object, got {keys:?}"
                );
                assert!(
                    keys[0].contains(ACCESS_CHECK_MARKER),
                    "case {case:?}: expected the access-check object, got {:?}",
                    keys[0]
                );
                assert_eq!(
                    stored_names,
                    vec![name],
                    "case {case:?}: expected the config to be listed, got {listed}"
                );
            }
            Expected::Refused => {
                assert_eq!(
                    status, 431,
                    "case {case:?}: expected HTTP 431, got {status} with {payload}"
                );
                assert_eq!(
                    error_code_of(&payload),
                    INVALID_PARAMETER,
                    "case {case:?}: expected {INVALID_PARAMETER}, got {payload}"
                );
                assert_eq!(
                    message_of(&payload),
                    WRITE_DENIED,
                    "case {case:?}: expected {WRITE_DENIED:?}, got {payload}"
                );
                // Fixed text: nothing of the request reaches it.
                assert!(
                    !message_of(&payload).contains(BUCKET)
                        && !message_of(&payload).contains(row.prefix),
                    "case {case:?}: the refusal interpolates nothing from the request, got \
                     {payload}"
                );
                assert!(
                    keys.is_empty(),
                    "case {case:?}: a refused create writes no object, got {keys:?}"
                );
                assert!(
                    stored_names.is_empty(),
                    "case {case:?}: a refused create stores no config, got {listed}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_same_request_goes_through_once_the_denying_bucket_policy_is_gone() {
    let (router, role_arn) = harness(Some(&format!("arn:aws:s3:::{BUCKET}/*"))).await;
    let denied_prefix = "quarantine";
    put_bucket_policy(
        &router,
        BUCKET,
        &deny_role_write(&role_arn, &format!("arn:aws:s3:::{BUCKET}/{denied_prefix}/*")),
    )
    .await;

    let (status, payload) =
        create_recording_config(&router, "recording", &role_arn, denied_prefix).await;
    assert_eq!(
        status, 431,
        "case policy-in-force: expected HTTP 431, got {status} with {payload}"
    );
    assert!(
        object_keys(&router, BUCKET).await.is_empty(),
        "case policy-in-force: nothing is written under a denied prefix"
    );

    // `DELETE /<bucket>?policy` — the policy that denied the write is removed, and the very
    // same request is taken.
    let request = http::Request::builder()
        .method("DELETE")
        .uri(format!("https://s3.{REGION}.amazonaws.com/{BUCKET}?policy"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let removed = router.dispatch(request).await.status().as_u16();
    assert!(
        (200..300).contains(&removed),
        "case policy-removed: DeleteBucketPolicy must succeed, got {removed}"
    );

    let (status, payload) =
        create_recording_config(&router, "recording", &role_arn, denied_prefix).await;
    assert_eq!(
        status, 200,
        "case policy-removed: expected the config to be stored, got {status} with {payload}"
    );
    let keys = object_keys(&router, BUCKET).await;
    assert_eq!(
        keys.len(),
        1,
        "case policy-removed: expected the access check's one object, got {keys:?}"
    );
    assert!(
        keys[0].starts_with(&format!("{denied_prefix}/")) && keys[0].contains(ACCESS_CHECK_MARKER),
        "case policy-removed: expected the access-check object under {denied_prefix:?}, got {:?}",
        keys[0]
    );
}
