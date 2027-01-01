// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch ALARM STATES a generated execution report carries, driven over the wire.
//!
//! THE RULE UNDER TEST: `ReportConfiguration` is documented as producing a report that
//! "includes execution events, plan configuration, and CloudWatch alarm states", so the
//! report a finished execution generates carries, for each alarm the plan associates, the
//! state Amazon CloudWatch holds for the alarm that record's `resourceIdentifier` names —
//! whatever state that is, read in the Region the identifier names and in the Region the
//! execution ran in for an identifier that names none. An identifier CloudWatch answers
//! nothing for carries no state at all, which is the absence of an answer rather than a
//! state.
//!
//! The rows span what the rule generalises over: the form of the identifier (an alarm ARN or
//! a bare alarm name), the Region it names, every `StateValue` CloudWatch declares
//! (`ALARM | OK | INSUFFICIENT_DATA`), the `AlarmType` the plan associates the alarm as, and
//! an identifier the account holds no alarm under.
//!
//! Amazon CloudWatch and Amazon S3 are mounted beside this service on ONE shared engine, so
//! the alarms are alarms that store really holds and the document read back is an object the
//! object store really took.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, create_plan, decide, get_execution, object_address, plan_request,
    poll_until_state, report_document, role_arn, start_execution, workflow_of, Emulator, ACCOUNT,
    DELIVERY_DEADLINE, POLL_INTERVAL,
};

/// The Region the execution targets, which is also the Region the report is written in and
/// the one an identifier naming no Region is read in.
const TARGET_REGION: &str = "us-west-2";

/// The plan's other Region, where one of the alarms lives.
const OTHER_REGION: &str = "us-east-1";

/// The two Regions the plan covers.
const REGIONS: [&str; 2] = [OTHER_REGION, TARGET_REGION];

/// The bucket the report is delivered into.
const BUCKET: &str = "switch-reports";

/// The `StateValue` values CloudWatch declares
/// (`smithy_query(query="shape", shape="StateValue", model_path="services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/smithy-model/com-amazonaws-cloudwatch-graniteserviceversion20100801.json")`:
/// `OK | ALARM | INSUFFICIENT_DATA`). An alarm is created in `INSUFFICIENT_DATA` — "When you
/// create an alarm, the alarm state is immediately set to INSUFFICIENT_DATA"
/// (`PutMetricAlarm`) — and `SetAlarmState` is what moves it to either of the others.
const ALARM: &str = "ALARM";
const OK: &str = "OK";
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// One alarm the plan associates: how it is identified, which state CloudWatch is to hold it
/// in, and what the report is to carry for it.
struct Associated {
    case: &'static str,
    /// The name the plan associates the alarm under — the key of `associatedAlarms`.
    name: &'static str,
    /// The alarm `PutMetricAlarm` creates, and the Region it is created in; `None` for a
    /// record naming an alarm the account holds none of.
    alarm: Option<(&'static str, &'static str)>,
    /// The state `SetAlarmState` forces on it, if any.
    forced: Option<&'static str>,
    /// How the plan's record identifies the alarm, built from the alarm above.
    identifier: fn(&str, &str) -> String,
    /// The `AlarmType` the plan associates it as: `applicationHealth` or `trigger`.
    alarm_type: &'static str,
    /// The `stateValue` the report is to carry, or `None` for no state at all.
    reported: Option<&'static str>,
}

