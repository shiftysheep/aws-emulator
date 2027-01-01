// SPDX-License-Identifier: CC0-1.0

//! The alarm estate a CDK-shaped stack deploys — two metric alarms, the composite alarm that
//! rolls them up, and a metric-math alarm beside them — read back through Amazon CloudWatch
//! itself.
//!
//! RULE under test: **a stack reaches `CREATE_COMPLETE` only once every declared resource of a
//! type this emulator provisions is HELD by the service that OWNS it, under the identifier the
//! stack publishes for it — whichever call deployed the template, `CreateStack` or the execution
//! of a change set, which is the path the CDK CLI takes.** For the two CloudWatch alarm types
//! that means:
//!
//! * an `AWS::CloudWatch::CompositeAlarm` a completed stack publishes is one Amazon CloudWatch
//!   holds as a COMPOSITE alarm: `DescribeAlarms(AlarmNames=[<name>], AlarmTypes=["CompositeAlarm"])`
//!   answers HTTP 200 with EXACTLY ONE `CompositeAlarms` entry carrying that `AlarmName`, the
//!   `AlarmRule` the declaration stated over the children the same stack created, and a
//!   `StateValue` that rule derives from those children's own states — never an empty list, which
//!   is what a client indexing the first row of its own freshly deployed roll-up reads as "the
//!   alarm does not exist";
//! * an `AWS::CloudWatch::Alarm` whose nested property structures each carry the members their own
//!   contract marks required — a `Metrics` list of `MetricDataQuery` with a
//!   `MetricStat`(`Metric`+`Period`+`Stat`), beside an
//!   `ActionConfiguration.AlarmTagsPropagation.Enabled` — is a conforming declaration, so it is
//!   provisioned as written rather than refused: the stack completes instead of rolling back, and
//!   `DescribeAlarms` reports the alarm in `MetricAlarms` with those very queries.
//!
//! Required members of the nested property types, from the `cloudwatch` model
//! (`smithy_query(query="shape",shape="MetricDataQuery,MetricStat,AlarmTagsPropagation")`):
//! `MetricDataQuery$Id`, `MetricStat`'s `Metric`, `Period` and `Stat`, and
//! `AlarmTagsPropagation$Enabled`.
//!
//! The rows differ along what the rule generalises over rather than restating one recorded
//! deploy: the FORM of the alarm rule (a conjunction, a disjunction, a negation, a single state
//! function), how many children the stack declares, which state each child settles in, where the
//! roll-up's name comes from (declared or left to CloudFormation), and WHICH call deployed the
//! template. The second table varies the metric-math alarm's own shape: how many queries it
//! carries, whether one of them is an expression, the cadence they retrieve at, and which of the
//! tag-propagation members the `ActionConfiguration` states.
//!
//! Nothing is waited out: the change set, the stack and each alarm state are POLLED until the
//! condition holds, under a generous deadline.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, describe_change_set, execute_change_set};
use crate::cloudwatch_alarm_and_ecs_service_resources::cloudwatch;
use crate::dynamodb_table_resources::failure_reasons;
use crate::dynamic_references::put_parameter;
use crate::harness::{SETTLE_DEADLINE, SETTLE_POLL_INTERVAL};
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, member, output_value, router, settled_stack, xml_text, REGION,
};

/// The logical ids the app this suite is written for synthesizes: the roll-up, the two children
/// its rule may name, the metric-math alarm deployed beside them, and the metadata resource the
/// CDK adds to every synthesized stack.
const ROLL_UP_ID: &str = "RollUp0E4E0E8C";
const FIRST_CHILD_ID: &str = "FirstChildB3C1A6F2";
const SECOND_CHILD_ID: &str = "SecondChild7A0D5C11";
const MATH_ALARM_ID: &str = "MathAlarm4F2B9D30";
const METADATA_LOGICAL_ID: &str = "CDKMetadata";

/// The name of the condition the CDK guards its metadata resource with, and a property value of
/// the form it encodes its version report in.
const METADATA_CONDITION: &str = "CDKMetadataAvailable";
const ANALYTICS: &str = "v2:deflate64:H4sIAAAAAAAA";

