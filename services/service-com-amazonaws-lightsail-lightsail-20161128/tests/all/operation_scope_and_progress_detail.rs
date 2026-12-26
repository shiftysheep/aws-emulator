// SPDX-License-Identifier: CC0-1.0

//! Where an operation-log entry is LOCATED and what it DETAILS for the calls
//! whose work the service carries on after the call returns, driven over the
//! wire through the same front door a client uses.
//!
//! The rules under test:
//!
//! * `Operation$location` targets `ResourceLocation` — "the Amazon Web Services
//!   Region and Availability Zone" — of the WORK the entry records, not of the
//!   resource its `resourceName` names: a GUI (Amazon DCV) session call is
//!   served by the Region's session plane, which belongs to no one Availability
//!   Zone of the Region and spans no set of them, so its entry names the Region
//!   in both members while the virtual computer the session ran on keeps
//!   reporting its own zone.
//! * `Operation$operationDetails` is "details about the operation", a member
//!   BESIDE the `resourceName` the entry already carries. An entry whose plane
//!   reports the progress of its own work details that progress: nothing while
//!   the work is still running, and `<operationType> is now completed` once the
//!   clock has owed the entry its terminal status. The member is NEVER the
//!   resource name the entry already reports — the calls served by the
//!   object-storage plane detail the STORE they acted on, as that plane holds it
//!   (the identifier the bucket's own support code names), and name the CALL for
//!   the two that act on one of its access keys, which is no resource of the
//!   modelled `ResourceType` enum.
//!
//! The rows span what each rule generalises over: for the session, the computers
//! of `gui_session_start.rs` — four Availability Zones in four Regions, four
//! blueprint platforms, four bundle sizes and every IP address type, none of
//! which the entry's location depends on; for the bucket plane, the Region, the
//! plan and the CALL (a create and a delete of the bucket, and a create and a
//! delete of an access key of it).

use serde_json::{json, Value};

use crate::gui_session_start::{
    create_body, create_research_computer, start_session, wait_until_operation_terminal,
    wait_until_session_started, HOST, ROWS,
};
use crate::instance_lifecycle::{wait_for_state, Emulator};

/// The call that terminates a session, and the `operationType` its entry
/// carries.
const STOP_GUI_SESSION: &str = "StopGUISession";

/// The fixed text the detail of an entry whose work is DONE ends with, after the
/// kind of call that work was (`crate::state::OPERATION_COMPLETED_DETAIL`).
const COMPLETED: &str = " is now completed";

/// The detail an entry whose work is still running, or whose call had no second
/// party at all, reports (`crate::state::OPERATION_DETAILS_NONE`).
const NO_DETAIL: &str = "";

/// The one entry the response `answered` carries, whether the call answers one
/// record or a list of them.
fn only_entry(case: &str, answered: &Value) -> Value {
    let entries = answered["operations"].as_array().unwrap_or_else(|| {
        panic!("case {case}: expected an operations list, got {answered:?}")
    });
    assert_eq!(
        entries.len(),
        1,
        "case {case}: the call acts on one resource, so it logs one entry, got {answered:?}"
    );
    entries[0].clone()
}

/// The `regionName` and `availabilityZone` `entry` reports.
fn located_at(entry: &Value) -> (Option<&str>, Option<&str>) {
    (
        entry["location"]["regionName"].as_str(),
        entry["location"]["availabilityZone"].as_str(),
    )
}

// ---------------------------------------------------------------------------
// The session plane: a Region-scoped entry that reports its own progress
// ---------------------------------------------------------------------------

/// RULE: the entry a GUI-session call appends is located at the REGION the work
/// was served by — both members name the Region, whatever zone the virtual
/// computer sits in — and details the progress of that work: nothing while the
/// session is still closing, and `<operationType> is now completed` once the
/// entry has reached its terminal status.
#[tokio::test]
async fn a_gui_session_entry_names_its_region_and_details_its_progress() {
    for row in ROWS {
        let emulator = Emulator::new();
        let case = row.case;
        let name = row.name;
        create_research_computer(&emulator, row.region, create_body(row, name), name).await;
        wait_for_state(&emulator, name, "running").await;
        start_session(&emulator, row.region, name).await;
        wait_until_session_started(&emulator, row.region, name).await;

        let answered = emulator
            .ok_at(
                Some(HOST),
                Some(row.region),
                STOP_GUI_SESSION,
                json!({"resourceName": name}),
            )
            .await;
        let entry = only_entry(case, &answered);
        assert_eq!(
            located_at(&entry),
            (Some(row.region), Some(row.region)),
            "case {case}: expected the entry located at the Region {} in both members, got \
             {entry:?}",
            row.region
        );
        assert_eq!(
            (
                entry["isTerminal"].as_bool(),
                entry["operationDetails"].as_str()
            ),
            (Some(false), Some(NO_DETAIL)),
            "case {case}: the close is still running, so the entry details nothing yet, got \
             {entry:?}"
        );

        // The clock owes the close its terminal status, and the detail follows
        // it: the same entry, read back by its id, reports the completion.
        let id = entry["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an entry id, got {entry:?}"));
        let settled = wait_until_operation_terminal(&emulator, id).await;
        let completed = format!("{STOP_GUI_SESSION}{COMPLETED}");
        assert_eq!(
            settled["operationDetails"].as_str(),
            Some(completed.as_str()),
            "case {case}: expected the completed entry to detail {completed:?}, got {settled:?}"
        );
        assert_eq!(
            located_at(&settled),
            (Some(row.region), Some(row.region)),
            "case {case}: expected the settled entry still located at the Region {}, got \
             {settled:?}",
            row.region
        );

        // The computer the session ran on is zonal, and still reports its own
        // zone: it is the WORK the entry locates, not the resource.
        let instance = emulator
            .ok_at(
                Some(HOST),
                Some(row.region),
                "GetInstance",
                json!({"instanceName": name}),
            )
            .await["instance"]
            .clone();
        assert_eq!(
            (
                instance["location"]["regionName"].as_str(),
                instance["location"]["availabilityZone"].as_str()
            ),
            (Some(row.region), Some(row.availability_zone)),
            "case {case}: expected the computer itself still reported in {}, got {instance:?}",
            row.availability_zone
        );
    }
}

