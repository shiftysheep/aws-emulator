// SPDX-License-Identifier: CC0-1.0

//! Amazon Redshift's SCHEDULE, LIMIT, ACTION and SNAPSHOT types are resource types a template
//! may DECLARE: every operation that submits a template admits a body declaring one.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the
//! catalogue a submitted template is held to, so a body declaring it is admitted** — the half
//! of the rule this crate owns on its own. It is the mirror of `unrecognized_resource_types.rs`,
//! which pins the other direction: a type CloudFormation does NOT know is refused `Template
//! format error: Unrecognized resource types: [<types>]`, and that refusal must never be the
//! answer for a type AWS publishes.
//!
//! What the stack then DOES with each declaration — the call to Amazon Redshift's own
//! `CreateSnapshotSchedule`, `CreateUsageLimit`, `CreateScheduledAction` or
//! `CreateClusterSnapshot`, what that service holds afterwards, its removal with the stack and
//! the refusal a value that service will not take earns — needs that service mounted beside
//! this one, so it lives in the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_redshift_schedules_and_limits.rs`). This
//! suite asserts admission alone, which is what a client sees before any resource is attempted.
//!
//! The rows differ along what the rule generalises over: which of the four types the body
//! declares, whether the declaration NAMES the resource or leaves the name to CloudFormation,
//! whether it carries the type's own `Tags`, the template spelling (JSON and YAML), how many
//! resources one body declares and whether they stand beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};

use crate::stack_lifecycle::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The four types under test, spelled as the "AWS resource and property types reference"
/// spells them.
const SCHEDULE: &str = "AWS::Redshift::SnapshotSchedule";
const LIMIT: &str = "AWS::Redshift::UsageLimit";
const ACTION: &str = "AWS::Redshift::ScheduledAction";
const SNAPSHOT: &str = "AWS::Redshift::Snapshot";

/// The cluster the limit, the action and the snapshot are declared over. A body is admitted
/// before anything is asked of Amazon Redshift, so the identifier here names no resource of
/// this run.
const CLUSTER: &str = "a-warehouse";

/// The role a scheduled action declares it runs as.
const SCHEDULER_ROLE: &str = "arn:aws:iam::000000000000:role/RedshiftScheduler";

/// One row: a template body declaring one or more of the types, and the name of the stack it is
/// submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // A schedule naming itself, with the identifier read back through `Ref`.
        Row {
            case: "a named snapshot schedule, with Ref read back",
            stack_name: "redshift-schedule-admitted",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{"Schedule": {{"Type": "{SCHEDULE}",
                       "Properties": {{"ScheduleIdentifier": "cfn-schedule-admitted",
                         "ScheduleDescription": "Twice a day",
                         "ScheduleDefinitions": ["rate(12 hours)"]}}}}}},
                     "Outputs": {{"ScheduleRef": {{"Value": {{"Ref": "Schedule"}}}}}}}}"#
            ),
        },
        // The same type with its name left to CloudFormation, and the type's own `Tags`.
        Row {
            case: "an unnamed snapshot schedule carrying tags",
            stack_name: "redshift-schedule-generated-name",
            template: format!(
                r#"{{"Resources": {{"Schedule": {{"Type": "{SCHEDULE}",
                     "Properties": {{"ScheduleDefinitions": ["cron(30 12 *)"],
                       "Tags": [{{"Key": "team", "Value": "analytics"}}]}}}}}}}}"#
            ),
        },
        // A usage limit, which names itself nowhere: its identifier is the one Amazon Redshift
        // mints, so the declaration carries only what is bounded and on which cluster.
        Row {
            case: "a usage limit on one feature of a cluster",
            stack_name: "redshift-limit-admitted",
            template: format!(
                r#"{{"Resources": {{"Limit": {{"Type": "{LIMIT}",
                     "Properties": {{"ClusterIdentifier": "{CLUSTER}",
                       "FeatureType": "spectrum", "LimitType": "data-scanned",
                       "Amount": 1, "Period": "monthly", "BreachAction": "log"}}}}}},
                     "Outputs": {{"LimitRef": {{"Value": {{"Ref": "Limit"}}}}}}}}"#
            ),
        },
        // A scheduled action, whose `TargetAction` is a STRUCTURE naming the operation the
        // scheduler runs and the cluster it runs it on.
        Row {
            case: "a scheduled action that pauses a cluster",
            stack_name: "redshift-action-admitted",
            template: format!(
                r#"{{"Resources": {{"Action": {{"Type": "{ACTION}",
                     "Properties": {{"ScheduledActionName": "cfn-action-admitted",
                       "Schedule": "cron(0 22 * * ? *)", "IamRole": "{SCHEDULER_ROLE}",
                       "Enable": true,
                       "TargetAction": {{"PauseCluster": {{"ClusterIdentifier": "{CLUSTER}"}}}}}}}}}},
                     "Outputs": {{"ActionRef": {{"Value": {{"Ref": "Action"}}}}}}}}"#
            ),
        },
        // The YAML spelling of a manual snapshot, with the short-form `Ref` in its output.
        Row {
            case: "the YAML spelling of a manual cluster snapshot",
            stack_name: "redshift-snapshot-yaml",
            template: format!(
                "\
Resources:
  Backup:
    Type: {SNAPSHOT}
    Properties:
      SnapshotIdentifier: cfn-snapshot-yaml
      ClusterIdentifier: {CLUSTER}
      ManualSnapshotRetentionPeriod: 7
      Tags:
        - Key: team
          Value: analytics
Outputs:
  SnapshotRef:
    Value: !Ref Backup
"
            ),
        },
        // All four in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "all four types beside a resource of another type",
            stack_name: "redshift-schedules-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "Schedule": {{"Type": "{SCHEDULE}",
                       "Properties": {{"ScheduleDefinitions": ["rate(12 hours)"]}}}},
                     "Limit": {{"Type": "{LIMIT}",
                       "Properties": {{"ClusterIdentifier": "{CLUSTER}",
                         "FeatureType": "concurrency-scaling", "LimitType": "time",
                         "Amount": 60}}}},
                     "Action": {{"Type": "{ACTION}",
                       "Properties": {{"Schedule": "at(2026-03-04T17:27:00)",
                         "IamRole": "{SCHEDULER_ROLE}",
                         "TargetAction": {{"ResumeCluster": {{"ClusterIdentifier": "{CLUSTER}"}}}}}}}},
                     "Backup": {{"Type": "{SNAPSHOT}",
                       "Properties": {{"ClusterIdentifier": "{CLUSTER}"}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "redshift-schedules-topic"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring these types,
/// and so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_these_redshift_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: each type is published and recognised, while a
/// near-miss spelling of one still is not.
#[test]
fn the_catalogue_publishes_each_of_these_redshift_types() {
    for resource_type in [SCHEDULE, LIMIT, ACTION, SNAPSHOT] {
        assert!(
            AWS_RESOURCE_TYPES.contains(&resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does. Each is a spelling the resource
    // reference does NOT publish — a plural, a dropped word, and a word order of its own.
    for misspelled in [
        "AWS::Redshift::SnapshotSchedules",
        "AWS::Redshift::Schedule",
        "AWS::Redshift::UsageLimits",
        "AWS::Redshift::Limit",
        "AWS::Redshift::ScheduledActions",
        "AWS::Redshift::ActionSchedule",
        "AWS::Redshift::Snapshots",
        "AWS::Redshift::ClusterSnapshot",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
