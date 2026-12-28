// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListJobs`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.ListJobs`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, so what
//! these tests exercise is what a real SDK client gets. The harness (`Emulator`,
//! `error_code`, `str_field`) is the one `inference_deployment_lifecycle` already defines
//! for this target.
//!
//! Where the case is about the listing's order, filters or paging, the jobs are put into
//! the shared store directly, through the same `crate::state::Job` record `CreateJob`
//! writes, so each fixture row's instants and statuses are exactly what the table declares
//! rather than whatever a create would mint from the wall clock. The round-trip case drives
//! `CreateJob` over the wire instead, so what the listing reports is shown to be what a
//! create actually persisted.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: the
//! category the result set is scoped to, every documented sort field and order, every
//! documented filter, the projection of each stored member into a `JobSummary`, the paging
//! walk at every page size up to past the end of the result set, and the refusals the
//! modelled constraints require.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    ComAmazonawsSagemakerSagemakerState, Job, MAX_PAGE_SIZE,
};

use super::inference_deployment_lifecycle::{error_code, str_field, Emulator, ACCOUNT};

/// The region these tests sign for, so a seeded ARN and a minted one agree — the one
/// [`Emulator::call`] signs for.
const REGION: &str = "us-east-1";

/// The instant the fixture's timestamps hang off, so every bound in a table is exact
/// rather than relative to the test's wall clock.
const EPOCH_BASE_SECS: u64 = 1_700_000_000;

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// Every member of the `JobCategory` enum.
///
/// Catalog source: `smithy_query(query="shape", shape="JobCategory")`.
const JOB_CATEGORIES: [&str; 7] = [
    "AgentRFT",
    "SyntheticDataGeneration",
    "DataQualityEvaluation",
    "AgentRFTEvaluation",
    "GenAIEvaluation",
    "GapAnalysis",
    "DataTransformation",
];

/// Every member of the `JobStatus` enum — the value set `StatusEquals` selects on.
///
/// Catalog source: `smithy_query(query="shape", shape="JobStatus")`.
const JOB_STATUSES: [&str; 7] = [
    "InProgress",
    "Completed",
    "Failed",
    "Stopping",
    "Stopped",
    "Deleting",
    "DeleteFailed",
];

/// The category the order, filter and paging fixtures are stored under, so the result set
/// under test is one category's.
const FIXTURE_CATEGORY: &str = "AgentRFT";

/// `EPOCH_BASE_SECS + offset` as the epoch-seconds number `awsJson1_1` carries a
/// `Timestamp` as.
fn epoch_secs(offset: u64) -> i64 {
    i64::try_from(EPOCH_BASE_SECS + offset).expect("the fixture's instants fit an i64")
}

/// `EPOCH_BASE_SECS + offset` as a stored instant.
fn at(offset: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(EPOCH_BASE_SECS + offset)
}

/// A job ARN of the form `CreateJob` mints
/// (`arn:aws:sagemaker:<region>:<account>:job/<JobCategory>/<JobName>`).
fn job_arn(category: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:job/{category}/{name}")
}

/// A stored job: `created` and `modified` are offsets from [`EPOCH_BASE_SECS`].
fn job(name: &str, category: &str, status: &str, created: u64, modified: u64) -> Job {
    Job {
        name: name.to_string(),
        arn: job_arn(category, name),
        category: category.to_string(),
        role_arn: ROLE_ARN.to_string(),
        config_schema_version: "1.0.0".to_string(),
        config_document: "{}".to_string(),
        tags: Vec::new(),
        status: status.to_string(),
        // A `JobSecondaryStatus` member (smithy_query shape=JobSecondaryStatus): the one a
        // job this emulator accepted carries.
        secondary_status: "Starting".to_string(),
        creation_time: at(created),
        last_modified_time: at(modified),
        // Nothing failed and no `StopJob` asked this fixture to stop, so the clock owes it
        // no move: the rows below pin the statuses a listing filters and sorts over, not the
        // schedule of a stop or of a job's own run.
        failure_reason: None,
        stop_requested_at: None,
        run: None,
    }
}

/// Put a job in the shared store, under the `JobName` it is keyed by.
fn seed(emulator: &Emulator, record: Job) {
    emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>()
        .lock()
        .jobs
        .insert(record.name.clone(), record);
}

/// The names the store holds, so a read can be shown not to change it.
fn stored_jobs(emulator: &Emulator) -> Vec<String> {
    emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>()
        .lock()
        .jobs
        .keys()
        .cloned()
        .collect()
}

