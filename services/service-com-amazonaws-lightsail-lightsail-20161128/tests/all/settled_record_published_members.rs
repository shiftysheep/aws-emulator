// SPDX-License-Identifier: CC0-1.0

//! The identity and location members `GetDisks`, `GetDiskSnapshots` and
//! `GetKeyPairs` publish for records the CLOCK has since settled — driven over
//! the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body, so
//! the handlers and the list projections are exercised rather than bypassed. The
//! `Authorization` header carries only a credential SCOPE, which is what names
//! the Region a request is made in.
//!
//! The rule under test: a list read serves these members from the ONE stored
//! record, so each keeps the value the resource's own scope and provenance fix
//! for as long as the account holds it — the clock-owed transition that takes a
//! capture from `pending` to its settled state moves the record's STATE and
//! nothing else:
//!
//! * a snapshot is held by its Region as a whole and not by one zone of it, so
//!   `DiskSnapshot$location.availabilityZone` is the non-zonal token
//!   ([`state::AVAILABILITY_ZONE_ALL`]) with `regionName` the Region the request
//!   was made in, whatever zone the disk it was taken of lives in — while that
//!   disk keeps reporting its own zone;
//! * `supportCode` — "The support code. Include this code in your email to
//!   support when you have questions about an instance or another resource in
//!   Lightsail" (`Disk$supportCode`, and the same sentence on every resource
//!   that carries one) — names the AWS resource that BACKS the record: the
//!   account the service holds that resource in, a `/`, and that resource's own
//!   identifier, so it carries neither the caller's account id nor the Lightsail
//!   record's own identifier;
//! * `KeyPair$fingerprint` — "The RSA fingerprint of the key pair" — is the
//!   digest of the public half the create reported, so a client that holds that
//!   key recomputes the value the listing publishes.
//!
//! Each rule is stated in general, and over more inputs, by the suite that owns
//! it — `published_identity_members.rs` for the three members on every resource
//! kind that carries them, `disk_snapshot_listing_region_scope.rs` for the
//! Region a snapshot is listed in (including a snapshot taken of an instance's
//! system volume and one made by a copy), `key_pair_create.rs` for the key
//! material a create reports. What this suite adds is the LIFECYCLE dimension
//! the recorded traces exercise: the lists are read once while the snapshot is
//! still being taken and again after the clock has settled it, and the published
//! members have to agree.
//!
//! The rows span what the rule generalises over: four Regions on three
//! continents, a different Availability Zone of each (drawn from the service's
//! own Region catalog rather than hand-written), disk sizes from the smallest
//! upward, and both forms the modelled `ResourceName` pattern admits for the
//! names.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

// The harness and the published-form helpers this test target already exposes: a
// sibling suite drives the service through the same front door, and the
// fingerprint rule is checked with the one helper that states it.
use crate::instance_lifecycle::{is_uuid_shaped, Emulator};
use crate::key_pair_create::{
    is_sha1_colon_hex, published_fingerprint, public_key_der, SHA1_DIGEST_BYTES,
};
use crate::snapshot_copy::{wait_for_snapshot_state, Kind};

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and that a support code, which names an account of the service's
/// own, must NOT carry.
const ACCOUNT: &str = "000000000000";

/// The members a list read publishes that no caller supplied and that the
/// clock-owed transition must leave alone: the record's name, its ARN, the
/// support code of the resource behind it, the instant it was created at and
/// where it is held.
const CARRIED_OVER: &[&str] = &["name", "arn", "supportCode", "createdAt", "location"];

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

/// One Region's worth of the three records, and the zone its disk lives in.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    region: &'static str,
    /// Which of the Region's published Availability Zones the disk is created
    /// in, so the rows are not pinned to the first zone of a Region.
    zone_index: usize,
    /// "The size of the disk in GB" (`CreateDiskRequest$sizeInGb`), from the
    /// smallest a disk may be upward.
    size_in_gb: i64,
}

/// The table.
///
/// Every Region named here is an entry of the service's own Region catalog
/// (`state::REGION_SPECS`, what `GetRegions` reports), and the zone is drawn
/// from that catalog below.
const ROWS: &[Row] = &[
    Row {
        case: "the smallest disk, in the first zone of a US Region",
        region: "us-east-1",
        zone_index: 0,
        size_in_gb: 8,
    },
    Row {
        case: "a larger disk, in a later zone of another US Region",
        region: "us-west-2",
        zone_index: 2,
        size_in_gb: 48,
    },
    Row {
        case: "a disk in the second zone of a European Region",
        region: "eu-west-1",
        zone_index: 1,
        size_in_gb: 16,
    },
    Row {
        case: "a disk in a Region whose zone letters are not contiguous",
        region: "ap-northeast-1",
        zone_index: 2,
        size_in_gb: 1024,
    },
];

