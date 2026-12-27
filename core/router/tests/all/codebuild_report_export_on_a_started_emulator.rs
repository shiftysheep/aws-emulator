// SPDX-License-Identifier: CC0-1.0

//! The report-export permission DIFFERENTIAL against the emulator a customer STARTS: the built
//! binary on its own TLS port, with every call signed as an SDK signs one.
//!
//! RULE: a build whose project's service role may write one report group's S3 export path and
//! not its twin's still SETTLES — `BatchGetBuilds` reports `buildComplete` true and a terminal
//! `Build$buildStatus`, its `UPLOAD_ARTIFACTS` phase ends FAILED carrying one `PhaseContext`
//! whose `statusCode` is a non-empty string, nothing is written under the withheld path while
//! the granted twin's raw data is at its own, and the withheld group's run still leaves
//! GENERATING and still serves the case its result file declared. Granting the second path makes
//! the next build of the same project export there and end SUCCEEDED.
//!
//! Why this suite is HERE: what no in-process driving can see is the emulator a client really
//! starts — the booted binary serving its own front door, verifying every request's signature
//! there, with every service crate mounted, where the build's own `s3:PutObject` is made by the
//! running process against itself.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::query_wire::element;
use crate::started_emulator::LOOK_INTERVAL;

/// How long a poll waits for the transition the clock owes the build. Generous: what is waited
/// for is the CONDITION (the build reporting itself complete), never an elapsed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// The one result file the build writes, and the document it holds.
const RESULT_FILE: &str = "result.xml";
/// See [`RESULT_FILE`].
const RESULT_XML: &str = "<testsuite name=\"unit\" tests=\"1\"><testcase name=\"one\"/></testsuite>";

/// One CodeBuild call that must be served, answered with its decoded body.
fn codebuild(started: &Started, operation: &str, body: &Value) -> Value {
    let (status, text) = started.rpc(
        "codebuild",
        &format!("CodeBuild_20161006.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    assert_eq!(status, 200, "codebuild {operation} answered {status}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// Create a role trusting CodeBuild whose inline policy carries `statements`, and answer its ARN.
fn role_stating(started: &Started, name: &str, statements: Value) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "codebuild.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = started.form_call(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    );
    assert_eq!(status, 200, "setup: CreateRole({name:?}) answered {status}: {body}");
    let arn = element(&body, "Arn");
    put_role_policy(started, name, statements);
    arn
}

/// Put `statements` in force as the one inline policy of the role `name`.
fn put_role_policy(started: &Started, name: &str, statements: Value) {
    let document = json!({"Version": "2012-10-17", "Statement": statements}).to_string();
    let (status, body) = started.form_call(
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "build-permissions"),
            ("PolicyDocument", &document),
        ],
    );
    assert_eq!(
        status, 200,
        "setup: PutRolePolicy({name:?}) answered {status}: {body}"
    );
}

