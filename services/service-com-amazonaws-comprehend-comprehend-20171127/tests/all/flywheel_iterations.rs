// SPDX-License-Identifier: CC0-1.0

//! Comprehend's flywheel ITERATIONS: `StartFlywheelIteration`,
//! `DescribeFlywheelIteration`, `ListFlywheelIterationHistory` and the deletion that
//! ends a flywheel's history.
//!
//! RULE: an iteration is a record `StartFlywheelIteration` persists for ONE flywheel —
//! identified by the instant it started, in the modelled `FlywheelIterationId` form,
//! and started only for a flywheel that is `ACTIVE` and is not already running one —
//! and the two reporting operations report back exactly what was persisted plus the
//! status the clock already owed it; `ListFlywheelIterationHistory` reports the
//! iterations of the flywheel its ARN names, in start order, narrowed by the
//! creation-time filter and served one `MaxResults`-sized page at a time, and refuses
//! an ARN this service holds no flywheel for — including one whose deletion has
//! completed — with `ResourceNotFoundException`.
//!
//! Each suite asserts those rules over a SET of inputs: the start rows differ along
//! the model the flywheel trains and whether it already holds one; the filter rows
//! along which end of the creation-time range is set; the paging rows along the page
//! size, from one record per page to more than the history holds; and the refusal rows
//! along what is missing — the flywheel, the iteration id, the Region, or a flywheel
//! ready to run an iteration at all.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only
// because every call below is awaited sequentially on a current-thread runtime with
// nothing in the background.
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::FLYWHEEL_ITERATION_STATUS_VALUES;
use service_com_amazonaws_comprehend_comprehend_20171127::state::{
    flywheel_arn, flywheel_iteration_id, service_state, Flywheel, FlywheelIteration,
};

use crate::comprehend_client::{error_code, error_message, Comprehend, ACCOUNT_ID, REGION};

/// The ONE sentence a `ResourceNotFoundException` carries for a resource in general
/// (`crate::state::RESOURCE_NOT_FOUND_MESSAGE`). Written out here rather than imported
/// from the service, so the suite pins the sentence instead of whatever the code
/// currently believes.
const RESOURCE_NOT_FOUND_MESSAGE: &str = "RESOURCE_NOT_FOUND: Could not find specified resource.";

/// The HTTP status this frontend serves a modelled CLIENT error with, whichever status
/// the model's own `@httpError` trait states: this emulator's front door answers every
/// modelled client refusal with 400 (`not_found_refusals.rs`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// Longest a suite waits for the clock to owe a flywheel or an iteration its settled
/// status. Every phase span in `crate::state` is one `LIFECYCLE_PHASE_SPAN`; this
/// leaves ample head-room on a loaded machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(60);

/// Far enough ahead that nothing the clock owes a SEEDED record falls due while the
/// suite runs, so a seeded status is the status every call below reads.
const WELL_AFTER_THE_SUITE: Duration = Duration::from_secs(3_600);

/// The IAM role every creation below grants the flywheel, in the form the modelled
/// `IamRoleArn` pattern requires.
const DATA_ACCESS_ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendFlywheelRole";

/// A fixed instant in the past, on a whole second, the seeded iteration creation times
/// are laid out from.
fn base_time() -> SystemTime {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs();
    UNIX_EPOCH + Duration::from_secs(now - 3_600)
}

/// The epoch seconds an `awsJson1_1` request carries a timestamp as.
fn epoch_seconds(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(UNIX_EPOCH)
            .expect("the instant is after the epoch")
            .as_secs(),
    )
    .expect("the instant fits an i64")
}

/// The body that creates a flywheel for a new model of `model_type`.
fn creation(name: &str, model_type: &str) -> Value {
    let task_config = if model_type == "ENTITY_RECOGNIZER" {
        json!({
            "LanguageCode": "en",
            "EntityRecognitionConfig": {
                "EntityTypes": [{ "Type": "DEVICE" }],
            },
        })
    } else {
        json!({
            "LanguageCode": "en",
            "DocumentClassificationConfig": { "Mode": "MULTI_CLASS" },
        })
    };
    json!({
        "FlywheelName": name,
        "DataAccessRoleArn": DATA_ACCESS_ROLE_ARN,
        "DataLakeS3Uri": format!("s3://flywheel-lake/{name}/"),
        "ModelType": model_type,
        "TaskConfig": task_config,
    })
}