/// The `zone_index`th Availability Zone the service's own Region catalog
/// publishes for `region` — so this suite hand-writes no zone name.
fn zone_of(case: &str, region: &str, zone_index: usize) -> String {
    let spec = state::REGION_SPECS
        .iter()
        .find(|spec| spec.name == region)
        .unwrap_or_else(|| panic!("case {case}: expected the Region catalog to serve {region}"));
    let zones = spec.zone_names();
    assert!(
        zone_index < zones.len(),
        "case {case}: expected {region} to publish more than {zone_index} zones, got {zones:?}"
    );
    zones[zone_index].clone()
}

/// The names the `index`th row's three records take.
///
/// Hyphenated and underscored by turns: the modelled `ResourceName` pattern
/// (`^\w[\w\-]*\w$`) admits both, and the published members are about the record
/// rather than about how it was named.
fn names(index: usize) -> (String, String, String) {
    if index.is_multiple_of(2) {
        (
            format!("settled-disk-{index}"),
            format!("settled-disk-{index}-snapshot"),
            format!("settled-key-pair-{index}"),
        )
    } else {
        (
            format!("settled_disk_{index}"),
            format!("settled_disk_{index}_snapshot"),
            format!("settled_key_pair_{index}"),
        )
    }
}

// ---------------------------------------------------------------------------
// Reading what the lists publish
// ---------------------------------------------------------------------------

/// The entry `operation` lists for `name` in `region`, under the output member
/// `member`.
async fn listed(
    emulator: &Emulator,
    case: &str,
    region: &str,
    operation: &str,
    member: &str,
    name: &str,
) -> Value {
    let body = emulator.ok_at(None, Some(region), operation, json!({})).await;
    body[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a {member} array, got {body:?}"))
        .iter()
        .find(|entry| entry["name"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!("case {case}: expected {operation} to list {name}, got {body:?}")
        })
        .clone()
}

/// The three records of one row, as the three LIST reads publish them.
struct Published {
    disk: Value,
    snapshot: Value,
    key_pair: Value,
}

impl Published {
    /// Read all three in the Region the row is held in.
    async fn read(emulator: &Emulator, case: &str, row: &Row, named: &(String, String, String)) -> Self {
        Self {
            disk: listed(emulator, case, row.region, "GetDisks", "disks", &named.0).await,
            snapshot: listed(
                emulator,
                case,
                row.region,
                "GetDiskSnapshots",
                "diskSnapshots",
                &named.1,
            )
            .await,
            key_pair: listed(
                emulator,
                case,
                row.region,
                "GetKeyPairs",
                "keyPairs",
                &named.2,
            )
            .await,
        }
    }
}

/// The id the service minted for the record `entry` — the one its ARN publishes
/// and its support code must not.
fn record_id(case: &str, entry: &Value, arn_resource_type: &str, region: &str) -> String {
    let arn = entry["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {entry:?}"));
    let prefix = format!("arn:aws:lightsail:{region}:{ACCOUNT}:{arn_resource_type}/");
    let id = arn
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("case {case}: expected an arn under {prefix:?}, got {arn:?}"));
    assert!(
        is_uuid_shaped(id),
        "case {case}: expected a uuid-shaped resource id in the arn, got {id:?}"
    );
    id.to_string()
}

/// Assert the `supportCode` of `entry` NAMES the AWS resource that backs it —
/// `backing`, in the account the service holds that resource in — and so
/// publishes neither the account the call was signed for nor this record's own id.
fn assert_support_code(case: &str, entry: &Value, backing: &str, id: &str) -> String {
    let support_code = entry["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {entry:?}"))
        .to_string();
    assert_eq!(
        support_code,
        state::support_code(backing),
        "case {case}: expected the support code of this record's backing resource, got \
         {support_code:?}"
    );
    assert!(
        !support_code.contains(ACCOUNT),
        "case {case}: a support code names the account the service holds the backing resource \
         in, and never the one the call was signed for, got {support_code:?}"
    );
    assert!(
        !support_code.is_empty() && !support_code.contains(id),
        "case {case}: this record's id {id:?} belongs to its arn and to nothing else, got \
         {support_code:?}"
    );
    support_code
}

// ---------------------------------------------------------------------------
// The case
// ---------------------------------------------------------------------------