// ---------------------------------------------------------------------------
// The object-storage plane: an entry that never repeats its own resource name
// ---------------------------------------------------------------------------

/// One bucket row: the Region the calls are made in and the plan the bucket is
/// created on. Neither selects what an entry details.
struct BucketRow {
    case: &'static str,
    name: &'static str,
    region: &'static str,
    /// An id of the published object-storage catalog
    /// (`crate::state::BUCKET_BUNDLE_SPECS`).
    bundle_id: &'static str,
}

const BUCKET_ROWS: &[BucketRow] = &[
    BucketRow {
        case: "a bucket in us-west-2 on the smallest plan",
        name: "ops-detail-plane-bucket",
        region: "us-west-2",
        bundle_id: "small_1_0",
    },
    BucketRow {
        case: "a bucket in eu-central-1 on the middle plan",
        name: "ops-detail-plane-bucket-2",
        region: "eu-central-1",
        bundle_id: "medium_1_0",
    },
    BucketRow {
        case: "a bucket in ap-northeast-1 on the largest plan",
        name: "ops-detail-plane-bucket-3",
        region: "ap-northeast-1",
        bundle_id: "large_1_0",
    },
];

/// RULE: no entry of the object-storage plane reports the bucket name its own
/// `resourceName` already carries as its detail — a call that acts on the bucket
/// details the store that plane served it from, and the two that act on one of
/// its access keys name the call — and the log holds what each call answered.
#[tokio::test]
async fn a_bucket_plane_entry_never_details_the_bucket_its_entry_already_names() {
    for row in BUCKET_ROWS {
        let emulator = Emulator::new();
        let case = row.case;
        let created = emulator
            .ok_at(
                None,
                Some(row.region),
                "CreateBucket",
                json!({"bucketName": row.name, "bundleId": row.bundle_id}),
            )
            .await;
        // The store the plane serves this bucket from: the handle it minted for
        // the bucket's record, named through the shared helper.
        let store = crate::bucket_store_identity::bucket_store_handle(&created["bucket"])
            .unwrap_or_else(|| {
                panic!("case {case}: expected a bucket record to read the store handle off, got {created:?}")
            });
        assert_detail(&emulator, case, &only_entry(case, &created), &store, row.name).await;

        let key = emulator
            .ok_at(
                None,
                Some(row.region),
                "CreateBucketAccessKey",
                json!({"bucketName": row.name}),
            )
            .await;
        assert_detail(
            &emulator,
            case,
            &only_entry(case, &key),
            "CreateBucketAccessKey",
            row.name,
        )
        .await;
        let access_key_id = key["accessKey"]["accessKeyId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a minted access key, got {key:?}"))
            .to_string();

        let withdrawn = emulator
            .ok_at(
                None,
                Some(row.region),
                "DeleteBucketAccessKey",
                json!({"bucketName": row.name, "accessKeyId": access_key_id}),
            )
            .await;
        assert_detail(
            &emulator,
            case,
            &only_entry(case, &withdrawn),
            "DeleteBucketAccessKey",
            row.name,
        )
        .await;

        let deleted = emulator
            .ok_at(
                None,
                Some(row.region),
                "DeleteBucket",
                json!({"bucketName": row.name}),
            )
            .await;
        assert_detail(&emulator, case, &only_entry(case, &deleted), &store, row.name).await;
    }
}

/// Assert `entry` details `expected`, never the bucket `name` it is keyed to,
/// and that the log holds the same detail when the entry is read back by its id.
async fn assert_detail(
    emulator: &Emulator,
    case: &str,
    entry: &Value,
    expected: &str,
    name: &str,
) {
    let operation_type = entry["operationType"].as_str().unwrap_or_default();
    assert_eq!(
        entry["operationDetails"].as_str(),
        Some(expected),
        "case {case}: expected the {operation_type} entry to detail {expected:?}, got {entry:?}"
    );
    assert_ne!(
        entry["operationDetails"].as_str(),
        Some(name),
        "case {case}: the {operation_type} entry must not repeat the bucket its resourceName \
         already names, got {entry:?}"
    );
    let id = entry["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected an entry id, got {entry:?}"));
    let read_back = emulator
        .ok("GetOperation", json!({"operationId": id}))
        .await["operation"]
        .clone();
    assert_eq!(
        read_back["operationDetails"].as_str(),
        Some(expected),
        "case {case}: expected the log to hold the detail the {operation_type} call reported, \
         got {read_back:?}"
    );
}
