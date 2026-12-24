// SPDX-License-Identifier: CC0-1.0

//! What a bucket's `supportCode` and the `operationDetails` of the entries its
//! calls log are KEYED to — driven over the wire through the same front door a
//! client uses: `POST /` with `X-Amz-Target: Lightsail_20161128.<Operation>` and
//! an `awsJson1_1` body, dispatched by the multi-service router, so the handlers
//! and the read projections are exercised rather than bypassed.
//!
//! The rule under test, stated as the INVARIANT that tells a code keyed to the
//! service's own store from one composed out of what the caller already holds:
//!
//! * `Bucket$supportCode` (`NonEmptyString`, pattern `\S`) — "The support code
//!   for a bucket. Include this code in your email to support when you have
//!   questions about a Lightsail bucket. This code enables our support team to
//!   look up your Lightsail information" — identifies the STORE the service
//!   stood up for this bucket, not the name the request named it by. So the code
//!   is the same on the create and on every later read of ONE bucket, and a
//!   DIFFERENT bucket created afterwards under the very same name in the very
//!   same account and Region — the name is released by the delete and "can be
//!   reused for a new bucket" — reports a different one. A code composed out of
//!   the caller's account and the bucket's name cannot tell those two buckets
//!   apart; this one does.
//! * `Operation$operationDetails` (string) — "Details about the operation
//!   (Debian-1GB-Ohio-1)" — is a member BESIDE `Operation$resourceName`, which
//!   already names the resource the entry is keyed to, so it carries the detail
//!   of the work rather than that name: every entry of ONE bucket details the
//!   one store the object-storage plane served it from, and the entries of the
//!   next bucket of the same name detail another.
//!
//! The rows span what the rule generalises over: the length of the caller-chosen
//! name (the modelled `BucketName` bounds, 3 and 54 characters, and a middle
//! length), whether it is hyphenated, the Region the bucket is created in and
//! the published plan it is created on — none of which the two members may be a
//! function of.
//!
//! Beside `bucket_store_identity.rs`, which states what the two members NAME,
//! and `minted_value_echo.rs`, which states that no caller-chosen name reaches
//! them: this suite states what they are keyed TO, which is the part a name-
//! composed value would satisfy neither of the other two suites' way.

use serde_json::{json, Value};

// The harness this test target already exposes: a sibling suite drives the
// service through the same front door rather than standing up a second one.
use crate::instance_lifecycle::Emulator;
use crate::minted_value_echo::assert_support_code_publishes_no_name;

/// One bucket row: the name the caller chose, where the bucket is created and
/// on which published plan.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    name: &'static str,
    region: &'static str,
    /// An id of the published object-storage catalog
    /// (`crate::state::BUCKET_BUNDLE_SPECS`).
    bundle_id: &'static str,
}

/// The table: the modelled `BucketName` is 3..54 characters long (pattern
/// `^[a-z0-9][a-z0-9-]{1,52}[a-z0-9]$`), so the shortest and the longest name a
/// request can carry are both rows, beside a hyphenated middle-length one, each
/// in its own Region and on its own plan.
const ROWS: &[Row] = &[
    Row {
        case: "the shortest name a request can carry, in us-east-1 on the small plan",
        name: "s3c",
        region: "us-east-1",
        bundle_id: "small_1_0",
    },
    Row {
        case: "a hyphenated name in eu-west-1 on the middle plan",
        name: "store-keyed-bucket-eu",
        region: "eu-west-1",
        bundle_id: "medium_1_0",
    },
    Row {
        case: "the longest name a request can carry, in ap-south-1 on the large plan",
        name: "store-keyed-bucket-at-the-upper-bound-of-this-names-54",
        region: "ap-south-1",
        bundle_id: "large_1_0",
    },
];

/// RULE: a bucket's support code and the detail of every entry its calls log are
/// keyed to the store the service stood up for THAT bucket — so one bucket
/// reports one code and one detail from its create through its delete, and the
/// next bucket of the same name, account and Region reports neither of them.
#[tokio::test]
async fn a_bucket_support_code_and_detail_are_keyed_to_its_store_not_to_its_name() {
    for row in ROWS {
        let case = row.case;
        // One account per row, so the second incarnation below is created into
        // the same account and Region the first one was deleted from.
        let emulator = Emulator::new();

        let created = create(&emulator, row).await;
        let first_code = support_code(case, &created["bucket"]);
        let first_detail = detail_of(case, &created, "CreateBucket");
        assert_support_code_publishes_no_name(case, &first_code, row.name);

        // The read answers from the one stored record: the code the create
        // reported is the code the bucket keeps.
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
            first_code,
            "case {case}: the read must report the support code the create did, got {listed:?}"
        );

        // The delete is served by the same plane for the same store, so its
        // entry details what the create's did — one bucket, one store.
        let deleted = emulator
            .ok_at(
                None,
                Some(row.region),
                "DeleteBucket",
                json!({"bucketName": row.name}),
            )
            .await;
        let deleted_detail = detail_of(case, &deleted, "DeleteBucket");
        assert_eq!(
            deleted_detail, first_detail,
            "case {case}: expected the delete of this bucket to detail the store its create did \
             ({first_detail:?}), got {deleted_detail:?}"
        );

        // "When you delete your bucket, the bucket name is released and can be
        // reused for a new bucket": the bucket created under it is a NEW one,
        // held in a store of its own, and neither member of the two buckets can
        // be the same — which is exactly what a value composed out of the
        // account and the name could not manage.
        let again = create(&emulator, row).await;
        let second_code = support_code(case, &again["bucket"]);
        let second_detail = detail_of(case, &again, "CreateBucket");
        assert_support_code_publishes_no_name(case, &second_code, row.name);
        assert_ne!(
            second_code, first_code,
            "case {case}: expected the bucket created under the reused name to report a support \
             code of its own, got the deleted bucket's {first_code:?}"
        );
        assert_ne!(
            second_detail, first_detail,
            "case {case}: expected the create of the bucket under the reused name to detail its \
             own store, got the deleted bucket's {first_detail:?}"
        );
    }
}

/// Create `row`'s bucket, answering the whole response — the record and the
/// entries the create logged.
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

/// The `supportCode` of `record`, asserted present and in the modelled form:
/// `NonEmptyString` carries the pattern `\S`, so a code is a value of at least
/// one character and holds no whitespace.
fn support_code(case: &str, record: &Value) -> String {
    let code = record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string();
    assert!(
        !code.is_empty() && !code.chars().any(char::is_whitespace),
        "case {case}: a support code is a NonEmptyString matching \\S, got {code:?}"
    );
    code
}

/// The `operationDetails` of the one entry of `answered` that records a call of
/// `operation_type`, asserted present and keyed to a `resourceName` it does not
/// repeat.
fn detail_of(case: &str, answered: &Value, operation_type: &str) -> String {
    let entries = answered["operations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected an operations list, got {answered:?}"));
    let entry = entries
        .iter()
        .find(|entry| entry["operationType"].as_str() == Some(operation_type))
        .unwrap_or_else(|| {
            panic!("case {case}: expected an entry of type {operation_type}, got {entries:?}")
        });
    let detail = entry["operationDetails"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case}: expected the {operation_type} entry to report its detail, got {entry:?}")
        })
        .to_string();
    assert_ne!(
        Some(detail.as_str()),
        entry["resourceName"].as_str(),
        "case {case}: the {operation_type} entry details the work beside the resource its \
         resourceName names, got {entry:?}"
    );
    detail
}