/// Four jobs of [`FIXTURE_CATEGORY`] whose rows differ along name, status, creation time
/// and last-modified time (ordered the OPPOSITE way to creation time, so the two bounds
/// cannot be confused), plus one job in each of two OTHER categories, which no listing of
/// the fixture category may report.
fn seed_fixture(emulator: &Emulator) {
    for record in [
        job("alpha-one", FIXTURE_CATEGORY, "InProgress", 10, 40),
        job("beta-two", FIXTURE_CATEGORY, "Completed", 20, 30),
        job("demo-three", FIXTURE_CATEGORY, "Failed", 30, 20),
        job("demo-four", FIXTURE_CATEGORY, "Stopped", 40, 10),
        job("eval-five", "AgentRFTEvaluation", "InProgress", 25, 25),
        job("quality-six", "DataQualityEvaluation", "Deleting", 35, 35),
    ] {
        seed(emulator, record);
    }
}

/// `ListJobs` over `category` with the extra members `body` carries, requiring a 200.
async fn list(emulator: &Emulator, category: &str, body: &Value) -> Value {
    let mut request = json!({ "JobCategory": category });
    for (key, value) in body.as_object().expect("a JSON object of extra members") {
        request[key] = value.clone();
    }
    emulator.ok("ListJobs", &request).await
}

/// The `JobSummary` entries a response lists, in the order it listed them.
fn summaries(listed: &Value) -> Vec<Value> {
    listed
        .get("JobSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("JobSummaries is a required output member: {listed}"))
}

/// The `JobName`s a response lists, in the order it listed them.
fn listed_names(listed: &Value) -> Vec<String> {
    summaries(listed)
        .iter()
        .map(|summary| str_field(summary, "JobName"))
        .collect()
}

fn next_token(listed: &Value) -> Option<String> {
    listed
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// A configuration document carrying exactly `properties`, each as an empty object.
fn document_of(properties: &[String]) -> String {
    let members: Vec<String> = properties
        .iter()
        .map(|property| format!("\"{property}\":{{}}"))
        .collect();
    format!("{{{}}}", members.join(","))
}

/// The configuration a `CreateJob` of `category` must carry: the first version the service
/// publishes for it, and a document built from that very schema — both read off the
/// service's own `ListJobSchemaVersions` / `DescribeJobSchemaVersion` rather than assumed.
async fn published_configuration(emulator: &Emulator, category: &str) -> (String, String) {
    let catalogue = emulator
        .ok("ListJobSchemaVersions", &json!({ "JobCategory": category }))
        .await;
    let version = catalogue["JobConfigSchemas"]
        .as_array()
        .and_then(|schemas| schemas.first())
        .map(|summary| str_field(summary, "JobConfigSchemaVersion"))
        .unwrap_or_else(|| panic!("case {category:?}: expected a published catalogue"));
    let reported = emulator
        .ok(
            "DescribeJobSchemaVersion",
            &json!({ "JobCategory": category, "JobConfigSchemaVersion": version }),
        )
        .await;
    let schema: Value = serde_json::from_str(&str_field(&reported, "JobConfigSchema"))
        .unwrap_or_else(|error| panic!("case {category:?}: the schema must be JSON: {error}"));
    let required: Vec<String> = schema["required"]
        .as_array()
        .unwrap_or_else(|| panic!("case {category:?}: the schema must list its required set"))
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    (version, document_of(&required))
}

/// RULE: the listing reports the jobs the account holds under the `JobCategory` the request
/// names — one `JobSummary` per job, projecting what the create persisted — and no job of
/// any other category.
#[tokio::test]
async fn the_listing_reports_what_create_persisted_in_the_named_category() {
    let emulator = Emulator::new();

    // Rows are every member of the modelled `JobCategory` enum: one job created under
    // each, so a listing of one category has six other categories' jobs to leave out.
    let mut created: Vec<(&str, String, String)> = Vec::new();
    for category in JOB_CATEGORIES {
        let (version, document) = published_configuration(&emulator, category).await;
        let name = format!("job-{}", category.to_lowercase());
        let body = json!({
            "JobName": name,
            "JobCategory": category,
            "JobConfigSchemaVersion": version,
            "JobConfigDocument": document,
            "RoleArn": ROLE_ARN,
        });
        let answered = emulator.ok("CreateJob", &body).await;
        created.push((category, name, str_field(&answered, "JobArn")));
    }

    for (category, name, arn) in &created {
        let listed = list(&emulator, category, &json!({})).await;
        assert_eq!(
            listed_names(&listed),
            vec![name.clone()],
            "case {category:?}: the listing reports that category's jobs only, got {listed}"
        );
        let summary = &summaries(&listed)[0];
        // Every required member of `JobSummary`, projected from what the create stored.
        for (member, expected) in [
            ("JobArn", arn.clone()),
            ("JobName", name.clone()),
            ("JobCategory", (*category).to_string()),
            ("JobStatus", "InProgress".to_string()),
            ("JobSecondaryStatus", "Starting".to_string()),
        ] {
            assert_eq!(
                str_field(summary, member),
                expected,
                "case {category:?}: {member} must report what was stored, got {summary}"
            );
        }
        // The summary agrees with the full record the reader replays.
        let described = emulator
            .ok(
                "DescribeJob",
                &json!({ "JobName": name, "JobCategory": category }),
            )
            .await;
        for member in ["CreationTime", "LastModifiedTime"] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {category:?}: {member} must agree with DescribeJob, got {summary}"
            );
        }
        assert!(
            summary.get("EndTime").is_none(),
            "case {category:?}: a job that has not ended reports no EndTime, got {summary}"
        );
        assert!(
            next_token(&listed).is_none(),
            "case {category:?}: nothing is left, so no NextToken, got {listed}"
        );
    }
}