/// RULE: the three list reads serve the identity and location members from the
/// one stored record — a snapshot located in its Region as a whole rather than in
/// the zone of the disk it was taken of, a support code naming the resource that
/// backs the record, and the fingerprint of the key a create reported — and the
/// clock-owed transition that settles a capture moves the record's state alone.
#[tokio::test]
async fn the_list_reads_publish_the_same_members_before_and_after_the_clock_settles_a_snapshot() {
    // ONE account holding every row, so the uniqueness half of the support-code
    // rule is checked across Regions rather than within one.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let zone = zone_of(case, row.region, row.zone_index);
        let named = names(index);
        let (disk_name, snapshot_name, key_pair_name) = named.clone();

        emulator
            .ok_at(
                None,
                Some(row.region),
                "CreateDisk",
                json!({
                    "diskName": disk_name,
                    "availabilityZone": zone,
                    "sizeInGb": row.size_in_gb,
                }),
            )
            .await;
        emulator
            .ok_at(
                None,
                Some(row.region),
                "CreateDiskSnapshot",
                json!({"diskSnapshotName": snapshot_name, "diskName": disk_name}),
            )
            .await;
        let created = emulator
            .ok_at(
                None,
                Some(row.region),
                "CreateKeyPair",
                json!({"keyPairName": key_pair_name}),
            )
            .await;
        // The public half as the create reported it, re-read with the crate that
        // implements the published encoding, so the fingerprint below is checked
        // against the KEY rather than against whatever the handler computed.
        let reported_public_key = crate::key_pair_public_key_encoding::assert_reported_ssh_public_key(
            case,
            created["publicKeyBase64"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: expected publicKeyBase64, got {created:?}")),
        );

        // The lists as they read while the service is still taking the capture…
        let before = Published::read(&emulator, case, row, &named).await;
        // …the transition the clock owes, which nobody but the clock performs…
        wait_for_snapshot_state(
            &emulator,
            Kind::DiskSnapshot,
            &snapshot_name,
            Kind::DiskSnapshot.settled(),
        )
        .await;
        // …and the same three lists afterwards.
        let after = Published::read(&emulator, case, row, &named).await;
        assert_eq!(
            after.snapshot["state"].as_str(),
            Some(Kind::DiskSnapshot.settled()),
            "case {case}: expected the listing to report the settled capture, got {:?}",
            after.snapshot
        );

        // A snapshot is held by its Region and not by one zone of it, whatever
        // zone the disk it was taken of lives in — and that disk keeps its own.
        assert_eq!(
            (
                after.snapshot["location"]["availabilityZone"].as_str(),
                after.snapshot["location"]["regionName"].as_str(),
            ),
            (Some(state::AVAILABILITY_ZONE_ALL), Some(row.region)),
            "case {case}: a snapshot is held by its Region and not by one zone of it, got {:?}",
            after.snapshot["location"]
        );
        assert_eq!(
            (
                after.disk["location"]["availabilityZone"].as_str(),
                after.disk["location"]["regionName"].as_str(),
            ),
            (Some(zone.as_str()), Some(row.region)),
            "case {case}: expected the disk to keep the zone it was created in, got {:?}",
            after.disk["location"]
        );
        assert_ne!(
            after.snapshot["location"]["availabilityZone"],
            after.disk["location"]["availabilityZone"],
            "case {case}: expected the snapshot's scope rather than its source disk's zone, got \
             {:?}",
            after.snapshot["location"]
        );
        assert_eq!(
            after.key_pair["location"]["regionName"].as_str(),
            Some(row.region),
            "case {case}: expected the key pair to be held in the Region it was created in, got \
             {:?}",
            after.key_pair["location"]
        );

        // The support code of each record names the AWS resource behind it: the
        // volume a disk is, the snapshot a disk snapshot is, and — where the
        // backing service addresses the resource by name — the key pair's own
        // name.
        let disk_id = record_id(case, &after.disk, "Disk", row.region);
        let snapshot_id = record_id(case, &after.snapshot, "DiskSnapshot", row.region);
        let key_pair_id = record_id(case, &after.key_pair, "KeyPair", row.region);
        for (entry, backing, id) in [
            (
                &after.disk,
                state::backing_volume_id(&disk_id),
                disk_id.as_str(),
            ),
            (
                &after.snapshot,
                state::backing_snapshot_id(&snapshot_id),
                snapshot_id.as_str(),
            ),
            (&after.key_pair, key_pair_name.clone(), key_pair_id.as_str()),
        ] {
            let support_code = assert_support_code(case, entry, &backing, id);
            assert!(
                codes.insert(support_code.clone()),
                "case {case}: expected a support code no other record holds, got the \
                 already-used {support_code:?}"
            );
        }

        // The fingerprint the listing publishes is the digest of the key the
        // create reported, so a client holding that key recomputes it.
        let fingerprint = after.key_pair["fingerprint"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a fingerprint, got {:?}", after.key_pair));
        assert!(
            is_sha1_colon_hex(fingerprint),
            "case {case}: expected {SHA1_DIGEST_BYTES} colon-separated hex octets, got \
             {fingerprint:?}"
        );
        assert_eq!(
            fingerprint,
            published_fingerprint(&public_key_der(case, reported_public_key.key_data())),
            "case {case}: expected the digest of the public half the create reported"
        );
        assert_eq!(
            created["keyPair"]["fingerprint"].as_str(),
            Some(fingerprint),
            "case {case}: expected the create and the listing to report one fingerprint, got {:?}",
            created["keyPair"]
        );

        // And nothing the clock did changed what the three lists publish about
        // the records: only the capture's state moved.
        for (kind, before_entry, after_entry) in [
            ("the disk", &before.disk, &after.disk),
            ("the disk snapshot", &before.snapshot, &after.snapshot),
            ("the key pair", &before.key_pair, &after.key_pair),
        ] {
            for member in CARRIED_OVER {
                assert_eq!(
                    before_entry[member], after_entry[member],
                    "case {case}: expected {kind} to publish one {member} across the settling, \
                     got {:?} then {:?}",
                    before_entry[member], after_entry[member]
                );
            }
        }
    }
}