/// Create a flywheel through the API and return its ARN.
async fn create(comprehend: &Comprehend, case: &str, body: &Value) -> String {
    let output = comprehend.ok("CreateFlywheel", body).await;
    output["FlywheelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a FlywheelArn, got {output}"))
        .to_string()
}

/// The properties `DescribeFlywheel` reports for `arn`.
async fn describe_flywheel(comprehend: &Comprehend, arn: &str) -> Value {
    let output = comprehend
        .ok("DescribeFlywheel", &json!({ "FlywheelArn": arn }))
        .await;
    output["FlywheelProperties"].clone()
}

/// A string member of a reported properties block.
fn member_str(properties: &Value, member: &str) -> Option<String> {
    properties
        .get(member)
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Poll `DescribeFlywheel` until the flywheel is `ACTIVE`, so an iteration can be
/// started on it. Waits for the CONDITION, never for a fixed time.
async fn active(comprehend: &Comprehend, case: &str, arn: &str) {
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let properties = describe_flywheel(comprehend, arn).await;
        if member_str(&properties, "Status").as_deref() == Some("ACTIVE") {
            return;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the flywheel never became ACTIVE within {SETTLE_TIMEOUT:?}: \
             {properties}"
        );
        sleep(Duration::from_millis(40));
    }
}

/// Seed a flywheel in `status` directly in the store and hand back its ARN.
///
/// Seeded through `state::service_state`, exactly as a handler reaches the store, so
/// the record every call below reads is the one `DescribeFlywheel` would serve. The
/// due instants are pushed well past the suite, so a seeded status does not move
/// while the suite runs.
fn seed_flywheel(comprehend: &Comprehend, name: &str, status: &str) -> String {
    let arn = flywheel_arn(REGION, name);
    let state = service_state(&**comprehend.engine())
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let seq = store.mint_flywheel_seq();
    let mut record = Flywheel::creating(
        seq,
        arn.clone(),
        name.to_string(),
        DATA_ACCESS_ROLE_ARN.to_string(),
        format!("s3://flywheel-lake/{name}/"),
        base_time(),
    );
    record.status = status.to_string();
    record.active_due_at = SystemTime::now() + WELL_AFTER_THE_SUITE;
    store.insert_flywheel(record);
    arn
}

/// Seed one iteration of `flywheel_arn`, created at `created_at` and holding `status`,
/// and hand back the `FlywheelIterationId` it carries.
///
/// Seeded for the same reason as [`seed_flywheel`]: a history spanning several
/// creation instants is what the filter and the paging rules are ABOUT, and the clock
/// cannot be asked to lay one out while a test watches. The terminal instant is pushed
/// past the suite, so a seeded status does not move either.
fn seed_iteration(
    comprehend: &Comprehend,
    flywheel: &str,
    created_at: SystemTime,
    status: &str,
) -> String {
    let iteration_id = flywheel_iteration_id(created_at);
    let state = service_state(&**comprehend.engine())
        .expect("the shared engine carries this service's store");
    let mut store = state.lock();
    let seq = store.mint_flywheel_iteration_seq();
    let mut record = FlywheelIteration::training(
        seq,
        flywheel.to_string(),
        iteration_id.clone(),
        created_at,
        "COMPLETED".to_string(),
        None,
    );
    record.status = status.to_string();
    record.terminal_due_at = SystemTime::now() + WELL_AFTER_THE_SUITE;
    if status != "TRAINING" {
        record.end_time = Some(created_at + Duration::from_secs(60));
    }
    store.insert_flywheel_iteration(record);
    iteration_id
}

