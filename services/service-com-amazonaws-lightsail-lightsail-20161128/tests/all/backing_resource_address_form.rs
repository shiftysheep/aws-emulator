// SPDX-License-Identifier: CC0-1.0

//! WHICH form the identifier inside a published `supportCode` is written in —
//! driven over the wire through the same front door a client uses (`POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router), so the handlers and the read
//! projections are exercised rather than bypassed.
//!
//! The rule under test: a record's support code — "The support code. Include this
//! code in your email to support when you have questions about an instance or
//! another resource in Lightsail. This code enables our support team to look up
//! your Lightsail information" (`Disk$supportCode` and the same sentence on every
//! resource carrying one; `Bucket$supportCode` names a bucket instead) — names the
//! AWS resource BEHIND the record by the ADDRESS the service that runs that
//! resource knows it by, so the identifier it carries is:
//!
//! * where this service holds the record's backing resource as an AWS resource of
//!   its own — the block storage volume a disk IS, the volume snapshot a disk
//!   snapshot IS, the machine an instance RUNS as, the image an instance snapshot
//!   IS, the store an object-storage plane serves a bucket from — that resource's
//!   id in AWS's long-id form: a type prefix, a `-`, and 17 lowercase hexadecimal
//!   characters (`vol-0123456789abcdef0`);
//! * where the backing service addresses the resource by a value the record
//!   itself carries — the NAME an account holds an SSH key pair under, the public
//!   ADDRESS a static IP reserves — that value.
//!
//! In neither case is it an identifier of THIS service's record keeping: the
//! record's own id, in the canonical 8-4-4-4-12 form its ARN carries, addresses
//! the Lightsail record a caller already reads and names nothing the support team
//! can look up, so no published code carries it or is written in its form.
//!
//! The rows span what the rule generalises over: the KIND of backing resource a
//! code is keyed to — four kinds this service holds as an AWS resource of their
//! own, each with its own type prefix, and two the backing service addresses by a
//! value instead — rather than one resource per rule.
//!
//! Beside `published_support_code_form.rs`, which states the `<account>/<identifier>`
//! frame a code is published in: this suite states the form of the identifier
//! inside it.

use std::collections::BTreeSet;

use serde_json::{json, Value};

// The harness and the fixtures this test target already exposes: sibling suites
// drive the service through the same front door and stand a running instance up,
// rather than each suite writing that a second time.
use crate::disk_attachment::create_running_instance;
use crate::instance_lifecycle::{is_modelled_ipv4, is_uuid_shaped, Emulator};

/// The Region every row is created in, and a zone of it for the rows that need
/// one.
const REGION: &str = "us-west-2";
/// See [`REGION`].
const ZONE: &str = "us-west-2a";

/// A blueprint and a bundle from the service's own published catalogs, for the
/// rows that need a machine.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";
/// The plan the published object-storage catalog carries.
const BUCKET_BUNDLE: &str = "small_1_0";

/// How many decimal digits the account a support code names carries.
const ACCOUNT_DIGITS: usize = 12;

/// How many hexadecimal characters an AWS resource id carries after its type
/// prefix: 17, the long-id form (`vol-0123456789abcdef0`).
const LONG_ID_HEX: usize = 17;

/// What the identifier a row's support code names is.
#[derive(Debug, Clone, Copy)]
enum Address {
    /// The id of an AWS resource of this type, in the long-id form.
    LongId(&'static str),
    /// The name the record itself carries, which the backing service addresses
    /// the resource by.
    OwnName,
    /// The public address the record reserves.
    ReservedIp,
}

/// One row: the resource kind, the name it takes, and what its code names.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
    address: Address,
}

/// The kinds the table creates and reads back.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Disk,
    DiskSnapshot,
    Instance,
    InstanceSnapshot,
    Bucket,
    KeyPair,
    StaticIp,
}

