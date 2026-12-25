// SPDX-License-Identifier: CC0-1.0

//! How a `WorkgroupName` FILTER is read by the listings of this service's own
//! records, driven over the wire against the Data API mounted beside the two
//! Redshift control planes that own the warehouses.
//!
//! ONE rule, asserted over a TABLE of inputs rather than one recorded request:
//! the two forms `WorkgroupNameString` admits ask different questions, and a
//! listing answers each on its own terms.
//!
//! 1. An Amazon Resource Name ADDRESSES a workgroup — a partition, a Region, an
//!    account and the workgroup itself — so it is dereferenced against the
//!    control plane that owns the resource before the listing is served, and one
//!    addressing no workgroup of the Region the request was signed for addresses
//!    no endpoint at all: `ValidationException` at HTTP 400 in the fixed sentence
//!    of that refusal.
//! 2. A bare NAME addresses nothing: it is the value this service records on a
//!    session and on a statement, so it selects records by that value and a name
//!    no record carries selects an EMPTY page rather than refusing the call. The
//!    same goes for a `ClusterIdentifier`, which has no ARN form at all.
//! 3. A reference that does resolve is served, and reports the records really
//!    held for the warehouse it addresses.
//!
//! The rows differ along what the rule generalises over: the OPERATION carrying
//! the filter (the session listing and the statement listing), the FORM of the
//! reference (an ARN, a bare name, a cluster identifier), the way an ARN
//! addresses its workgroup (by id, by namespace and name) and the partition and
//! Region it addresses it in, and whether the Region holds the workgroup at all.

use serde_json::{json, Value};

use super::emulator::{error_code, list, Warehouses};

/// The fixed sentence the service refuses a reference addressing no endpoint in
/// the Region with. It names neither the workgroup nor the Region that could not
/// be resolved.
const NO_ENDPOINT: &str = "Redshift endpoint doesn't exist in this region.";

/// The database both warehouses below are CREATED with, so the statements and
/// sessions of this suite run on a database their warehouse really holds and
/// what decides each answer is the REFERENCE.
const PROVISIONED_DATABASE: &str = "dev";

/// The provisioned cluster the Region holds.
const PRESENT_CLUSTER: &str = "present-cluster";

/// The serverless workgroup the Region holds.
const PRESENT_WORKGROUP: &str = "present-workgroup";

/// How long a session this suite opens is asked to stay alive, so every listing
/// below reads a session that is still live.
const KEEP_ALIVE_SECONDS: i64 = 300;

/// How long a submit waits for its statement, in the units
/// `ExecuteStatementInput$WaitTimeSeconds` models. The statement is a trivial
/// `SELECT`, so this is a generous ceiling it never reaches rather than a budget
/// under test.
const WAIT_SECONDS: i64 = 30;

/// The `Message` an error body carries, or `None` when it carries none.
fn message(response: &Value) -> Option<&str> {
    response["Message"].as_str()
}

/// One listing of this service's own records: the operation, the output member
/// its page arrives in, and the member each entry of that page is identified by.
struct Listing {
    operation: &'static str,
    member: &'static str,
    key: &'static str,
}

/// Both listings whose input models `WorkgroupName` as a FILTER over the records
/// this service keeps
/// (`smithy_query(query="operation",operation="ListSessions,ListStatements")`).
const LISTINGS: [Listing; 2] = [
    Listing {
        operation: "ListSessions",
        member: "Sessions",
        key: "SessionId",
    },
    Listing {
        operation: "ListStatements",
        member: "Statements",
        key: "Id",
    },
];

/// The two warehouses this suite resolves against — a provisioned cluster and a
/// serverless workgroup, both created with [`PROVISIONED_DATABASE`] — and the
/// workgroup's own ARN, as the control plane that owns it minted it.
async fn warehouses() -> (Warehouses, String) {
    let warehouses = Warehouses::new();
    warehouses
        .create_cluster_with_database(PRESENT_CLUSTER, Some(PROVISIONED_DATABASE))
        .await;
    let arn = warehouses
        .create_workgroup_with_database(PRESENT_WORKGROUP, Some(PROVISIONED_DATABASE))
        .await;
    (warehouses, arn)
}

/// Run one statement on `selection`'s warehouse to completion, asking to keep a
/// session alive, so that warehouse really has a statement and a session of its
/// own to report.
async fn open_record(warehouses: &Warehouses, selection: &Value) -> Value {
    let mut request = json!({
        "Database": PROVISIONED_DATABASE,
        "DbUser": "awsuser",
        "Sql": "SELECT 1",
        "SessionKeepAliveSeconds": KEEP_ALIVE_SECONDS,
        "WaitTimeSeconds": WAIT_SECONDS,
    });
    for (member, value) in selection.as_object().expect("an object of members") {
        request[member] = value.clone();
    }
    let submitted = warehouses.data_ok("ExecuteStatement", &request).await;
    assert_eq!(
        submitted["Status"], "FINISHED",
        "the statement on {selection} must run to completion, got {submitted}"
    );
    submitted
}

/// Open a record on each warehouse the Region holds, so no answer below can be
/// explained by this service holding no record at all.
async fn open_records(warehouses: &Warehouses) {
    for present in [
        json!({"ClusterIdentifier": PRESENT_CLUSTER}),
        json!({"WorkgroupName": PRESENT_WORKGROUP}),
    ] {
        open_record(warehouses, &present).await;
    }
}

