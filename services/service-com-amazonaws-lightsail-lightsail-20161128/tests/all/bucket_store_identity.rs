// SPDX-License-Identifier: CC0-1.0

//! What a bucket's `supportCode` names, and what the entries of the calls that
//! act on a bucket DETAIL — driven over the wire through the same front door a
//! client uses: `POST /` with `X-Amz-Target: Lightsail_20161128.<Operation>` and
//! an `awsJson1_1` body, dispatched by the multi-service router, so the handlers
//! and the read projections are exercised rather than bypassed.
//!
//! The rules under test:
//!
//! * `Bucket$supportCode` (NonEmptyString, pattern `\S`) — "The support code for
//!   a bucket. Include this code in your email to support when you have
//!   questions about a Lightsail bucket. This code enables our support team to
//!   look up your Lightsail information" — names the AWS resource that BACKS the
//!   record: the account the Lightsail service holds that resource in, a `/`,
//!   and the identifier the service running it addresses it by. A bucket's
//!   backing resource is the object store, which is addressed by the bucket's
//!   NAME — the address the object endpoint serves it on — so that is what the
//!   code names, exactly as a key pair's code names the key pair's name. The
//!   account is the SERVICE's own, never the account the call was signed for,
//!   and the record's own id belongs to the ARN and to nothing else.
//! * `Operation$operationDetails` (string) — "Details about the operation
//!   (Debian-1GB-Ohio-1)" — is a member BESIDE `Operation$resourceName`
//!   (`ResourceName`), which already names the resource the entry is keyed to.
//!   A call that acted on that one resource has no second party to detail, so
//!   its entry details nothing; a call that JOINS two resources details, on each
//!   entry, the counterpart its own resource was joined to.
//!
//! The rows span what those rules generalise over: the Region the bucket is
//! created in, the plan it is created on, the length of the name the caller
//! chose (the modelled lower bound, a middle length and the upper bound) and
//! whether that name is hyphenated — and, for the detail, the KIND of call that
//! acts on a bucket (a create, two updates, a grant and a revoke that act on two
//! resources at once, and a delete).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

// The harness and the fixtures this test target already exposes: a sibling
// suite drives the service through the same front door rather than standing up
// a second one.
use crate::disk_attachment::create_running_instance;
use crate::instance_lifecycle::Emulator;

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN
/// carries — and which a support code, naming the account the service holds the
/// backing store in, must not carry.
const ACCOUNT: &str = "000000000000";

/// The zone the instance of the access-grant case runs in.
const ZONE: &str = "us-east-1a";

/// One bucket row: where it is created, on which published plan, and under
/// which caller-chosen name.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    name: &'static str,
    region: &'static str,
    /// An id of the published object-storage catalog
    /// (`crate::state::BUCKET_BUNDLE_SPECS`).
    bundle_id: &'static str,
}

/// The table: the Region, the plan, and the shape of the name the caller chose
/// — the modelled `BucketName` bounds are 3 and 54 characters, so the shortest
/// and the longest name a request can carry are both rows.
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name a request can carry, in us-west-2",
        name: "abc",
        region: "us-west-2",
        bundle_id: "small_1_0",
    },
    Row {
        case: "a hyphenated name in eu-central-1 on the middle plan",
        name: "store-identity-bucket-eu",
        region: "eu-central-1",
        bundle_id: "medium_1_0",
    },
    Row {
        case: "the longest name a request can carry, in ap-northeast-1",
        name: "store-identity-bucket-at-the-upper-bound-of-the-name-1",
        region: "ap-northeast-1",
        bundle_id: "large_1_0",
    },
];

/// Create `row`'s bucket, answering the record the create reported.
async fn create(emulator: &Emulator, row: &Row) -> Value {
    emulator
        .ok_at(
            None,
            Some(row.region),
            "CreateBucket",
            json!({"bucketName": row.name, "bundleId": row.bundle_id}),
        )
        .await
}

/// The entry under `member` of `answered`, as a list of its operation entries.
fn entries(case: &str, answered: &Value) -> Vec<Value> {
    answered["operations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected an operations list, got {answered:?}"))
        .clone()
}

/// The id `arn` carries after the resource type, which is the Lightsail
/// record's OWN identifier — the one a support code must not publish.
fn record_id(case: &str, region: &str, record: &Value) -> String {
    let arn = record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an arn, got {record:?}"));
    let prefix = format!("arn:aws:lightsail:{region}:{ACCOUNT}:Bucket/");
    arn.strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("case {case}: expected an arn under {prefix:?}, got {arn:?}"))
        .to_string()
}

/// The `supportCode` of `record`, asserted present.
pub(crate) fn support_code(case: &str, record: &Value) -> String {
    record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string()
}