/// RULE: the report of a finished execution carries, for each alarm its plan associates, the
/// state CloudWatch holds for the alarm the record names.
#[tokio::test]
async fn the_report_carries_the_cloudwatch_state_of_each_associated_alarm() {
    let rows = [
        Associated {
            case: "an alarm of the execution's Region, identified by its ARN, in ALARM",
            name: "health",
            alarm: Some(("switch-health", TARGET_REGION)),
            forced: Some(ALARM),
            identifier: alarm_arn,
            alarm_type: "applicationHealth",
            reported: Some(ALARM),
        },
        Associated {
            case: "an alarm of the plan's other Region, identified by its ARN, in OK",
            name: "counterpart",
            alarm: Some(("switch-counterpart", OTHER_REGION)),
            forced: Some(OK),
            identifier: alarm_arn,
            alarm_type: "applicationHealth",
            reported: Some(OK),
        },
        Associated {
            case: "an alarm identified by its bare name, read in the execution's Region",
            name: "trigger",
            alarm: Some(("switch-trigger", TARGET_REGION)),
            forced: Some(ALARM),
            identifier: |_, name| name.to_string(),
            alarm_type: "trigger",
            reported: Some(ALARM),
        },
        Associated {
            case: "an alarm nothing has moved, which stands where its creation left it",
            name: "fresh",
            alarm: Some(("switch-fresh", TARGET_REGION)),
            forced: None,
            identifier: alarm_arn,
            alarm_type: "applicationHealth",
            reported: Some(INSUFFICIENT_DATA),
        },
        Associated {
            case: "an identifier the account holds no alarm under",
            name: "absent",
            alarm: None,
            forced: None,
            identifier: |_, _| alarm_arn(TARGET_REGION, "no-such-alarm"),
            alarm_type: "trigger",
            reported: None,
        },
    ];

    let emulator = Emulator::with_objects_and_alarms();
    let (status, body) = emulator
        .s3(TARGET_REGION, "PUT", &format!("/{BUCKET}"), &location_constraint())
        .await;
    assert_eq!(
        status,
        200,
        "CreateBucket expected 200, got {status} with {}",
        String::from_utf8_lossy(&body)
    );

    // The alarms the plan associates, created and moved through CloudWatch's own API: what
    // the report carries for one is what that store holds for it.
    let mut associated = serde_json::Map::new();
    for row in &rows {
        if let Some((alarm_name, region)) = row.alarm {
            let (status, answered) = emulator
                .cloudwatch(region, "PutMetricAlarm", &metric_alarm(alarm_name))
                .await;
            assert_eq!(
                status, 200,
                "case {:?}: PutMetricAlarm expected 200, got {status} with {answered}",
                row.case
            );
            if let Some(state) = row.forced {
                let (status, answered) = emulator
                    .cloudwatch(
                        region,
                        "SetAlarmState",
                        &json!({
                            "AlarmName": alarm_name,
                            "StateValue": state,
                            "StateReason": format!("the operator put {alarm_name} in {state}"),
                        }),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: SetAlarmState expected 200, got {status} with {answered}",
                    row.case
                );
            }
        }
        let (alarm_name, region) = row.alarm.unwrap_or(("", TARGET_REGION));
        associated.insert(
            row.name.to_string(),
            json!({
                "resourceIdentifier": (row.identifier)(region, alarm_name),
                "alarmType": row.alarm_type,
                "externalId": "a-secret-external-id",
            }),
        );
    }

    let plan_name = "AlarmStates";
    let mut request = plan_request(
        plan_name,
        REGIONS,
        &role_arn("ArcRegionSwitchRole"),
        json!([workflow_of("activate", vec![approval_step("Approve")])]),
    );
    request["reportConfiguration"] = json!({
        "reportOutput": [{"s3Configuration": {"bucketPath": BUCKET, "bucketOwner": ACCOUNT}}]
    });
    request["associatedAlarms"] = Value::Object(associated);
    let case = "a plan associating alarms CloudWatch holds";
    let plan_arn = create_plan(&emulator, case, &request).await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

    // The execution runs to its end the way a real one does, which is what owes the report.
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
    poll_until_state(&emulator, case, &plan_arn, &execution_id, &["completed"]).await;

    let document = the_report_document(&emulator, case, &plan_arn, &execution_id).await;
    let reported = document["planConfiguration"]["associatedAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        reported.len(),
        rows.len(),
        "expected one entry per associated alarm, got {}",
        document["planConfiguration"]["associatedAlarms"]
    );

    for row in &rows {
        let case = row.case;
        let entry = reported
            .iter()
            .find(|entry| entry["name"].as_str() == Some(row.name))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the report to carry {}, got {document}", row.name)
            });
        let state = &entry["state"];
        match row.reported {
            None => assert!(
                state.is_null(),
                "case {case:?}: expected no state for an alarm nothing answered for, got {entry}"
            ),
            Some(expected) => {
                assert_eq!(
                    state["stateValue"].as_str(),
                    Some(expected),
                    "case {case:?}: expected the state CloudWatch holds ({expected}), got {entry}"
                );
                // And it is the state that store itself answers with, read back through
                // CloudWatch's own API rather than only against the table.
                let (alarm_name, region) = row.alarm.unwrap_or_default();
                assert_eq!(
                    state["stateValue"].as_str(),
                    described_state(&emulator, case, region, alarm_name).await.as_deref(),
                    "case {case:?}: expected the report to agree with DescribeAlarms, got {entry}"
                );
                if row.forced.is_some() {
                    assert!(
                        state["stateReason"]
                            .as_str()
                            .is_some_and(|reason| reason.contains(alarm_name)),
                        "case {case:?}: expected the alarm's own explanation, got {entry}"
                    );
                }
                assert!(
                    state["stateUpdatedTimestamp"].is_string(),
                    "case {case:?}: expected when the alarm's state was last updated, got {entry}"
                );
            }
        }
        assert_eq!(
            entry["alarmType"].as_str(),
            Some(row.alarm_type),
            "case {case:?}: expected the alarm reported as the plan associates it, got {entry}"
        );
    }

    // An alarm's `externalId` is "The external ID (secret key) for the configuration", so no
    // alarm state ever brings one into the object.
    let rendered = document.to_string();
    assert!(
        !rendered.contains("a-secret-external-id"),
        "expected no alarm secret in the report document, got {rendered}"
    );
}

