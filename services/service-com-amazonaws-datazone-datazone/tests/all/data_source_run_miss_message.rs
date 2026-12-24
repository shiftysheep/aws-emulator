// SPDX-License-Identifier: CC0-1.0

//! The sentence `GetDataSourceRun` states for a run the domain holds no record of.
//!
//! The RULE under test: the read's `ResourceNotFoundException` (HTTP 404) names the DOMAIN
//! the read was scoped to and the RUN it addressed, both taken verbatim from the request's
//! path, in the fixed template AWS words that miss with. Nothing else about the request, the
//! caller or the store appears in it, so the message is built from the request rather than
//! being one recorded sentence.
//!
//! The rows span what the rule generalises over: the FORM of the run identifier (the
//! shortest and the longest `DataSourceRunId`'s modelled pattern admits, digits only, mixed
//! case, a mix of hyphens and underscores), the DOMAIN the read is scoped to (two of them,
//! so both variable parts move with the request), and a run that exists in ANOTHER domain —
//! not found through this one, and named by the identifiers THIS request carried.

use crate::data_sources::DEFAULT_ENVIRONMENT;
use crate::harness::{Answer, Emulator};
use serde_json::json;

/// The `GetDataSourceRun` read of `run` through `domain`.
async fn get_run(dz: &Emulator, domain: &str, run: &str) -> Answer {
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/data-source-runs/{run}"),
        None,
    )
    .await
}

/// The message AWS states for a run `domain` holds no record of: the fixed text with the
/// domain and the run of the REQUEST substituted into it. Built from the request's own
/// values, so a handler that echoed something else — or named only the kind — fails here.
fn run_miss_message(domain: &str, run: &str) -> String {
    format!("Data Source Run not found with domainId = {domain} and dataSourceRunId = {run}")
}

/// Run identifiers no domain of this store holds, each satisfying `DataSourceRunId`'s
/// modelled pattern `^[a-zA-Z0-9_-]{1,36}$` (smithy_query shape="DataSourceRunId") so that
/// nothing refuses them before the handler runs.
fn absent_run_ids() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest identifier the pattern admits", "r".to_string()),
        ("the longest identifier the pattern admits", "w".repeat(36)),
        ("digits only", "1024".to_string()),
        ("mixed case letters", "NoSuchRunAtAll".to_string()),
        (
            "a mix of hyphens, underscores and digits",
            "no-such_run_11".to_string(),
        ),
    ]
}

#[tokio::test]
async fn a_missing_run_is_named_by_the_domain_and_the_run_the_request_carried() {
    let dz = Emulator::new();
    let first = dz.available_domain("data-source-run-miss-message").await;
    let second = dz
        .available_domain("data-source-run-miss-message-other")
        .await;

    // One run that DOES exist, in the second domain, so the misses below are the lookup's
    // and the run can also be asked for through the domain that does not hold it.
    let project = dz.project(&second, "data source run miss message").await;
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{second}/data-sources"),
            Some(json!({
                "name": "run-miss-message-source",
                "projectIdentifier": project,
                "type": "GLUE",
                "environmentIdentifier": DEFAULT_ENVIRONMENT,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the data source expected 201, got {} {:?}",
        created.status, created.body
    );
    let source = created.s("id");
    let started = dz
        .call(
            "POST",
            &format!("/v2/domains/{second}/data-sources/{source}/runs"),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "starting a run expected 200, got {} {:?}",
        started.status, started.body
    );
    let run = started.s("id");

    let mut cases: Vec<(String, String, String)> = Vec::new();
    for domain in [&first, &second] {
        for (label, identifier) in absent_run_ids() {
            cases.push((
                format!("{label} in {domain}"),
                (*domain).clone(),
                identifier,
            ));
        }
    }
    cases.push((
        "a run another domain holds".to_string(),
        first.clone(),
        run.clone(),
    ));

    for (case, domain, identifier) in cases {
        let answer = get_run(&dz, &domain, &identifier).await;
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
            run_miss_message(&domain, &identifier),
            "case {case:?}: expected the miss to name the domain and the run of the request, \
             got {:?}",
            answer.body
        );
    }

    // The run the domain DOES hold is still reported, so the misses above are the lookup's.
    let read = get_run(&dz, &second, &run).await;
    assert_eq!(
        read.status, 200,
        "the run its own domain holds expected 200, got {} {:?}",
        read.status, read.body
    );
}
