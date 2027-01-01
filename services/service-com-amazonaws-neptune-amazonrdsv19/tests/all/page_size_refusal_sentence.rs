// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusal this front door answers a `MaxRecords` outside the window
//! its own member publishes with.
//!
//! THE RULE: `MaxRecords` is the page size of a paginated report, and each report's member
//! publishes the window it accepts — "Constraints: Minimum 20, maximum 100" on the record
//! reports, "Constraints: Minimum 1, maximum 200" on the platform-version report. A value
//! outside that window is a member VALUE outside the domain that member accepts, so the call is
//! refused with HTTP 400, the Query API's `InvalidParameterValue`, and ONE sentence pair —
//! `Invalid value <n> for MaxRecords. Must be between <low> and <high>` — whose variable parts
//! are the value the REQUEST carried and the two bounds the member publishes, and whose pair
//! ENDS at the maximum with no period after it. A client that tells a paging-argument refusal
//! apart from the other `InvalidParameterValue` causes of its report by matching that text finds
//! it, on whichever report it sent the value to. A value INSIDE the window is served, which is
//! what makes the refusal about the window rather than about the member.
//!
//! The table spans what the rule generalises over: the reports that publish the member (two
//! record reports, a catalogue report, the two engine-default parameter reports and the
//! platform-version report, whose window is its own), and the values on each side of each
//! window — one step outside each published bound, a page size of none at all, a negative one
//! and one far past the maximum — beside the published bounds themselves and one step inside
//! them, which are served.
//!
//! Every test drives the service over its real wire protocol (awsQuery form bodies in, XML out)
//! through the wire harness this test target shares (`db_cluster_lifecycle::Neptune`), so each
//! assertion reads the XML the emulator itself answered with.

use service_com_amazonaws_neptune_amazonrdsv19::state;

use crate::db_cluster_lifecycle::Neptune;

/// The `<Code>` this control plane refuses a member value outside its domain with.
const PAGE_SIZE_CODE: &str = "InvalidParameterValue";

/// How this front door words a page size outside the window: fixed text around the value the
/// request sent and the two bounds the member publishes, the pair ending at the maximum.
///
/// Spelled out here rather than read off the service, so the test states the text rather than
/// agreeing with whatever the service happens to build.
fn out_of_range_sentence(value: i32, low: i32, high: i32) -> String {
    format!("Invalid value {value} for MaxRecords. Must be between {low} and {high}")
}

/// One report the rule is asserted over: the operation, the window ITS `MaxRecords` member
/// publishes, and the members the operation requires beside the page size.
struct Report {
    label: &'static str,
    action: &'static str,
    bounds: (i32, i32),
    required: Vec<(&'static str, String)>,
}

/// The reports this service serves that publish a `MaxRecords` member.
///
/// The engine-default parameter reports require `DBParameterGroupFamily`, so each row carries
/// the members its operation requires: a page-size refusal is about the page size, not about a
/// request the boundary would reject before any handler reads it.
fn reports() -> Vec<Report> {
    let family = published_family();
    let records = state::MAX_RECORDS_BOUNDS;
    vec![
        Report {
            label: "the DB cluster report",
            action: "DescribeDBClusters",
            bounds: records,
            required: Vec::new(),
        },
        Report {
            label: "the DB instance report",
            action: "DescribeDBInstances",
            bounds: records,
            required: Vec::new(),
        },
        Report {
            label: "the engine-version catalogue",
            action: "DescribeDBEngineVersions",
            bounds: records,
            required: Vec::new(),
        },
        Report {
            label: "the engine-default cluster parameter report",
            action: "DescribeEngineDefaultClusterParameters",
            bounds: records,
            required: vec![("DBParameterGroupFamily", family.clone())],
        },
        Report {
            label: "the engine-default parameter report",
            action: "DescribeEngineDefaultParameters",
            bounds: records,
            required: vec![("DBParameterGroupFamily", family)],
        },
        Report {
            label: "the platform-version report",
            action: "DescribeServerlessV2PlatformVersions",
            bounds: state::PLATFORM_VERSION_MAX_RECORDS_BOUNDS,
            required: Vec::new(),
        },
    ]
}

/// A family the engine-default reports publish a catalogue for: the one the engine's default
/// version belongs to.
fn published_family() -> String {
    state::engine_versions()
        .find(|row| row.default_of.is_engine_default())
        .map(|row| row.family.to_string())
        .expect("the published catalogue designates a default version")
}

/// The parameters of one call to `report`: its required members plus `MaxRecords`.
fn params<'a>(report: &'a Report, page_size: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut params: Vec<(&str, &str)> = report
        .required
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    params.push(("MaxRecords", page_size));
    params
}

/// RULE: a page size outside the window the report's own member publishes is refused with
/// HTTP 400, `InvalidParameterValue` and the whole sentence pair, whichever report it was sent
/// to.
#[tokio::test]
async fn a_page_size_outside_the_published_window_is_refused_by_one_sentence() {
    let neptune = Neptune::new();
    for report in reports() {
        let (low, high) = report.bounds;
        // (case, the value sent) — one step outside each published bound, no page at all, a
        // negative page size, and one far past the maximum.
        let values: [(&str, i32); 5] = [
            ("one below the published minimum", low - 1),
            ("no page at all", 0),
            ("a negative page size", -1),
            ("one above the published maximum", high + 1),
            ("far above the published maximum", high.saturating_mul(10)),
        ];
        for (label, value) in values {
            let case = format!("{} with a page size {label}", report.label);
            let sent = value.to_string();
            let refused = neptune
                .call(report.action, &params(&report, sent.as_str()))
                .await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, PAGE_SIZE_CODE),
                "case {case:?}: expected HTTP 400 {PAGE_SIZE_CODE}, got {} with body {}",
                refused.status,
                refused.body
            );
            let expected = out_of_range_sentence(value, low, high);
            assert_eq!(
                refused.error_message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.error_message()
            );
        }
    }
}

/// RULE: a page size INSIDE the window is served, which is what makes the refusals above about
/// the window rather than about the member.
#[tokio::test]
async fn a_page_size_inside_the_published_window_is_served() {
    let neptune = Neptune::new();
    for report in reports() {
        let (low, high) = report.bounds;
        for (label, value) in [
            ("the published minimum", low),
            ("one inside the minimum", low + 1),
            ("one inside the maximum", high - 1),
            ("the published maximum", high),
        ] {
            let case = format!("{} with a page size at {label}", report.label);
            let sent = value.to_string();
            let served = neptune
                .call(report.action, &params(&report, sent.as_str()))
                .await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: a page size the member publishes is served, got {} with body {}",
                served.status, served.body
            );
        }
    }
}
