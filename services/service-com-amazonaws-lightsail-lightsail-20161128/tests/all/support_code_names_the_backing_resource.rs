// SPDX-License-Identifier: CC0-1.0

//! What a resource's `supportCode` names, for the resource kinds the sibling
//! suite `published_identity_members.rs` does not create — and the SAME value on
//! the plural listing as on the singular read.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the handlers and the read
//! projections are exercised rather than bypassed.
//!
//! The rule under test is that suite's first one: a resource's support code —
//! "The support code. Include this code in your email to support when you have
//! questions about an instance or another resource in Lightsail. This code
//! enables our support team to look up your Lightsail information"
//! (`Disk$supportCode`, and the same sentence on every resource that carries
//! one) — is the ADDRESS of the AWS resource that BACKS the Lightsail resource:
//! the account the service holds that resource in, a `/`, and the identifier the
//! service running it knows it by — the machine image an instance snapshot is, the
//! volume snapshot a disk snapshot is, the store the object-storage plane holds a
//! bucket in, and the resource's own NAME where the backing service addresses it
//! by the name the Lightsail record carries (an EC2 key pair). It therefore
//! publishes neither the account the call was signed for nor the Lightsail
//! record's own identifier.
//!
//! What this suite adds to the sibling's table is the kinds it leaves out, and
//! the READ the fixtures of this rule's issue exercise:
//!
//! * an instance snapshot, whose backing resource is an image rather than a
//!   volume snapshot;
//! * a disk snapshot taken of an instance's SYSTEM VOLUME rather than of a block
//!   storage disk — the other source `CreateDiskSnapshot` admits, which must name
//!   a volume snapshot just the same, and be held by its Region rather than by
//!   the zone that instance runs in;
//! * a key pair the account holds because a caller IMPORTED a public key, rather
//!   than one the service minted;
//! * a bucket, whose store the object-storage plane holds under an identifier of
//!   the service's own rather than under the name the caller gave the bucket;
//! * and, for every one of them, the plural listing — `GetInstanceSnapshots`,
//!   `GetDiskSnapshots`, `GetKeyPairs`, `GetBuckets` — reporting the same
//!   identity members as the singular read, because both answer from the one
//!   stored record.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

// The harness this test target already exposes: a sibling suite drives the
// service through the same front door rather than standing up a second one.
use crate::instance_lifecycle::Emulator;

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and which a support code, naming the account the backing resources
/// are held in, carries ahead of that resource's identifier.
const ACCOUNT: &str = "000000000000";

/// The Region every row is created in, and the zone its source resource lives
/// in: a snapshot must report its Region rather than that zone.
const REGION: &str = "us-west-2";
/// See [`REGION`].
const ZONE: &str = "us-west-2a";

/// A blueprint and a bundle from the service's own published catalogs, for the
/// rows that need an instance.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";
/// The bucket plan the published bucket catalog carries.
const BUCKET_BUNDLE: &str = "small_1_0";

/// How the AWS resource that backs one kind of Lightsail resource is identified,
/// which is what that resource's support code names.
#[derive(Debug, Clone, Copy)]
enum Backing {
    /// The machine image an instance snapshot is.
    Image,
    /// The volume snapshot a disk snapshot is.
    Snapshot,
    /// The backing service addresses the resource by the NAME the Lightsail
    /// resource carries — an EC2 key pair.
    Name,
    /// The store the object-storage plane holds a bucket in, under an identifier
    /// of the service's own.
    Store,
}

impl Backing {
    /// The identifier the backing resource of the record `name`/`id` has in the
    /// service that runs it, built by the state helper that owns that reading.
    fn identifier(self, name: &str, id: &str) -> String {
        match self {
            Self::Image => state::backing_image_id(id),
            Self::Snapshot => state::backing_snapshot_id(id),
            Self::Name => name.to_string(),
            Self::Store => state::backing_bucket_store_id(id),
        }
    }
}

/// One resource kind, as the calls that create it, read it and list it.
#[derive(Debug, Clone, Copy)]
enum Kind {
    InstanceSnapshot,
    SystemVolumeSnapshot,
    ImportedKeyPair,
    Bucket,
}

/// One row: a resource of one kind, the name it takes, the resource type its ARN
/// carries, and the AWS resource its support code must name.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    arn_resource_type: &'static str,
    backing: Backing,
    /// Whether a snapshot's Region-wide scope is part of this row's rule: a
    /// snapshot is held by its Region, a key pair and a bucket by a Region too,
    /// so every row here reports the zone-independent scope.
    region_wide: bool,
}