/// The Parameter Store parameter a `DefaultStackSynthesizer` stack reads the bootstrap version
/// from, and the version this environment is bootstrapped at.
const BOOTSTRAP_VERSION_PARAMETER: &str = "/cdk-bootstrap/hnb659fds/version";
const BOOTSTRAP_VERSION: &str = "21";

/// The namespace the children and the metric-math alarm are declared over.
const NAMESPACE: &str = "Sim/RollUp";

/// The `StackStatus` the rule is stated in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The member `DescribeAlarms` answers each kind of alarm in, and the `AlarmType` value that
/// asks for the composite ones: "if you omit this parameter, only metric alarms are returned,
/// even if composite alarms or log alarms exist in the account"
/// (`DescribeAlarmsInput$AlarmTypes`), so a read of a COMPOSITE alarm names its kind.
const COMPOSITE_ALARMS_MEMBER: &str = "CompositeAlarms";
const METRIC_ALARMS_MEMBER: &str = "MetricAlarms";
const COMPOSITE_ALARM_TYPE: &str = "CompositeAlarm";
const METRIC_ALARM_TYPE: &str = "MetricAlarm";

/// Which call deploys a row's template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DeployedBy {
    /// A `CREATE` change set over the synthesized template, then `ExecuteChangeSet` — the path
    /// the CDK CLI takes.
    ChangeSet,
    /// `CreateStack` with the template inline.
    CreateStack,
}

/// The state an alarm no datapoint has been published for settles in, decided by its
/// missing-data treatment alone.
///
/// "Sets how this alarm is to handle missing data points. […] Valid Values: `breaching |
/// notBreaching | ignore | missing`"
/// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`):
/// `notBreaching` substitutes a non-breaching datapoint for every empty window, so the evaluation
/// reaches `OK`; `breaching` substitutes a breaching one, so it reaches `ALARM`; `missing` and
/// `ignore` leave the alarm in the `INSUFFICIENT_DATA` its creation set ("When this operation
/// creates an alarm, the alarm state is immediately set to INSUFFICIENT_DATA",
/// `PutMetricAlarm`).
fn settled_state(treat_missing_data: &str) -> &'static str {
    match treat_missing_data {
        "notBreaching" => "OK",
        "breaching" => "ALARM",
        _ => "INSUFFICIENT_DATA",
    }
}

/// One roll-up row: the children the template declares, the rule over them, and the states the
/// roll-up must then report — as the stack created it, and after each child state a caller
/// forces.
struct RollUp {
    case: &'static str,
    stack: &'static str,
    /// The name the roll-up's declaration states, or `None` where CloudFormation names it.
    declared_name: Option<&'static str>,
    /// The `TreatMissingData` of each child the template declares, first [`FIRST_CHILD_ID`] then
    /// [`SECOND_CHILD_ID`].
    children: &'static [&'static str],
    /// The rule as the `Fn::Sub` source the declaration carries, naming each child by its logical
    /// id — which is what makes the child a DEPENDENCY of the roll-up, so the stack creates the
    /// alarms the rule reads before the alarm that reads them.
    rule: &'static str,
    /// The state the rule derives from those children as the stack created them.
    state: &'static str,
    /// The progression a caller then drives: each step forces `(child index, state)` with
    /// `SetAlarmState` and expects the roll-up to derive the state beside it.
    forced: &'static [(&'static [(usize, &'static str)], &'static str)],
    deployed_by: DeployedBy,
}