/// Create the TEST report group `name` exporting to `bucket` under `path`, and answer its ARN.
fn report_group(started: &Started, name: &str, bucket: &str, path: &str) -> String {
    let created = codebuild(
        started,
        "CreateReportGroup",
        &json!({
            "name": name,
            "type": "TEST",
            "exportConfig": {
                "exportConfigType": "S3",
                "s3Destination": {"bucket": bucket, "path": path},
            },
        }),
    );
    created["reportGroup"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the group must carry an ARN, got {created}"))
        .to_string()
}

/// The keys the bucket holds, as its own `ListObjectsV2` reports them.
fn object_keys(started: &Started, bucket: &str) -> Vec<String> {
    let (status, body) = started.s3("GET", &format!("/{bucket}?list-type=2"), "");
    assert_eq!(status, 200, "ListObjectsV2({bucket:?}) answered {status}: {body}");
    crate::query_wire::elements(&body, "Key")
}

/// Start a build of `project` and look again until it reports itself complete.
fn settled_build(started: &Started, project: &str) -> Value {
    let begun = codebuild(started, "StartBuild", &json!({"projectName": project}));
    let id = begun["build"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("StartBuild({project:?}) must mint a build, got {begun}"))
        .to_string();
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < giving_up_at {
        let read = codebuild(started, "BatchGetBuilds", &json!({"ids": [id.clone()]}));
        last = read["builds"][0].clone();
        if last["buildComplete"] == json!(true) {
            return last;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
    panic!("the build {id} never reported itself complete; last read {last}");
}

/// RULE: the differential settles on the started emulator, and only the granted path is written.
#[test]
fn a_withheld_report_export_path_settles_the_build_on_a_started_emulator() {
    let started = Started::start();
    let bucket = "codebuild-export-differential";
    // `us-east-1` is the location a bucket with no `LocationConstraint` is created in, and the
    // one value the element may not carry, so the body is empty for it.
    let configuration = if REGION == "us-east-1" {
        String::new()
    } else {
        format!(
            "<CreateBucketConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
             <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
        )
    };
    let (status, body) = started.s3("PUT", &format!("/{bucket}"), &configuration);
    assert_eq!(
        status, 200,
        "setup: CreateBucket({bucket:?}) answered {status}: {body}"
    );

    let role_name = "export-differential-role";
    let role = role_stating(
        &started,
        role_name,
        json!([
            {
                "Effect": "Allow",
                "Action": [
                    "codebuild:CreateReport",
                    "codebuild:UpdateReport",
                    "codebuild:BatchPutTestCases",
                ],
                "Resource": "*",
            },
            {
                "Effect": "Allow",
                "Action": "s3:PutObject",
                "Resource": format!("arn:aws:s3:::{bucket}/granted/*"),
            },
        ]),
    );

    let granted = "export-differential-granted";
    let withheld = "export-differential-withheld";
    let granted_arn = report_group(&started, granted, bucket, "granted");
    let withheld_arn = report_group(&started, withheld, bucket, "withheld");

    let buildspec = format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      - mkdir -p junit\n      \
         - printf '%s' '{RESULT_XML}' > junit/{RESULT_FILE}\nreports:\n  \"{granted_arn}\":\n    \
         files:\n      - {RESULT_FILE}\n    base-directory: junit\n    file-format: JUNITXML\n  \
         \"{withheld_arn}\":\n    files:\n      - {RESULT_FILE}\n    base-directory: junit\n    \
         file-format: JUNITXML\n"
    );
    let project = "export-differential-project";
    codebuild(
        &started,
        "CreateProject",
        &json!({
            "name": project,
            "source": {"type": "NO_SOURCE", "buildspec": buildspec},
            "artifacts": {"type": "NO_ARTIFACTS"},
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role,
            "logsConfig": {"cloudWatchLogs": {"status": "DISABLED"}},
            "timeoutInMinutes": 10,
        }),
    );

    let build = settled_build(&started, project);
    assert_eq!(
        build["buildStatus"],
        json!("FAILED"),
        "the build whose twin export was withheld settles FAILED, got {build}"
    );
    let phase = build["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|phase| phase["phaseType"] == json!("UPLOAD_ARTIFACTS"))
        .unwrap_or_else(|| panic!("expected an UPLOAD_ARTIFACTS phase, got {build}"));
    assert_eq!(
        phase["phaseStatus"],
        json!("FAILED"),
        "expected the upload phase to carry the refusal, got {phase}"
    );
    let keys = object_keys(&started, bucket);
    assert_eq!(
        keys.iter().filter(|key| key.starts_with("withheld/")).count(),
        0,
        "nothing lands under the withheld path, got {keys:?}"
    );
    assert_eq!(
        keys.iter().filter(|key| key.starts_with("granted/")).count(),
        1,
        "the granted twin's raw data lands, got {keys:?}"
    );

    let listed = codebuild(
        &started,
        "ListReportsForReportGroup",
        &json!({"reportGroupArn": withheld_arn}),
    );
    let arns = listed["reports"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        arns.len(),
        1,
        "the withheld group still holds the run the build minted, got {listed}"
    );
    let read = codebuild(&started, "BatchGetReports", &json!({"reportArns": arns.clone()}));
    assert_ne!(
        read["reports"][0]["status"],
        json!("GENERATING"),
        "the run leaves GENERATING however its raw data fared, got {read}"
    );
    let cases = codebuild(&started, "DescribeTestCases", &json!({"reportArn": arns[0]}));
    assert_eq!(
        cases["testCases"].as_array().map(Vec::len),
        Some(1),
        "the run serves the case its result file declared, got {cases}"
    );

    put_role_policy(
        &started,
        role_name,
        json!([{
            "Effect": "Allow",
            "Action": "s3:PutObject",
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }]),
    );
    let rebuilt = settled_build(&started, project);
    assert_eq!(
        rebuilt["buildStatus"],
        json!("SUCCEEDED"),
        "the rebuild whose role may write both paths succeeds, got {rebuilt}"
    );
    let keys = object_keys(&started, bucket);
    assert_eq!(
        keys.iter().filter(|key| key.starts_with("withheld/")).count(),
        1,
        "expected the second run's raw data under the withheld path, got {keys:?}"
    );
}
