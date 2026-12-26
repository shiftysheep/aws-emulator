// SPDX-License-Identifier: CC0-1.0

//! The APPLICATION SET a release line publishes, as `DescribeReleaseLabel` reports it.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE: a release reports exactly the applications ITS LINE publishes, each at the
//! version that line carries — a row of the catalog applies from the line that published it
//! up to the next, and an application a line no longer carries is reported by no release at or
//! after it. The set is reported in application-name order, so two callers reading one release
//! see one list.

use serde_json::json;

use crate::job_flow_lifecycle::{at, Emr};

/// One release line, with what it must and must not report.
struct LineRow {
    /// A release label of the line.
    label: &'static str,
    /// Applications the line publishes, each with the version it carries.
    carries: &'static [(&'static str, &'static str)],
    /// Applications the line does not publish at all.
    carries_none_of: &'static [&'static str],
}

/// The applications the 7.x series stopped carrying on its 7.6 line, so a release of that line
/// or a later one reports none of them while an earlier 7.x release still does.
const DROPPED_ON_THE_SIXTH_LINE: &[&str] = &["Hudi", "Iceberg", "MXNet", "Sqoop"];

/// Rows spanning the boundary the versions and the set move across: the line before it, the
/// line that moved them, and two later lines — plus a release of the series before the
/// CloudWatch agent is published at all.
const LINE_ROWS: &[LineRow] = &[
    LineRow {
        label: "emr-7.5.0",
        carries: &[
            ("AmazonCloudWatchAgent", "1.300031.1"),
            ("Hadoop", "3.4.0"),
            ("Hudi", "0.15.0"),
            ("Iceberg", "1.5.0"),
            ("MXNet", "1.9.1"),
            ("Sqoop", "1.4.7"),
        ],
        carries_none_of: &["Ganglia"],
    },
    LineRow {
        label: "emr-7.6.0",
        carries: &[
            ("AmazonCloudWatchAgent", "1.300032.2"),
            ("Hadoop", "3.4.1"),
            ("Hive", "3.1.3"),
            ("JupyterEnterpriseGateway", "2.6.0"),
            ("TensorFlow", "2.11.0"),
        ],
        carries_none_of: DROPPED_ON_THE_SIXTH_LINE,
    },
    LineRow {
        label: "emr-7.9.0",
        carries: &[
            ("AmazonCloudWatchAgent", "1.300032.2"),
            ("Hadoop", "3.4.1"),
            ("JupyterEnterpriseGateway", "2.6.0"),
        ],
        carries_none_of: DROPPED_ON_THE_SIXTH_LINE,
    },
    LineRow {
        label: "emr-7.10.0",
        carries: &[("AmazonCloudWatchAgent", "1.300032.2"), ("Hadoop", "3.4.1")],
        carries_none_of: DROPPED_ON_THE_SIXTH_LINE,
    },
    LineRow {
        label: "emr-7.14.0",
        carries: &[("AmazonCloudWatchAgent", "1.300032.2"), ("Hadoop", "3.4.2")],
        carries_none_of: DROPPED_ON_THE_SIXTH_LINE,
    },
    LineRow {
        label: "emr-6.15.0",
        carries: &[("Hudi", "0.14.0"), ("MXNet", "1.9.1"), ("Ganglia", "3.7.2")],
        carries_none_of: &["AmazonCloudWatchAgent"],
    },
];

/// The `(Name, Version)` pairs `DescribeReleaseLabel` reports for `label`.
async fn applications(emr: &Emr, label: &str) -> Vec<(String, String)> {
    let payload = emr
        .ok("DescribeReleaseLabel", json!({ "ReleaseLabel": label }))
        .await;
    at(&payload, &["Applications"])
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {label:?}: DescribeReleaseLabel must report Applications, got {payload}")
        })
        .iter()
        .map(|application| {
            (
                at(application, &["Name"]).as_str().unwrap_or_default().to_string(),
                at(application, &["Version"]).as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// RULE: each line reports the applications it publishes at that line's versions, and none of
/// the ones it no longer carries.
#[tokio::test]
async fn a_release_reports_the_application_set_its_line_publishes() {
    let emr = Emr::new();
    for row in LINE_ROWS {
        let reported = applications(&emr, row.label).await;
        for (name, version) in row.carries {
            let found = reported
                .iter()
                .find(|(reported, _)| reported == name)
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: the line publishes {name:?}, got {reported:?}",
                        row.label
                    )
                });
            assert_eq!(
                found.1, *version,
                "case {:?}: expected {name:?} at {version:?}, got {:?}",
                row.label, found.1
            );
        }
        for name in row.carries_none_of {
            assert!(
                !reported.iter().any(|(reported, _)| reported == name),
                "case {:?}: the line carries no {name:?}, got {reported:?}",
                row.label
            );
        }
    }
}

/// The set is reported in application-name order, with no application reported twice, so one
/// release reads the same way for every caller.
#[tokio::test]
async fn the_application_set_is_reported_in_name_order() {
    let emr = Emr::new();
    for row in LINE_ROWS {
        let names: Vec<String> = applications(&emr, row.label)
            .await
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let mut ordered = names.clone();
        ordered.sort();
        ordered.dedup();
        assert_eq!(
            names, ordered,
            "case {:?}: the applications must be reported in name order, once each",
            row.label
        );
    }
}

/// A patch release carries its LINE's set: the rows above name one patch of each line, and
/// another patch of the same line reports the same applications and versions.
#[tokio::test]
async fn every_patch_of_a_line_reports_that_lines_set() {
    let emr = Emr::new();
    for (line, patch) in [("emr-6.15.0", "emr-6.15.0"), ("emr-5.36.0", "emr-5.36.2")] {
        let of_the_line = applications(&emr, line).await;
        let of_the_patch = applications(&emr, patch).await;
        assert_eq!(
            of_the_line, of_the_patch,
            "case {patch:?}: a patch release reports its line's set, got {of_the_patch:?}"
        );
    }
}
