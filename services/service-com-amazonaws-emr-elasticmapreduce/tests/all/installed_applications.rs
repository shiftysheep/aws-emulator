// SPDX-License-Identifier: CC0-1.0

//! The applications a cluster whose launch named none runs.
//!
//! THE RULE under test: **every Amazon EMR cluster runs Hadoop — the release's Hadoop
//! distribution is what provides the cluster's HDFS and the resource manager its steps are
//! submitted to, and `RunJobFlow$Applications` ("a case-insensitive list of applications for
//! Amazon EMR to install and configure when launching the cluster") names what is installed
//! BESIDE it — so a cluster whose launch requested no application still reports Hadoop under
//! `Cluster$Applications`, at the version its release ships.** A launch that DID request
//! applications is described with the ones it asked for, as before.
//!
//! Each row's version is checked against the version `DescribeReleaseLabel` publishes for that
//! release rather than against a constant, so the two readers of the one release catalog
//! cannot drift: the catalog's own content is the companion release-catalog issue's subject,
//! not this suite's.
//!
//! The rows differ along what the rule generalises over: the release series the launch names
//! (5.x, 6.x and two 7.x releases, so the version is read off the catalog rather than off one
//! row), the launch form (an `Applications` member absent altogether and one present and
//! empty) and launches that DO name applications — one naming Hadoop itself and one naming
//! another application entirely.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// The one application every cluster runs, spelled as the release catalog publishes it.
const HADOOP: &str = "Hadoop";

/// A `RunJobFlow` body on `release`, with `applications` merged in when the row states one.
fn launch_request(name: &str, release: &str, applications: Option<Value>) -> Value {
    let mut request = json!({
        "Name": name,
        "ReleaseLabel": release,
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "InstanceCount": 1,
            "MasterInstanceType": "m5.xlarge",
            "KeepJobFlowAliveWhenNoSteps": true,
        },
    });
    if let Some(applications) = applications {
        request["Applications"] = applications;
    }
    request
}

/// `(Name, Version)` per reported application, in the order the cluster reports them.
fn reported(case: &str, cluster: &Value) -> Vec<(String, Option<String>)> {
    cluster["Applications"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: Applications must be a list, got {cluster}"))
        .iter()
        .map(|application| {
            (
                application["Name"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                application["Version"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// The version `DescribeReleaseLabel` publishes for `application` on `release`.
async fn published_version(emr: &Emr, release: &str, application: &str) -> String {
    let published = emr
        .ok("DescribeReleaseLabel", json!({ "ReleaseLabel": release }))
        .await;
    published["Applications"]
        .as_array()
        .and_then(|applications| {
            applications
                .iter()
                .find(|catalogued| catalogued["Name"].as_str() == Some(application))
                .and_then(|catalogued| catalogued["Version"].as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| panic!("release {release:?} must publish {application}, got {published}"))
}

/// THE RULE: a launch that requested no application is described running Hadoop at the version
/// its release ships, however the empty request was written.
#[tokio::test]
async fn a_launch_that_requested_no_application_still_runs_hadoop() {
    let emr = Emr::new();
    // (the case, the release, the `Applications` member the launch carried)
    let rows: Vec<(&str, &str, Option<Value>)> = vec![
        ("no Applications member at all, 6.x", "emr-6.15.0", None),
        ("no Applications member at all, 5.x", "emr-5.36.1", None),
        ("no Applications member at all, 7.x", "emr-7.5.0", None),
        (
            "an Applications member that is present and empty",
            "emr-7.9.0",
            Some(json!([])),
        ),
    ];

    let mut launched: Vec<(&str, &str, String)> = Vec::new();
    for (case, release, applications) in &rows {
        let cluster_id = emr
            .run_job_flow(launch_request(case, release, applications.clone()))
            .await;
        launched.push((case, release, cluster_id));
    }

    for (case, release, cluster_id) in &launched {
        let version = published_version(&emr, release, HADOOP).await;
        let cluster = emr.describe_cluster(cluster_id).await;
        let said = reported(case, &cluster);
        assert_eq!(
            said,
            vec![(HADOOP.to_string(), Some(version.clone()))],
            "case {case:?}: a cluster whose launch named no application runs {HADOOP} at the \
             version {release} ships ({version}), got {said:?}"
        );

        // A read changes nothing a later caller sees: the same applications are reported again.
        let again = emr.describe_cluster(cluster_id).await;
        assert_eq!(
            reported(case, &again),
            said,
            "case {case:?}: every read reports the same applications, got {again}"
        );
    }
}

/// THE RULE's other side: a launch that DID request applications is described with exactly
/// those, each at the version its release ships — naming Hadoop itself adds no second entry,
/// and naming another application does not drop it.
#[tokio::test]
async fn a_launch_that_requested_applications_is_described_with_them() {
    let emr = Emr::new();
    let release = "emr-7.9.0";
    // (the case, the names the launch requested)
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("Hadoop itself", vec![HADOOP]),
        ("another application alone", vec!["Spark"]),
        ("several applications", vec![HADOOP, "Spark", "Tez"]),
    ];

    let mut launched: Vec<(&str, Vec<&str>, String)> = Vec::new();
    for (case, names) in &rows {
        let applications: Vec<Value> = names.iter().map(|name| json!({ "Name": name })).collect();
        let cluster_id = emr
            .run_job_flow(launch_request(
                case,
                release,
                Some(Value::Array(applications)),
            ))
            .await;
        launched.push((case, names.clone(), cluster_id));
    }

    for (case, names, cluster_id) in &launched {
        let mut expected: Vec<(String, Option<String>)> = Vec::new();
        for name in names {
            expected.push((
                (*name).to_string(),
                Some(published_version(&emr, release, name).await),
            ));
        }
        let cluster = emr.describe_cluster(cluster_id).await;
        let said = reported(case, &cluster);
        assert_eq!(
            said, expected,
            "case {case:?}: the cluster runs the applications its launch requested, got {said:?}"
        );
    }
}