/// RULE: a category the account holds no job under lists nothing — the required
/// `JobSummaries` member is reported EMPTY rather than left out, and carries no token.
#[tokio::test]
async fn a_category_holding_no_job_lists_an_empty_set() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // Rows: every category the fixture stores no job under, plus one it does.
    for category in JOB_CATEGORIES {
        let expected_empty = ![FIXTURE_CATEGORY, "AgentRFTEvaluation", "DataQualityEvaluation"]
            .contains(&category);
        let listed = list(&emulator, category, &json!({})).await;
        assert_eq!(
            summaries(&listed).is_empty(),
            expected_empty,
            "case {category:?}: expected empty={expected_empty}, got {listed}"
        );
        assert!(
            next_token(&listed).is_none(),
            "case {category:?}: a complete page carries no NextToken, got {listed}"
        );
    }
}

/// RULE: the listing orders the category's jobs by the field `SortBy` names in the
/// direction `SortOrder` names, defaulting to creation time, newest first.
#[tokio::test]
async fn the_listing_orders_by_sort_by_in_sort_order() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // `SortBy` is `Name | CreationTime | Status` and `SortOrder` is
    // `Ascending | Descending` (smithy_query shape=SortBy, shape=SortOrder), so the rows
    // are every pair, plus each default: an omitted member falls back to the service's
    // documented default (`CreationTime`, `Descending`).
    let by_creation = ["alpha-one", "beta-two", "demo-three", "demo-four"];
    let by_name = ["alpha-one", "beta-two", "demo-four", "demo-three"];
    // `Status` has no documented order, so it compares the stored status string:
    // Completed < Failed < InProgress < Stopped.
    let by_status = ["beta-two", "demo-three", "alpha-one", "demo-four"];

    let rows: [(&str, Value, Vec<&str>); 8] = [
        (
            "creation-ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            by_creation.to_vec(),
        ),
        (
            "creation-descending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Descending" }),
            by_creation.iter().rev().copied().collect(),
        ),
        (
            "name-ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            by_name.to_vec(),
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            by_name.iter().rev().copied().collect(),
        ),
        (
            "status-ascending",
            json!({ "SortBy": "Status", "SortOrder": "Ascending" }),
            by_status.to_vec(),
        ),
        (
            "status-descending",
            json!({ "SortBy": "Status", "SortOrder": "Descending" }),
            by_status.iter().rev().copied().collect(),
        ),
        (
            "sort-by-only",
            json!({ "SortBy": "Name" }),
            by_name.iter().rev().copied().collect(),
        ),
        (
            "neither-member",
            json!({}),
            by_creation.iter().rev().copied().collect(),
        ),
    ];

    for (case, body, expected) in rows {
        let listed = list(&emulator, FIXTURE_CATEGORY, &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: order, got {listed}"
        );
    }
}

