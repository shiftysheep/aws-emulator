// SPDX-License-Identifier: CC0-1.0

//! The FORM of the two opaque values a Lightsail record publishes for the AWS
//! resource behind it: the `supportCode` every resource carries and the
//! `operationDetails` the entries of the object-storage plane's calls report —
//! driven over the wire through the same front door a client uses (`POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router), so the handlers and the read
//! projections are exercised rather than bypassed.
//!
//! The rules under test:
//!
//! * a resource's support code — "The support code. Include this code in your
//!   email to support when you have questions about an instance or another
//!   resource in Lightsail. This code enables our support team to look up your
//!   Lightsail information" (`Disk$supportCode`, and the same sentence on every
//!   resource that carries one; `Bucket$supportCode` names a bucket instead) — is
//!   the ADDRESS of the AWS resource that BACKS the record: the account the
//!   service holds that resource in, a `/`, and the identifier the service that
//!   runs it knows it by. So the published value carries neither the account the
//!   call was signed for nor the record's own id, every record of one account
//!   names the one account, one record reports one code for its whole lifetime,
//!   and no two records share one. WHICH identifier each kind's code names is the
//!   sibling suites' rule (`published_identity_members.rs`,
//!   `support_code_names_the_backing_resource.rs`,
//!   `support_code_published_form.rs`); the form a client reads is this one's.
//! * `Operation$operationDetails` (string) — "Details about the operation
//!   (Debian-1GB-Ohio-1)" — is a member BESIDE `Operation$resourceName`, which
//!   already names the resource the entry is keyed to. The entries the
//!   object-storage plane writes detail the STORE that plane acted on, which it
//!   holds under a name of its own — published as that name, and
//!   never a name or an identifier the caller already holds.
//!
//! The rows span what the rules generalise over: the KIND of resource that
//! carries a support code, and so the kind of backing resource the code is keyed
//! to (a volume, a machine, a store an object-storage plane holds, a key pair the
//! backing service addresses by name, and the public address a reservation
//! holds), and, for the detail, the kind of call that plane serves (a create, a
//! grant, a revoke and a delete).
//!
//! Beside `published_identity_members.rs` and `bucket_store_identity.rs`, which
//! state what the two members are KEYED to: this suite states the form a client
//! actually reads.

use std::collections::BTreeSet;

use serde_json::{json, Value};

// The harness and the fixtures this test target already exposes: a sibling
// suite drives the service through the same front door, and stands an instance
// up, rather than each suite writing that a second time.
use crate::disk_attachment::create_running_instance;
use crate::instance_lifecycle::Emulator;

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and which a support code carries ahead of the resource it names,
/// while the plane's own name for a store carries none.
const ACCOUNT: &str = "000000000000";

/// The Region every row is created in, and a zone of it for the rows that need
/// one.
const REGION: &str = "us-west-2";
/// See [`REGION`].
const ZONE: &str = "us-west-2a";

/// A zone of the Region a request carrying no credential scope is served in
/// (`state::DEFAULT_REGION`), for the detail rule below, which stands an instance
/// up through the shared fixture.
const DEFAULT_REGION_ZONE: &str = "us-east-1a";

/// A blueprint and a bundle from the service's own published catalogs, for the
/// row that needs an instance.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "nano_3_0";
/// The plan the published object-storage catalog carries.
const BUCKET_BUNDLE: &str = "small_1_0";

/// How many hexadecimal characters the object-storage plane's own name for a
/// store carries after its type prefix — the form the handle a bucket's store is
/// held under, which `Operation$operationDetails` reports, is published in: the
/// type-prefixed form every backing resource is addressed by, and none of the
/// forms a digest or a minted record id is written in.
const STORE_HANDLE_HEX: usize = 17;

/// How many decimal digits the account a support code names carries.
const ACCOUNT_DIGITS: usize = 12;

/// Whether `value` is the plane's own name for a store: a store type, a `-` and
/// [`STORE_HANDLE_HEX`] lowercase hexadecimal characters — no account field, no
/// name a client chose, and none of the forms a digest or a minted record id is
/// written in.
fn is_store_handle(value: &str) -> bool {
    value.split_once('-').is_some_and(|(prefix, hex)| {
        !prefix.is_empty()
            && prefix.chars().all(|c| c.is_ascii_lowercase())
            && hex.len() == STORE_HANDLE_HEX
            && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
    })
}

