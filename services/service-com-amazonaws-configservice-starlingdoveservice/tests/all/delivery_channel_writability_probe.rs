// SPDX-License-Identifier: CC0-1.0

//! The WRITABILITY PROBE `PutDeliveryChannel` performs on the bucket a delivery channel
//! names.
//!
//! RULE: **Config establishes that it can deliver through a delivery channel by WRITING one
//! object into the channel's Amazon S3 bucket as the delivery principal, under the key
//! prefix the channel configures — the `ConfigWritabilityCheckFile` of the AWS Config
//! Developer Guide — so a channel Config takes has left that object in the bucket, and a
//! channel whose write the account does not permit is refused with HTTP 400
//! `InsufficientDeliveryPolicyException` with nothing written and nothing persisted.**
//!
//! Config and Amazon S3 are mounted on ONE engine (the harness
//! `config_recorded_resource_compliance` builds), so the object the probe writes is an object
//! Amazon S3's own `ListObjectsV2` reports — the read a client makes of the destination.
//!
//! The rows differ along what the rule generalises over: whether the channel configures a key
//! prefix at all, how that prefix is written (with and without a trailing delimiter), and
//! whether the grant the account states reaches the key the probe goes to.

use serde_json::{json, Value};

use crate::config_recorded_resource_compliance::{Emulator, ACCOUNT_ID};
use crate::delivery_channel_bucket_policy::{
    allow, policy, CONFIG_PRINCIPAL, GET_BUCKET_ACL, INSUFFICIENT_POLICY, LIST_BUCKET, PUT_OBJECT,
};

/// The bucket every case points its delivery channel at.
const PROBE_BUCKET: &str = "config-probe-bucket";

/// The channel every case puts.
const CHANNEL_NAME: &str = "the-channel";

/// The name of the object Config writes to check that it can deliver into a bucket (AWS
/// Config Developer Guide, *Permissions for the Amazon S3 bucket*).
const WRITABILITY_PROBE_FILE: &str = "ConfigWritabilityCheckFile";

/// The ARN of the probe bucket, which a statement's `Resource` names.
fn bucket_arn() -> String {
    format!("arn:aws:s3:::{PROBE_BUCKET}")
}

/// The key the probe goes to for a channel configuring `prefix`:
/// `[<prefix>/]AWSLogs/<account-id>/Config/ConfigWritabilityCheckFile`, the root this
/// account's delivered Config objects share.
fn probe_key(prefix: Option<&str>) -> String {
    let root = format!("AWSLogs/{ACCOUNT_ID}/Config/{WRITABILITY_PROBE_FILE}");
    match prefix {
        Some(prefix) => format!("{}/{root}", prefix.trim_end_matches('/')),
        None => root,
    }
}

/// A bucket policy granting the Config service principal the two bucket-level reads and the
/// object write on `objects`.
fn delivery_policy(objects: String) -> String {
    let bucket = bucket_arn();
    policy(vec![
        allow(
            CONFIG_PRINCIPAL,
            &[GET_BUCKET_ACL, LIST_BUCKET],
            std::slice::from_ref(&bucket),
        ),
        allow(CONFIG_PRINCIPAL, &[PUT_OBJECT], &[objects]),
    ])
}

/// Create the probe bucket carrying `document`, and the customer managed configuration
/// recorder a delivery channel needs.
async fn setup(emulator: &Emulator, document: String) {
    emulator.create_bucket(PROBE_BUCKET, &[]).await;
    emulator
        .s3()
        .put_bucket_policy()
        .bucket(PROBE_BUCKET)
        .policy(document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("writing the bucket policy must succeed, got {error:?}"));
    emulator
        .config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": "the-recorder",
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                    "recordingGroup": { "allSupported": true },
                }
            }),
        )
        .await;
}

/// The `PutDeliveryChannel` request for a channel delivering into the probe bucket under
/// `prefix`.
fn channel_request(prefix: Option<&str>) -> Value {
    let mut channel = json!({ "name": CHANNEL_NAME, "s3BucketName": PROBE_BUCKET });
    if let Some(prefix) = prefix {
        channel["s3KeyPrefix"] = json!(prefix);
    }
    json!({ "DeliveryChannel": channel })
}

