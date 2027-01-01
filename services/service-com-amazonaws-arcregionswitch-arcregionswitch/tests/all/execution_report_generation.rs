// SPDX-License-Identifier: CC0-1.0

//! The report a plan execution GENERATES when it ends, driven over the wire.
//!
//! THE RULE UNDER TEST: a plan whose `reportConfiguration` names a destination has a report
//! generated after each of its executions — the report is WRITTEN into the Amazon S3 bucket
//! that configuration names, as a PDF document, and `generatedReportDetails` reports WHERE it
//! went as the full `s3://` URI of that object: the configured bucket and prefix, then a name
//! stating whose report it is (`ExecutionReport-`, the account, the plan id the plan ARN
//! carries and the execution id, whose key separator is carried as a hyphen) and the `.pdf`
//! extension. A destination the store refuses is reported as the modelled
//! `FailedReportOutput` for what it answered: `invalidResource` for a bucket it holds none
//! of, `insufficientPermissions` for a bucket the configured `bucketOwner` does not own, and
//! `configurationError` for a configuration that names no destination at all. A plan that
//! configures no report generates none.
//!
//! The rows span what the rule generalises over: whether a report is configured, how the
//! `bucketPath` spells its bucket and prefix, whether the account holds that bucket, and
//! who the configuration expects to own it.
//!
//! Amazon S3 is mounted beside this service on ONE shared engine, so the object a case reads
//! back is an object the object store really holds.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, create_plan, decide, get_execution, object_address, plan_request,
    poll_until_state, report_document, role_arn, start_execution, workflow_of, Emulator, ACCOUNT,
    DELIVERY_DEADLINE, POLL_INTERVAL, S3_SCHEME,
};

/// The Region every execution here targets, which is also the Region the report is written
/// in.
const TARGET_REGION: &str = "us-west-2";

/// The two Regions every plan here covers.
const REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];

/// An account that is not the one this emulator serves, for a configuration that expects
/// another account to own the bucket.
const ANOTHER_ACCOUNT: &str = "123456789012";

/// What the execution's `generatedReportDetails` says once the execution has ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reported {
    /// No report at all: the plan configures none.
    None,
    /// One report, delivered to the object store under the expected key.
    Object,
    /// One report that was not written, naming this `FailedReportErrorCode`.
    Failure(&'static str),
}

/// One row: the plan's report configuration, the bucket the account holds, and what the
/// execution reports.
struct Generated {
    case: &'static str,
    /// The `reportConfiguration` the plan is created with.
    configuration: fn() -> Option<Value>,
    /// The bucket the case creates before the execution runs, if any.
    bucket: Option<&'static str>,
    /// The prefix the report object is expected under.
    prefix: &'static str,
    reported: Reported,
}