/// The `FlywheelIterationId`s `ListFlywheelIterationHistory` reports for `body`, in the
/// order it reported them, together with the `NextToken` it answered with.
async fn history_page(comprehend: &Comprehend, body: &Value) -> (Vec<String>, Option<String>) {
    let output = comprehend.ok("ListFlywheelIterationHistory", body).await;
    let ids = output["FlywheelIterationPropertiesList"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a FlywheelIterationPropertiesList, got {output}"))
        .iter()
        .map(|properties| {
            member_str(properties, "FlywheelIterationId")
                .unwrap_or_else(|| panic!("expected an iteration id, got {properties}"))
        })
        .collect();
    let next_token = member_str(&output, "NextToken");
    (ids, next_token)
}

/// Every iteration `ListFlywheelIterationHistory` reports for `arn`, in one page.
async fn history(comprehend: &Comprehend, arn: &str) -> Vec<String> {
    history_page(comprehend, &json!({ "FlywheelArn": arn })).await.0
}

/// A started iteration is persisted and reported back by BOTH readers, with the
/// identity, the flywheel and the evaluated model the start derived — and the flywheel
/// itself then names it as its latest iteration.
#[tokio::test]
async fn a_started_iteration_is_persisted_and_reported_by_both_readers() {
    let comprehend = Comprehend::new();

    // (case, flywheel name, the model type the flywheel trains) — the rows differ
    // along the model an iteration would train, which is what an iteration is for.
    let cases: &[(&str, &str, &str)] = &[
        (
            "a flywheel for a new classification model",
            "iteration-classifier",
            "DOCUMENT_CLASSIFIER",
        ),
        (
            "a flywheel for a new entity recognition model",
            "iteration-recognizer",
            "ENTITY_RECOGNIZER",
        ),
    ];

    // Create every flywheel first, so the spans the clock owes them run together
    // rather than one after another.
    let mut created = Vec::new();
    for (case, name, model_type) in cases {
        created.push((case, create(&comprehend, case, &creation(name, model_type)).await));
    }

    for (case, arn) in created {
        active(&comprehend, case, &arn).await;

        let started = comprehend
            .ok("StartFlywheelIteration", &json!({ "FlywheelArn": &arn }))
            .await;
        assert_eq!(
            member_str(&started, "FlywheelArn").as_deref(),
            Some(arn.as_str()),
            "case {case:?}: expected the start to answer the flywheel it ran for, got {started}"
        );
        let iteration_id = member_str(&started, "FlywheelIterationId")
            .unwrap_or_else(|| panic!("case {case:?}: expected a FlywheelIterationId, got {started}"));

        // The modelled `FlywheelIterationId` pattern is `^[0-9]{8}T[0-9]{6}Z$`: the
        // instant the iteration started, to the second, in the basic ISO-8601 form.
        let (date, rest) = iteration_id
            .split_once('T')
            .unwrap_or_else(|| panic!("case {case:?}: expected <date>T<time>Z, got {iteration_id:?}"));
        let time = rest
            .strip_suffix('Z')
            .unwrap_or_else(|| panic!("case {case:?}: expected a trailing Z, got {iteration_id:?}"));
        assert!(
            date.len() == 8
                && time.len() == 6
                && date.chars().chain(time.chars()).all(|c| c.is_ascii_digit()),
            "case {case:?}: expected eight date digits and six time digits, got {iteration_id:?}"
        );

        let described = comprehend
            .ok(
                "DescribeFlywheelIteration",
                &json!({ "FlywheelArn": &arn, "FlywheelIterationId": &iteration_id }),
            )
            .await;
        let properties = described["FlywheelIterationProperties"].clone();
        assert_eq!(
            (
                member_str(&properties, "FlywheelArn"),
                member_str(&properties, "FlywheelIterationId"),
            ),
            (Some(arn.clone()), Some(iteration_id.clone())),
            "case {case:?}: expected the iteration the start minted, got {properties}"
        );
        assert!(
            FLYWHEEL_ITERATION_STATUS_VALUES
                .contains(&member_str(&properties, "Status").unwrap_or_default().as_str()),
            "case {case:?}: expected a modelled FlywheelIterationStatus, got {properties}"
        );
        assert!(
            properties["CreationTime"].is_number(),
            "case {case:?}: expected the instant the iteration started, got {properties}"
        );
        // A flywheel whose first model version is yet to be trained has no active model
        // version for an iteration to have evaluated.
        assert!(
            properties["EvaluatedModelArn"].is_null(),
            "case {case:?}: expected no evaluated model for a flywheel that holds none, got \
             {properties}"
        );

        // The one iteration the flywheel has run is its history, and the flywheel names
        // it as its latest.
        assert_eq!(
            history(&comprehend, &arn).await,
            vec![iteration_id.clone()],
            "case {case:?}: expected the started iteration to be the flywheel's history"
        );
        assert_eq!(
            member_str(&describe_flywheel(&comprehend, &arn).await, "LatestFlywheelIteration"),
            Some(iteration_id),
            "case {case:?}: expected the flywheel to name the iteration it just started"
        );
    }
}

/// The clock owes a started iteration a terminal status, and the iteration reports no
/// trained model version, because this emulator trained none: a completion carrying a
/// model nothing trained would be a model no reader could resolve. A read reports the
/// status the iteration already had rather than advancing it.
#[tokio::test]
async fn a_started_iteration_settles_into_a_terminal_status_reporting_no_trained_model() {
    let comprehend = Comprehend::new();
    let case = "an iteration of a flywheel for a new classification model";
    let arn = create(
        &comprehend,
        case,
        &creation("settling-flywheel", "DOCUMENT_CLASSIFIER"),
    )
    .await;
    active(&comprehend, case, &arn).await;

    let started = comprehend
        .ok("StartFlywheelIteration", &json!({ "FlywheelArn": &arn }))
        .await;
    let iteration_id =
        member_str(&started, "FlywheelIterationId").expect("the start answers an iteration id");
    let request = json!({ "FlywheelArn": &arn, "FlywheelIterationId": &iteration_id });

    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    let settled = loop {
        let described = comprehend.ok("DescribeFlywheelIteration", &request).await;
        let properties = described["FlywheelIterationProperties"].clone();
        if member_str(&properties, "Status").as_deref() != Some("TRAINING") {
            break properties;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the iteration never left TRAINING within {SETTLE_TIMEOUT:?}: \
             {properties}"
        );
        sleep(Duration::from_millis(40));
    };

    assert_eq!(
        member_str(&settled, "Status").as_deref(),
        Some("FAILED"),
        "case {case:?}: expected an iteration that trained nothing to end FAILED, got {settled}"
    );
    assert!(
        member_str(&settled, "Message").is_some_and(|message| !message.is_empty()),
        "case {case:?}: expected the terminal status to carry its reason, got {settled}"
    );
    assert!(
        settled["TrainedModelArn"].is_null() && settled["TrainedModelMetrics"].is_null(),
        "case {case:?}: expected no trained model version to be reported, got {settled}"
    );
    assert!(
        settled["EndTime"].is_number(),
        "case {case:?}: expected the instant the iteration ended, got {settled}"
    );

    // A read does not move the resource on: the same read answers the same thing.
    let again = comprehend.ok("DescribeFlywheelIteration", &request).await;
    assert_eq!(
        again["FlywheelIterationProperties"], settled,
        "case {case:?}: expected a repeated read to report exactly what the first one did"
    );
    // And the history reports the same record the reader does.
    let listed = comprehend
        .ok(
            "ListFlywheelIterationHistory",
            &json!({ "FlywheelArn": &arn }),
        )
        .await;
    assert_eq!(
        listed["FlywheelIterationPropertiesList"],
        json!([settled]),
        "case {case:?}: expected the history to report the same iteration the reader does"
    );
}

/// The history is the history OF one flywheel: it reports that flywheel's own
/// iterations, in start order, and nothing another flywheel ran.
#[tokio::test]
async fn the_history_reports_the_iterations_of_the_flywheel_it_names() {
    let comprehend = Comprehend::new();
    let first = seed_flywheel(&comprehend, "history-first", "ACTIVE");
    let second = seed_flywheel(&comprehend, "history-second", "ACTIVE");

    // Seeded oldest-first on the first flywheel, with one iteration of the second
    // flywheel interleaved between them, so an implementation that ignored the ARN
    // would answer a different list.
    let oldest = seed_iteration(&comprehend, &first, base_time(), "COMPLETED");
    let other = seed_iteration(
        &comprehend,
        &second,
        base_time() + Duration::from_secs(30),
        "FAILED",
    );
    let newest = seed_iteration(
        &comprehend,
        &first,
        base_time() + Duration::from_secs(60),
        "TRAINING",
    );

    assert_eq!(
        history(&comprehend, &first).await,
        vec![oldest, newest],
        "case \"the first flywheel\": expected its own two iterations, oldest start first"
    );
    assert_eq!(
        history(&comprehend, &second).await,
        vec![other],
        "case \"the second flywheel\": expected only the iteration it ran"
    );

    // A flywheel that has run no iteration has an empty history, which is a different
    // answer from a flywheel this service does not hold.
    let untouched = seed_flywheel(&comprehend, "history-untouched", "ACTIVE");
    assert!(
        history(&comprehend, &untouched).await.is_empty(),
        "case \"a flywheel that has run no iteration\": expected an empty history"
    );
}

/// `FlywheelIterationFilter` narrows the history on creation time, and its two members
/// are the two ends of one range, read strictly.
#[tokio::test]
async fn the_history_filter_narrows_on_creation_time() {
    let comprehend = Comprehend::new();
    let arn = seed_flywheel(&comprehend, "filtered-history", "ACTIVE");

    // Four iterations a minute apart, so every bound below falls between two of them.
    let instants: Vec<SystemTime> = (0..4)
        .map(|index| base_time() + Duration::from_secs(60 * index))
        .collect();
    let ids: Vec<String> = instants
        .iter()
        .map(|created_at| seed_iteration(&comprehend, &arn, *created_at, "COMPLETED"))
        .collect();

    // (case, the Filter the request carries, the iterations it selects) — the rows
    // differ along which end of the range is set, and include each bound landing ON an
    // iteration's own creation instant, which is outside a strictly-read bound.
    let cases: Vec<(&str, Value, Vec<String>)> = vec![
        ("no filter at all", json!({}), ids.clone()),
        (
            "created after the first iteration",
            json!({ "CreationTimeAfter": epoch_seconds(instants[0]) }),
            ids[1..].to_vec(),
        ),
        (
            "created before the last iteration",
            json!({ "CreationTimeBefore": epoch_seconds(instants[3]) }),
            ids[..3].to_vec(),
        ),
        (
            "created inside a range with both ends set",
            json!({
                "CreationTimeAfter": epoch_seconds(instants[0]),
                "CreationTimeBefore": epoch_seconds(instants[3]),
            }),
            ids[1..3].to_vec(),
        ),
        (
            "created after the newest iteration",
            json!({ "CreationTimeAfter": epoch_seconds(instants[3]) }),
            Vec::new(),
        ),
        (
            "created before the oldest iteration",
            json!({ "CreationTimeBefore": epoch_seconds(instants[0]) }),
            Vec::new(),
        ),
        (
            "a range that selects nothing because its ends cross",
            json!({
                "CreationTimeAfter": epoch_seconds(instants[3]),
                "CreationTimeBefore": epoch_seconds(instants[0]),
            }),
            Vec::new(),
        ),
    ];

    for (case, filter, expected) in cases {
        let mut body = json!({ "FlywheelArn": &arn });
        if filter != json!({}) {
            body["Filter"] = filter;
        }
        let (reported, next_token) = history_page(&comprehend, &body).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the iterations the filter selects, got {reported:?}"
        );
        assert_eq!(
            next_token, None,
            "case {case:?}: expected no further page, got {next_token:?}"
        );
    }
}

