// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListJobSchemaVersions`: the catalogue of configuration
//! schema versions the service publishes for a job category.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses.
//!
//! The rules asserted here are:
//!
//! * the listing reports the versions the service publishes, latest first, and every
//!   version it reports is one `DescribeJobSchemaVersion` answers with a schema — so the
//!   listing and the reader cannot publish different catalogues;
//! * one page carries at most the `MaxResults` the request asked for (the documented
//!   default of 5 where it named none), and a `NextToken` is returned only where a further
//!   page exists, so a paginating client walks the catalogue exactly once;
//! * a `NextToken` that names no boundary of the result set is refused 400
//!   `ValidationException`, and a `MaxResults` outside the modelled range is refused before
//!   the handler runs.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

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

/// `MaxResults`' documented default on this operation ("The default value is 5.").
const DEFAULT_MAX_RESULTS: usize = 5;

/// The versions one `ListJobSchemaVersions` answer reports.
fn listed_versions(answer: &Value) -> Vec<String> {
    answer["JobConfigSchemas"]
        .as_array()
        .unwrap_or_else(|| panic!("expected a JobConfigSchemas list, got {answer}"))
        .iter()
        .map(|summary| str_field(summary, "JobConfigSchemaVersion"))
        .collect()
}

/// Whether `version` has the modelled `JobSchemaVersion` form (`^\d+\.\d+\.\d+$`, len
/// 5..16).
fn is_schema_version(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    (5..=16).contains(&version.len())
        && parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|digit| digit.is_ascii_digit()))
}

/// RULE: the listing reports the schema versions the service publishes for the category
/// asked about, latest first, and every reported version resolves through
/// `DescribeJobSchemaVersion` — the first one being the version that reader answers a
/// request naming none with.
#[tokio::test]
async fn every_listed_version_is_one_the_reader_answers_with() {
    let emulator = Emulator::new();

    // Rows differ along the job category asked about: every member of the modelled enum.
    for category in JOB_CATEGORIES {
        let listed = listed_versions(
            &emulator
                .ok("ListJobSchemaVersions", &json!({ "JobCategory": category }))
                .await,
        );
        assert!(
            !listed.is_empty(),
            "case {category:?}: expected at least one published version, got {listed:?}"
        );
        for version in &listed {
            assert!(
                is_schema_version(version),
                "case {category:?}: expected a JobSchemaVersion, got {version:?}"
            );
            let described = emulator
                .ok(
                    "DescribeJobSchemaVersion",
                    &json!({ "JobCategory": category, "JobConfigSchemaVersion": version }),
                )
                .await;
            assert_eq!(
                str_field(&described, "JobConfigSchemaVersion"),
                *version,
                "case {category:?}/{version}: expected the reader to answer for the \
                 listed version, got {described}"
            );
            assert!(
                !str_field(&described, "JobConfigSchema").is_empty(),
                "case {category:?}/{version}: expected a schema document, got {described}"
            );
        }

        // "If you don't specify a schema version, the latest version is returned": the
        // latest is the one the listing leads with.
        let latest = emulator
            .ok(
                "DescribeJobSchemaVersion",
                &json!({ "JobCategory": category }),
            )
            .await;
        assert_eq!(
            str_field(&latest, "JobConfigSchemaVersion"),
            listed[0],
            "case {category:?}: expected the listing to lead with the latest version, \
             got {listed:?} against {latest}"
        );
    }
}

/// RULE: one page carries at most the page size the request asked for, the documented
/// default where it named none, and the `NextToken` resumes after it — so walking the token
/// reports every published version exactly once, whatever page size the caller asked for.
#[tokio::test]
async fn walking_the_token_reports_every_version_once() {
    let emulator = Emulator::new();
    let whole = listed_versions(
        &emulator
            .ok(
                "ListJobSchemaVersions",
                &json!({ "JobCategory": JOB_CATEGORIES[0] }),
            )
            .await,
    );

    // Rows differ along the page size asked for: absent (the documented default), each
    // bound of `MaxResults`' modelled 1..100 range, and a size between them.
    for max_results in [None, Some(1), Some(3), Some(100)] {
        let case = format!("max_results={max_results:?}");
        let expected_page = max_results.map_or(DEFAULT_MAX_RESULTS, |max| {
            usize::try_from(max).expect("a positive page size")
        });
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0_usize;
        loop {
            let mut body = json!({ "JobCategory": JOB_CATEGORIES[0] });
            if let Some(max) = max_results {
                body["MaxResults"] = json!(max);
            }
            if let Some(ref token) = token {
                body["NextToken"] = json!(token);
            }
            let answer = emulator.ok("ListJobSchemaVersions", &body).await;
            let page = listed_versions(&answer);
            assert!(
                page.len() <= expected_page,
                "case {case:?}: expected at most {expected_page} per page, got {page:?}"
            );
            seen.extend(page);
            pages += 1;
            assert!(
                pages <= whole.len() + 1,
                "case {case:?}: expected the walk to stop, got {pages} pages and {seen:?}"
            );
            match answer.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => {
                    assert!(
                        seen.len() < whole.len(),
                        "case {case:?}: expected no token on the last page, got {next:?} \
                         after {seen:?}"
                    );
                    token = Some(next.to_string());
                }
            }
        }
        assert_eq!(
            seen, whole,
            "case {case:?}: expected the whole catalogue in order, got {seen:?}"
        );
    }
}

/// RULE: a `NextToken` that names no boundary of the result set is refused 400
/// `ValidationException`, and a `MaxResults` outside the modelled range never reaches the
/// listing at all.
#[tokio::test]
async fn an_unusable_request_is_refused_rather_than_answered() {
    let emulator = Emulator::new();

    // (case, the token offered) — a token this service never minted, in each form a client
    // could offer one.
    let tokens = [
        ("not hex at all", "not-a-token"),
        ("hex of a version the service does not publish", "392e392e39"),
        ("hex of something that is no version", "4167656e74524654"),
    ];
    for (case, token) in tokens {
        let (status, refused) = emulator
            .call(
                "ListJobSchemaVersions",
                &json!({ "JobCategory": JOB_CATEGORIES[0], "NextToken": token }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            "Invalid pagination token because \"{0}\".",
            "case {case:?}: expected the stale-token sentence, got {refused}"
        );
    }

    // `MaxResults` is modelled `range 1..100`: each bound is served, one past either bound
    // is refused before the handler runs.
    for (case, max_results, expected) in [
        ("the low bound", 1, 200),
        ("the high bound", 100, 200),
        ("below the low bound", 0, 400),
        ("past the high bound", 101, 400),
    ] {
        let (status, answer) = emulator
            .call(
                "ListJobSchemaVersions",
                &json!({ "JobCategory": JOB_CATEGORIES[0], "MaxResults": max_results }),
            )
            .await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected HTTP {expected}, got {status} with {answer}"
        );
    }
}
