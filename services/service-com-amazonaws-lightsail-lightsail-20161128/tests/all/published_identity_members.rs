// SPDX-License-Identifier: CC0-1.0

//! The member values a Lightsail READ publishes for a resource it did not take
//! from the request: the support code every resource carries, the RSA
//! fingerprint of a key pair, and the location a snapshot is held at — driven
//! over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body, so
//! the handlers and the read projections are exercised rather than bypassed, and
//! each rule is checked on the LIST read as well as on the singular one, because
//! both answer from the one stored record.
//!
//! The rules under test:
//!
//! * `supportCode` — "The support code. Include this code in your email to
//!   support when you have questions about an instance or another resource in
//!   Lightsail. This code enables our support team to look up your Lightsail
//!   information" (`Disk$supportCode`, and the same sentence on every resource
//!   that carries one) — is the ADDRESS of the AWS resource that BACKS the
//!   Lightsail resource: the account the service holds that resource in, a `/`,
//!   and the identifier the service running it knows it by (the volume a disk is,
//!   the snapshot a disk snapshot is, the machine an instance runs as, the public
//!   ADDRESS a static IP reserves, and the resource's own NAME where the backing
//!   service addresses it by name). It therefore publishes neither the account the
//!   call was signed for nor the Lightsail record's own identifier, it is the same
//!   on every read of one resource, and no two resources share one.
//! * `KeyPair$fingerprint` — "The RSA fingerprint of the key pair" — is the
//!   SHA-1 digest of the key's DER-encoded public half, in the colon-separated
//!   hexadecimal an AWS key pair fingerprint is published in, and a pair whose
//!   public half was imported publishes the same value as the pair it was
//!   reported from.
//! * a SNAPSHOT is held by its Region and not by one zone of it, so its
//!   `location.availabilityZone` is `all` whatever zone the resource it was taken
//!   of lives in, while that resource keeps its own zone.
//! * a SNAPSHOT is held by its Region and not by one zone of it, so its
//!   `location.availabilityZone` is `all` whatever zone the resource it was taken
//!   of lives in, while that resource keeps its own zone.

use std::collections::BTreeSet;

use serde_json::{json, Value};

// The harness and the published-form helpers this test target already exposes: a
// sibling suite drives the service through the same front door, and the
// fingerprint rule is checked with the one helper that states it.
use crate::instance_lifecycle::{is_uuid_shaped, Emulator};
use crate::key_pair_create::{
    is_sha1_colon_hex, published_fingerprint, public_key_der, SHA1_DIGEST_BYTES,
};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and that a support code, naming the account the SERVICE holds the
/// backing resource in, must NOT carry.
const ACCOUNT: &str = "000000000000";

/// A Region every row below is created in, and two zones of it, so a rule that
/// generalises over the zone a resource lives in is checked on more than one.
const REGION: &str = "us-west-2";
/// See [`REGION`].
const ZONE_A: &str = "us-west-2a";
/// See [`REGION`].
const ZONE_B: &str = "us-west-2b";

// ---------------------------------------------------------------------------
// The support code the backing resource is addressed by
// ---------------------------------------------------------------------------

/// How the AWS resource that BACKS a Lightsail resource is identified, which is
/// what that resource's support code names.
#[derive(Debug, Clone, Copy)]
enum Backing {
    /// A block storage volume, a volume snapshot or a virtual machine: each has
    /// an id of its own, built from the Lightsail record's id by the state
    /// helper that owns that rule.
    Volume,
    Snapshot,
    Instance,
    /// A reserved public address, which the service that hands addresses out
    /// addresses by the ADDRESS itself — the value the record reports as its
    /// `ipAddress`.
    ReservedAddress,
    /// The backing service addresses the resource by the NAME the Lightsail
    /// resource carries — an SSH key pair.
    Name,
    /// A resource the Lightsail service RUNS for the account in an account of
    /// its own — the DNS zone a domain's recordsets live in — which that service
    /// holds under an identifier the Lightsail service gave it.
    DnsZone,
}

