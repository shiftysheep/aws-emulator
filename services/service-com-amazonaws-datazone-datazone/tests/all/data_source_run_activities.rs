// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the two listings OVER a data source's runs:
//! `ListDataSourceRunActivities`, which reports what one run did with each data asset it
//! read, and `ListDataSourceRuns`, which reports the runs of one data source.
//!
//! Every case asserts on the HTTP answer alone, so a handler that answered from anything
//! other than the stored runs fails here. The rules these suites pin, each over a TABLE of
//! inputs:
//!
//! 1. Both listings are SCOPED by the resource the request's path addresses: a domain this
//!    store serves no record of is DENIED before any lookup, a run the domain holds no
//!    record of is that read's own 404 with the recorded sentence naming the domain and the
//!    run, and a data source the domain holds no record of is the 404 that miss is worded
//!    with.
//! 2. A run that imported nothing reports NO activity — the empty page the output's
//!    required `items` carries — and a data source nothing has run reports no run, neither
//!    being a miss. What a run that DID import reports is pinned end to end, against the
//!    source it read, in `core/router/tests/all/datazone_data_source_run_imports_glue_tables.rs`.
//! 3. The runs of one data source are reported from the store, one page at a time, filtered
//!    by the `status` the request carries; a `status` outside the modelled enum and a
//!    `nextToken` this service never issued are both refused as bad input rather than
//!    answered.

use crate::data_sources::DEFAULT_ENVIRONMENT;
use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    DATA_SOURCE_RUN_STATUS_REQUESTED, DATA_SOURCE_RUN_STATUS_SUCCESS,
};
use std::time::{Duration, Instant};