/// The table.
const ROWS: &[Row] = &[
    Row {
        case: "an instance snapshot, backed by a machine image",
        kind: Kind::InstanceSnapshot,
        name: "backing-instance-snapshot",
        arn_resource_type: "InstanceSnapshot",
        backing: Backing::Image,
        region_wide: true,
    },
    Row {
        case: "a snapshot of an instance's system volume, backed by a volume snapshot",
        kind: Kind::SystemVolumeSnapshot,
        name: "backing-system-volume-snapshot",
        arn_resource_type: "DiskSnapshot",
        backing: Backing::Snapshot,
        region_wide: true,
    },
    Row {
        case: "a key pair imported from a public key the caller brought",
        kind: Kind::ImportedKeyPair,
        name: "backing-imported-key-pair",
        arn_resource_type: "KeyPair",
        backing: Backing::Name,
        region_wide: true,
    },
    Row {
        case: "a bucket, whose store the object-storage plane holds for it",
        kind: Kind::Bucket,
        name: "backing-bucket",
        arn_resource_type: "Bucket",
        backing: Backing::Store,
        region_wide: true,
    },
];

impl Row {
    /// The name of the resource this row's resource is taken or copied from.
    fn source_name(&self) -> String {
        format!("{}-source", self.name)
    }

    /// The singular read of this row's resource: the operation, the member that
    /// addresses it, and the member it is reported under.
    fn reader(&self) -> (&'static str, &'static str, &'static str) {
        match self.kind {
            Kind::InstanceSnapshot => (
                "GetInstanceSnapshot",
                "instanceSnapshotName",
                "instanceSnapshot",
            ),
            Kind::SystemVolumeSnapshot => {
                ("GetDiskSnapshot", "diskSnapshotName", "diskSnapshot")
            }
            Kind::ImportedKeyPair => ("GetKeyPair", "keyPairName", "keyPair"),
            // A bucket is reported by the plural read alone, asked for by name.
            Kind::Bucket => ("GetBuckets", "bucketName", "buckets"),
        }
    }

    /// The plural read of this row's resource: the operation and the member its
    /// entries are reported under.
    fn listing(&self) -> (&'static str, &'static str) {
        match self.kind {
            Kind::InstanceSnapshot => ("GetInstanceSnapshots", "instanceSnapshots"),
            Kind::SystemVolumeSnapshot => ("GetDiskSnapshots", "diskSnapshots"),
            Kind::ImportedKeyPair => ("GetKeyPairs", "keyPairs"),
            Kind::Bucket => ("GetBuckets", "buckets"),
        }
    }
}

/// Create the resource `row` describes, with whatever source resource it is
/// taken from.
async fn create(emulator: &Emulator, row: &Row) {
    let case = row.case;
    let region = Some(REGION);
    let source = row.source_name();
    match row.kind {
        Kind::InstanceSnapshot => {
            create_instance(emulator, &source).await;
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateInstanceSnapshot",
                    json!({"instanceSnapshotName": row.name, "instanceName": source}),
                )
                .await;
        }
        Kind::SystemVolumeSnapshot => {
            create_instance(emulator, &source).await;
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDiskSnapshot",
                    json!({"diskSnapshotName": row.name, "instanceName": source}),
                )
                .await;
        }
        Kind::ImportedKeyPair => {
            let created = emulator
                .ok_at(None, region, "CreateKeyPair", json!({"keyPairName": source}))
                .await;
            let public_key = created["publicKeyBase64"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected publicKeyBase64, got {created:?}"))
                .to_string();
            emulator
                .ok_at(
                    None,
                    region,
                    "ImportKeyPair",
                    json!({"keyPairName": row.name, "publicKeyBase64": public_key}),
                )
                .await;
        }
        Kind::Bucket => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateBucket",
                    json!({"bucketName": row.name, "bundleId": BUCKET_BUNDLE}),
                )
                .await;
        }
    }
}

/// Create the instance `name` in [`ZONE`], the source a row's snapshot is taken
/// of.
async fn create_instance(emulator: &Emulator, name: &str) {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateInstances",
            json!({
                "instanceNames": [name],
                "availabilityZone": ZONE,
                "blueprintId": BLUEPRINT,
                "bundleId": BUNDLE,
            }),
        )
        .await;
}

/// The record this row's singular read reports.
async fn read(emulator: &Emulator, row: &Row) -> Value {
    let (operation, addressed_by, member) = row.reader();
    let body = emulator
        .ok_at(None, Some(REGION), operation, json!({addressed_by: row.name}))
        .await;
    match row.kind {
        // The one kind read through a listing asked for by name answers its
        // record as that listing's single entry.
        Kind::Bucket => body[member][0].clone(),
        _ => body[member].clone(),
    }
}

