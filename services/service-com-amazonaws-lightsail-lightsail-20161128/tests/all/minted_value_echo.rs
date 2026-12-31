// SPDX-License-Identifier: CC0-1.0

//! Which ACCOUNT a value the service minted publishes — and how a suite states
//! that it is not the caller's.
//!
//! A support code names the resource behind the record: the account the
//! Lightsail service holds that resource in, a `/`, and the identifier the
//! service running it addresses it by (`crate::state::support_code`). The first
//! field is therefore the SERVICE's own account — a customer never holds the
//! stores, volumes and machines behind their Lightsail resources in their own
//! account, which is why those resources are reached through support rather than
//! directly — so a code that carried the account the call was signed for would
//! name nothing the support team can look up, and a client comparing codes
//! across accounts would read the caller back instead of the resource.
//!
//! [`assert_support_code_names_the_service_account`] is `pub(crate)` so every
//! suite that reads a support code holds it to this one statement rather than
//! each carrying a copy of it.
//!
//! The rows span what the rule generalises over: the KIND of resource whose code
//! is read — one whose backing resource is addressed by a name (a bucket's
//! object store, a key pair) and one addressed by an id the backing service
//! issues (a disk's block storage volume) — and, for the bucket, the length and
//! alphabet of the caller-chosen name.

use serde_json::{json, Value};

use crate::instance_lifecycle::Emulator;

/// How many decimal digits the account a support code names carries: 12, as
/// every AWS account number does.
const ACCOUNT_DIGITS: usize = 12;

/// The account the emulator signs its calls for (`engine::EMULATOR_ACCOUNT_ID`),
/// which every ARN carries and no support code may.
const CALLER_ACCOUNT: &str = "000000000000";

/// Assert `code` is a support code of the published form — the account the
/// service holds the backing resource in, a `/`, and the identifier that service
/// addresses it by — and that the account it names is not the caller's.
pub(crate) fn assert_support_code_names_the_service_account(case: &str, code: &str) {
    let (account, named) = code.split_once('/').unwrap_or_else(|| {
        panic!("case {case}: expected an account, a '/' and the backing identifier, got {code:?}")
    });
    assert!(
        account.len() == ACCOUNT_DIGITS && account.chars().all(|c| c.is_ascii_digit()),
        "case {case}: expected {ACCOUNT_DIGITS} decimal digits of account, got {code:?}"
    );
    assert_ne!(
        account, CALLER_ACCOUNT,
        "case {case}: a support code names the account the service holds the backing resource \
         in, not the account the call was signed for, got {code:?}"
    );
    assert!(
        !named.is_empty() && !named.chars().any(char::is_whitespace),
        "case {case}: expected the backing identifier after the account, got {code:?}"
    );
}

/// One resource whose support code is read: the case, and what makes it a case.
struct Row {
    case: &'static str,
    /// The bucket name the row creates, which is also the name its object store
    /// is served under.
    name: &'static str,
}

/// The names, spanning what the rule generalises over: the alphabet the name is
/// written in and its length at both bounds the modelled `BucketName` admits
/// (length 3..54, pattern `^[a-z0-9][a-z0-9-]{1,52}[a-z0-9]$`, from
/// `smithy_query(query="shape",shape="BucketName")`).
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name the model admits",
        name: "abc",
    },
    Row {
        case: "a digits-only name",
        name: "012345",
    },
    Row {
        case: "the longest name the model admits",
        name: "deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbe",
    },
    Row {
        case: "a hyphenated name",
        name: "minted-value-echo-bucket",
    },
];

/// RULE: the support code of every bucket an account holds names the SERVICE's
/// account and the name the bucket's store is served under, whatever alphabet or
/// length the caller's name is written in — and the stored record answers the
/// same code a later read reports.
#[tokio::test]
async fn a_bucket_support_code_names_the_service_account_and_the_served_name() {
    // ONE account holding every row, so each case is made against a store that
    // already holds the rows before it.
    let emulator = Emulator::new();

    for row in ROWS {
        let case = row.case;
        let created = emulator
            .ok(
                "CreateBucket",
                json!({"bucketName": row.name, "bundleId": "small_1_0"}),
            )
            .await;
        let bucket = created["bucket"].clone();
        let code = support_code(case, &bucket);
        assert_support_code_names_the_service_account(case, &code);
        assert!(
            code.ends_with(&format!("/{}", row.name)),
            "case {case}: expected the code to name the bucket's store by the name its endpoint \
             serves it under, got {code:?}"
        );

        // The round trip: the record the create reported is the one the reader
        // answers from, so the same code is published by both.
        let listed = emulator
            .ok("GetBuckets", json!({"bucketName": row.name}))
            .await["buckets"][0]
            .clone();
        assert_eq!(
            support_code(case, &listed),
            code,
            "case {case}: the read must report the support code the create did, got {listed:?}"
        );
    }
}

/// RULE: the account a support code names is the SERVICE's own whichever kind of
/// resource reports it, so the codes of resources whose backing resource is
/// addressed by a name and of one addressed by an id the backing service issues
/// all open with the same account — and none of them with the caller's.
#[tokio::test]
async fn every_kind_of_record_names_the_one_service_account() {
    let emulator = Emulator::new();

    let bucket = emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": "minted-echo-accounts", "bundleId": "small_1_0"}),
        )
        .await["bucket"]
        .clone();
    let key_pair = emulator
        .ok("CreateKeyPair", json!({"keyPairName": "minted-echo-kp"}))
        .await["keyPair"]
        .clone();
    let disk = emulator
        .ok(
            "CreateDisk",
            json!({
                "diskName": "minted-echo-disk",
                "availabilityZone": "us-east-1a",
                "sizeInGb": 8,
            }),
        )
        .await["operations"][0]
        .clone();
    assert_eq!(
        disk["resourceName"].as_str(),
        Some("minted-echo-disk"),
        "expected the disk create to log an entry for the disk, got {disk:?}"
    );
    let disk_record = emulator
        .ok("GetDisk", json!({"diskName": "minted-echo-disk"}))
        .await["disk"]
        .clone();

    let mut accounts = std::collections::BTreeSet::new();
    for (case, record) in [
        ("the bucket's store, addressed by name", &bucket),
        ("the key pair, addressed by name", &key_pair),
        ("the disk's volume, addressed by its own id", &disk_record),
    ] {
        let code = support_code(case, record);
        assert_support_code_names_the_service_account(case, &code);
        accounts.insert(
            code.split_once('/')
                .map(|(account, _)| account.to_string())
                .unwrap_or_default(),
        );
    }
    assert_eq!(
        accounts.len(),
        1,
        "expected every backing resource to be held in the ONE account the service holds them \
         in, got {accounts:?}"
    );
}

/// The `supportCode` of `record`, asserted present.
fn support_code(case: &str, record: &Value) -> String {
    record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string()
}