/// The table: every kind of backing address a published support code names.
const ROWS: &[Row] = &[
    Row {
        case: "a disk, backed by the block storage volume it is",
        kind: Kind::Disk,
        name: "address-form-disk",
        address: Address::LongId("vol"),
    },
    Row {
        case: "a disk snapshot, backed by the volume snapshot it is",
        kind: Kind::DiskSnapshot,
        name: "address-form-disk-snapshot",
        address: Address::LongId("snap"),
    },
    Row {
        case: "an instance, backed by the machine it runs as",
        kind: Kind::Instance,
        name: "address-form-instance",
        address: Address::LongId("i"),
    },
    Row {
        case: "an instance snapshot, backed by the machine image it is",
        kind: Kind::InstanceSnapshot,
        name: "address-form-instance-snapshot",
        address: Address::LongId("ami"),
    },
    Row {
        case: "a bucket, backed by the store an object-storage plane serves it from",
        kind: Kind::Bucket,
        name: "address-form-bucket",
        address: Address::LongId("bucket"),
    },
    Row {
        case: "a key pair, which the account holding its public half addresses by name",
        kind: Kind::KeyPair,
        name: "address-form-key-pair",
        address: Address::OwnName,
    },
    Row {
        case: "a static IP, keyed to the public address it reserves",
        kind: Kind::StaticIp,
        name: "address-form-static-ip",
        address: Address::ReservedIp,
    },
];

impl Row {
    /// Create this row's resource, standing up whatever it is taken of.
    async fn create(&self, emulator: &Emulator) {
        match self.kind {
            Kind::Disk => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "CreateDisk",
                        json!({"diskName": self.name, "availabilityZone": ZONE, "sizeInGb": 8}),
                    )
                    .await;
            }
            Kind::DiskSnapshot => {
                let source = format!("{}-source", self.name);
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "CreateDisk",
                        json!({"diskName": source, "availabilityZone": ZONE, "sizeInGb": 8}),
                    )
                    .await;
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "CreateDiskSnapshot",
                        json!({"diskSnapshotName": self.name, "diskName": source}),
                    )
                    .await;
            }
            Kind::Instance => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "CreateInstances",
                        json!({
                            "instanceNames": [self.name],
                            "availabilityZone": ZONE,
                            "blueprintId": BLUEPRINT,
                            "bundleId": BUNDLE,
                        }),
                    )
                    .await;
            }
            Kind::InstanceSnapshot => {
                // An instance snapshot is taken of an instance that is no longer
                // coming up, so the shared fixture polls for that state rather
                // than waiting a fixed time. It serves the Region a request
                // carrying no credential scope is served in, so the snapshot of
                // it is taken in that Region too.
                let source = format!("{}-source", self.name);
                create_running_instance(emulator, &source, "us-east-1a").await;
                emulator
                    .ok(
                        "CreateInstanceSnapshot",
                        json!({"instanceSnapshotName": self.name, "instanceName": source}),
                    )
                    .await;
            }
            Kind::Bucket => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "CreateBucket",
                        json!({"bucketName": self.name, "bundleId": BUCKET_BUNDLE}),
                    )
                    .await;
            }
            Kind::KeyPair => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "CreateKeyPair",
                        json!({"keyPairName": self.name}),
                    )
                    .await;
            }
            Kind::StaticIp => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "AllocateStaticIp",
                        json!({"staticIpName": self.name}),
                    )
                    .await;
            }
        }
    }

    /// The record a read of this row's resource reports.
    async fn read(&self, emulator: &Emulator) -> Value {
        match self.kind {
            Kind::Disk => {
                emulator
                    .ok_at(None, Some(REGION), "GetDisk", json!({"diskName": self.name}))
                    .await["disk"]
                    .clone()
            }
            Kind::DiskSnapshot => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "GetDiskSnapshot",
                        json!({"diskSnapshotName": self.name}),
                    )
                    .await["diskSnapshot"]
                    .clone()
            }
            Kind::Instance => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "GetInstance",
                        json!({"instanceName": self.name}),
                    )
                    .await["instance"]
                    .clone()
            }
            Kind::InstanceSnapshot => {
                emulator
                    .ok(
                        "GetInstanceSnapshot",
                        json!({"instanceSnapshotName": self.name}),
                    )
                    .await["instanceSnapshot"]
                    .clone()
            }
            Kind::Bucket => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "GetBuckets",
                        json!({"bucketName": self.name}),
                    )
                    .await["buckets"][0]
                    .clone()
            }
            Kind::KeyPair => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "GetKeyPair",
                        json!({"keyPairName": self.name}),
                    )
                    .await["keyPair"]
                    .clone()
            }
            Kind::StaticIp => {
                emulator
                    .ok_at(
                        None,
                        Some(REGION),
                        "GetStaticIp",
                        json!({"staticIpName": self.name}),
                    )
                    .await["staticIp"]
                    .clone()
            }
        }
    }
}