/// A GENEROUS deadline for a status the clock owes a data source run, far longer than the
/// spans the service gives one, so a loaded host still reaches it. The wait is for the
/// CONDITION; this only bounds how long it is looked for.
const RUN_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Create a data source of `project` carrying no configuration at all, which names no
/// source this emulator holds a catalog for: a run of it reads no data asset.
async fn sourceless_data_source(dz: &Emulator, domain: &str, project: &str, name: &str) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/data-sources"),
            Some(json!({
                "name": name,
                "projectIdentifier": project,
                "type": "GLUE",
                "environmentIdentifier": DEFAULT_ENVIRONMENT,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating data source {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Start one run of `data_source` and answer its identifier.
async fn start(dz: &Emulator, domain: &str, data_source: &str) -> String {
    let started = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/data-sources/{data_source}/runs"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "starting a run expected 200, got {} {:?}",
        started.status, started.body
    );
    started.s("id")
}

/// The `ListDataSourceRunActivities` answer for `run`, with the query `query` appended.
async fn activities(dz: &Emulator, domain: &str, run: &str, query: &str) -> Answer {
    let uri = format!("/v2/domains/{domain}/data-source-runs/{run}/activities{query}");
    dz.call("GET", &uri, None).await
}

/// The `ListDataSourceRuns` answer for `data_source`, with the query `query` appended.
async fn runs(dz: &Emulator, domain: &str, data_source: &str, query: &str) -> Answer {
    let uri = format!("/v2/domains/{domain}/data-sources/{data_source}/runs{query}");
    dz.call("GET", &uri, None).await
}

/// The identifiers of the runs one answer reports, in the order it reported them.
fn reported_runs(answer: &Answer) -> Vec<String> {
    answer
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Look again until `GetDataSourceRun` reports `run` as `SUCCESS` — the terminal status the
/// clock owes a run that read no source — or a generous deadline passes. Waits for the
/// CONDITION, never for a fixed time.
async fn await_terminal(dz: &Emulator, domain: &str, run: &str) -> Answer {
    let started = Instant::now();
    loop {
        let answer = dz
            .call(
                "GET",
                &format!("/v2/domains/{domain}/data-source-runs/{run}"),
                None,
            )
            .await;
        if answer.status == 200 && answer.s("status") == DATA_SOURCE_RUN_STATUS_SUCCESS {
            return answer;
        }
        assert!(
            started.elapsed() < RUN_DEADLINE,
            "run {run:?} never reached {DATA_SOURCE_RUN_STATUS_SUCCESS}: last answer {} {:?}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Identifiers no run and no data source of this store carries, each satisfying the
/// `^[a-zA-Z0-9_-]{1,36}$` pattern both `DataSourceRunId` and `DataSourceId` declare
/// (smithy_query shape="DataSourceRunId,DataSourceId") so that nothing refuses them before
/// a handler runs. The rows differ along what that pattern leaves open: the shortest and the
/// longest identifier it admits, digits only, mixed case, and a tail mixing separators.
fn absent_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest identifier the pattern admits", "a".to_string()),
        ("the longest identifier the pattern admits", "z".repeat(36)),
        ("digits only", "90210".to_string()),
        ("mixed case letters", "NoSuchRecord".to_string()),
        (
            "a mix of hyphens, underscores and digits",
            "no-such_record_3".to_string(),
        ),
    ]
}

#[tokio::test]
async fn a_run_that_imported_nothing_reports_no_activity() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-source-run-activities").await;
    let project = dz.project(&domain, "data source run activities").await;
    let source = sourceless_data_source(&dz, &domain, &project, "activities-source").await;
    let run = start(&dz, &domain, &source).await;

    // A run that has not finished importing has nothing settled to report either, and once
    // it has, the data source it ran read no data asset — so the listing is the empty page
    // the required `items` carries, at every point of the run's life and whatever page
    // bounds or status filter the request carries.
    let settled = await_terminal(&dz, &domain, &run).await;
    assert_eq!(
        settled.s("status"),
        DATA_SOURCE_RUN_STATUS_SUCCESS,
        "the run expected to have stopped, got {:?}",
        settled.body
    );
    // The rows differ along the FILTERS the operation models: none at all, each page bound,
    // and each `DataAssetActivityStatus` member an activity could carry.
    let queries = [
        ("no filter at all", String::new()),
        ("the smallest page the bound admits", "?maxResults=1".to_string()),
        ("the largest page the bound admits", "?maxResults=50".to_string()),
        (
            "a status an imported asset carries",
            "?status=SUCCEEDED_CREATED".to_string(),
        ),
        (
            "a status an asset already in the inventory carries",
            "?status=UNCHANGED".to_string(),
        ),
        ("a status a failed import carries", "?status=FAILED".to_string()),
    ];
    for (case, query) in queries {
        let answer = activities(&dz, &domain, &run, &query).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: listing the activities expected 200, got {} {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.body.get("items"),
            Some(&json!([])),
            "case {case:?}: a run that imported nothing expected no activity, got {:?}",
            answer.body
        );
        assert!(
            answer.body.get("nextToken").is_none(),
            "case {case:?}: an exhausted listing expected no nextToken, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn the_runs_of_a_data_source_are_reported_and_paged() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-source-runs-listing").await;
    let project = dz.project(&domain, "data source runs listing").await;
    let source = sourceless_data_source(&dz, &domain, &project, "runs-listing-source").await;
    // A second data source of the same project, so the listing is shown to report the runs
    // OF the data source the path addresses and not the domain's.
    let other = sourceless_data_source(&dz, &domain, &project, "runs-listing-other").await;

    // A data source nothing has run reports no run: an empty page, never a miss.
    let empty = runs(&dz, &domain, &source, "").await;
    assert_eq!(
        (empty.status, empty.body.get("items")),
        (200, Some(&json!([]))),
        "a data source nothing has run expected an empty page, got {} {:?}",
        empty.status,
        empty.body
    );

    let mut started: Vec<String> = Vec::new();
    for _ in 0..3 {
        started.push(start(&dz, &domain, &source).await);
    }
    let elsewhere = start(&dz, &domain, &other).await;

    // Every run of the data source the path addresses, in the order the store holds them,
    // and no run of the other data source.
    let listed = runs(&dz, &domain, &source, "").await;
    assert_eq!(
        reported_runs(&listed),
        started,
        "the listing expected the runs of this data source, got {:?}",
        listed.body
    );
    assert!(
        !reported_runs(&listed).contains(&elsewhere),
        "the listing expected not to report another data source's run, got {:?}",
        listed.body
    );

    // One page at a time, each resuming exactly after the run the last page ended on: the
    // rows differ along the page SIZE, which has to cover every run exactly once whatever it
    // is.
    for page_size in [1, 2, 3] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let query = match &token {
                Some(next) => format!("?maxResults={page_size}&nextToken={next}"),
                None => format!("?maxResults={page_size}"),
            };
            let page = runs(&dz, &domain, &source, &query).await;
            assert_eq!(
                page.status, 200,
                "page size {page_size}: expected 200, got {} {:?}",
                page.status, page.body
            );
            let reported = reported_runs(&page);
            assert!(
                reported.len() <= page_size,
                "page size {page_size}: a page expected at most {page_size} runs, got {:?}",
                page.body
            );
            walked.extend(reported);
            token = page
                .body
                .get("nextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, started,
            "page size {page_size}: paging expected to cover every run exactly once, got {walked:?}"
        );
    }

    // `status` narrows the result to the runs that carry it: the runs just started are
    // REQUESTED, and a status none of them is in reports nothing.
    for (case, status, expected) in [
        (
            "the status every run just started is in",
            DATA_SOURCE_RUN_STATUS_REQUESTED,
            started.clone(),
        ),
        ("a status no run of it is in", "PARTIALLY_SUCCEEDED", Vec::new()),
    ] {
        let filtered = runs(&dz, &domain, &source, &format!("?status={status}")).await;
        assert_eq!(
            filtered.status, 200,
            "case {case:?}: expected 200, got {} {:?}",
            filtered.status, filtered.body
        );
        assert_eq!(
            reported_runs(&filtered),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            filtered.body
        );
    }
}

#[tokio::test]
async fn a_listing_is_refused_for_what_the_store_does_not_hold() {
    let dz = Emulator::new();
    let domain = dz.available_domain("data-source-run-listing-miss").await;
    let project = dz.project(&domain, "data source run listing miss").await;
    let source = sourceless_data_source(&dz, &domain, &project, "listing-miss-source").await;
    let run = start(&dz, &domain, &source).await;

    // A RUN the domain holds no record of: the read's own 404, naming the domain the read
    // was scoped to and the run it addressed, both taken from the request's path.
    for (case, identifier) in absent_identifiers() {
        let answer = activities(&dz, &domain, &identifier, "").await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a 404 ResourceNotFoundException, got {} {:?} {:?}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_eq!(
            answer.s("message"),
            format!(
                "Data Source Run not found with domainId = {domain} and dataSourceRunId = \
                 {identifier}"
            ),
            "case {case:?}: expected the recorded miss, got {:?}",
            answer.body
        );
    }

    // A DATA SOURCE the domain holds no record of: the sentence that miss is worded with.
    for (case, identifier) in absent_identifiers() {
        let answer = runs(&dz, &domain, &identifier, "").await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected a 404 ResourceNotFoundException, got {} {:?} {:?}",
            answer.status,
            answer.error_code,
            answer.body
        );
        assert_eq!(
            answer.s("message"),
            format!("The DataSource doesn't exist with dataSourceId={identifier}."),
            "case {case:?}: expected the recorded miss, got {:?}",
            answer.body
        );
    }

    // Bad input both listings refuse rather than answer: a `status` outside the modelled
    // enum, and a `nextToken` this service never issued.
    let bad_input: Vec<(&str, Answer)> = vec![
        (
            "an activity status the model does not declare",
            activities(&dz, &domain, &run, "?status=NOT_A_STATUS").await,
        ),
        (
            "a run status the model does not declare",
            runs(&dz, &domain, &source, "?status=NOT_A_STATUS").await,
        ),
        (
            "a token the activities listing never issued",
            activities(&dz, &domain, &run, "?nextToken=not-a-token").await,
        ),
        (
            "a token the runs listing never issued",
            runs(&dz, &domain, &source, "?nextToken=not-a-token").await,
        ),
    ];
    for (case, answer) in bad_input {
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {} {:?} {:?}",
            answer.status,
            answer.error_code,
            answer.body
        );
    }

    // And a call scoped to a domain this store serves no record of is DENIED before any
    // lookup, so the refusal says nothing about what exists.
    for (case, scope) in [
        ("an underscore separator", "dzd_nolisting0000".to_string()),
        ("a hyphen separator", "dzd-nolisting0001".to_string()),
        ("the shortest tail the pattern admits", "dzd_l".to_string()),
    ] {
        for (operation, answer) in [
            (
                "ListDataSourceRunActivities",
                activities(&dz, &scope, &run, "").await,
            ),
            ("ListDataSourceRuns", runs(&dz, &scope, &source, "").await),
        ] {
            assert_eq!(
                (answer.status, answer.error_code.as_str()),
                (403, "AccessDeniedException"),
                "case {case:?} {operation}: expected a 403 AccessDeniedException, got {} {:?} {:?}",
                answer.status,
                answer.error_code,
                answer.body
            );
            assert_eq!(
                answer.s("message"),
                format!("User is not permitted to perform operation: {operation}"),
                "case {case:?} {operation}: expected the recorded denial, got {:?}",
                answer.body
            );
        }
    }
}