/// The ARN CloudWatch holds an alarm of `region` under:
/// `arn:aws:cloudwatch:<region>:<account>:alarm:<AlarmName>`.
fn alarm_arn(region: &str, alarm_name: &str) -> String {
    format!("arn:aws:cloudwatch:{region}:{ACCOUNT}:alarm:{alarm_name}")
}

/// The `PutMetricAlarm` request one of these alarms is created by, with the members that
/// operation requires of a metric alarm: the series it watches, the period and count of
/// periods it evaluates, and the comparison it makes against its threshold.
fn metric_alarm(alarm_name: &str) -> Value {
    json!({
        "AlarmName": alarm_name,
        "Namespace": "Custom/RegionSwitch",
        "MetricName": "UnHealthyHostCount",
        // "Valid values are 10, 20, 30, and any multiple of 60" (`PutMetricAlarmInput$Period`).
        "Period": 60,
        "EvaluationPeriods": 1,
        "Statistic": "Maximum",
        "ComparisonOperator": "GreaterThanThreshold",
        "Threshold": 0.0,
    })
}

/// The `StateValue` `DescribeAlarms` answers for one alarm.
async fn described_state(
    emulator: &Emulator,
    case: &str,
    region: &str,
    alarm_name: &str,
) -> Option<String> {
    let (status, answered) = emulator
        .cloudwatch(
            region,
            "DescribeAlarms",
            &json!({"AlarmNames": [alarm_name]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeAlarms expected 200, got {status} with {answered}"
    );
    answered["MetricAlarms"]
        .as_array()
        .and_then(|alarms| alarms.first())
        .and_then(|alarm| alarm["StateValue"].as_str())
        .map(str::to_string)
}

/// The `CreateBucketConfiguration` a bucket outside `us-east-1` is created with: "If you
/// create a bucket in a Region other than US East (N. Virginia), your application must
/// specify the Region in the request body" (`CreateBucket$CreateBucketConfiguration`).
fn location_constraint() -> Vec<u8> {
    format!(
        "<CreateBucketConfiguration><LocationConstraint>{TARGET_REGION}</LocationConstraint>\
         </CreateBucketConfiguration>"
    )
    .into_bytes()
}

/// The report document of one finished execution, read out of the object store at the
/// location `GetPlanExecution` reports for it.
///
/// Waits for the CONDITION rather than for a duration: the report is written outside the
/// store lock, so it lands on the settle pass that follows the execution's end.
async fn the_report_document(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
) -> Value {
    let deadline = std::time::Instant::now() + DELIVERY_DEADLINE;
    let location = loop {
        let execution = get_execution(emulator, case, plan_arn, execution_id).await;
        let location = execution["generatedReportDetails"]
            .as_array()
            .and_then(|reports| reports.first())
            .map(|report| report["reportOutput"]["s3ReportOutput"]["s3ObjectKey"].clone())
            .and_then(|key| key.as_str().map(str::to_string));
        if let Some(location) = location {
            break location;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected a generated report, got {}",
            execution["generatedReportDetails"]
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let (bucket, key) = object_address(&location);
    assert_eq!(
        bucket, BUCKET,
        "case {case:?}: expected the location to name the configured bucket, got {location:?}"
    );
    let (status, stored) = emulator
        .s3(TARGET_REGION, "GET", &format!("/{BUCKET}/{key}"), &[])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the report object at {key:?} to be served, got {status}"
    );
    report_document(case, &stored)
}