impl Backing {
    /// The identifier the backing resource of the Lightsail record `name`/`id`
    /// has in the service that runs it, as that record (`reported`) stands.
    fn identifier(self, name: &str, id: &str, reported: &Value) -> String {
        match self {
            Self::Volume => state::backing_volume_id(id),
            Self::Snapshot => state::backing_snapshot_id(id),
            Self::Instance => state::backing_instance_id(id),
            Self::ReservedAddress => reported["ipAddress"]
                .as_str()
                .unwrap_or_else(|| panic!("expected a reserved address, got {reported:?}"))
                .to_string(),
            Self::Name => name.to_string(),
            Self::DnsZone => state::backing_dns_zone_id(id),
        }
    }
}

/// One kind of resource that carries a support code, as one create plus the two
/// reads that report the record it made.
///
/// The rows are the resource kinds the LIST reads of this service publish a
/// support code for, created the way a client creates them: a block storage disk
/// (in each of two zones, so the rule is not pinned to one), an SSH key pair, a
/// snapshot of a disk, an instance, a static IP and a DNS zone — zonal,
/// regional and global resources alike.
struct Row {
    case: &'static str,
    /// The name the resource takes, and the value its reader is addressed by.
    name: &'static str,
    /// The resource type in its ARN, which the id the support code must not
    /// carry is cut from.
    arn_resource_type: &'static str,
    /// The Region the ARN carries, which is the Region the create was made in
    /// except for the one resource Lightsail holds globally.
    arn_region: &'static str,
    /// The Region every call about this row is made in: a DNS zone is created
    /// and read in the one Region the domain APIs are served from, while its ARN
    /// carries `global`.
    call_region: &'static str,
    /// How the AWS resource behind this one is identified, which its support
    /// code names.
    backing: Backing,
}

/// Create the resource `row` names, answering nothing: every row is read back
/// through the two reads below.
async fn create(emulator: &Emulator, row: &Row) {
    let region = Some(row.call_region);
    match row.case {
        "a block storage disk in one zone" => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDisk",
                    json!({"diskName": row.name, "availabilityZone": ZONE_A, "sizeInGb": 8}),
                )
                .await;
        }
        "a block storage disk in another zone" => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDisk",
                    json!({"diskName": row.name, "availabilityZone": ZONE_B, "sizeInGb": 32}),
                )
                .await;
        }
        "an SSH key pair" => {
            emulator
                .ok_at(None, region, "CreateKeyPair", json!({"keyPairName": row.name}))
                .await;
        }
        "a snapshot of a block storage disk" => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDisk",
                    json!({"diskName": "snapshot-source-disk", "availabilityZone": ZONE_A, "sizeInGb": 8}),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDiskSnapshot",
                    json!({"diskSnapshotName": row.name, "diskName": "snapshot-source-disk"}),
                )
                .await;
        }
        "an instance" => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateInstances",
                    json!({
                        "instanceNames": [row.name],
                        "availabilityZone": ZONE_B,
                        "blueprintId": "amazon_linux_2023",
                        "bundleId": "nano_3_0",
                    }),
                )
                .await;
        }
        "a static IP" => {
            emulator
                .ok_at(
                    None,
                    region,
                    "AllocateStaticIp",
                    json!({"staticIpName": row.name}),
                )
                .await;
        }
        "a DNS zone" => {
            emulator
                .ok_at(
                    None,
                    region,
                    "CreateDomain",
                    json!({"domainName": row.name}),
                )
                .await;
        }
        other => panic!("case {other}: this row has no create"),
    }
}

