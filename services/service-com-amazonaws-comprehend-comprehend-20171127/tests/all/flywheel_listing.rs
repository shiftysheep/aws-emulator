// SPDX-License-Identifier: CC0-1.0

//! Comprehend's `ListFlywheels`.
//!
//! RULE: a flywheel listing is a report computed from the flywheel records this
//! service persists — it enumerates them in creation order, projects each into the
//! modelled `FlywheelSummary` shape from the SAME record `DescribeFlywheel` reports,
//! narrows the set by whichever single `Filter` criterion the request set (a status
//! matched exactly, a creation-time bound read strictly), truncates the page at
//! `MaxResults` and hands back an opaque `NextToken` that resumes exactly after the
//! last flywheel on it; a `Filter` setting more than one criterion is refused, and so
//! is a `NextToken` this service never issued.
//!
//! Each suite asserts that rule over a SET of inputs rather than one call: the paging
//! rows differ along page size, the filter rows along which criterion is set and which
//! value it carries (including each published bound and one past it), and the refusal
//! rows along which criteria were combined and what the token looked like.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only
// because every call below is awaited sequentially on a current-thread runtime with
// nothing in the background.
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::FLYWHEEL_STATUS_VALUES;
use service_com_amazonaws_comprehend_comprehend_20171127::state::{
    encode_page_cursor, flywheel_arn, service_state, Flywheel,
};

use crate::comprehend_client::{error_code, error_message, Comprehend, REGION};

/// The ONE sentence this service refuses an over-specified `Filter` with
/// (`crate::state::MULTI_CRITERION_FILTER_MESSAGE`). Written out here rather than
/// imported from the service, so the suite pins the sentence instead of whatever the
/// code currently believes.
const MULTI_CRITERION_FILTER_MESSAGE: &str = "Filters, if specified, must specify exactly 1 filter.";

/// The IAM role every flywheel below grants, in the form the modelled `IamRoleArn`
/// pattern requires.
const DATA_ACCESS_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendFlywheelRole";

/// Longest a suite waits for the clock to owe a flywheel a status or its removal. A
/// flywheel walks one phase span to `ACTIVE` and one from `DELETING` to gone; this
/// leaves ample head-room on a loaded machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// The flywheels every end-to-end suite below creates, in the order it creates them.
///
/// Deliberately NOT in ARN order (`alpha`, `beta`, `delta`, `gamma` sort differently
/// from the creation order here), because the store is keyed by ARN: a listing that
/// reported the store's own key order would get these rows wrong.
const CREATED_NAMES: &[&str] = &[
    "alpha-flywheel",
    "beta-flywheel",
    "gamma-flywheel",
    "delta-flywheel",
];

/// The `CreateFlywheel` body for `name`: a flywheel that trains a NEW document
/// classification model, which is the shortest request that describes exactly one
/// model.
fn creation(name: &str) -> Value {
    json!({
        "FlywheelName": name,
        "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
        "DataLakeS3Uri": format!("s3://flywheel-listing-lake/{name}/"),
        "ModelType": "DOCUMENT_CLASSIFIER",
        "TaskConfig": {
            "LanguageCode": "en",
            "DocumentClassificationConfig": { "Mode": "MULTI_LABEL", "Labels": ["a", "b"] },
        },
    })
}

/// Create every flywheel of [`CREATED_NAMES`] and return their ARNs in creation order.
async fn create_all(comprehend: &Comprehend) -> Vec<String> {
    let mut arns = Vec::new();
    for name in CREATED_NAMES {
        let output = comprehend.ok("CreateFlywheel", &creation(name)).await;
        let arn = output["FlywheelArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: expected a FlywheelArn, got {output}"))
            .to_string();
        arns.push(arn);
    }
    arns
}

/// One `ListFlywheels` call, expecting success.
async fn list(comprehend: &Comprehend, body: &Value) -> Value {
    comprehend.ok("ListFlywheels", body).await
}

/// The `FlywheelArn` of every summary a listing answered with, in the order it
/// answered them.
fn listed_arns(output: &Value) -> Vec<String> {
    output["FlywheelSummaryList"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a FlywheelSummaryList, got {output}"))
        .iter()
        .map(|summary| {
            summary["FlywheelArn"]
                .as_str()
                .unwrap_or_else(|| panic!("expected a FlywheelArn on each summary, got {summary}"))
                .to_string()
        })
        .collect()
}

/// Poll `DescribeFlywheel` until `arn` leaves `CREATING`, returning the properties it
/// then reports.
async fn settled(comprehend: &Comprehend, case: &str, arn: &str) -> Value {
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let output = comprehend
            .ok("DescribeFlywheel", &json!({ "FlywheelArn": arn }))
            .await;
        let properties = output["FlywheelProperties"].clone();
        if properties["Status"].as_str() != Some("CREATING") {
            return properties;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the flywheel never left CREATING within {SETTLE_TIMEOUT:?}: \
             {properties}"
        );
        sleep(POLL_INTERVAL);
    }
}