/// `MaxResults` bounds the page and `NextToken` resumes after it, so walking the pages
/// reports every iteration exactly once, in the one order the history is served in.
#[tokio::test]
async fn the_history_pages_on_max_results() {
    let comprehend = Comprehend::new();
    let arn = seed_flywheel(&comprehend, "paged-history", "ACTIVE");
    let ids: Vec<String> = (0..5)
        .map(|index| {
            seed_iteration(
                &comprehend,
                &arn,
                base_time() + Duration::from_secs(60 * index),
                "COMPLETED",
            )
        })
        .collect();

    // (case, the MaxResults the request carries) — from one record per page, through
    // sizes that divide the history evenly and unevenly, to more than it holds.
    let cases: &[(&str, i64)] = &[
        ("one iteration per page", 1),
        ("a page that divides the history evenly", 5),
        ("a page that leaves a remainder", 2),
        ("a page larger than the history", 500),
    ];

    for (case, max_results) in cases {
        let mut walked: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({ "FlywheelArn": &arn, "MaxResults": max_results });
            if let Some(token) = next_token.as_ref() {
                body["NextToken"] = json!(token);
            }
            let (page, token) = history_page(&comprehend, &body).await;
            assert!(
                page.len() <= usize::try_from(*max_results).expect("the page size fits a usize"),
                "case {case:?}: expected at most {max_results} iterations in a page, got {page:?}"
            );
            walked.extend(page);
            pages += 1;
            assert!(
                pages <= ids.len() + 1,
                "case {case:?}: the walk did not end after {pages} pages, got {walked:?}"
            );
            match token {
                Some(token) => next_token = Some(token),
                None => break,
            }
        }
        assert_eq!(
            walked, ids,
            "case {case:?}: expected the whole history exactly once, in start order"
        );
    }

    // A `NextToken` this service never issued names no page, so it is refused rather
    // than read as "from the beginning".
    let (status, refusal) = comprehend
        .call(
            "ListFlywheelIterationHistory",
            &json!({ "FlywheelArn": &arn, "NextToken": "not-a-token" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refusal).as_str()),
        (CLIENT_ERROR_STATUS, "InvalidRequestException"),
        "case \"a token this service never issued\": expected it to be refused, got {refusal}"
    );
}