/// The record `row` names, as the SINGULAR read of its kind reports it.
async fn singular(emulator: &Emulator, row: &Row) -> Value {
    let (operation, member, answer) = match row.case {
        "a block storage disk in one zone" | "a block storage disk in another zone" => {
            ("GetDisk", "diskName", "disk")
        }
        "an SSH key pair" => ("GetKeyPair", "keyPairName", "keyPair"),
        "a snapshot of a block storage disk" => {
            ("GetDiskSnapshot", "diskSnapshotName", "diskSnapshot")
        }
        "an instance" => ("GetInstance", "instanceName", "instance"),
        "a static IP" => ("GetStaticIp", "staticIpName", "staticIp"),
        "a DNS zone" => ("GetDomain", "domainName", "domain"),
        other => panic!("case {other}: this row has no singular read"),
    };
    emulator
        .ok_at(
            None,
            Some(row.call_region),
            operation,
            json!({member: row.name}),
        )
        .await[answer]
        .clone()
}

/// The record `row` names, as the LIST read of its kind reports it — the read
/// family the rule is about.
async fn listed(emulator: &Emulator, row: &Row) -> Value {
    let (operation, answer) = match row.case {
        "a block storage disk in one zone" | "a block storage disk in another zone" => {
            ("GetDisks", "disks")
        }
        "an SSH key pair" => ("GetKeyPairs", "keyPairs"),
        "a snapshot of a block storage disk" => ("GetDiskSnapshots", "diskSnapshots"),
        "an instance" => ("GetInstances", "instances"),
        "a static IP" => ("GetStaticIps", "staticIps"),
        "a DNS zone" => ("GetDomains", "domains"),
        other => panic!("case {other}: this row has no list read"),
    };
    let body = emulator
        .ok_at(None, Some(row.call_region), operation, json!({}))
        .await;
    body[answer]
        .as_array()
        .unwrap_or_else(|| panic!("case {}: expected a {answer} array, got {body:?}", row.case))
        .iter()
        .find(|entry| entry["name"].as_str() == Some(row.name))
        .unwrap_or_else(|| panic!("case {}: expected {} to be listed", row.case, row.name))
        .clone()
}

const ROWS: &[Row] = &[
    Row {
        case: "a block storage disk in one zone",
        name: "support-code-disk-a",
        arn_resource_type: "Disk",
        arn_region: REGION,
        call_region: REGION,
        backing: Backing::Volume,
    },
    Row {
        case: "a block storage disk in another zone",
        name: "support_code_disk_b",
        arn_resource_type: "Disk",
        arn_region: REGION,
        call_region: REGION,
        backing: Backing::Volume,
    },
    Row {
        case: "an SSH key pair",
        name: "support-code-key-pair",
        arn_resource_type: "KeyPair",
        arn_region: REGION,
        call_region: REGION,
        // An SSH key pair is addressed by its name where it is held, so that is
        // what its support code names.
        backing: Backing::Name,
    },
    Row {
        case: "a snapshot of a block storage disk",
        name: "support-code-disk-snapshot",
        arn_resource_type: "DiskSnapshot",
        arn_region: REGION,
        call_region: REGION,
        backing: Backing::Snapshot,
    },
    Row {
        case: "an instance",
        name: "support-code-instance-1",
        arn_resource_type: "Instance",
        arn_region: REGION,
        call_region: REGION,
        backing: Backing::Instance,
    },
    Row {
        case: "a static IP",
        name: "support-code-static-ip",
        arn_resource_type: "StaticIp",
        arn_region: REGION,
        call_region: REGION,
        backing: Backing::ReservedAddress,
    },
    Row {
        case: "a DNS zone",
        // A DNS zone is a domain name, and Lightsail holds it globally: its ARN
        // carries `global` where a zonal resource's carries a Region, and the
        // domain APIs are served from one Region alone.
        name: "support-code-zone.example",
        arn_resource_type: "Domain",
        arn_region: "global",
        call_region: "us-east-1",
        // A DNS zone is held under the identifier the service that holds it gave
        // it, not under the domain name it is a zone for.
        backing: Backing::DnsZone,
    },
];

