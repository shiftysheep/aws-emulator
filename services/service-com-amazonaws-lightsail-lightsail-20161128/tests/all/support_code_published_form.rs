// SPDX-License-Identifier: CC0-1.0

//! WHICH identifier the `supportCode` of a disk, a disk snapshot and a key pair
//! names, and the two members those same list reads serve beside it —
//! `GetDisks`, `GetDiskSnapshots` and `GetKeyPairs`, the three projections a
//! client inventories those kinds through, driven over the wire through the same
//! front door a client uses (`POST /` with `X-Amz-Target:
//! Lightsail_20161128.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router).
//!
//! What every one of them publishes beside the name and the ARN is a value no
//! request carried, and this suite pins the three a list read serves from the
//! stored record:
//!
//! * `supportCode` (string) — "The support code. Include this code in your email
//!   to support when you have questions about an instance or another resource in
//!   Lightsail. This code enables our support team to look up your Lightsail
//!   information" — is the ADDRESS of the AWS resource that BACKS the record: the
//!   account the service holds that resource in, a `/`, and the identifier the
//!   service that runs it knows it by. That identifier is the AWS resource id
//!   where the backing resource has one — the block storage volume a disk IS, the
//!   volume snapshot a disk snapshot IS — and the value the backing service
//!   addresses the resource BY where it has none: the NAME an account holds an
//!   SSH key pair under. The form itself is the sibling suite
//!   `published_support_code_form.rs`'s rule; which identifier it names is this
//!   one's.
//! * `DiskSnapshot$location` (`ResourceLocation`) — "The AWS Region and
//!   Availability Zone where the disk snapshot was created": a disk snapshot is
//!   held by its REGION and not by one zone of it, however zonal the disk it was
//!   taken of is, so `availabilityZone` is the Region-wide token while
//!   `regionName` is the Region the record was created in, and the source disk
//!   goes on reporting its own zone.
//! * `KeyPair$fingerprint` (`Base64`) — "The RSA fingerprint of the key pair": a
//!   digest of the key's public half, published as colon-separated hexadecimal
//!   octets, so a client holding the public key can match what it computes
//!   against what the service reports.
//!
//! The rows span the zones a disk can be created in, so the snapshot rule is
//! asserted on more than one source zone, and span a key pair the service MINTED
//! and one a caller IMPORTED, the two ways an account comes to hold one.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

// The harness this test target already exposes: a sibling suite drives the
// service through the same front door rather than standing up a second one.
use crate::instance_lifecycle::Emulator;

/// The Region every row is created in.
const REGION: &str = "us-west-2";

/// The Region-wide token a resource held by its Region reports instead of a zone
/// (`crate::state::AVAILABILITY_ZONE_ALL`).
const ZONE_ALL: &str = "all";

/// One row: a disk in one zone, the snapshot taken of it, and the key pair held
/// beside them.
struct Row {
    case: &'static str,
    zone: &'static str,
    disk: &'static str,
    snapshot: &'static str,
    key_pair: &'static str,
    /// Whether the key pair is one a caller IMPORTED rather than one the service
    /// minted.
    imported: bool,
}

/// The rows: two source zones of one Region, and both ways an account holds a key
/// pair.
const ROWS: &[Row] = &[
    Row {
        case: "a disk in the Region's first zone, beside a minted key pair",
        zone: "us-west-2a",
        disk: "listed-members-disk-a",
        snapshot: "listed-members-snapshot-a",
        key_pair: "listed-members-key-pair-minted",
        imported: false,
    },
    Row {
        case: "a disk in another zone, beside an imported key pair",
        zone: "us-west-2b",
        disk: "listed-members-disk-b",
        snapshot: "listed-members-snapshot-b",
        key_pair: "listed-members-key-pair-imported",
        imported: true,
    },
];

/// Create this row's disk, the snapshot of it, and its key pair.
async fn create(emulator: &Emulator, row: &Row) {
    emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateDisk",
            json!({"diskName": row.disk, "availabilityZone": row.zone, "sizeInGb": 8}),
        )
        .await;
    emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateDiskSnapshot",
            json!({"diskSnapshotName": row.snapshot, "diskName": row.disk}),
        )
        .await;
    let minted = emulator
        .ok_at(
            None,
            Some(REGION),
            "CreateKeyPair",
            json!({"keyPairName": format!("{}-source", row.key_pair)}),
        )
        .await;
    if row.imported {
        // A pair the caller BROUGHT: the public half of the pair minted above is
        // what this account then holds under the row's name.
        let public_key = minted["publicKeyBase64"].as_str().unwrap_or_else(|| {
            panic!(
                "case {}: expected the minted public key to import, got {minted:?}",
                row.case
            )
        });
        emulator
            .ok_at(
                None,
                Some(REGION),
                "ImportKeyPair",
                json!({"keyPairName": row.key_pair, "publicKeyBase64": public_key}),
            )
            .await;
    } else {
        emulator
            .ok_at(
                None,
                Some(REGION),
                "CreateKeyPair",
                json!({"keyPairName": row.key_pair}),
            )
            .await;
    }
}