/// Every key the probe bucket holds.
async fn held_keys(emulator: &Emulator) -> Vec<String> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(PROBE_BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("listing {PROBE_BUCKET} must succeed, got {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// A channel the account permits the write for leaves the probe object in the bucket, under
/// the prefix the channel configures.
#[tokio::test]
async fn a_taken_channel_has_left_its_writability_probe_in_the_bucket() {
    // The rows differ along the prefix the channel configures and how it is written; each
    // one's grant reaches every object of the bucket, so the prefix alone decides the key.
    let cases: [(&str, Option<&str>); 3] = [
        ("no prefix at all", None),
        ("a prefix", Some("audit")),
        ("a prefix written with a trailing delimiter", Some("audit/")),
    ];

    for (case, prefix) in cases {
        let emulator = Emulator::new();
        setup(&emulator, delivery_policy(format!("{}/*", bucket_arn()))).await;
        emulator
            .config("PutDeliveryChannel", &channel_request(prefix))
            .await;

        let keys = held_keys(&emulator).await;
        assert_eq!(
            keys,
            vec![probe_key(prefix)],
            "case {case:?}: the channel Config took must have left its probe object in \
             {PROBE_BUCKET}, got {keys:?}"
        );
    }
}

/// The grant the account states decides the probe: a grant that reaches the key the probe
/// goes to leaves the object there, and one that does not refuses the channel and writes
/// nothing.
///
/// The rows differ along whether the channel's prefix is inside the path the delivery grant
/// covers — the one thing that moves between them, the request being identical otherwise.
#[tokio::test]
async fn a_channel_whose_probe_the_grant_does_not_reach_is_refused_and_writes_nothing() {
    // The grant covers this account's Config path under ONE prefix and nothing else.
    let granted_prefix = "granted";
    let granted_objects = || {
        format!(
            "{}/{granted_prefix}/AWSLogs/{ACCOUNT_ID}/Config/*",
            bucket_arn()
        )
    };
    let cases: [(&str, Option<&str>, bool); 3] = [
        ("the granted prefix", Some(granted_prefix), true),
        ("a prefix outside the grant", Some("ungranted"), false),
        ("no prefix at all, which the grant does not cover", None, false),
    ];

    for (case, prefix, permitted) in cases {
        let emulator = Emulator::new();
        setup(&emulator, delivery_policy(granted_objects())).await;
        let (status, body) = emulator
            .call(
                "config",
                "StarlingDoveService",
                "1.1",
                "PutDeliveryChannel",
                &channel_request(prefix),
            )
            .await;

        if permitted {
            assert_eq!(
                status, 200,
                "case {case:?}: a channel whose probe the grant reaches is taken, got \
                 {status} with {body}"
            );
            let keys = held_keys(&emulator).await;
            assert_eq!(
                keys,
                vec![probe_key(prefix)],
                "case {case:?}: the probe object must be under the granted prefix, got \
                 {keys:?}"
            );
            continue;
        }

        let expected = format!(
            "Insufficient delivery policy to s3 bucket: {PROBE_BUCKET}, unable to write to \
             bucket, provided s3 key prefix is '{}'.",
            prefix.unwrap_or("null")
        );
        let code = body["__type"]
            .as_str()
            .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
            .unwrap_or("<no __type>");
        assert_eq!(
            (status, code, body["message"].as_str()),
            (400, INSUFFICIENT_POLICY, Some(expected.as_str())),
            "case {case:?}: expected HTTP 400 {INSUFFICIENT_POLICY} and {expected:?}, got \
             {status} with {body}"
        );
        let keys = held_keys(&emulator).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a refused channel writes no object, got {keys:?}"
        );
        let held = emulator
            .config("DescribeDeliveryChannels", &json!({}))
            .await;
        assert_eq!(
            held["DeliveryChannels"],
            json!([]),
            "case {case:?}: a refused put persists no channel, got {held}"
        );
    }
}