/// Assert `code` is a support code of the published form — an account of
/// [`ACCOUNT_DIGITS`] decimal digits, a `/`, and the identifier the service that
/// runs the backing resource knows it by, which is a value of at least one
/// character holding no whitespace (`supportCode` targets a string, and
/// `Bucket$supportCode` a `NonEmptyString` matching `\S`) — and answer the account
/// it names, so one account can be asserted across the rows.
fn account_of_support_code(case: &str, code: &str) -> String {
    let (account, backing) = code
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case}: expected '<account>/<identifier>', got {code:?}"));
    assert!(
        account.len() == ACCOUNT_DIGITS && account.chars().all(|c| c.is_ascii_digit()),
        "case {case}: expected an account of {ACCOUNT_DIGITS} decimal digits, got {account:?}"
    );
    assert!(
        !backing.is_empty() && !backing.chars().any(char::is_whitespace),
        "case {case}: expected the identifier the backing service knows the resource by, got \
         {backing:?}"
    );
    account.to_string()
}

/// One resource kind that publishes a support code.
#[derive(Debug, Clone, Copy)]
enum Kind {
    Bucket,
    Disk,
    Instance,
    KeyPair,
    StaticIp,
}

/// One row: the kind, the name the resource takes, and what makes it a case.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    kind: Kind,
    name: &'static str,
}

/// The table: one row per kind of backing resource a support code is keyed to.
const ROWS: &[Row] = &[
    Row {
        case: "a bucket, whose store an object-storage plane holds",
        kind: Kind::Bucket,
        name: "opaque-code-bucket",
    },
    Row {
        case: "a block storage disk, backed by a volume",
        kind: Kind::Disk,
        name: "opaque-code-disk",
    },
    Row {
        case: "an instance, backed by the machine it runs as",
        kind: Kind::Instance,
        name: "opaque-code-instance",
    },
    Row {
        case: "a key pair, whose backing service addresses it by name",
        kind: Kind::KeyPair,
        name: "opaque-code-key-pair",
    },
    Row {
        case: "a static IP, keyed to the public address it reserves",
        kind: Kind::StaticIp,
        name: "opaque-code-static-ip",
    },
];

impl Row {
    /// Create this row's resource.
    async fn create(&self, emulator: &Emulator) {
        let body = match self.kind {
            Kind::Bucket => json!({"bucketName": self.name, "bundleId": BUCKET_BUNDLE}),
            Kind::Disk => {
                json!({"diskName": self.name, "availabilityZone": ZONE, "sizeInGb": 8})
            }
            Kind::Instance => json!({
                "instanceNames": [self.name],
                "availabilityZone": ZONE,
                "blueprintId": BLUEPRINT,
                "bundleId": BUNDLE,
            }),
            Kind::KeyPair => json!({"keyPairName": self.name}),
            Kind::StaticIp => json!({"staticIpName": self.name}),
        };
        let operation = match self.kind {
            Kind::Bucket => "CreateBucket",
            Kind::Disk => "CreateDisk",
            Kind::Instance => "CreateInstances",
            Kind::KeyPair => "CreateKeyPair",
            Kind::StaticIp => "AllocateStaticIp",
        };
        emulator.ok_at(None, Some(REGION), operation, body).await;
    }

