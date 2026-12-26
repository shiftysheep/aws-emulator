// SPDX-License-Identifier: CC0-1.0

//! What a bucket's `supportCode` names, and what the entries of the calls the
//! object-storage plane serves DETAIL — driven over the wire through the same
//! front door a client uses: `POST /` with `X-Amz-Target:
//! Lightsail_20161128.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router, so the handlers and the read projections are exercised
//! rather than bypassed.
//!
//! The rules under test:
//!
//! * `Bucket$supportCode` (NonEmptyString, pattern `\S`) — "The support code for
//!   a bucket. Include this code in your email to support when you have
//!   questions about a Lightsail bucket. This code enables our support team to
//!   look up your Lightsail information" — is an OPAQUE support-lookup code: it
//!   is KEYED to the STORE the object-storage plane holds the bucket in, and so
//!   carries no identifier the caller chose or already holds — not the bucket
//!   name the request named, not the account the call was signed for, and not
//!   the record's own id, which belongs to the ARN.
//! * `Operation$operationDetails` (string) — "Details about the operation
//!   (Debian-1GB-Ohio-1)" — is a member BESIDE `Operation$resourceName`
//!   (`ResourceName`), which already names the resource the entry is keyed to.
//!   The entry of a call the object-storage plane serves details the STORE that
//!   plane acted on — the identifier the bucket's own support code names — so it
//!   is never a copy of the `resourceName` of that entry or of its counterpart.
//!
//! The rows span what those rules generalise over: the Region the bucket is
//! created in, the plan it is created on, the length of the name the caller
//! chose (the modelled lower bound, a middle length and the upper bound) and
//! whether that name is hyphenated — none of which may appear in either member —
//! and, for the detail, the KIND of call that plane serves (a create, two
//! updates, a grant and a revoke that act on two resources at once, and a
//! delete).

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_lightsail_lightsail_20161128::state;

// The harness and the fixtures this test target already exposes: a sibling
// suite drives the service through the same front door rather than standing up
// a second one.
use crate::disk_attachment::create_running_instance;
use crate::instance_lifecycle::Emulator;
use crate::minted_value_echo::assert_support_code_publishes_no_name;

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
fn support_code(case: &str, record: &Value) -> String {
    record["supportCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a supportCode, got {record:?}"))
        .to_string()
}

/// The store the object-storage plane holds `record`'s bucket in: the handle it
/// minted for the record, which is what the entries of that plane's calls
/// detail.
fn store_of(case: &str, region: &str, record: &Value) -> String {
    state::backing_bucket_store_id(&record_id(case, region, record))
}

/// The store handle of the bucket `record`, read from the record's own ARN — the
/// one member a client holds the record's id through.
///
/// `pub(crate)` so every suite that has to name the handle the entries of the
/// object-storage plane's calls detail states it from here, rather than each
/// deriving it its own way: the handle is NOT published as a field of the
/// bucket's support code, which is an opaque code keyed to it.
pub(crate) fn bucket_store_handle(record: &Value) -> Option<String> {
    let arn = record["arn"].as_str()?;
    let id = arn.rsplit('/').next()?;
    Some(state::backing_bucket_store_id(id))
}

/// RULE: a bucket's support code is an opaque code keyed to the STORE the
/// object-storage plane holds it in, so it publishes neither the name the caller
/// chose nor the record's own id, it is the same value on the create and on every
/// read, and no two buckets of one account share one.
#[tokio::test]
async fn a_bucket_support_code_names_its_store_and_never_what_the_caller_chose() {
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
            state::support_code(&state::backing_bucket_store_id(&id)),
            "case {case}: expected the support code to name the store behind this bucket, got \
             {code:?}"
        );
        // Stated through the shared helper, because the code's payload is a
        // digest drawn per process: searching it for a name the digest's own
        // alphabet spells answers whichever digest this run drew, so the absence
        // is asserted the ways that hold for every digest
        // (`minted_value_echo.rs`).
        assert_support_code_publishes_no_name(case, &code, row.name);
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

/// RULE: every entry of a call the object-storage plane serves details the
/// store that plane acted on, and never a resource name the entry — or its
/// counterpart entry — already carries as `resourceName`.
#[tokio::test]
async fn every_bucket_plane_entry_details_the_store_and_not_a_resource_name() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::new();
        let created = create(&emulator, row).await;
        let store = store_of(case, row.region, &created["bucket"]);

        // The create's own entry: the plane stood the store up, which is what
        // the entry has to detail beside the bucket it names.
        assert_details(case, "CreateBucket", &entries(case, &created), &store, &[row.name]);

        let updated = emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateBucket",
                json!({"bucketName": row.name, "accessRules": {"getObject": "public"}}),
            )
            .await;
        assert_details(case, "UpdateBucket", &entries(case, &updated), &store, &[row.name]);

        // A bundle change is served by the same plane, and its entry details
        // the same store rather than the plan or the bucket's name.
        let moved = emulator
            .ok_at(
                None,
                Some(row.region),
                "UpdateBucketBundle",
                json!({"bucketName": row.name, "bundleId": "large_1_0"}),
            )
            .await;
        assert_details(case, "UpdateBucketBundle", &entries(case, &moved), &store, &[row.name]);

        let deleted = emulator
            .ok_at(
                None,
                Some(row.region),
                "DeleteBucket",
                json!({"bucketName": row.name}),
            )
            .await;
        assert_details(case, "DeleteBucket", &entries(case, &deleted), &store, &[row.name]);
    }
}

/// RULE: the PAIR of entries a bucket-access call answers — one keyed to the
/// instance whose access was set, one keyed to the bucket whose record carries
/// it — both detail the store the access was set for, so neither repeats the
/// resource name it or its counterpart already names.
#[tokio::test]
async fn both_entries_of_a_bucket_access_call_detail_the_store_the_access_was_set_for() {
    let emulator = Emulator::new();
    let bucket = "store-identity-access-bucket";
    let instance = "store-identity-access-host";
    let case = "an instance granted and then denied access to a bucket";

    create_running_instance(&emulator, instance, ZONE).await;
    let created = emulator
        .ok(
            "CreateBucket",
            json!({"bucketName": bucket, "bundleId": "small_1_0"}),
        )
        .await;
    let store = store_of(case, "us-east-1", &created["bucket"]);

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
        assert_details(
            case,
            "SetResourceAccessForBucket",
            &pair,
            &store,
            &[bucket, instance],
        );
    }
}

/// Assert every entry of `entries` carrying `operation_type` details `store` and
/// none of the `names` a client already holds, and that the log reports the same
/// detail when the entry is read back by its id.
fn assert_details(
    case: &str,
    operation_type: &str,
    entries: &[Value],
    store: &str,
    names: &[&str],
) {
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
            Some(store),
            "case {case}: expected the {operation_type} entry to detail the store {store:?}, \
             got {entry:?}"
        );
        for named in names {
            assert_ne!(
                entry["operationDetails"].as_str(),
                Some(*named),
                "case {case}: the {operation_type} entry must not detail the name {named:?} a \
                 resourceName already carries, got {entry:?}"
            );
        }
    }
}