/// Whether `value` is an AWS resource id of type `prefix` in the long-id form:
/// the prefix, a `-`, and [`LONG_ID_HEX`] lowercase hexadecimal characters.
fn is_long_id(prefix: &str, value: &str) -> bool {
    value
        .strip_prefix(&format!("{prefix}-"))
        .is_some_and(|hex| {
            hex.len() == LONG_ID_HEX && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
        })
}

/// The id `record`'s ARN carries — the identifier of the LIGHTSAIL record, which
/// belongs to that ARN and to nothing else.
fn record_id(case: &str, record: &Value) -> String {
    let arn = record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {record:?}"));
    arn.rsplit('/')
        .next()
        .unwrap_or_else(|| panic!("case {case}: expected an id in the arn {arn:?}"))
        .to_string()
}

/// RULE: whatever the resource, the identifier inside its support code is the
/// ADDRESS of the AWS resource behind the record — an id in AWS's long-id form
/// (`<type>-<17 hexadecimal characters>`) where this service holds that resource
/// as an AWS resource of its own, and the name or address the backing service
/// knows it by otherwise — and never the record's own id or a value written in
/// the canonical uuid form that id takes.
#[tokio::test]
async fn every_support_code_addresses_its_backing_resource_in_that_service_s_own_form() {
    // ONE account holding every row, so the uniqueness assertion below is made
    // over resources that really coexist.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;
        row.create(&emulator).await;
        let record = row.read(&emulator).await;
        let code = record["supportCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
            .to_string();

        let (account, identifier) = code.split_once('/').unwrap_or_else(|| {
            panic!("case {case}: expected '<account>/<identifier>', got {code:?}")
        });
        assert!(
            account.len() == ACCOUNT_DIGITS && account.chars().all(|c| c.is_ascii_digit()),
            "case {case}: expected an account of {ACCOUNT_DIGITS} decimal digits, got {account:?}"
        );

        match row.address {
            Address::LongId(prefix) => assert!(
                is_long_id(prefix, identifier),
                "case {case}: expected the backing resource's id as '{prefix}-<{LONG_ID_HEX} \
                 hexadecimal characters>', got {identifier:?}"
            ),
            Address::OwnName => assert_eq!(
                identifier, row.name,
                "case {case}: expected the name the backing service holds the resource under, got \
                 {identifier:?}"
            ),
            Address::ReservedIp => assert!(
                is_modelled_ipv4(identifier),
                "case {case}: expected the public address the record reserves, got {identifier:?}"
            ),
        }

        // The record's own identity belongs to its ARN: neither the code nor the
        // identifier inside it carries that id, and neither is written in the
        // form that id takes.
        let id = record_id(case, &record);
        assert!(
            !code.contains(&id),
            "case {case}: the record's own id {id:?} belongs to its arn and to nothing else, got \
             {code:?}"
        );
        assert!(
            !is_uuid_shaped(identifier),
            "case {case}: a code names the backing resource by that service's own address, never \
             a value in the form this service mints its record ids in, got {identifier:?}"
        );

        // One resource, one code: reading does not re-mint it.
        let again = row.read(&emulator).await;
        assert_eq!(
            again["supportCode"].as_str(),
            Some(code.as_str()),
            "case {case}: expected every read of one resource to report the same code, got \
             {again:?}"
        );
        assert!(
            codes.insert(code.clone()),
            "case {case}: expected a code no other resource holds, got the already-used {code:?}"
        );
    }
}