/// Both iteration readers refuse what this service does not hold: a flywheel nobody
/// created, an iteration id a flywheel has not run, and an ARN naming another Region.
#[tokio::test]
async fn the_iteration_readers_refuse_what_this_service_does_not_hold() {
    let comprehend = Comprehend::new();
    let arn = seed_flywheel(&comprehend, "refusal-flywheel", "ACTIVE");
    let ran = seed_iteration(&comprehend, &arn, base_time(), "COMPLETED");
    let unknown_flywheel = flywheel_arn(REGION, "no-such-flywheel");
    let other_region = format!("arn:aws:comprehend:us-east-2:{ACCOUNT_ID}:flywheel/refusal-flywheel");

    // (case, operation, body, expected error code) — the rows differ along WHICH half
    // of the request names nothing: the flywheel, the iteration, or the Region.
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a history of a flywheel nobody created",
            "ListFlywheelIterationHistory",
            json!({ "FlywheelArn": &unknown_flywheel }),
            "ResourceNotFoundException",
        ),
        (
            "an iteration of a flywheel nobody created",
            "DescribeFlywheelIteration",
            json!({ "FlywheelArn": &unknown_flywheel, "FlywheelIterationId": &ran }),
            "ResourceNotFoundException",
        ),
        (
            "an iteration id this flywheel has not run",
            "DescribeFlywheelIteration",
            json!({ "FlywheelArn": &arn, "FlywheelIterationId": "19700101T000000Z" }),
            "ResourceNotFoundException",
        ),
        (
            "a history asked of another Region's ARN",
            "ListFlywheelIterationHistory",
            json!({ "FlywheelArn": &other_region }),
            "InvalidRequestException",
        ),
        (
            "an iteration asked of another Region's ARN",
            "DescribeFlywheelIteration",
            json!({ "FlywheelArn": &other_region, "FlywheelIterationId": &ran }),
            "InvalidRequestException",
        ),
    ];

    for (case, operation, body, expected_code) in cases {
        let (status, refusal) = comprehend.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&refusal).as_str()),
            (CLIENT_ERROR_STATUS, expected_code),
            "case {case:?}: expected {expected_code}, got {refusal}"
        );
        if expected_code == "ResourceNotFoundException" {
            assert_eq!(
                error_message(&refusal),
                RESOURCE_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the service's not-found sentence, got {refusal}"
            );
        }
    }

    // The iteration this service DOES hold is still reported.
    assert_eq!(
        history(&comprehend, &arn).await,
        vec![ran],
        "case \"the iteration this flywheel ran\": expected it to still be reported"
    );
}