/// RULE: a bucket's support code names the account the service holds the bucket's
/// object store in and the name that store is served under, so it is the same
/// value on the create and on every read, it carries neither the caller's
/// account nor the record's own id, and no two buckets of one account share one.
#[tokio::test]
async fn a_bucket_support_code_names_the_store_its_endpoint_serves() {
    // ONE account holding every row, so the uniqueness assertion is made over
    // buckets that really coexist.
    let emulator = Emulator::new();
    let mut codes: BTreeSet<String> = BTreeSet::new();

    for row in ROWS {
        let case = row.case;
        let created = create(&emulator, row).await;
        let bucket = created["bucket"].clone();
        let id = record_id(case, row.region, &bucket);
        let code = support_code(case, &bucket);

        assert_eq!(
            code,
            state::support_code(row.name),
            "case {case}: expected the account the service holds this bucket's store in and the \
             name it is served under, got {code:?}"
        );
        assert!(
            !code.contains(&id),
            "case {case}: the record's own id belongs to the arn and to nothing else, got \
             {code:?} beside the id {id:?}"
        );
        assert!(
            !code.contains(ACCOUNT),
            "case {case}: a support code names the account the service holds the store in, not \
             the caller's, got {code:?}"
        );
        assert!(
            !code.is_empty() && !code.chars().any(char::is_whitespace),
            "case {case}: a support code is a NonEmptyString matching \\S, got {code:?}"
        );
        assert!(
            codes.insert(code.clone()),
            "case {case}: support code {code:?} was handed out twice"
        );

        // The read answers from the one stored record, and reading it again
        // changes nothing a later caller sees: one bucket, one support code.
        for attempt in 1..=2 {
            let listed = emulator
                .ok_at(
                    None,
                    Some(row.region),
                    "GetBuckets",
                    json!({"bucketName": row.name}),
                )
                .await["buckets"][0]
                .clone();
            assert_eq!(
                support_code(case, &listed),
                code,
                "case {case}: read {attempt} must report the support code the create did, got \
                 {listed:?}"
            );
        }
    }
}

/// RULE: the entry of a call that acted on the bucket its `resourceName` names
/// and on nothing else details nothing, whichever of those calls it records.
#[tokio::test]
async fn every_entry_of_a_call_acting_on_one_bucket_details_nothing() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        let created = create(&emulator, row).await;

        // The create's own entry: the call acted on the bucket it names, so the
        // entry has no second party to detail.
        assert_details(case, "CreateBucket", &entries(case, &created), "");

        let updated = emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateBucket",
                json!({"bucketName": row.name, "accessRules": {"getObject": "public"}}),
            )
            .await;
        assert_details(case, "UpdateBucket", &entries(case, &updated), "");

        // A bundle change acts on the same one bucket, and its entry details
        // nothing either rather than the plan or the bucket's own name.
        let moved = emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateBucketBundle",
                json!({"bucketName": row.name, "bundleId": "large_1_0"}),
            )
            .await;
        assert_details(case, "UpdateBucketBundle", &entries(case, &moved), "");

        let deleted = emulator
            .ok_at(
                None,
                Some(row.region),
                "DeleteBucket",
                json!({"bucketName": row.name}),
            )
            .await;
        assert_details(case, "DeleteBucket", &entries(case, &deleted), "");
    }
}

/// RULE: the PAIR of entries a bucket-access call answers — one keyed to the
/// bucket whose record carries the grant, one keyed to the instance whose access
/// was set — each detail the COUNTERPART the call joined their resource to, so
/// neither repeats the name its own `resourceName` already carries.
#[tokio::test]
async fn both_entries_of_a_bucket_access_call_detail_the_counterpart() {
    let emulator = Emulator::new();
    let bucket = "store-identity-access-bucket";
    let instance = "store-identity-access-host";
    let case = "an instance granted and then denied access to a bucket";

    create_running_instance(&emulator, instance, ZONE).await;
    emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": bucket, "bundleId": "small_1_0"}),
        )
        .await;

    for access in ["allow", "deny"] {
        let answered = emulator
            .ok(
                "SetResourceAccessForBucket",
                json!({"bucketName": bucket, "resourceName": instance, "access": access}),
            )
            .await;
        let pair = entries(case, &answered);
        assert_eq!(
            pair.len(),
            2,
            "case {case}: setting access to {access} changes two resources, so it logs two \
             entries, got {pair:?}"
        );
        for entry in &pair {
            let keyed_to = entry["resourceName"].as_str().unwrap_or_default();
            let counterpart = if keyed_to == bucket { instance } else { bucket };
            assert_eq!(
                entry["operationDetails"].as_str(),
                Some(counterpart),
                "case {case}: expected the entry keyed to {keyed_to:?} to detail the \
                 counterpart {counterpart:?}, got {entry:?}"
            );
        }
    }
}

/// Assert every entry of `entries` carrying `operation_type` details exactly
/// `expected`.
fn assert_details(case: &str, operation_type: &str, entries: &[Value], expected: &str) {
    let matching: Vec<&Value> = entries
        .iter()
        .filter(|entry| entry["operationType"].as_str() == Some(operation_type))
        .collect();
    assert!(
        !matching.is_empty(),
        "case {case}: expected an entry of type {operation_type}, got {entries:?}"
    );
    for entry in matching {
        assert_eq!(
            entry["operationDetails"].as_str(),
            Some(expected),
            "case {case}: expected the {operation_type} entry to detail {expected:?}, got \
             {entry:?}"
        );
    }
}