    /// The record a read of this row's resource reports.
    async fn read(&self, emulator: &Emulator) -> Value {
        match self.kind {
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
            Kind::Disk => {
                emulator
                    .ok_at(None, Some(REGION), "GetDisk", json!({"diskName": self.name}))
                    .await["disk"]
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

/// RULE: whatever resource publishes it, a support code is the address of the AWS
/// resource behind the record — the account the service holds that resource in, a
/// `/`, and the identifier that service knows it by — so it carries neither the
/// account the call was signed for nor the record's own id, every record of one
/// account names the one account, one resource reports one code however often it
/// is read, and no two resources share one.
#[tokio::test]
async fn every_published_support_code_addresses_the_resource_behind_the_record() {
    // ONE account holding every row, so the uniqueness assertion below is made
    // over resources that really coexist.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();
    let mut accounts: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;
        row.create(&emulator).await;
        let record = row.read(&emulator).await;
        let code = record["supportCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
            .to_string();

        accounts.insert(account_of_support_code(case, &code));
        assert!(
            !code.contains(ACCOUNT),
            "case {case}: a code names the account the service holds the backing resource in, \
             never the one the call was signed for, got {code:?}"
        );
        let arn = record["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an arn, got {record:?}"));
        let id = arn
            .rsplit('/')
            .next()
            .unwrap_or_else(|| panic!("case {case}: expected an id in the arn {arn:?}"));
        assert!(
            !code.contains(id),
            "case {case}: the record's own id {id:?} belongs to its arn and to nothing else, got \
             {code:?}"
        );
        assert!(
            codes.insert(code.clone()),
            "case {case}: expected a code no other resource holds, got the already-used {code:?}"
        );

        // Reading does not re-mint it: one resource, one code.
        let again = row.read(&emulator).await;
        assert_eq!(
            again["supportCode"].as_str(),
            Some(code.as_str()),
            "case {case}: expected every read of one resource to report the same code, got \
             {again:?}"
        );
    }

    assert_eq!(
        accounts.len(),
        1,
        "expected every backing resource to be held in the ONE account the service holds them \
         in, got {accounts:?}"
    );
}

/// RULE: every entry the object-storage plane writes details the store it acted
/// on, by the name that plane holds the store under, and never a resource name
/// the entry — or its counterpart — already carries as `resourceName`.
#[tokio::test]
async fn every_bucket_plane_entry_details_a_store_in_the_opaque_form() {
    let emulator = Emulator::new();
    let bucket = "opaque-detail-bucket";
    let instance = "opaque-detail-host";

    // The grant below is served only for an instance that is no longer coming
    // up, so the instance is stood up through the shared fixture, which polls
    // for that state rather than waiting a fixed time. It serves the Region a
    // request carrying no credential scope is served in, so every call of this
    // test names none.
    create_running_instance(&emulator, instance, DEFAULT_REGION_ZONE).await;
    let created = emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": bucket, "bundleId": BUCKET_BUNDLE}),
        )
        .await;
    // (the case, the call's entries, the names those entries already carry)
    let mut answered: Vec<(&str, Value, Vec<&str>)> =
        vec![("the create of the bucket", created, vec![bucket])];
    for access in ["allow", "deny"] {
        let set = emulator
            .ok(
                "SetResourceAccessForBucket",
                json!({"bucketName": bucket, "resourceName": instance, "access": access}),
            )
            .await;
        answered.push((
            if access == "allow" {
                "a grant of instance access to the bucket"
            } else {
                "a revoke of that access"
            },
            set,
            vec![bucket, instance],
        ));
    }
    answered.push((
        "the delete of the bucket",
        emulator
            .ok("DeleteBucket", json!({"bucketName": bucket}))
            .await,
        vec![bucket],
    ));

    let mut details: BTreeSet<String> = BTreeSet::new();
    for (case, body, names) in answered {
        let entries = body["operations"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: expected an operations list, got {body:?}"))
            .clone();
        assert!(
            !entries.is_empty(),
            "case {case}: expected the call to log at least one entry, got {body:?}"
        );
        for entry in entries {
            let detail = entry["operationDetails"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: expected the entry to report its detail, got {entry:?}")
                })
                .to_string();
            assert!(
                is_store_handle(&detail),
                "case {case}: expected the store the plane acted on, by the name that plane holds \
                 it under, got {detail:?}"
            );
            for named in &names {
                assert_ne!(
                    detail.as_str(),
                    *named,
                    "case {case}: the entry details the work beside the resource its \
                     resourceName names, got {entry:?}"
                );
            }
            details.insert(detail);
        }
    }

    // One bucket, one store: every entry of this bucket's calls details the same
    // handle, from the create through the delete.
    assert_eq!(
        details.len(),
        1,
        "case the entries of one bucket's calls: expected every entry to detail the one store \
         that bucket is held in, got {details:?}"
    );
}