/// The members `FlywheelSummary` declares, from
/// `smithy_query(query="shape",shape="FlywheelSummary")`. Every one of them is also a
/// member of `FlywheelProperties`, so a listing and a describe of the same flywheel
/// must agree on all of them.
const SUMMARY_MEMBERS: &[&str] = &[
    "FlywheelArn",
    "ActiveModelArn",
    "DataLakeS3Uri",
    "Status",
    "ModelType",
    "Message",
    "CreationTime",
    "LastModifiedTime",
    "LatestFlywheelIteration",
];

#[tokio::test]
async fn the_listing_reports_every_persisted_flywheel_in_creation_order() {
    let comprehend = Comprehend::new();

    // A listing over an empty store is an empty list, not a refusal.
    let empty = list(&comprehend, &json!({})).await;
    assert!(
        listed_arns(&empty).is_empty(),
        "case \"an empty store\": expected no flywheels, got {empty}"
    );
    assert!(
        empty["NextToken"].is_null(),
        "case \"an empty store\": expected no NextToken, got {empty}"
    );

    let created = create_all(&comprehend).await;
    // Read each flywheel to its settled status first, so the listing and the describe
    // below are compared on a record the clock is no longer owed anything on.
    for (name, arn) in CREATED_NAMES.iter().zip(&created) {
        settled(&comprehend, name, arn).await;
    }

    let output = list(&comprehend, &json!({})).await;
    assert_eq!(
        listed_arns(&output),
        created,
        "case \"every persisted flywheel\": expected creation order, got {output}"
    );
    assert!(
        output["NextToken"].is_null(),
        "case \"every persisted flywheel\": a complete page carries no NextToken, got {output}"
    );

    // Each summary is the SAME record `DescribeFlywheel` reports, member for member.
    let summaries = output["FlywheelSummaryList"]
        .as_array()
        .expect("the listing answered a list")
        .clone();
    for (index, name) in CREATED_NAMES.iter().enumerate() {
        let arn = &created[index];
        assert_eq!(
            arn,
            &flywheel_arn(REGION, name),
            "case {name:?}: expected the ARN the service's own renderer states"
        );
        let described = comprehend
            .ok("DescribeFlywheel", &json!({ "FlywheelArn": arn }))
            .await["FlywheelProperties"]
            .clone();
        let summary = &summaries[index];
        for member in SUMMARY_MEMBERS {
            assert_eq!(
                summary[member], described[member],
                "case {name:?}: expected the listing's {member} to be the described \
                 record's, got {summary} against {described}"
            );
        }
        assert!(
            FLYWHEEL_STATUS_VALUES.contains(&summary["Status"].as_str().unwrap_or_default()),
            "case {name:?}: expected a modelled FlywheelStatus, got {summary}"
        );
    }
}

#[tokio::test]
async fn a_page_is_truncated_at_max_results_and_the_token_resumes_after_it() {
    let comprehend = Comprehend::new();
    let created = create_all(&comprehend).await;

    // Page sizes below, at and above the number of flywheels the store holds, plus a
    // page size that divides it exactly.
    for page_size in [1_usize, 2, 3, created.len(), created.len() + 1] {
        let case = format!("MaxResults {page_size}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One more request than there can be pages, so a token that never clears is a
        // failure rather than a hang.
        for _ in 0..=created.len() + 1 {
            let mut body = json!({ "MaxResults": page_size });
            if let Some(cursor) = token.as_ref() {
                body["NextToken"] = json!(cursor);
            }
            let output = list(&comprehend, &body).await;
            let page = listed_arns(&output);
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page carries at most MaxResults entries, got {output}"
            );
            walked.extend(page);
            match output["NextToken"].as_str() {
                Some(next) => token = Some(next.to_string()),
                None => {
                    token = None;
                    break;
                }
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: the walk never ran out of pages, reached {walked:?}"
        );
        assert_eq!(
            walked, created,
            "case {case:?}: expected the paged walk to visit every flywheel once, in \
             creation order"
        );
    }
}

/// A fixed instant in the past, on a whole second, the seeded records below are laid
/// out from.
fn base_time() -> SystemTime {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs();
    UNIX_EPOCH + Duration::from_secs(now - 3_600)
}

/// How far apart the seeded records' creation times are laid out.
const SEED_STEP: Duration = Duration::from_secs(60);

/// The creation time of the seeded record at `index`.
fn seeded_time(index: usize) -> SystemTime {
    base_time() + SEED_STEP * u32::try_from(index).expect("a small index")
}

/// `CreationTimeBefore`/`CreationTimeAfter` as the wire carries a timestamp on this
/// service's JSON route: epoch seconds.
fn epoch_seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH)
        .expect("the instant is after the epoch")
        .as_secs_f64()
}