/// An iteration is started only for a flywheel that can run one, and a retry under one
/// `ClientRequestToken` resolves to the iteration it already started.
#[tokio::test]
async fn starting_an_iteration_is_refused_unless_the_flywheel_can_run_one() {
    let comprehend = Comprehend::new();
    let creating = seed_flywheel(&comprehend, "still-creating", "CREATING");
    let busy = seed_flywheel(&comprehend, "already-iterating", "ACTIVE");
    seed_iteration(&comprehend, &busy, base_time(), "TRAINING");

    // (case, the ARN the start names, expected error code) — the rows differ along WHY
    // the flywheel cannot run an iteration now.
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "a flywheel nobody created",
            flywheel_arn(REGION, "no-such-flywheel"),
            "ResourceNotFoundException",
        ),
        (
            "a flywheel still being created",
            creating,
            "ResourceInUseException",
        ),
        (
            "a flywheel already running an iteration",
            busy.clone(),
            "ResourceInUseException",
        ),
    ];

    for (case, arn, expected_code) in cases {
        let (status, refusal) = comprehend
            .call("StartFlywheelIteration", &json!({ "FlywheelArn": arn }))
            .await;
        assert_eq!(
            (status, error_code(&refusal).as_str()),
            (CLIENT_ERROR_STATUS, expected_code),
            "case {case:?}: expected {expected_code}, got {refusal}"
        );
    }

    // The refused starts persisted nothing: the busy flywheel still has exactly the one
    // iteration it was running.
    assert_eq!(
        history(&comprehend, &busy).await.len(),
        1,
        "case \"a flywheel already running an iteration\": expected the refused start to have \
         persisted nothing"
    );

    // One token names one iteration, however often the start is retried.
    let ready = seed_flywheel(&comprehend, "retried-start", "ACTIVE");
    let body = json!({ "FlywheelArn": &ready, "ClientRequestToken": "one-token" });
    let first = comprehend.ok("StartFlywheelIteration", &body).await;
    let again = comprehend.ok("StartFlywheelIteration", &body).await;
    assert_eq!(
        member_str(&first, "FlywheelIterationId"),
        member_str(&again, "FlywheelIterationId"),
        "case \"retries under one token\": expected the retry to resolve to the iteration the \
         first start created, got {again}"
    );
    assert_eq!(
        history(&comprehend, &ready).await.len(),
        1,
        "case \"retries under one token\": expected one iteration to have been started"
    );
}