/// The entry this row's resource has in its kind's plural listing.
async fn listed(emulator: &Emulator, row: &Row) -> Value {
    let (operation, member) = row.listing();
    let body = emulator
        .ok_at(None, Some(REGION), operation, json!({}))
        .await;
    body[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["name"].as_str() == Some(row.name))
        .unwrap_or_else(|| {
            panic!(
                "case {}: expected {operation} to report {}, got {body:?}",
                row.case, row.name
            )
        })
}

/// The id the record's own ARN carries — the Lightsail record's internal
/// identifier, which the support code must not publish.
fn record_id(row: &Row, record: &Value) -> String {
    let case = row.case;
    let arn = record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {record:?}"));
    let prefix = format!(
        "arn:aws:lightsail:{REGION}:{ACCOUNT}:{}/",
        row.arn_resource_type
    );
    arn.strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("case {case}: expected an arn under {prefix:?}, got {arn:?}"))
        .to_string()
}

/// RULE: a resource's support code names the AWS resource behind it — by the id
/// that resource has in the service that runs it, or by the resource's own name
/// where that service addresses it by name — in the account that service holds it
/// in, and publishes neither the account the call was signed for nor the
/// Lightsail record's own id. The plural listing reports the same value, and the
/// same location, the singular read does.
#[tokio::test]
async fn every_kind_publishes_a_support_code_naming_the_resource_behind_it() {
    // ONE account holding every row, so the uniqueness assertion below is made
    // over resources that really coexist.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;
        create(&emulator, row).await;
        let record = read(&emulator, row).await;
        let id = record_id(row, &record);
        let support_code = record["supportCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
            .to_string();

        assert_eq!(
            support_code,
            state::support_code(&row.backing.identifier(row.name, &id)),
            "case {case}: expected the support code to name the resource behind this one, got \
             {support_code:?}"
        );
        assert!(
            !support_code.contains(ACCOUNT),
            "case {case}: a support code names the account the service holds the backing \
             resource in, and never the one the call was signed for, got {support_code:?}"
        );
        assert!(
            !support_code.contains(&id),
            "case {case}: the Lightsail record's own id belongs to the arn and to nothing \
             else, got {support_code:?} beside the id {id:?}"
        );
        assert!(
            codes.insert(support_code.clone()),
            "case {case}: support code {support_code:?} was handed out twice"
        );

        if row.region_wide {
            assert_eq!(
                record["location"]["availabilityZone"].as_str(),
                Some("all"),
                "case {case}: this resource is held by its Region and not by one zone of it, \
                 got {:?}",
                record["location"]
            );
            assert_eq!(
                record["location"]["regionName"].as_str(),
                Some(REGION),
                "case {case}: expected the Region the resource was created in, got {:?}",
                record["location"]
            );
        }

        // The plural read answers from the SAME stored record: the members a
        // client identifies the resource by are what the listing reports for it.
        let listing = listed(&emulator, row).await;
        for member in ["name", "arn", "supportCode", "location", "fingerprint"] {
            assert_eq!(
                listing[member], record[member],
                "case {case}: expected the listing to report the {member} the singular read \
                 does, got {:?} against {:?}",
                listing[member], record[member]
            );
        }

        // Reading does not re-mint it: one resource reports one support code.
        let again = read(&emulator, row).await;
        assert_eq!(
            again["supportCode"].as_str(),
            Some(support_code.as_str()),
            "case {case}: expected every read of one resource to report the same support code"
        );
    }
}

/// RULE: the source a snapshot was taken of keeps its OWN zone — the snapshot's
/// Region-wide scope is the snapshot's, not a zone the service forgot.
#[tokio::test]
async fn the_instance_a_snapshot_was_taken_of_keeps_its_own_zone() {
    for row in ROWS
        .iter()
        .filter(|row| matches!(row.kind, Kind::InstanceSnapshot | Kind::SystemVolumeSnapshot))
    {
        let case = row.case;
        let emulator = Emulator::new();
        create(&emulator, row).await;

        let source = emulator
            .ok_at(
                None,
                Some(REGION),
                "GetInstance",
                json!({"instanceName": row.source_name()}),
            )
            .await["instance"]
            .clone();
        assert_eq!(
            source["location"]["availabilityZone"].as_str(),
            Some(ZONE),
            "case {case}: the instance the snapshot was taken of IS zonal, got {:?}",
            source["location"]
        );
        assert_eq!(
            read(&emulator, row).await["location"]["availabilityZone"].as_str(),
            Some("all"),
            "case {case}: the snapshot of it is held by the whole Region"
        );
    }
}