/// The entry named `name` in the `member` list `operation` reports.
async fn listed(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    member: &str,
    name: &str,
) -> Value {
    let body = emulator
        .ok_at(None, Some(REGION), operation, json!({}))
        .await;
    body[member]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case}: expected {operation} to report {member}, got {body:?}")
        })
        .iter()
        .find(|entry| entry["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("case {case}: expected {operation} to report {name:?}"))
        .clone()
}

/// The `supportCode` of `entry`, asserted present.
fn support_code(case: &str, entry: &Value) -> String {
    entry["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {entry:?}"))
        .to_string()
}

/// The resource id `entry`'s ARN carries, which the record's own code must not
/// name.
fn record_id(case: &str, entry: &Value, resource_type: &str) -> String {
    let arn = entry["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {entry:?}"));
    arn.split_once(&format!("{resource_type}/"))
        .map(|(_, id)| id.to_string())
        .unwrap_or_else(|| panic!("case {case}: expected an arn naming a {resource_type}: {arn:?}"))
}

/// Whether `value` is lowercase hexadecimal octets joined by `:` — the form a key
/// pair fingerprint is published in.
fn is_colon_hex_octets(value: &str) -> bool {
    let fields: Vec<&str> = value.split(':').collect();
    fields.len() > 1
        && fields.iter().all(|field| {
            field.len() == 2 && field.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        })
}

/// RULE: the disk, disk snapshot and key pair list reads serve, from the one
/// stored record, the support code of the AWS resource behind it — the volume a
/// disk is, the volume snapshot a snapshot is, the name an account holds a key
/// pair under — the snapshot's Region-wide scope whatever zone its source disk
/// lives in, and a key pair's fingerprint as a digest of its public half; and no
/// two records share a code.
#[tokio::test]
async fn the_disk_snapshot_and_key_pair_listings_publish_the_members_of_their_records() {
    // ONE account holding every row, so the uniqueness assertion is made over
    // records that really coexist.
    let emulator = Emulator::new();
    for row in ROWS {
        create(&emulator, row).await;
    }

    let mut codes: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;

        let disk = listed(&emulator, case, "GetDisks", "disks", row.disk).await;
        let snapshot = listed(
            &emulator,
            case,
            "GetDiskSnapshots",
            "diskSnapshots",
            row.snapshot,
        )
        .await;
        let key_pair = listed(&emulator, case, "GetKeyPairs", "keyPairs", row.key_pair).await;

        // (the listing, the record, the identifier the backing service knows the
        // resource behind it by, the resource type the record's ARN carries)
        let backings = [
            (
                "GetDisks",
                &disk,
                state::backing_volume_id(&record_id(case, &disk, "Disk")),
                "Disk",
            ),
            (
                "GetDiskSnapshots",
                &snapshot,
                state::backing_snapshot_id(&record_id(case, &snapshot, "DiskSnapshot")),
                "DiskSnapshot",
            ),
            (
                // An SSH key pair has no AWS resource id: the account that holds
                // the public half addresses it by the name it is held under.
                "GetKeyPairs",
                &key_pair,
                row.key_pair.to_string(),
                "KeyPair",
            ),
        ];
        for (operation, entry, backing, resource_type) in backings {
            let code = support_code(case, entry);
            assert_eq!(
                code,
                state::support_code(&backing),
                "case {case}: expected {operation} to report the code of {backing:?}, got \
                 {code:?}"
            );
            let (_, named) = code.split_once('/').unwrap_or_else(|| {
                panic!("case {case}: expected '<account>/<identifier>', got {code:?}")
            });
            assert_eq!(
                named, backing,
                "case {case}: expected the code to name {backing:?}, got {code:?}"
            );
            let id = record_id(case, entry, resource_type);
            assert!(
                !code.contains(&id),
                "case {case}: the record's own id {id:?} belongs to its arn and to nothing else, \
                 got {code:?}"
            );
            assert!(
                codes.insert(code.clone()),
                "case {case}: {operation} reported the already-used support code {code:?}"
            );
        }

        assert_eq!(
            snapshot["location"]["availabilityZone"].as_str(),
            Some(ZONE_ALL),
            "case {case}: a disk snapshot is held by its Region and not by the zone its source \
             disk lives in, got {:?}",
            snapshot["location"]
        );
        assert_eq!(
            snapshot["location"]["regionName"].as_str(),
            Some(REGION),
            "case {case}: expected the Region the snapshot was created in, got {:?}",
            snapshot["location"]
        );
        assert_eq!(
            snapshot["fromDiskName"].as_str(),
            Some(row.disk),
            "case {case}: expected the snapshot to go on naming the disk it was taken of, got \
             {snapshot:?}"
        );
        assert_eq!(
            disk["location"]["availabilityZone"].as_str(),
            Some(row.zone),
            "case {case}: the source disk keeps its OWN zone, got {:?}",
            disk["location"]
        );

        let fingerprint = key_pair["fingerprint"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a fingerprint, got {key_pair:?}"));
        assert!(
            is_colon_hex_octets(fingerprint),
            "case {case}: expected the digest of the key's public half, got {fingerprint:?}"
        );
    }
}