/// A flywheel's iteration history belongs to the flywheel: once a deletion has
/// completed, the flywheel resolves to nothing and so does its history.
#[tokio::test]
async fn a_deleted_flywheels_history_is_refused_once_the_deletion_completes() {
    let comprehend = Comprehend::new();
    let case = "a deleted flywheel";
    let arn = create(
        &comprehend,
        case,
        &creation("deleted-flywheel", "DOCUMENT_CLASSIFIER"),
    )
    .await;
    active(&comprehend, case, &arn).await;
    let iteration_id = member_str(
        &comprehend
            .ok("StartFlywheelIteration", &json!({ "FlywheelArn": &arn }))
            .await,
        "FlywheelIterationId",
    )
    .expect("the start answers an iteration id");

    // The deletion is asynchronous: the flywheel goes DELETING and is removed once the
    // clock owes it, so the history is still served while it is winding down.
    comprehend
        .ok("DeleteFlywheel", &json!({ "FlywheelArn": &arn }))
        .await;
    assert_eq!(
        member_str(&describe_flywheel(&comprehend, &arn).await, "Status").as_deref(),
        Some("DELETING"),
        "case {case:?}: expected the deletion to put the flywheel into DELETING"
    );

    // Wait for the CONDITION — the flywheel no longer resolving — rather than for a
    // fixed time.
    let deadline = SystemTime::now() + SETTLE_TIMEOUT;
    loop {
        let (status, body) = comprehend
            .call("DescribeFlywheel", &json!({ "FlywheelArn": &arn }))
            .await;
        if status != 200 {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (CLIENT_ERROR_STATUS, "ResourceNotFoundException"),
                "case {case:?}: expected the removed flywheel to be refused as not found, got \
                 {body}"
            );
            break;
        }
        assert!(
            SystemTime::now() < deadline,
            "case {case:?}: the flywheel was never removed within {SETTLE_TIMEOUT:?}: {body}"
        );
        sleep(Duration::from_millis(40));
    }

    // (case, operation, the body it carries) — every iteration operation of a flywheel
    // that no longer exists answers the same not-found.
    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "the history of a deleted flywheel",
            "ListFlywheelIterationHistory",
            json!({ "FlywheelArn": &arn }),
        ),
        (
            "an iteration of a deleted flywheel",
            "DescribeFlywheelIteration",
            json!({ "FlywheelArn": &arn, "FlywheelIterationId": &iteration_id }),
        ),
        (
            "a new iteration of a deleted flywheel",
            "StartFlywheelIteration",
            json!({ "FlywheelArn": &arn }),
        ),
        (
            "a second deletion of a deleted flywheel",
            "DeleteFlywheel",
            json!({ "FlywheelArn": &arn }),
        ),
    ];

    for (case, operation, body) in cases {
        let (status, refusal) = comprehend.call(operation, &body).await;
        assert_eq!(
            (
                status,
                error_code(&refusal).as_str(),
                error_message(&refusal)
            ),
            (
                CLIENT_ERROR_STATUS,
                "ResourceNotFoundException",
                RESOURCE_NOT_FOUND_MESSAGE.to_string()
            ),
            "case {case:?}: expected the deleted flywheel to be refused as not found, got {refusal}"
        );
    }
}