/// RULE: a resource's `supportCode` names the AWS resource that backs it — the
/// account the service holds that resource in and the identifier it has there —
/// so it carries none of the Lightsail record's own identifier, it is the same on
/// every read of that resource, and no two resources share one.
#[tokio::test]
async fn every_resource_publishes_the_support_code_of_its_backing_resource() {
    // ONE account holding every row, so the uniqueness half of the rule is
    // checked across kinds rather than within one.
    let emulator = Emulator::new();
    for row in ROWS {
        create(&emulator, row).await;
    }

    let mut codes: BTreeSet<String> = BTreeSet::new();
    for row in ROWS {
        let case = row.case;
        let listed_entry = listed(&emulator, row).await;
        let support_code = listed_entry["supportCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {listed_entry:?}"))
            .to_string();

        // The id the service minted for this record, which the ARN publishes and
        // the support code must not.
        let arn = listed_entry["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an arn, got {listed_entry:?}"));
        let prefix = format!(
            "arn:aws:lightsail:{}:{ACCOUNT}:{}/",
            row.arn_region, row.arn_resource_type
        );
        let id = arn
            .strip_prefix(&prefix)
            .unwrap_or_else(|| panic!("case {case}: expected an arn under {prefix:?}, got {arn:?}"));
        assert!(
            is_uuid_shaped(id),
            "case {case}: expected a uuid-shaped resource id in the arn, got {id:?}"
        );

        // The code names the resource that backs this one, in the account the
        // service holds that resource in.
        assert_eq!(
            support_code,
            state::support_code(&row.backing.identifier(row.name, id, &listed_entry)),
            "case {case}: expected the support code of this resource's backing resource, got \
             {support_code:?}"
        );
        assert!(
            !support_code.contains(ACCOUNT),
            "case {case}: a support code names the account the service holds the backing \
             resource in, and never the one the call was signed for, got {support_code:?}"
        );
        assert!(
            !support_code.is_empty() && !support_code.contains(id),
            "case {case}: this record's id {id:?} belongs to its arn and to nothing else, got \
             {support_code:?}"
        );

        // The singular read answers from the same record, and a second read of
        // the same resource reports the same code: reading one does not mint a
        // new one.
        let singular_read = singular(&emulator, row).await;
        assert_eq!(
            singular_read["supportCode"].as_str(),
            Some(support_code.as_str()),
            "case {case}: expected both reads of one record to report one support code, got \
             {singular_read:?}"
        );
        let listed_again = listed(&emulator, row).await;
        assert_eq!(
            listed_again["supportCode"].as_str(),
            Some(support_code.as_str()),
            "case {case}: expected a repeated read to report the same support code, got \
             {listed_again:?}"
        );

        assert!(
            codes.insert(support_code.clone()),
            "case {case}: expected a support code no other resource holds, got the already-used \
             {support_code:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The RSA fingerprint of a key pair
// ---------------------------------------------------------------------------

/// RULE: `KeyPair$fingerprint` is a digest of the key's DER-encoded public half,
/// in the colon-separated hexadecimal an AWS key pair fingerprint is published
/// in, and the digest is taken over the KEY — so an imported copy of a reported
/// public half publishes the value that key determines under the rule an imported
/// pair is fingerprinted by.
#[tokio::test]
async fn a_key_pair_publishes_the_digest_of_its_public_key() {
    // Each row is one key pair created on a fresh account and read back through
    // the LIST read, so the rule is checked on more than one minted key.
    for (case, name) in [
        ("a hyphenated name", "fingerprint-key-pair"),
        ("an underscored name", "fingerprint_key_pair_2"),
    ] {
        let emulator = Emulator::new();
        let created = emulator
            .ok_at(
                None,
                Some(REGION),
                "CreateKeyPair",
                json!({"keyPairName": name}),
            )
            .await;
        let reported_public_key = created["publicKeyBase64"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected publicKeyBase64, got {created:?}"))
            .to_string();

        let listed_pair = emulator
            .ok_at(None, Some(REGION), "GetKeyPairs", json!({}))
            .await["keyPairs"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected a keyPairs array"))
            .iter()
            .find(|entry| entry["name"].as_str() == Some(name))
            .unwrap_or_else(|| panic!("case {case}: expected {name} to be listed"))
            .clone();
        let fingerprint = listed_pair["fingerprint"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a fingerprint, got {listed_pair:?}"))
            .to_string();

        // The published form: one hex octet per digest byte, joined by colons.
        assert!(
            is_sha1_colon_hex(&fingerprint),
            "case {case}: expected {SHA1_DIGEST_BYTES} colon-separated hex octets, got \
             {fingerprint:?}"
        );

        // And it is the digest of THIS key: rebuilt here from the public half the
        // create reported, by the crates that implement those encodings.
        let key = crate::key_pair_public_key_encoding::assert_reported_ssh_public_key(
            case,
            &reported_public_key,
        );
        assert_eq!(
            fingerprint,
            published_fingerprint(&public_key_der(case, key.key_data())),
            "case {case}: expected the digest of the reported key's DER public half"
        );

        // The digest is taken over the key rather than over the record, so a pair
        // holding the same public half publishes the fingerprint that key
        // determines — under the rule its own PROVENANCE fixes, an imported pair
        // being fingerprinted by the digest AWS publishes for a key it was given
        // ([`crate::key_pair_import_fingerprint`]).
        let imported_fingerprint = crate::key_pair_import_fingerprint::imported_fingerprint(
            &public_key_der(case, key.key_data()),
        );
        let imported_name = format!("{name}-imported");
        emulator
            .ok_at(
                None,
                Some(REGION),
                "ImportKeyPair",
                json!({"keyPairName": imported_name, "publicKeyBase64": reported_public_key}),
            )
            .await;
        let imported = emulator
            .ok_at(
                None,
                Some(REGION),
                "GetKeyPair",
                json!({"keyPairName": imported_name}),
            )
            .await["keyPair"]
            .clone();
        assert_eq!(
            imported["fingerprint"].as_str(),
            Some(imported_fingerprint.as_str()),
            "case {case}: expected the imported copy of this key to publish the digest its DER \
             public half determines, got {imported:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Where a snapshot is held
// ---------------------------------------------------------------------------

/// What one snapshot is taken of, and in which zone that source lives.
struct SnapshotRow {
    case: &'static str,
    /// The source resource's name, and the snapshot's name.
    source_name: &'static str,
    snapshot_name: &'static str,
    /// The zone the SOURCE lives in, which the snapshot must not report.
    source_zone: &'static str,
    /// Whether the source is an instance's system volume rather than a block
    /// storage disk: the two mutually exclusive sources `CreateDiskSnapshot`
    /// admits.
    from_instance: bool,
}

/// The table: both source kinds, in both zones, so the rule is checked wherever
/// the source happens to live.
const SNAPSHOT_ROWS: &[SnapshotRow] = &[
    SnapshotRow {
        case: "a block storage disk in the first zone",
        source_name: "zoned-source-disk-a",
        snapshot_name: "zoned-source-disk-a-snapshot",
        source_zone: ZONE_A,
        from_instance: false,
    },
    SnapshotRow {
        case: "a block storage disk in the second zone",
        source_name: "zoned_source_disk_b",
        snapshot_name: "zoned_source_disk_b_snapshot",
        source_zone: ZONE_B,
        from_instance: false,
    },
    SnapshotRow {
        case: "an instance's system volume in the first zone",
        source_name: "zoned-source-instance-a",
        snapshot_name: "zoned-source-instance-a-snapshot",
        source_zone: ZONE_A,
        from_instance: true,
    },
    SnapshotRow {
        case: "an instance's system volume in the second zone",
        source_name: "zoned-source-instance-b",
        snapshot_name: "zoned-source-instance-b-snapshot",
        source_zone: ZONE_B,
        from_instance: true,
    },
];

/// RULE: a snapshot is held by its Region and not by one zone of it, so its
/// `location.availabilityZone` is `all` whatever zone the resource it was taken
/// of lives in — while that resource keeps reporting its own zone.
#[tokio::test]
async fn a_snapshot_is_reported_in_every_zone_of_its_region() {
    let emulator = Emulator::new();
    for row in SNAPSHOT_ROWS {
        let case = row.case;
        let source = if row.from_instance {
            emulator
                .ok_at(
                    None,
                    Some(REGION),
                    "CreateInstances",
                    json!({
                        "instanceNames": [row.source_name],
                        "availabilityZone": row.source_zone,
                        "blueprintId": "amazon_linux_2023",
                        "bundleId": "nano_3_0",
                    }),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    Some(REGION),
                    "CreateDiskSnapshot",
                    json!({
                        "diskSnapshotName": row.snapshot_name,
                        "instanceName": row.source_name,
                    }),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    Some(REGION),
                    "GetInstance",
                    json!({"instanceName": row.source_name}),
                )
                .await["instance"]
                .clone()
        } else {
            emulator
                .ok_at(
                    None,
                    Some(REGION),
                    "CreateDisk",
                    json!({
                        "diskName": row.source_name,
                        "availabilityZone": row.source_zone,
                        "sizeInGb": 8,
                    }),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    Some(REGION),
                    "CreateDiskSnapshot",
                    json!({
                        "diskSnapshotName": row.snapshot_name,
                        "diskName": row.source_name,
                    }),
                )
                .await;
            emulator
                .ok_at(
                    None,
                    Some(REGION),
                    "GetDisk",
                    json!({"diskName": row.source_name}),
                )
                .await["disk"]
                .clone()
        };

        // The SOURCE is zonal: it keeps the zone it was created in.
        assert_eq!(
            source["location"]["availabilityZone"].as_str(),
            Some(row.source_zone),
            "case {case}: expected the source to keep its own zone, got {:?}",
            source["location"]
        );

        let listed_snapshot = emulator
            .ok_at(None, Some(REGION), "GetDiskSnapshots", json!({}))
            .await["diskSnapshots"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected a diskSnapshots array"))
            .iter()
            .find(|entry| entry["name"].as_str() == Some(row.snapshot_name))
            .unwrap_or_else(|| panic!("case {case}: expected {} to be listed", row.snapshot_name))
            .clone();
        assert_eq!(
            (
                listed_snapshot["location"]["availabilityZone"].as_str(),
                listed_snapshot["location"]["regionName"].as_str(),
            ),
            (Some("all"), Some(REGION)),
            "case {case}: a snapshot is held by its Region and not by one zone of it, got {:?}",
            listed_snapshot["location"]
        );

        // The singular read answers from the same record.
        let singular_snapshot = emulator
            .ok_at(
                None,
                Some(REGION),
                "GetDiskSnapshot",
                json!({"diskSnapshotName": row.snapshot_name}),
            )
            .await["diskSnapshot"]
            .clone();
        assert_eq!(
            singular_snapshot["location"], listed_snapshot["location"],
            "case {case}: expected both reads of one snapshot to report one location, got \
             {singular_snapshot:?}"
        );

        // The snapshot still names the source it was taken of, which is where a
        // client reads the zone that source lives in.
        let source_member = if row.from_instance {
            "fromInstanceName"
        } else {
            "fromDiskName"
        };
        assert_eq!(
            singular_snapshot[source_member].as_str(),
            Some(row.source_name),
            "case {case}: expected the snapshot to name its source in {source_member}, got \
             {singular_snapshot:?}"
        );
    }
}