/// RULE: the end of an execution of a plan that configures report generation generates one
/// report, written where that configuration points; a configuration that cannot be written
/// to reports the failure the attempt established.
#[tokio::test]
async fn the_end_of_an_execution_generates_the_report_its_plan_configures() {
    let cases = [
        Generated {
            case: "no report configured",
            configuration: || None,
            bucket: None,
            prefix: "",
            reported: Reported::None,
        },
        Generated {
            case: "a bucket the account holds",
            configuration: || Some(s3_report("switch-reports", None)),
            bucket: Some("switch-reports"),
            prefix: "",
            reported: Reported::Object,
        },
        Generated {
            case: "a bucket and a prefix",
            configuration: || Some(s3_report("switch-reports/reports/region-switch", None)),
            bucket: Some("switch-reports"),
            prefix: "reports/region-switch/",
            reported: Reported::Object,
        },
        Generated {
            case: "a bucket spelled as an s3 URI",
            configuration: || Some(s3_report("s3://switch-reports/archive", None)),
            bucket: Some("switch-reports"),
            prefix: "archive/",
            reported: Reported::Object,
        },
        Generated {
            case: "the account the plan belongs to as the expected bucket owner",
            configuration: || Some(s3_report("switch-reports", Some(ACCOUNT))),
            bucket: Some("switch-reports"),
            prefix: "",
            reported: Reported::Object,
        },
        Generated {
            case: "an output destination that names no bucket path",
            configuration: || {
                Some(json!({"reportOutput": [{"s3Configuration": {"bucketOwner": ACCOUNT}}]}))
            },
            bucket: None,
            prefix: "",
            reported: Reported::Failure("configurationError"),
        },
        Generated {
            case: "a bucket the account does not hold",
            configuration: || Some(s3_report("no-such-switch-reports", None)),
            bucket: None,
            prefix: "",
            reported: Reported::Failure("invalidResource"),
        },
        Generated {
            case: "a bucket another account is expected to own",
            configuration: || Some(s3_report("switch-reports", Some(ANOTHER_ACCOUNT))),
            bucket: Some("switch-reports"),
            prefix: "",
            reported: Reported::Failure("insufficientPermissions"),
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::with_objects();
        if let Some(bucket) = row.bucket {
            let (status, body) = emulator
                .s3(
                    TARGET_REGION,
                    "PUT",
                    &format!("/{bucket}"),
                    &location_constraint(TARGET_REGION),
                )
                .await;
            assert_eq!(
                status,
                200,
                "case {case:?}: CreateBucket expected 200, got {status} with {}",
                String::from_utf8_lossy(&body)
            );
        }

        let plan_name = format!("Reported{index}");
        let mut request = plan_request(
            &plan_name,
            REGIONS,
            &role_arn("ArcRegionSwitchRole"),
            json!([workflow_of("activate", vec![approval_step("Approve")])]),
        );
        if let Some(configuration) = (row.configuration)() {
            request["reportConfiguration"] = configuration;
        }
        let plan_arn = create_plan(&emulator, case, &request).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

        // The execution runs to its end the way a real one does: its one step waits for a
        // decision, the operator approves it, and the clock takes the workflow to `completed`
        // — which is what owes the report.
        poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        let (status, body) = decide(&emulator, &plan_arn, &execution_id, "Approve", "approve").await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving expected 200, got {status} with {body}"
        );
        let completed =
            poll_until_state(&emulator, case, &plan_arn, &execution_id, &["completed"]).await;

        match row.reported {
            Reported::None => {
                assert!(
                    completed["generatedReportDetails"].is_null(),
                    "case {case:?}: a plan configuring no report generates none, got {}",
                    completed["generatedReportDetails"]
                );
            }
            Reported::Object => {
                let report = the_one_report(&emulator, case, &plan_arn, &execution_id).await;
                let bucket = row.bucket.unwrap_or_default();
                let location = report["reportOutput"]["s3ReportOutput"]["s3ObjectKey"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();

                // WHERE the report is, as a location a client can hand to any consumer of an
                // S3 URI: the scheme, the configured bucket and prefix, the name stating
                // whose report it is, and the extension of the document it is.
                let folder = format!("{S3_SCHEME}{bucket}/{}", row.prefix);
                let stem = format!(
                    "ExecutionReport-{ACCOUNT}-{}-{}-",
                    plan_id(&plan_arn),
                    execution_id.replace('/', "-")
                );
                assert!(
                    location.starts_with(&folder),
                    "case {case:?}: expected the report under {folder:?}, got {location:?}"
                );
                assert!(
                    location[folder.len()..].starts_with(&stem),
                    "case {case:?}: expected the report named {stem:?}…, got {location:?}"
                );
                assert!(
                    location.ends_with(".pdf"),
                    "case {case:?}: expected a PDF document, got {location:?}"
                );
                assert!(
                    report["reportGenerationTime"].is_number(),
                    "case {case:?}: expected the report to carry when it was generated, got \
                     {report}"
                );

                // The location names an object the object store really holds, which is a PDF
                // carrying what this execution came to.
                let (named_bucket, key) = object_address(&location);
                assert_eq!(
                    named_bucket, bucket,
                    "case {case:?}: expected the location to name the configured bucket, got \
                     {location:?}"
                );
                let (status, stored) = emulator
                    .s3(TARGET_REGION, "GET", &format!("/{bucket}/{key}"), &[])
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the report object at {key:?} to be served, got \
                     {status}"
                );
                let document = report_document(case, &stored);
                assert_eq!(
                    document["executionId"].as_str(),
                    Some(execution_id.as_str()),
                    "case {case:?}: expected the report to be of this execution, got {document}"
                );
                assert_eq!(
                    document["execution"]["executionState"].as_str(),
                    Some("completed"),
                    "case {case:?}: expected the report to carry the state the execution \
                     reached, got {document}"
                );
                assert_eq!(
                    document["planArn"].as_str(),
                    Some(plan_arn.as_str()),
                    "case {case:?}: expected the report to name the plan, got {document}"
                );
            }
            Reported::Failure(code) => {
                let report = the_one_report(&emulator, case, &plan_arn, &execution_id).await;
                let failed = &report["reportOutput"]["failedReportOutput"];
                assert_eq!(
                    failed["errorCode"].as_str(),
                    Some(code),
                    "case {case:?}: expected the report to fail with {code:?}, got {report}"
                );
                assert!(
                    failed["errorMessage"]
                        .as_str()
                        .is_some_and(|message| !message.is_empty()),
                    "case {case:?}: expected a failed report to say why, got {report}"
                );
            }
        }
    }
}