/// The roll-up rows.
///
/// The rule grammar is CloudWatch's own
/// (`smithy_query(query="doc",shape="PutCompositeAlarmInput",member="AlarmRule")`: "ALARM", "OK",
/// "INSUFFICIENT_DATA", "AND", "OR", "NOT", and a name that "can be surrounded with
/// double-quotes (\"), but do not have to be").
fn roll_ups() -> Vec<RollUp> {
    vec![
        // A conjunction REQUIRES both children in ALARM: one of them alone does not satisfy it.
        RollUp {
            case: "a conjunction over two children, satisfied only once both are in ALARM",
            stack: "cdk-rollup-and",
            declared_name: Some("cdk-rollup-and-signal"),
            children: &["notBreaching", "notBreaching"],
            rule: "ALARM(\"${FirstChildB3C1A6F2}\") AND ALARM(\"${SecondChild7A0D5C11}\")",
            state: "OK",
            forced: &[
                (&[(0, "ALARM")], "OK"),
                (&[(1, "ALARM")], "ALARM"),
                (&[(0, "OK")], "OK"),
            ],
            deployed_by: DeployedBy::ChangeSet,
        },
        // A disjunction REFLECTS either child: one of them alone satisfies it.
        RollUp {
            case: "a disjunction over two children, satisfied by either one of them",
            stack: "cdk-rollup-or",
            declared_name: None,
            children: &["notBreaching", "notBreaching"],
            rule: "ALARM(${FirstChildB3C1A6F2}) OR ALARM(${SecondChild7A0D5C11})",
            state: "OK",
            forced: &[
                (&[(1, "ALARM")], "ALARM"),
                (&[(1, "OK")], "OK"),
                (&[(0, "ALARM")], "ALARM"),
            ],
            deployed_by: DeployedBy::ChangeSet,
        },
        // A negation over a single child, deployed by `CreateStack` instead: the rule is true
        // while the child is NOT in ALARM.
        RollUp {
            case: "a negation over one child, deployed by CreateStack",
            stack: "cdk-rollup-not",
            declared_name: Some("cdk-rollup-not-signal"),
            children: &["notBreaching"],
            rule: "NOT ALARM(${FirstChildB3C1A6F2})",
            state: "ALARM",
            forced: &[(&[(0, "ALARM")], "OK"), (&[(0, "OK")], "ALARM")],
            deployed_by: DeployedBy::CreateStack,
        },
        // A single state function over a child the stack creates BREACHING, so the roll-up is in
        // ALARM the moment the stack completes.
        RollUp {
            case: "a single state function over a breaching child",
            stack: "cdk-rollup-single",
            declared_name: None,
            children: &["breaching"],
            rule: "ALARM(${FirstChildB3C1A6F2})",
            state: "ALARM",
            forced: &[(&[(0, "INSUFFICIENT_DATA")], "OK")],
            deployed_by: DeployedBy::CreateStack,
        },
    ]
}

/// The `AWS::CloudWatch::Alarm` properties one child declares: a plain single-metric alarm whose
/// missing-data treatment decides the state it settles in.
fn child_properties(stack: &str, index: usize, treat_missing_data: &str) -> Value {
    json!({
        "AlarmName": format!("{stack}-child-{index}"),
        "Namespace": NAMESPACE,
        "MetricName": "Dropped",
        "Statistic": "Sum",
        "Period": 60,
        "EvaluationPeriods": 1,
        "Threshold": 1,
        "ComparisonOperator": "GreaterThanThreshold",
        "TreatMissingData": treat_missing_data,
    })
}

/// One metric-math row: the queries the alarm declares, the cadence they retrieve at, and the
/// tag-propagation settings its `ActionConfiguration` carries.
struct MathAlarm {
    case: &'static str,
    stack: &'static str,
    alarm_name: &'static str,
    /// The cadence every `MetricStat` of the row retrieves at, in seconds.
    period: u64,
    /// Whether the `Metrics` list carries a second query that is a math EXPRESSION over the
    /// first, rather than a single retrieval.
    expression: bool,
    /// The `AlarmTagsPropagation$Enabled` the declaration states.
    propagation_enabled: bool,
    /// The tag keys the propagation includes or excludes, if any: "You can't specify both
    /// `IncludedTagKeys` and `ExcludedTagKeys`" (`AlarmTagsPropagation`).
    included_tag_keys: Option<&'static [&'static str]>,
    excluded_tag_keys: Option<&'static [&'static str]>,
    deployed_by: DeployedBy,
}

