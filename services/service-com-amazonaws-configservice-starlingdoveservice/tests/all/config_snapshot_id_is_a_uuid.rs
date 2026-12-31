// SPDX-License-Identifier: CC0-1.0

//! The FORM of the `configSnapshotId` a scheduled configuration-snapshot delivery is
//! answered with.
//!
//! RULE: **`DeliverConfigSnapshot` answers with the id of the snapshot being created as a
//! lowercase uuid in the canonical hyphenated `8-4-4-4-12` form, drawn per delivery, and the
//! object the delivery writes carries that same id in its key** — so a client that parses the
//! id, or locates the delivered object by it, reads the form AWS publishes.
//!
//! Config and Amazon S3 are mounted on ONE engine (the harness
//! `config_recorded_resource_compliance` builds), so the key the assertion looks the id up in
//! is a key Amazon S3's own `ListObjectsV2` reports.
//!
//! The rows differ along which delivery of several the id belongs to, which is what the
//! "drawn per delivery" half of the rule generalises over: every id has to take the form and
//! no two of them may be the same.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::config_recorded_resource_compliance::{Emulator, ACCOUNT_ID};

/// The recorder and the delivery channel this suite sets up.
const RECORDER_NAME: &str = "the-recorder";
/// See [`RECORDER_NAME`].
const CHANNEL_NAME: &str = "the-channel";

/// The bucket the snapshots are delivered into.
const DELIVERY_BUCKET: &str = "config-snapshot-bucket";

/// The object `PutDeliveryChannel` leaves in the bucket it takes: Config's writability probe,
/// written when the CHANNEL is established rather than by any delivery, so the assertions
/// below about what a DELIVERY wrote leave it out.
const WRITABILITY_PROBE_FILE: &str = "ConfigWritabilityCheckFile";

/// The widths of the five hyphen-separated groups a uuid's canonical form is written in
/// (RFC 9562's `8-4-4-4-12`).
const UUID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// How many snapshots this suite delivers: several, because the id is drawn per delivery.
const DELIVERIES: usize = 3;

/// How long a poll waits for the delivery the clock owes, which falls due a fraction of a
/// second after the call that scheduled it. Many deliveries' worth of slack: the deadline is
/// here only so a condition that never holds reports what the read DID answer instead of
/// hanging, and nothing below asserts on how long anything took.
const DELIVERY_BUDGET: Duration = Duration::from_secs(30);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// Whether `id` is a uuid written the one way AWS publishes one: five hyphen-separated groups
/// of LOWERCASE hexadecimal digits, of the widths [`UUID_GROUPS`].
fn is_canonical_lowercase_uuid(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == UUID_GROUPS.len()
        && groups
            .iter()
            .zip(UUID_GROUPS)
            .all(|(group, width)| {
                group.len() == width
                    && group
                        .chars()
                        .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit))
            })
}

/// Every key the delivery bucket holds that a DELIVERY wrote.
async fn delivered_keys(emulator: &Emulator) -> Vec<String> {
    let listed = emulator
        .s3()
        .list_objects_v2()
        .bucket(DELIVERY_BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("listing {DELIVERY_BUCKET} must succeed, got {error:?}"));
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .filter(|key| !key.ends_with(WRITABILITY_PROBE_FILE))
        .collect()
}

/// Poll the delivery bucket until it holds a key carrying `snapshot_id`, and answer every key
/// a delivery wrote either way.
async fn await_delivered_key(emulator: &Emulator, snapshot_id: &str) -> Vec<String> {
    let deadline = Instant::now() + DELIVERY_BUDGET;
    loop {
        let keys = delivered_keys(emulator).await;
        if keys.iter().any(|key| key.contains(snapshot_id)) || Instant::now() >= deadline {
            return keys;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn every_scheduled_snapshot_is_identified_by_a_lowercase_uuid_its_object_carries() {
    let emulator = Emulator::new();
    emulator.create_delivery_bucket(DELIVERY_BUCKET).await;
    emulator
        .config(
            "PutConfigurationRecorder",
            &json!({
                "ConfigurationRecorder": {
                    "name": RECORDER_NAME,
                    "roleARN": format!("arn:aws:iam::{ACCOUNT_ID}:role/config-role"),
                    "recordingGroup": { "allSupported": true },
                }
            }),
        )
        .await;
    emulator
        .config(
            "PutDeliveryChannel",
            &json!({
                "DeliveryChannel": { "name": CHANNEL_NAME, "s3BucketName": DELIVERY_BUCKET }
            }),
        )
        .await;
    emulator
        .config(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": RECORDER_NAME }),
        )
        .await;

    let mut ids: BTreeSet<String> = BTreeSet::new();
    for delivery in 1..=DELIVERIES {
        let case = format!("delivery {delivery} of {DELIVERIES}");
        let answered = emulator
            .config(
                "DeliverConfigSnapshot",
                &json!({ "deliveryChannelName": CHANNEL_NAME }),
            )
            .await;
        let id = answered["configSnapshotId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a configSnapshotId, got {answered}"))
            .to_string();
        assert!(
            is_canonical_lowercase_uuid(&id),
            "case {case:?}: the configSnapshotId must be a lowercase uuid in the groups \
             {UUID_GROUPS:?}, got {id:?}"
        );
        assert!(
            ids.insert(id.clone()),
            "case {case:?}: every delivery draws its own id, got {id:?} again among {ids:?}"
        );

        // The object the delivery writes carries that same id in its key, which is how a
        // client locates the snapshot it was handed the id of.
        let keys = await_delivered_key(&emulator, &id).await;
        assert!(
            keys.iter().any(|key| key.contains(&id)),
            "case {case:?}: the delivered object's key must carry {id:?}, got {keys:?}"
        );
    }
}
