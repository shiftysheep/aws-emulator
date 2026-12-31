// SPDX-License-Identifier: CC0-1.0

//! What a bucket's `supportCode` and the `operationDetails` of the entries its
//! calls log are a function OF — driven over the wire through the same front
//! door a client uses: `POST /` with `X-Amz-Target:
//! Lightsail_20161128.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router, so the handlers and the read projections are exercised
//! rather than bypassed.
//!
//! The rule under test, stated as the INVARIANT a client depends on across a
//! bucket's whole life:
//!
//! * `Bucket$supportCode` (`NonEmptyString`, pattern `\S`) — "The support code
//!   for a bucket. Include this code in your email to support when you have
//!   questions about a Lightsail bucket. This code enables our support team to
//!   look up your Lightsail information" — names the object store the bucket IS,
//!   as the service that holds it addresses it: by the name its endpoint serves
//!   it under. So the code is the same on the create and on every later read of
//!   one bucket, and a bucket created again under the very same name in the
//!   very same account and Region — the name is released by the delete and "can
//!   be reused for a new bucket" — is served under that same address and reports
//!   that same code, while its own id and ARN are new.
//! * `Operation$operationDetails` (string) — "Details about the operation
//!   (Debian-1GB-Ohio-1)" — is a member BESIDE `Operation$resourceName`, which
//!   already names the resource the entry is keyed to. A call that acted on that
//!   one bucket has no second party to detail, so every such entry of every such
//!   call details nothing, from the create through the delete.
//!
//! The rows span what the rule generalises over: the length of the caller-chosen
//! name (the modelled `BucketName` bounds, 3 and 54 characters, and a middle
//! length), whether it is hyphenated, the Region the bucket is created in and
//! the published plan it is created on.
//!
//! Beside `bucket_store_identity.rs`, which states what the two members NAME, and
//! `minted_value_echo.rs`, which states which ACCOUNT a code opens with: this
//! suite states what they stay the same across.

use serde_json::{json, Value};

// The harness this test target already exposes: a sibling suite drives the
// service through the same front door rather than standing up a second one.
use crate::instance_lifecycle::Emulator;
use crate::minted_value_echo::assert_support_code_names_the_service_account;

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

/// RULE: a bucket's support code names the store its endpoint serves and so is
/// one value from its create through its delete and again for a bucket created
/// under the reused name, while the entry of every call that acts on that one
/// bucket details nothing.
#[tokio::test]
async fn a_bucket_support_code_follows_the_store_its_endpoint_serves() {
    for row in ROWS {
        let case = row.case;
        // One account per row, so the second incarnation below is created into
        // the same account and Region the first one was deleted from.
        let emulator = Emulator::new();

        let created = create(&emulator, row).await;
        let first_code = support_code(case, &created["bucket"]);
        assert_support_code_names_the_service_account(case, &first_code);
        assert_eq!(
            detail_of(case, &created, "CreateBucket"),
            "",
            "case {case}: a create acts on the bucket its entry names and on nothing else, so \
             the entry details nothing"
        );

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

        let deleted = emulator
            .ok_at(
                None,
                Some(row.region),
                "DeleteBucket",
                json!({"bucketName": row.name}),
            )
            .await;
        assert_eq!(
            detail_of(case, &deleted, "DeleteBucket"),
            "",
            "case {case}: a delete acts on the bucket its entry names and on nothing else, so \
             the entry details nothing"
        );

        // "When you delete your bucket, the bucket name is released and can be
        // reused for a new bucket": the bucket created under it is served at the
        // same address, so it reports that address's support code, while the
        // record itself is a new one with an id and an ARN of its own.
        let again = create(&emulator, row).await;
        let second_code = support_code(case, &again["bucket"]);
        assert_eq!(
            second_code, first_code,
            "case {case}: expected the bucket created under the reused name to report the code \
             of the store that name is served under, got {second_code:?}"
        );
        assert_ne!(
            again["bucket"]["arn"].as_str(),
            created["bucket"]["arn"].as_str(),
            "case {case}: expected the bucket created under the reused name to be a record of \
             its own, got the deleted bucket's arn"
        );
        assert_eq!(
            detail_of(case, &again, "CreateBucket"),
            "",
            "case {case}: the create of the bucket under the reused name details nothing either"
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
/// `operation_type`, asserted present.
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
    entry["operationDetails"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected the {operation_type} entry to report its detail, got \
                 {entry:?}"
            )
        })
        .to_string()
}