fn math_alarms() -> Vec<MathAlarm> {
    vec![
        MathAlarm {
            case: "one retrieval at the five-minute cadence, with the tags propagated",
            stack: "cdk-math-single",
            alarm_name: "cdk-math-single-latency",
            period: 300,
            expression: false,
            propagation_enabled: true,
            included_tag_keys: None,
            excluded_tag_keys: None,
            deployed_by: DeployedBy::ChangeSet,
        },
        MathAlarm {
            case: "a retrieval and the expression over it, at the one-minute cadence",
            stack: "cdk-math-expression",
            alarm_name: "cdk-math-expression-latency",
            period: 60,
            expression: true,
            propagation_enabled: true,
            included_tag_keys: Some(&["team"]),
            excluded_tag_keys: None,
            deployed_by: DeployedBy::ChangeSet,
        },
        MathAlarm {
            case: "the propagation switched off, deployed by CreateStack",
            stack: "cdk-math-disabled",
            alarm_name: "cdk-math-disabled-latency",
            period: 300,
            expression: false,
            propagation_enabled: false,
            included_tag_keys: None,
            excluded_tag_keys: None,
            deployed_by: DeployedBy::CreateStack,
        },
        MathAlarm {
            case: "an expression whose propagation excludes a tag key, deployed by CreateStack",
            stack: "cdk-math-excluded",
            alarm_name: "cdk-math-excluded-latency",
            period: 60,
            expression: true,
            propagation_enabled: true,
            included_tag_keys: None,
            excluded_tag_keys: Some(&["noisy", "scratch"]),
            deployed_by: DeployedBy::CreateStack,
        },
    ]
}

/// The `Metrics` list one metric-math row declares: the retrieval, plus the expression over it
/// where the row carries one. "one must have `true` as the value for `ReturnData`. The result of
/// this expression is the value the alarm watches." (`MetricDataQuery`).
fn math_metrics(row: &MathAlarm) -> Value {
    if row.expression {
        return json!([
            {
                "Id": "m1",
                "ReturnData": false,
                "MetricStat": {
                    "Metric": {"Namespace": NAMESPACE, "MetricName": "Latency"},
                    "Period": row.period,
                    "Stat": "Average",
                },
            },
            {"Id": "doubled", "Expression": "m1 * 2", "ReturnData": true},
        ]);
    }
    json!([{
        "Id": "m1",
        "ReturnData": true,
        "MetricStat": {
            "Metric": {"Namespace": NAMESPACE, "MetricName": "Latency"},
            "Period": row.period,
            "Stat": "Average",
        },
    }])
}

/// The `ActionConfiguration` one metric-math row declares.
fn action_configuration(row: &MathAlarm) -> Value {
    let mut propagation = json!({"Enabled": row.propagation_enabled});
    if let Some(keys) = row.included_tag_keys {
        propagation["IncludedTagKeys"] = json!(keys);
    }
    if let Some(keys) = row.excluded_tag_keys {
        propagation["ExcludedTagKeys"] = json!(keys);
    }
    json!({"AlarmTagsPropagation": propagation})
}

/// The `AWS::CloudWatch::Alarm` properties one metric-math row declares — the conforming
/// declaration of the rule's second half.
fn math_alarm_properties(row: &MathAlarm) -> Value {
    json!({
        "AlarmName": row.alarm_name,
        "ComparisonOperator": "GreaterThanThreshold",
        "EvaluationPeriods": 1,
        "Threshold": 90,
        "Metrics": math_metrics(row),
        "ActionConfiguration": action_configuration(row),
    })
}

/// A synthesized CDK stack around `resources`: the bootstrap-version parameter and the rule over
/// it, the metadata resource and the condition guarding it, and the outputs the app publishes for
/// each resource it declares.
fn cdk_template(resources: serde_json::Map<String, Value>, outputs: Value) -> String {
    let mut declared = resources;
    declared.insert(
        METADATA_LOGICAL_ID.to_string(),
        json!({
            "Type": "AWS::CDK::Metadata",
            "Properties": {"Analytics": ANALYTICS},
            "Condition": METADATA_CONDITION,
        }),
    );
    json!({
        "Parameters": {
            "BootstrapVersion": {
                "Type": "AWS::SSM::Parameter::Value<String>",
                "Default": BOOTSTRAP_VERSION_PARAMETER,
                "Description": "Version of the CDK Bootstrap resources in this environment",
            },
        },
        "Rules": {
            "CheckBootstrapVersion": {
                "Assertions": [{
                    "Assert": {"Fn::Not": [{"Fn::Contains": [
                        ["1", "2", "3", "4", "5"], {"Ref": "BootstrapVersion"},
                    ]}]},
                    "AssertDescription":
                        "CDK bootstrap stack version 6 required. Please run 'cdk bootstrap' \
                         with a recent version of the CDK CLI.",
                }],
            },
        },
        "Conditions": {
            METADATA_CONDITION: {"Fn::Or": [
                {"Fn::Equals": [{"Ref": "AWS::Region"}, REGION]},
                {"Fn::Equals": [{"Ref": "AWS::Region"}, "eu-west-1"]},
            ]},
        },
        "Resources": Value::Object(declared),
        "Outputs": outputs,
    })
    .to_string()
}