/// RULE: one execution generates ONE report — `GeneratedReportDetails` is `@length(0..1)` —
/// and reading the execution again neither adds another nor re-dates the one it has.
#[tokio::test]
async fn one_execution_generates_one_report() {
    let case = "a finished execution read twice";
    let emulator = Emulator::with_objects();
    let (status, _) = emulator
        .s3(
            TARGET_REGION,
            "PUT",
            "/switch-reports",
            &location_constraint(TARGET_REGION),
        )
        .await;
    assert_eq!(status, 200, "case {case:?}: CreateBucket expected 200");

    let mut request = plan_request(
        "ReportOnce",
        REGIONS,
        &role_arn("ArcRegionSwitchRole"),
        json!([workflow_of("activate", vec![approval_step("Approve")])]),
    );
    request["reportConfiguration"] = s3_report("switch-reports", Some(ACCOUNT));
    let plan_arn = create_plan(&emulator, case, &request).await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    decide(&emulator, &plan_arn, &execution_id, "Approve", "approve").await;
    poll_until_state(&emulator, case, &plan_arn, &execution_id, &["completed"]).await;

    let first = the_one_report(&emulator, case, &plan_arn, &execution_id).await;
    let again = get_execution(&emulator, case, &plan_arn, &execution_id).await;
    let reports = again["generatedReportDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        reports.len(),
        1,
        "case {case:?}: expected exactly one report, got {}",
        again["generatedReportDetails"]
    );
    assert_eq!(
        reports.first(),
        Some(&first),
        "case {case:?}: expected the same report on a second read, got {:?}",
        reports.first()
    );
}

/// The plan id a plan ARN carries: everything after its resource segment, which is what the
/// report's name states the plan as.
fn plan_id(plan_arn: &str) -> &str {
    plan_arn
        .split_once(":plan/")
        .map_or(plan_arn, |(_, plan_id)| plan_id)
}

/// The `CreateBucketConfiguration` a bucket outside `us-east-1` is created with: "If you
/// create a bucket in a Region other than US East (N. Virginia), your application must
/// specify the Region in the request body" (`CreateBucket$CreateBucketConfiguration`), which
/// the object store enforces with `IllegalLocationConstraintException`.
fn location_constraint(region: &str) -> Vec<u8> {
    format!(
        "<CreateBucketConfiguration><LocationConstraint>{region}</LocationConstraint>\
         </CreateBucketConfiguration>"
    )
    .into_bytes()
}

/// A `reportConfiguration` naming one Amazon S3 destination, from the members
/// `smithy_query(query="shape", shape="S3ReportOutputConfiguration",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`
/// declares: `bucketPath` ("bucket-name or bucket-name/prefix") and `bucketOwner` (the
/// account expected to own the bucket at generation time).
fn s3_report(bucket_path: &str, bucket_owner: Option<&str>) -> Value {
    let mut configuration = json!({"bucketPath": bucket_path});
    if let Some(bucket_owner) = bucket_owner {
        configuration["bucketOwner"] = json!(bucket_owner);
    }
    json!({"reportOutput": [{"s3Configuration": configuration}]})
}

/// The one report `GetPlanExecution` reports for an execution, polled for until it is there
/// or the generous [`DELIVERY_DEADLINE`] passes.
///
/// Waits for the CONDITION rather than for a duration: the report is written outside the
/// store lock, so it lands on the settle pass that follows the execution's end.
async fn the_one_report(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
) -> Value {
    let deadline = std::time::Instant::now() + DELIVERY_DEADLINE;
    loop {
        let execution = get_execution(emulator, case, plan_arn, execution_id).await;
        if let Some(report) = execution["generatedReportDetails"]
            .as_array()
            .and_then(|reports| reports.first())
        {
            return report.clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected a generated report, got {}",
            execution["generatedReportDetails"]
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
