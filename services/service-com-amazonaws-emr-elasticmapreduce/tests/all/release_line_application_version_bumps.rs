// SPDX-License-Identifier: CC0-1.0

//! The VERSION a release reports for an application it bundles, across the lines that bump it.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE: an application's version is the one the requested release's LINE publishes, so a
//! row of the catalog applies from the line that published it until the next line bumps the
//! application — never past the point where a later line publishes a newer version, and never
//! stopping short of a release, which would report a release a generation of versions behind
//! what it ships. The same catalog answers both readers, so `DescribeReleaseLabel` and a
//! cluster's own `Applications` state one version for one release, and a member the model
//! documents as reserved (`MaxResults`) changes neither.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, kept_alive_request, Emr};

/// One version boundary of the catalog: the line that bumped an application, the line below
/// it, and a release above it that still carries the bumped version.
struct Bump {
    /// `SimplifiedApplication$Name`, as the catalog publishes it.
    application: &'static str,
    /// A release of the line BELOW the bump, and the version it publishes.
    below: (&'static str, &'static str),
    /// A release of the line that bumped the application, and the version it publishes.
    bumped: (&'static str, &'static str),
    /// A LATER release the bumped row still covers, because no line between the two bumps
    /// the application again.
    still: &'static str,
}

/// The boundaries asserted here.
///
/// SOURCE: the Amazon EMR Release Guide's "Application versions" tables, the same source
/// `state::APPLICATION_CATALOG` records. The rows span several release series (5.x, 6.x and
/// 7.x), applications bumped on a patch-level version (`Hadoop`, `Spark`, `ZooKeeper`), on a
/// minor one (`Flink`, `HBase`, `Livy`, `Phoenix`, `TensorFlow`), ones whose version is not a
/// dotted triple at all (`Presto`, `Trino`), and one the 7.x series publishes while the series
/// before it does not (`AmazonCloudWatchAgent`).
const BUMPS: &[Bump] = &[
    Bump {
        application: "Spark",
        below: ("emr-5.35.0", "2.4.7"),
        bumped: ("emr-5.36.0", "2.4.8"),
        still: "emr-5.36.2",
    },
    Bump {
        application: "Hive",
        below: ("emr-6.8.0", "3.1.2"),
        bumped: ("emr-6.9.0", "3.1.3"),
        still: "emr-6.15.0",
    },
    Bump {
        application: "AmazonCloudWatchAgent",
        below: ("emr-7.5.0", "1.300031.1"),
        bumped: ("emr-7.6.0", "1.300032.2"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "Hadoop",
        below: ("emr-7.5.0", "3.4.0"),
        bumped: ("emr-7.6.0", "3.4.1"),
        // The 7.14 line bumps Hadoop again, so the row stops below it.
        still: "emr-7.13.0",
    },
    Bump {
        application: "Flink",
        below: ("emr-7.11.0", "1.19.0"),
        bumped: ("emr-7.12.0", "1.20.0"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "HBase",
        below: ("emr-7.11.0", "2.5.8"),
        bumped: ("emr-7.12.0", "2.6.2"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "Livy",
        below: ("emr-7.11.0", "0.7.1"),
        bumped: ("emr-7.12.0", "0.8.0"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "Phoenix",
        below: ("emr-7.11.0", "5.1.3"),
        bumped: ("emr-7.12.0", "5.2.1"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "Presto",
        below: ("emr-7.11.0", "0.284"),
        bumped: ("emr-7.12.0", "0.287"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "Spark",
        below: ("emr-7.11.0", "3.5.5"),
        bumped: ("emr-7.12.0", "3.5.6"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "TensorFlow",
        below: ("emr-7.11.0", "2.11.0"),
        bumped: ("emr-7.12.0", "2.19.0"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "Trino",
        below: ("emr-7.11.0", "435"),
        bumped: ("emr-7.12.0", "476"),
        still: "emr-7.14.0",
    },
    Bump {
        application: "ZooKeeper",
        below: ("emr-7.11.0", "3.9.1"),
        bumped: ("emr-7.12.0", "3.9.3"),
        still: "emr-7.14.0",
    },
];

/// The version `DescribeReleaseLabel` publishes for one application of one release, or `None`
/// when that release publishes no such application.
async fn published_version(emr: &Emr, label: &str, application: &str) -> Option<String> {
    let payload = emr
        .ok("DescribeReleaseLabel", json!({ "ReleaseLabel": label }))
        .await;
    published_version_in(label, &payload, application)
}

/// The version an already-read `DescribeReleaseLabel` answer publishes for one application.
fn published_version_in(case: &str, payload: &Value, application: &str) -> Option<String> {
    at(payload, &["Applications"])
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: DescribeReleaseLabel must report Applications, got {payload}")
        })
        .iter()
        .find(|reported| at(reported, &["Name"]).as_str() == Some(application))
        .map(|reported| {
            at(reported, &["Version"])
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
}

/// RULE: the release on the line that bumped an application reports the bumped version, the
/// release below it the version its own line publishes, and a later release the bumped one
/// until the catalog records the next bump.
#[tokio::test]
async fn an_application_version_is_the_one_the_requested_release_line_publishes() {
    let emr = Emr::new();
    for bump in BUMPS {
        let Bump {
            application,
            below: (below_label, below_version),
            bumped: (bumped_label, bumped_version),
            still,
        } = bump;
        assert_ne!(
            below_version, bumped_version,
            "case {application:?} at {bumped_label:?}: a bump has to change the version, or the \
             row proves no boundary"
        );

        for (label, expected) in [
            (below_label, below_version),
            (bumped_label, bumped_version),
            (still, bumped_version),
        ] {
            let reported = published_version(&emr, label, application).await;
            assert_eq!(
                reported.as_deref(),
                Some(*expected),
                "case {application:?} at {label:?}: expected version {expected:?}, got {reported:?}"
            );
        }
    }
}

/// RULE: one catalog answers both readers — a cluster launched on a release reports, for each
/// application it installs, exactly the version `DescribeReleaseLabel` publishes for that
/// release.
#[tokio::test]
async fn a_cluster_reports_the_versions_its_release_publishes() {
    let emr = Emr::new();
    // One release of each series the rows above span, read back through a launch.
    for label in ["emr-6.15.0", "emr-7.6.0", "emr-7.12.0", "emr-7.14.0"] {
        let published = emr
            .ok("DescribeReleaseLabel", json!({ "ReleaseLabel": label }))
            .await;
        // Each application the rows above name, once, out of the ones this release publishes
        // at all.
        let mut installed: Vec<&str> = Vec::new();
        for application in BUMPS.iter().map(|bump| bump.application) {
            if !installed.contains(&application)
                && published_version_in(label, &published, application).is_some()
            {
                installed.push(application);
            }
        }

        let mut request = kept_alive_request(&format!("version-readback-{label}"));
        request["ReleaseLabel"] = json!(label);
        request["Applications"] = Value::Array(
            installed
                .iter()
                .map(|application| json!({ "Name": application }))
                .collect(),
        );
        let cluster_id = emr.run_job_flow(request).await;
        let cluster = emr.describe_cluster(&cluster_id).await;
        let reported = at(&cluster, &["Applications"])
            .as_array()
            .unwrap_or_else(|| {
                panic!("case {label:?}: a cluster reports its applications, got {cluster}")
            })
            .clone();

        for application in installed {
            let expected = published_version_in(label, &published, application);
            let on_the_cluster = reported
                .iter()
                .find(|entry| at(entry, &["Name"]).as_str() == Some(application))
                .map(|entry| at(entry, &["Version"]).as_str().unwrap_or_default().to_string());
            assert_eq!(
                on_the_cluster, expected,
                "case {label:?}: the cluster reports {application:?} at the version the release \
                 publishes ({expected:?}), got {on_the_cluster:?}"
            );
        }
    }
}

/// RULE: the reserved `MaxResults` pages nothing, so the versions a release publishes are the
/// same list whatever value it carries — inside the band its target declares
/// (`MaxResultsNumber`, `range 1..100`) and outside it.
#[tokio::test]
async fn the_published_versions_do_not_depend_on_the_reserved_page_size() {
    let emr = Emr::new();
    let label = "emr-7.12.0";
    let baseline = at(
        &emr.ok("DescribeReleaseLabel", json!({ "ReleaseLabel": label }))
            .await,
        &["Applications"],
    )
    .clone();
    for max_results in [1, 2, 20, 100, 101] {
        let case = format!("{label} with MaxResults={max_results}");
        let payload = emr
            .ok(
                "DescribeReleaseLabel",
                json!({ "ReleaseLabel": label, "MaxResults": max_results }),
            )
            .await;
        assert_eq!(
            at(&payload, &["Applications"]),
            &baseline,
            "case {case:?}: a reserved page size trims no version off the answer, got {payload}"
        );
    }
}