/// RULE: every documented filter selects on the job's own stored value, an omitted filter
/// selects every job of the category, and the time bounds are inclusive.
#[tokio::test]
async fn every_documented_filter_selects_on_the_stored_value() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // Rows cover each filter member and the axes it generalises over: the substring
    // `NameContains` matches none, one, some or all names; each creation/last-modified
    // bound exactly ON a stored instant (inclusive), one second inside it and one past the
    // whole set; and `StatusEquals` on every member of `JobStatus`, present in the fixture
    // or not. Results are compared in creation order ascending so the row states the set.
    let ascending = json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" });
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        ("no-filter", json!({}), vec![
            "alpha-one", "beta-two", "demo-three", "demo-four",
        ]),
        (
            "name-contains-some",
            json!({ "NameContains": "demo" }),
            vec!["demo-three", "demo-four"],
        ),
        (
            "name-contains-one",
            json!({ "NameContains": "alpha" }),
            vec!["alpha-one"],
        ),
        (
            "name-contains-none",
            json!({ "NameContains": "zeta" }),
            vec![],
        ),
        (
            "name-contains-all",
            json!({ "NameContains": "-" }),
            vec!["alpha-one", "beta-two", "demo-three", "demo-four"],
        ),
        (
            "creation-after-on-the-instant",
            json!({ "CreationTimeAfter": epoch_secs(20) }),
            vec!["beta-two", "demo-three", "demo-four"],
        ),
        (
            "creation-after-one-second-past-it",
            json!({ "CreationTimeAfter": epoch_secs(21) }),
            vec!["demo-three", "demo-four"],
        ),
        (
            "creation-before-on-the-instant",
            json!({ "CreationTimeBefore": epoch_secs(30) }),
            vec!["alpha-one", "beta-two", "demo-three"],
        ),
        (
            "creation-window",
            json!({ "CreationTimeAfter": epoch_secs(20), "CreationTimeBefore": epoch_secs(30) }),
            vec!["beta-two", "demo-three"],
        ),
        (
            "creation-after-the-whole-set",
            json!({ "CreationTimeAfter": epoch_secs(41) }),
            vec![],
        ),
        (
            "modified-after-on-the-instant",
            json!({ "LastModifiedTimeAfter": epoch_secs(30) }),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "modified-before-on-the-instant",
            json!({ "LastModifiedTimeBefore": epoch_secs(20) }),
            vec!["demo-three", "demo-four"],
        ),
        (
            "modified-window",
            json!({
                "LastModifiedTimeAfter": epoch_secs(20),
                "LastModifiedTimeBefore": epoch_secs(30),
            }),
            vec!["beta-two", "demo-three"],
        ),
        (
            "filters-together",
            json!({ "NameContains": "demo", "StatusEquals": "Failed" }),
            vec!["demo-three"],
        ),
    ];

    for (case, body, expected) in rows {
        let mut request = ascending.clone();
        for (key, value) in body.as_object().expect("a JSON object of extra members") {
            request[key] = value.clone();
        }
        let listed = list(&emulator, FIXTURE_CATEGORY, &request).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: selected set, got {listed}"
        );
    }

    // `StatusEquals` over every member of the modelled enum: exactly the fixture's jobs of
    // that status, and nothing for a status nothing is stored in.
    for status in JOB_STATUSES {
        let expected: Vec<&str> = match status {
            "InProgress" => vec!["alpha-one"],
            "Completed" => vec!["beta-two"],
            "Failed" => vec!["demo-three"],
            "Stopped" => vec!["demo-four"],
            _ => vec![],
        };
        let mut request = ascending.clone();
        request["StatusEquals"] = json!(status);
        let listed = list(&emulator, FIXTURE_CATEGORY, &request).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case status-equals-{status}: selected set, got {listed}"
        );
    }
}

/// RULE: the page is capped server-side, so no single call serialises the whole store
/// however large `MaxResults` is or whether the caller sends it at all — and following
/// `NextToken` walks the whole result set exactly once, at every page size.
#[tokio::test]
async fn the_page_is_capped_and_the_walk_covers_the_result_set_once() {
    let ceiling = usize::try_from(MAX_PAGE_SIZE).expect("the page ceiling is positive");
    let stored = ceiling + 7;

    let emulator = Emulator::new();
    for index in 0..stored {
        seed(
            &emulator,
            job(
                &format!("job-{index:03}"),
                FIXTURE_CATEGORY,
                "InProgress",
                index as u64,
                index as u64,
            ),
        );
    }
    // A job of another category is never part of this result set, however it is paged.
    seed(
        &emulator,
        job("other-category", "GapAnalysis", "InProgress", 1, 1),
    );

    // `MaxResults` is `range 1..100` (smithy_query ListJobsRequest), so the rows are the
    // absent member, the modelled maximum and a value below the ceiling.
    for (case, body, expected_page) in [
        ("no-max-results", json!({}), ceiling),
        ("max-results-at-the-bound", json!({ "MaxResults": 100 }), ceiling),
        ("max-results-below-the-ceiling", json!({ "MaxResults": 7 }), 7),
    ] {
        let mut request = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
        for (key, value) in body.as_object().expect("a JSON object of extra members") {
            request[key] = value.clone();
        }
        let listed = list(&emulator, FIXTURE_CATEGORY, &request).await;
        assert_eq!(
            listed_names(&listed).len(),
            expected_page,
            "case {case}: page size, got {listed}"
        );
        assert!(
            next_token(&listed).is_some(),
            "case {case}: entries remain, so a NextToken must be present, got {listed}"
        );
    }

    let ordered: Vec<String> = (0..stored).map(|index| format!("job-{index:03}")).collect();
    for page_size in [1_i64, 2, 7, 50, 100] {
        let case = format!("walk MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut body = json!({
                "MaxResults": page_size,
                "SortBy": "Name",
                "SortOrder": "Ascending",
            });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = list(&emulator, FIXTURE_CATEGORY, &body).await;
            let names = listed_names(&listed);
            assert!(
                names.len() <= ceiling.min(page_size as usize),
                "case {case}: a page must hold at most the smaller of the ceiling and the \
                 asked-for size, got {names:?}"
            );
            seen.extend(names);
            token = next_token(&listed);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, ordered,
            "case {case}: the walk must cover the ordered result exactly once"
        );
    }

    // A token that names no boundary of this result set is refused rather than silently
    // restarting the listing.
    let (status, parsed) = emulator
        .call(
            "ListJobs",
            &json!({ "JobCategory": FIXTURE_CATEGORY, "NextToken": "not-a-token" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&parsed).as_str()),
        (400, "ValidationException"),
        "case bogus-NextToken: expected 400 ValidationException, got {status} with {parsed}"
    );
}