/// The template one roll-up row deploys: a metric alarm per child, the roll-up over them, and a
/// conforming metric-math alarm beside them — so the roll-up is never read as provisioned only
/// when it is the one thing in the template.
fn roll_up_template(row: &RollUp) -> String {
    let mut resources = serde_json::Map::new();
    for (index, treatment) in row.children.iter().enumerate() {
        let logical_id = if index == 0 {
            FIRST_CHILD_ID
        } else {
            SECOND_CHILD_ID
        };
        resources.insert(
            logical_id.to_string(),
            json!({
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": child_properties(row.stack, index, treatment),
                "Metadata": {"aws:cdk:path": format!("{}/Child{index}/Resource", row.stack)},
            }),
        );
    }
    let mut composite = json!({"AlarmRule": {"Fn::Sub": row.rule}});
    if let Some(name) = row.declared_name {
        composite["AlarmName"] = json!(name);
    }
    resources.insert(
        ROLL_UP_ID.to_string(),
        json!({
            "Type": "AWS::CloudWatch::CompositeAlarm",
            "Properties": composite,
            "Metadata": {"aws:cdk:path": format!("{}/RollUp/Resource", row.stack)},
        }),
    );
    let beside = MathAlarm {
        case: row.case,
        stack: row.stack,
        alarm_name: "cdk-rollup-beside-latency",
        period: 300,
        expression: false,
        propagation_enabled: true,
        included_tag_keys: None,
        excluded_tag_keys: None,
        deployed_by: row.deployed_by,
    };
    let mut beside_properties = math_alarm_properties(&beside);
    beside_properties["AlarmName"] = json!(format!("{}-beside", row.stack));
    resources.insert(
        MATH_ALARM_ID.to_string(),
        json!({"Type": "AWS::CloudWatch::Alarm", "Properties": beside_properties}),
    );
    let mut outputs = json!({
        "RollUpName": {"Value": {"Ref": ROLL_UP_ID}},
        "RollUpArn": {"Value": {"Fn::GetAtt": [ROLL_UP_ID, "Arn"]}},
        "FirstChildName": {"Value": {"Ref": FIRST_CHILD_ID}},
        "BesideName": {"Value": {"Ref": MATH_ALARM_ID}},
    });
    if row.children.len() > 1 {
        outputs["SecondChildName"] = json!({"Value": {"Ref": SECOND_CHILD_ID}});
    }
    cdk_template(resources, outputs)
}

/// The template one metric-math row deploys: the alarm alone, inside the same CDK scaffolding.
fn math_template(row: &MathAlarm) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        MATH_ALARM_ID.to_string(),
        json!({
            "Type": "AWS::CloudWatch::Alarm",
            "Properties": math_alarm_properties(row),
            "Metadata": {"aws:cdk:path": format!("{}/MathAlarm/Resource", row.stack)},
        }),
    );
    cdk_template(
        resources,
        json!({"AlarmName": {"Value": {"Ref": MATH_ALARM_ID}}}),
    )
}