/// Seed one flywheel per modelled `FlywheelStatus`, each created a step apart, and
/// return their ARNs in creation order.
///
/// Seeded through `state::service_state`, exactly as a handler reaches the store, so
/// each record is the same record `DescribeFlywheel` would serve. The due instants are
/// pushed an hour out so the clock moves no status while the suite runs — which is
/// what lets a status filter be asserted without racing the lifecycle.
fn seed_one_per_status(comprehend: &Comprehend) -> Vec<String> {
    let state =
        service_state(&**comprehend.engine()).expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let mut arns = Vec::new();
    for (index, status) in FLYWHEEL_STATUS_VALUES.iter().enumerate() {
        let name = format!("seeded-{}", status.to_lowercase());
        let arn = flywheel_arn(REGION, &name);
        let seq = store.mint_flywheel_seq();
        let mut record = Flywheel::creating(
            seq,
            arn.clone(),
            name,
            DATA_ACCESS_ROLE_ARN.to_string(),
            "s3://flywheel-listing-lake/seeded/".to_string(),
            seeded_time(index),
        );
        record.status = (*status).to_string();
        record.active_due_at = SystemTime::now() + Duration::from_secs(3_600);
        store.insert_flywheel(record);
        arns.push(arn);
    }
    arns
}

#[tokio::test]
async fn the_filter_narrows_the_list_by_its_one_criterion() {
    let comprehend = Comprehend::new();
    let seeded = seed_one_per_status(&comprehend);
    let last = seeded.len() - 1;

    // (case, the Filter the request sets, the indices into `seeded` it selects).
    // The status rows cover every value of the modelled `FlywheelStatus` enum
    // (`smithy_query(query="shape",shape="FlywheelStatus")`), including ones no suite
    // of this crate cites; the time rows cover each published bound — a bound at a
    // record's own creation time, read strictly — and one past the whole range.
    let mut rows: Vec<(String, Value, Vec<usize>)> = Vec::new();
    for (index, status) in FLYWHEEL_STATUS_VALUES.iter().enumerate() {
        rows.push((
            format!("Status {status}"),
            json!({ "Status": status }),
            vec![index],
        ));
    }
    rows.push((
        "CreationTimeBefore the whole range".to_string(),
        json!({ "CreationTimeBefore": epoch_seconds(base_time()) }),
        Vec::new(),
    ));
    rows.push((
        "CreationTimeBefore the second record, read strictly".to_string(),
        json!({ "CreationTimeBefore": epoch_seconds(seeded_time(1)) }),
        vec![0],
    ));
    rows.push((
        "CreationTimeBefore past the whole range".to_string(),
        json!({ "CreationTimeBefore": epoch_seconds(seeded_time(last) + SEED_STEP) }),
        (0..=last).collect(),
    ));
    rows.push((
        "CreationTimeAfter the last record, read strictly".to_string(),
        json!({ "CreationTimeAfter": epoch_seconds(seeded_time(last)) }),
        Vec::new(),
    ));
    rows.push((
        "CreationTimeAfter the second-to-last record".to_string(),
        json!({ "CreationTimeAfter": epoch_seconds(seeded_time(last - 1)) }),
        vec![last],
    ));
    rows.push((
        "CreationTimeAfter before the whole range".to_string(),
        json!({ "CreationTimeAfter": epoch_seconds(base_time() - SEED_STEP) }),
        (0..=last).collect(),
    ));

    for (case, filter, expected_indices) in &rows {
        let expected: Vec<String> = expected_indices
            .iter()
            .map(|index| seeded[*index].clone())
            .collect();
        let output = list(&comprehend, &json!({ "Filter": filter })).await;
        assert_eq!(
            listed_arns(&output),
            expected,
            "case {case:?}: expected exactly the flywheels the filter selects, got {output}"
        );
    }

    // A filter narrows the list; it never changes it. The unfiltered listing is the
    // same before and after every row above.
    let output = list(&comprehend, &json!({})).await;
    assert_eq!(
        listed_arns(&output),
        seeded,
        "case \"after every filtered read\": a listing is a report, got {output}"
    );
}