/// RULE 1: a listing filtered by an ARN that addresses no workgroup of this
/// Region is refused as addressing no endpoint, whichever listing carries the
/// filter and however the ARN addresses its workgroup.
#[tokio::test]
async fn a_listing_filtered_by_an_arn_addressing_no_workgroup_is_refused() {
    let (warehouses, present_arn) = warehouses().await;
    open_records(&warehouses).await;

    // The same ARN form as the workgroup that IS there, for a workgroup id that
    // was never minted: only the id differs, so what decides the answer is the
    // resource addressed and not the shape of the reference.
    let absent_arn = present_arn.replace(
        present_arn.rsplit('/').next().unwrap_or_default(),
        "00000000-0000-4000-8000-000000000000",
    );

    // Each row is an ARN addressing a workgroup the Region does not hold. The
    // rows differ in HOW the ARN addresses its workgroup (by id, by namespace
    // and name — both forms `WorkgroupNameString`'s pattern admits) and in the
    // partition and Region it addresses it in.
    let absent: [(&str, String); 4] = [
        (
            "the ARN of a workgroup id the Region does not hold",
            absent_arn,
        ),
        (
            "an ARN addressing a workgroup by namespace and name",
            "arn:aws:redshift-serverless:us-east-1:123456789012:workgroup/absent-ns/absent-wg"
                .to_string(),
        ),
        (
            "an ARN of the GovCloud partition",
            "arn:aws-us-gov:redshift-serverless:us-gov-west-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
        ),
        (
            "an ARN of an isolated partition",
            "arn:aws-iso:redshift-serverless:us-iso-east-1:123456789012:workgroup/\
             11111111-2222-4333-8444-555555555555"
                .to_string(),
        ),
    ];

    for (case, reference) in &absent {
        for listing in &LISTINGS {
            let case = format!("{case:?} on {}", listing.operation);
            let (status, response) = warehouses
                .data(listing.operation, &json!({"WorkgroupName": reference}))
                .await;
            assert_eq!(
                status, 400,
                "case {case}: expected 400, got {status} {response}"
            );
            assert_eq!(
                error_code(&response),
                "ValidationException",
                "case {case}: expected ValidationException, got {response}"
            );
            assert_eq!(
                message(&response),
                Some(NO_ENDPOINT),
                "case {case}: expected {NO_ENDPOINT:?}, got {response}"
            );
            // Fixed text: no part of the reference reaches the message.
            assert!(
                !message(&response).unwrap_or_default().contains(reference),
                "case {case}: the message must carry no part of the reference, got {response}"
            );
        }
    }
}

/// RULE 2: a bare name — and a `ClusterIdentifier`, which has no ARN form —
/// addresses nothing, so a value no record of this service carries selects an
/// EMPTY page instead of refusing the call.
#[tokio::test]
async fn a_listing_filtered_by_a_name_no_record_carries_is_served_an_empty_page() {
    let (warehouses, _present_arn) = warehouses().await;
    open_records(&warehouses).await;

    // Each row is a filter naming a warehouse by a bare value no record of this
    // service carries. The rows differ in which member names it, in whether the
    // Region holds such a warehouse at all, and in how the value misses (never
    // created, a typo in the name of one that is there).
    let names: [(&str, Value); 4] = [
        (
            "a workgroup name the Region does not hold",
            json!({"WorkgroupName": "absent-workgroup"}),
        ),
        (
            "a typo in the name of a workgroup that is there",
            json!({"WorkgroupName": "presnt-workgroup"}),
        ),
        (
            "a cluster identifier the Region does not hold",
            json!({"ClusterIdentifier": "absent-cluster"}),
        ),
        (
            "a typo in the identifier of a cluster that is there",
            json!({"ClusterIdentifier": "presnt-cluster"}),
        ),
    ];

    for (case, filter) in &names {
        for listing in &LISTINGS {
            let case = format!("{case:?} on {}", listing.operation);
            let (status, page) = warehouses.data(listing.operation, filter).await;
            assert_eq!(status, 200, "case {case}: expected 200, got {status} {page}");
            let reported = list(&page, listing.member);
            assert!(
                reported.is_empty(),
                "case {case}: a filter no record carries must select nothing, got {page}"
            );
        }
    }
}

/// RULE 3 (the control both halves above are read against): a reference that
/// does resolve is served, and the page reports the records this service really
/// holds for the warehouse it names.
#[tokio::test]
async fn a_listing_filtered_by_a_warehouse_that_is_there_reports_its_own_records() {
    let (warehouses, present_arn) = warehouses().await;

    // Each row is a reference to a warehouse the Region holds, in one of the
    // forms it can be named in. A record is opened THROUGH each reference,
    // because this service records a statement under the reference it was
    // submitted with.
    let mut present: Vec<(&str, Value, Value)> = Vec::new();
    for (case, filter) in [
        (
            "a cluster the Region holds",
            json!({"ClusterIdentifier": PRESENT_CLUSTER}),
        ),
        (
            "a workgroup the Region holds, by name",
            json!({"WorkgroupName": PRESENT_WORKGROUP}),
        ),
        (
            "a workgroup the Region holds, by ARN",
            json!({"WorkgroupName": present_arn}),
        ),
    ] {
        let record = open_record(&warehouses, &filter).await;
        present.push((case, filter, record));
    }

    for (case, filter, record) in &present {
        for listing in &LISTINGS {
            let case = format!("{case:?} on {}", listing.operation);
            let (status, page) = warehouses.data(listing.operation, filter).await;
            assert_eq!(status, 200, "case {case}: expected 200, got {status} {page}");
            // The page is backed by the record the submit left behind on that
            // warehouse: the session the statement kept alive, and the statement
            // itself — so a served listing reports real state rather than a
            // merely tolerated filter.
            let wanted = record[listing.key].clone();
            let reported: Vec<Value> = list(&page, listing.member)
                .iter()
                .map(|entry| entry[listing.key].clone())
                .collect();
            assert!(
                reported.contains(&wanted),
                "case {case}: the warehouse's own record {wanted} must be reported, got {page}"
            );
        }
    }
}