/// Poll `DescribeChangeSet` the way a client's waiter does, and answer the status the creation
/// SETTLED on — the condition, never a span of the clock.
async fn settled_change_set_status(
    case: &str,
    router: &MultiServiceRouter,
    change_set: &str,
    stack: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = describe_change_set(router, change_set, Some(stack)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if reported == CREATE_COMPLETE || reported == "FAILED" {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the change set {change_set} to settle, last saw {reported:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Deploy one template the way `deployed_by` says a client deployed it, and answer the
/// `DescribeStacks` body of the settled stack — asserting it reached `CREATE_COMPLETE`, which is
/// the first half of the rule: a conforming declaration is provisioned rather than rolled back.
async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
    deployed_by: DeployedBy,
) -> String {
    put_parameter(
        router,
        case,
        BOOTSTRAP_VERSION_PARAMETER,
        "String",
        BOOTSTRAP_VERSION,
    )
    .await;
    match deployed_by {
        DeployedBy::CreateStack => {
            let (code, body) = create_stack(router, stack, template, &acknowledging_iam(&[])).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from CreateStack, got {code} {body}"
            );
        }
        DeployedBy::ChangeSet => {
            let change_set = format!("{stack}-changeset");
            let (code, body) = create_change_set(
                router,
                stack,
                &change_set,
                &acknowledging_iam(&[
                    member("ChangeSetType", "CREATE"),
                    member("TemplateBody", template),
                ]),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from CreateChangeSet, got {code} {body}"
            );
            let planned = settled_change_set_status(case, router, &change_set, stack).await;
            assert_eq!(
                planned, CREATE_COMPLETE,
                "case {case:?}: expected the change set to be available to execute, got \
                 {planned:?}"
            );
            let (code, body) = execute_change_set(router, &change_set, Some(stack)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from ExecuteChangeSet, got {code} {body}"
            );
        }
    }
    let described = settled_stack(router, case, stack).await;
    let reported = xml_text(&described, "StackStatus");
    assert_eq!(
        reported.as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the deployment to complete the stack, got {reported:?} because \
         {:?}",
        failure_reasons(router, stack).await
    );
    described
}

/// Every entry `DescribeAlarms` reports for `name` under `member_name`, asking for the alarm
/// `kind` — the read a client makes about one alarm it just deployed.
async fn alarms_named(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    kind: &str,
    member_name: &str,
) -> Vec<Value> {
    let (status, document) = cloudwatch(
        router,
        "DescribeAlarms",
        &json!({"AlarmNames": [name], "AlarmTypes": [kind]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAlarms for {name:?}, got {status} with \
         {document}"
    );
    document
        .get(member_name)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|alarm| alarm.get("AlarmName").and_then(Value::as_str) == Some(name))
        .collect()
}

/// The one alarm of `kind` CloudWatch reports for `name` — exactly one row, which is what a
/// client indexing the first entry of its own deployed alarm is entitled to.
async fn the_one_alarm(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    kind: &str,
    member_name: &str,
) -> Value {
    let reported = alarms_named(router, case, name, kind, member_name).await;
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected Amazon CloudWatch to report exactly one {kind} named {name:?} — \
         the one the completed stack published — got {reported:?}"
    );
    reported.into_iter().next().unwrap_or(Value::Null)
}

/// How often a caller looks again for a derived alarm state, and for how long: a composite
/// alarm's state is DERIVED from the alarms its rule names rather than written by the caller, so
/// what is waited for is that derivation APPEARING, under a generous deadline.
const DERIVATION_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);
/// See [`DERIVATION_DEADLINE`].
const DERIVATION_LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(50);

/// The one alarm of `kind` named `name`, once it reports the state `expected` — polled for,
/// never waited out.
///
/// Both kinds of alarm reach their state by an evaluation the clock owes rather than by the call
/// that configured them: "When this operation creates an alarm, the alarm state is immediately
/// set to INSUFFICIENT_DATA. The alarm is then evaluated and its state is set appropriately"
/// (`PutMetricAlarm`), and a composite alarm's state is DERIVED from the alarms its rule names.
/// So what a caller waits for is that evaluation appearing.
async fn alarm_in_state(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    kind: &str,
    member_name: &str,
    expected: &str,
) -> Value {
    let deadline = Instant::now() + DERIVATION_DEADLINE;
    loop {
        let last = the_one_alarm(router, case, name, kind, member_name).await;
        if last.get("StateValue").and_then(Value::as_str) == Some(expected) {
            return last;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the {kind} {name:?} to reach {expected:?}, last got {last:?}"
        );
        tokio::time::sleep(DERIVATION_LOOK_AGAIN).await;
    }
}

/// The composite alarm `name`, once its rule derives the state `expected` from its children.
async fn derived_composite(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    expected: &str,
) -> Value {
    alarm_in_state(
        router,
        case,
        name,
        COMPOSITE_ALARM_TYPE,
        COMPOSITE_ALARMS_MEMBER,
        expected,
    )
    .await
}

/// The metric alarm `name`, once its own evaluation reaches the state `expected`.
async fn evaluated_metric_alarm(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    expected: &str,
) -> Value {
    alarm_in_state(
        router,
        case,
        name,
        METRIC_ALARM_TYPE,
        METRIC_ALARMS_MEMBER,
        expected,
    )
    .await
}

/// The queries CloudWatch reports, with the EMPTY dimension list a metric that selects by no
/// dimension is reported with dropped — "The dimensions for the metric" (`Metric$Dimensions`) is
/// a list, so a declaration naming none reads back as the empty one. Everything else must be the
/// declaration as written.
fn without_empty_dimensions(metrics: &Value) -> Value {
    let mut queries = metrics.clone();
    for query in queries.as_array_mut().into_iter().flatten() {
        let Some(metric) = query
            .pointer_mut("/MetricStat/Metric")
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        if metric
            .get("Dimensions")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
        {
            metric.remove("Dimensions");
        }
    }
    queries
}

/// Force the state of one alarm, the way a runbook exercises a roll-up: "Temporarily sets the
/// state of an alarm for testing purposes" (`SetAlarmState`).
async fn force_state(router: &MultiServiceRouter, case: &str, name: &str, state: &str) {
    let (status, body) = cloudwatch(
        router,
        "SetAlarmState",
        &json!({
            "AlarmName": name,
            "StateValue": state,
            "StateReason": "exercising the roll-up",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from SetAlarmState({name}, {state}), got {status} with \
         {body}"
    );
}

/// The rule the stack really put: the declaration's `Fn::Sub` source with each child's logical id
/// replaced by the name that child was created under, which is what `Ref` resolves to.
fn resolved_rule(source: &str, child_names: &[String]) -> String {
    let mut resolved = source.to_string();
    for (index, logical_id) in [FIRST_CHILD_ID, SECOND_CHILD_ID].into_iter().enumerate() {
        if let Some(name) = child_names.get(index) {
            resolved = resolved.replace(&format!("${{{logical_id}}}"), name);
        }
    }
    resolved
}

/// RULE (above), first half: the composite alarm a CDK-shaped stack declares is one Amazon
/// CloudWatch reports under `CompositeAlarms`, with the declared rule and the state that rule
/// derives from the children the same stack created — and it keeps deriving as those children
/// move.
#[tokio::test]
async fn a_stack_deployed_composite_alarm_is_reported_by_describe_alarms() {
    for row in roll_ups() {
        let router = router();
        let case = row.case;
        let described = deploy(
            &router,
            case,
            row.stack,
            &roll_up_template(&row),
            row.deployed_by,
        )
        .await;

        // The children the rule reads are each a metric alarm CloudWatch holds, in the state
        // their own missing-data treatment settles them in.
        let mut child_names: Vec<String> = Vec::new();
        for (index, treatment) in row.children.iter().enumerate() {
            let key = if index == 0 {
                "FirstChildName"
            } else {
                "SecondChildName"
            };
            let name = output_value(&described, key).unwrap_or_default();
            assert_eq!(
                name,
                format!("{}-child-{index}", row.stack),
                "case {case:?}: expected the stack to publish the declared child name under \
                 {key}, got {name:?}"
            );
            let wanted = settled_state(treatment);
            let child = evaluated_metric_alarm(&router, case, &name, wanted).await;
            assert_eq!(
                child.get("StateValue").and_then(Value::as_str),
                Some(wanted),
                "case {case:?}: expected the child {name:?} treating missing data as \
                 {treatment:?} to settle in {wanted}, got {child:?}"
            );
            child_names.push(name);
        }

        // The metric-math alarm deployed beside them is held too: a conforming nested
        // declaration is provisioned, not refused.
        let beside = format!("{}-beside", row.stack);
        let held = the_one_alarm(
            &router,
            case,
            &beside,
            METRIC_ALARM_TYPE,
            METRIC_ALARMS_MEMBER,
        )
        .await;
        assert!(
            held.get("Metrics").and_then(Value::as_array).is_some(),
            "case {case:?}: expected the metric-math alarm beside the roll-up to carry the \
             queries it declared, got {held:?}"
        );

        // The roll-up itself: ONE row, under the name the stack published, carrying the rule the
        // declaration stated and the state that rule derives.
        let name = output_value(&described, "RollUpName").unwrap_or_default();
        match row.declared_name {
            Some(declared) => assert_eq!(
                name, declared,
                "case {case:?}: expected Ref to answer the declared roll-up name, got {name:?}"
            ),
            None => {
                let prefix = format!("{}-{ROLL_UP_ID}-", row.stack);
                assert!(
                    name.starts_with(&prefix),
                    "case {case:?}: expected a generated name of the form {prefix}<unique>, got \
                     {name:?}"
                );
            }
        }
        let alarm = derived_composite(&router, case, &name, row.state).await;
        let expected_rule = resolved_rule(row.rule, &child_names);
        assert_eq!(
            alarm.get("AlarmRule").and_then(Value::as_str),
            Some(expected_rule.as_str()),
            "case {case:?}: expected CloudWatch to hold the declared rule {expected_rule:?}, got \
             {alarm:?}"
        );
        // The ARN the stack published for the roll-up is the one CloudWatch holds it under.
        let published_arn = output_value(&described, "RollUpArn").unwrap_or_default();
        assert_eq!(
            alarm.get("AlarmArn").and_then(Value::as_str),
            Some(published_arn.as_str()),
            "case {case:?}: expected the published ARN {published_arn:?} to be the alarm's own, \
             got {alarm:?}"
        );

        // ...and it keeps deriving: each forced child state moves the roll-up exactly as far as
        // the rule's own semantics allow.
        for (forced, expected) in row.forced {
            for (index, state) in *forced {
                let child = child_names
                    .get(*index)
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: the row names child {index}"));
                force_state(&router, case, &child, state).await;
                // The force is in effect before the roll-up is read, so a step that leaves the
                // roll-up where it was still says something about the rule.
                let forced_child = evaluated_metric_alarm(&router, case, &child, state).await;
                assert_eq!(
                    forced_child.get("StateValue").and_then(Value::as_str),
                    Some(*state),
                    "case {case:?}: expected the forced state {state:?} to stand on {child:?}, \
                     got {forced_child:?}"
                );
            }
            let moved = derived_composite(&router, case, &name, expected).await;
            assert_eq!(
                moved.get("StateValue").and_then(Value::as_str),
                Some(*expected),
                "case {case:?}: expected the roll-up to derive {expected:?} after {forced:?}, got \
                 {moved:?}"
            );
        }
    }
}

/// RULE (above), second half: a metric-math alarm whose nested structures each carry the members
/// they require deploys as written — the stack completes rather than rolling back, and
/// CloudWatch holds the alarm with the queries and the action configuration the declaration
/// stated.
#[tokio::test]
async fn a_conforming_metric_math_alarm_deploys_instead_of_rolling_the_stack_back() {
    for row in math_alarms() {
        let router = router();
        let case = row.case;
        let described = deploy(
            &router,
            case,
            row.stack,
            &math_template(&row),
            row.deployed_by,
        )
        .await;
        let name = output_value(&described, "AlarmName").unwrap_or_default();
        assert_eq!(
            name, row.alarm_name,
            "case {case:?}: expected the stack to publish the declared alarm name, got {name:?}"
        );

        let alarm = the_one_alarm(
            &router,
            case,
            &name,
            METRIC_ALARM_TYPE,
            METRIC_ALARMS_MEMBER,
        )
        .await;

        // The queries the declaration stated, as the declaration stated them: the cadence and
        // the designation of the watched series travel as the numbers and booleans the call
        // models them as, not as the text a template carries.
        let declared = math_metrics(&row);
        let reported = alarm
            .get("Metrics")
            .map(without_empty_dimensions)
            .unwrap_or(Value::Null);
        assert_eq!(
            reported,
            declared,
            "case {case:?}: expected CloudWatch to hold the declared queries {declared}, got {:?}",
            alarm.get("Metrics")
        );
        let settings = action_configuration(&row);
        assert_eq!(
            alarm.get("ActionConfiguration"),
            Some(&settings),
            "case {case:?}: expected CloudWatch to hold the declared action configuration \
             {settings}, got {:?}",
            alarm.get("ActionConfiguration")
        );
        assert_eq!(
            alarm.get("Threshold").and_then(Value::as_f64),
            Some(90.0),
            "case {case:?}: expected the declared threshold, got {:?}",
            alarm.get("Threshold")
        );
        assert_eq!(
            alarm.get("ComparisonOperator").and_then(Value::as_str),
            Some("GreaterThanThreshold"),
            "case {case:?}: expected the declared comparison operator, got {:?}",
            alarm.get("ComparisonOperator")
        );
    }
}