#[tokio::test]
async fn a_filter_setting_more_than_one_criterion_is_refused() {
    let comprehend = Comprehend::new();
    seed_one_per_status(&comprehend);
    let before = epoch_seconds(seeded_time(9));
    let after = epoch_seconds(base_time());

    // The rows differ along WHICH criteria were combined, over the three members
    // `FlywheelFilter` declares.
    let rows: &[(&str, Value)] = &[
        (
            "a status and an upper time bound",
            json!({ "Status": "ACTIVE", "CreationTimeBefore": before }),
        ),
        (
            "a status and a lower time bound",
            json!({ "Status": "CREATING", "CreationTimeAfter": after }),
        ),
        (
            "both ends of a time range",
            json!({ "CreationTimeAfter": after, "CreationTimeBefore": before }),
        ),
        (
            "every criterion at once",
            json!({
                "Status": "DELETING",
                "CreationTimeAfter": after,
                "CreationTimeBefore": before,
            }),
        ),
    ];

    for (case, filter) in rows {
        let (status, response) = comprehend
            .call("ListFlywheels", &json!({ "Filter": filter }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidRequestException",
            "case {case:?}: an over-specified filter is a fault in the request, got {response}"
        );
        assert_eq!(
            error_message(&response),
            MULTI_CRITERION_FILTER_MESSAGE,
            "case {case:?}: expected the service's fixed sentence, got {response}"
        );
    }
}

#[tokio::test]
async fn a_next_token_this_service_never_issued_is_refused() {
    let comprehend = Comprehend::new();
    let created = create_all(&comprehend).await;

    // The rows differ along the FORM the token takes: not a cursor at all, a cursor of
    // the wrong width, and a well-formed cursor naming a page this service never
    // issued (zero, and a sequence past the newest flywheel).
    let rows: &[(&str, String)] = &[
        ("not a cursor at all", "next-page".to_string()),
        ("a cursor of the wrong width", "00ff".to_string()),
        ("a cursor naming the page before the first", encode_page_cursor(0)),
        (
            "a cursor past the newest flywheel",
            encode_page_cursor(u64::try_from(created.len()).expect("a small count") + 1),
        ),
    ];

    for (case, token) in rows {
        let (status, response) = comprehend
            .call("ListFlywheels", &json!({ "NextToken": token }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert_eq!(
            error_code(&response),
            "InvalidRequestException",
            "case {case:?}: expected InvalidRequestException, got {response}"
        );
    }

    // The refusals changed nothing: the whole list is still served.
    let output = list(&comprehend, &json!({})).await;
    assert_eq!(
        listed_arns(&output),
        created,
        "case \"after every refused token\": expected the list to be untouched, got {output}"
    );
}

#[tokio::test]
async fn a_deleted_flywheel_leaves_the_list_when_the_deletion_completes() {
    let comprehend = Comprehend::new();
    let created = create_all(&comprehend).await;
    let case = "a deleted flywheel";
    let deleted = created[1].clone();
    let remaining: Vec<String> = created
        .iter()
        .filter(|arn| *arn != &deleted)
        .cloned()
        .collect();

    // Deletion is asynchronous, so the flywheel is still listed — in `DELETING` —
    // until the clock owes its removal.
    settled(&comprehend, case, &deleted).await;
    comprehend
        .ok("DeleteFlywheel", &json!({ "FlywheelArn": &deleted }))
        .await;
    let output = list(&comprehend, &json!({})).await;
    assert_eq!(
        listed_arns(&output),
        created,
        "case {case:?}: a flywheel being deleted is still listed, got {output}"
    );

    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let output = list(&comprehend, &json!({})).await;
        let arns = listed_arns(&output);
        if !arns.contains(&deleted) {
            assert_eq!(
                arns, remaining,
                "case {case:?}: expected only the flywheel that was deleted to leave the \
                 list, got {output}"
            );
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the deleted flywheel never left the list within \
             {SETTLE_TIMEOUT:?}: {output}"
        );
        sleep(POLL_INTERVAL);
    }
}