/// RULE: listing is a report — it changes nothing, so a second identical call answers
/// identically and the store still holds exactly what it held.
#[tokio::test]
async fn listing_changes_nothing_a_later_caller_sees() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);
    let before = stored_jobs(&emulator);

    for (case, body) in [
        ("no-members", json!({})),
        ("max-results", json!({ "MaxResults": 2 })),
        (
            "filtered",
            json!({ "StatusEquals": "Completed", "SortBy": "Name" }),
        ),
    ] {
        let first = list(&emulator, FIXTURE_CATEGORY, &body).await;
        let second = list(&emulator, FIXTURE_CATEGORY, &body).await;
        assert_eq!(
            first, second,
            "case {case}: a repeated read must answer identically, got {first} then {second}"
        );
        assert_eq!(
            stored_jobs(&emulator),
            before,
            "case {case}: a read must not change the store"
        );
    }
}

/// RULE: a request outside a member's modelled constraint, or naming a value its enum does
/// not hold, is refused with HTTP 400 — never a 200 listing something, and never a 501.
#[tokio::test]
async fn requests_outside_the_modelled_constraints_are_refused() {
    let emulator = Emulator::new();
    seed_fixture(&emulator);

    // Rows: one past each published bound this operation's members state — `MaxResults`
    // range 1..100, `NameContains` len 0..63 with pattern `^[a-zA-Z0-9\-]+$` — a value
    // outside each enum, and the required `JobCategory` left out altogether.
    let cases: Vec<(&str, Value)> = vec![
        (
            "max-results-below-1",
            json!({ "JobCategory": FIXTURE_CATEGORY, "MaxResults": 0 }),
        ),
        (
            "max-results-above-100",
            json!({ "JobCategory": FIXTURE_CATEGORY, "MaxResults": 101 }),
        ),
        (
            "name-contains-past-63",
            json!({ "JobCategory": FIXTURE_CATEGORY, "NameContains": "a".repeat(64) }),
        ),
        (
            "name-contains-outside-pattern",
            json!({ "JobCategory": FIXTURE_CATEGORY, "NameContains": "bad_name" }),
        ),
        (
            "sort-by-unknown",
            json!({ "JobCategory": FIXTURE_CATEGORY, "SortBy": "EndTime" }),
        ),
        (
            "sort-order-wrong-case",
            json!({ "JobCategory": FIXTURE_CATEGORY, "SortOrder": "ascending" }),
        ),
        (
            "status-equals-unknown",
            json!({ "JobCategory": FIXTURE_CATEGORY, "StatusEquals": "Pending" }),
        ),
        (
            "status-equals-wrong-case",
            json!({ "JobCategory": FIXTURE_CATEGORY, "StatusEquals": "inprogress" }),
        ),
        ("job-category-unknown", json!({ "JobCategory": "AgentRFTTraining" })),
        ("job-category-missing", json!({})),
    ];

    for (case, body) in cases {
        let (status, parsed) = emulator.call("ListJobs", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {parsed}"
        );
    }

    // A refused request changed nothing: the fixture still lists in full.
    let listed = list(&emulator, FIXTURE_CATEGORY, &json!({})).await;
    assert_eq!(
        listed_names(&listed).len(),
        4,
        "a refused request must leave the store untouched, got {listed}"
    );
}
