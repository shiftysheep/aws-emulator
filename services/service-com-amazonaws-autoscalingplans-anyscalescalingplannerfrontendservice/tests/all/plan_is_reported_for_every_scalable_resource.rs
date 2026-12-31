// SPDX-License-Identifier: CC0-1.0

//! A created plan is reported whatever resource its instruction names.
//!
//! The RULE under test: **`CreateScalingPlan` stores the plan it was given, so
//! `DescribeScalingPlans` reports it from the moment it is created — first in the status
//! the creation is in flight under, then `Active` once that transition is due — for an
//! instruction naming ANY of the scalable resources the model lists, including one in the
//! `autoscaling` namespace, whose target tracking policy belongs to Amazon EC2 Auto Scaling
//! rather than to Application Auto Scaling and so installs nothing in the service this
//! crate writes policies to
//! (`crate::state::application_auto_scaling`'s `OWNED_NAMESPACES`).**
//!
//! Which service owns the policies a plan installs is a fact about that service's own
//! records; it is not a condition of the plan being STORED and REPORTED, and no namespace
//! may make a plan unreportable.
//!
//! The rows are the whole `ScalableDimension` value list
//! (`smithy_query(query="shape",shape="ScalableDimension")`), each with the `ResourceId`
//! form its own documentation gives for that dimension
//! (`smithy_query(query="doc",shape="ScalingInstruction",member="ResourceId")`) and a
//! `ScalingMetricType` that measures it — so they differ along the namespace, the resource
//! type, the capacity band (a band that scales to nothing included) and the metric tracked.
//!
//! The harness (`Emulator`, `instruction`, `stack_source`) is the sibling suites'; nothing
//! here builds a second one.

use serde_json::{json, Value};

use crate::scaling_plan_lifecycle::{instruction, reported_source, stack_source, Emulator};

/// The only scaling-plan version the model documents as valid ("This value is always 1").
const ONLY_VERSION: i64 = 1;

/// The status a plan is in while "the scaling plan is being created", and the one it
/// settles to (`smithy_query(query="shape",shape="ScalingPlanStatusCode")`).
const STATUS_CREATING: &str = "CreationInProgress";
const STATUS_ACTIVE: &str = "Active";

/// One row: the scalable resource an instruction names, and the band and metric it states.
struct Row {
    /// What tells this row from the others in a failure message.
    label: &'static str,
    namespace: &'static str,
    resource_id: &'static str,
    dimension: &'static str,
    metric: &'static str,
    band: (i64, i64),
}

/// Every `ScalableDimension` the model lists, with a resource of the kind it scales.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "an Auto Scaling group, scaling to nothing",
            namespace: "autoscaling",
            resource_id: "autoScalingGroup/my-asg",
            dimension: "autoscaling:autoScalingGroup:DesiredCapacity",
            metric: "ASGAverageCPUUtilization",
            band: (0, 1),
        },
        Row {
            label: "an ECS service",
            namespace: "ecs",
            resource_id: "service/default/sample-webapp",
            dimension: "ecs:service:DesiredCount",
            metric: "ECSServiceAverageCPUUtilization",
            band: (2, 20),
        },
        Row {
            label: "a Spot Fleet request",
            namespace: "ec2",
            resource_id: "spot-fleet-request/sfr-73fbd2ce-aa30-494c-8788-1cee4EXAMPLE",
            dimension: "ec2:spot-fleet-request:TargetCapacity",
            metric: "EC2SpotFleetRequestAverageCPUUtilization",
            band: (1, 4),
        },
        Row {
            label: "an Aurora replica set",
            namespace: "rds",
            resource_id: "cluster:my-db-cluster",
            dimension: "rds:cluster:ReadReplicaCount",
            metric: "RDSReaderAverageCPUUtilization",
            band: (1, 15),
        },
        Row {
            label: "a table's read capacity",
            namespace: "dynamodb",
            resource_id: "table/my-table",
            dimension: "dynamodb:table:ReadCapacityUnits",
            metric: "DynamoDBReadCapacityUtilization",
            band: (5, 500),
        },
        Row {
            label: "a table's write capacity",
            namespace: "dynamodb",
            resource_id: "table/my-table",
            dimension: "dynamodb:table:WriteCapacityUnits",
            metric: "DynamoDBWriteCapacityUtilization",
            band: (5, 500),
        },
        Row {
            label: "an index's read capacity",
            namespace: "dynamodb",
            resource_id: "table/my-table/index/my-table-index",
            dimension: "dynamodb:index:ReadCapacityUnits",
            metric: "DynamoDBReadCapacityUtilization",
            band: (1, 10),
        },
        Row {
            label: "an index's write capacity",
            namespace: "dynamodb",
            resource_id: "table/my-table/index/my-table-index",
            dimension: "dynamodb:index:WriteCapacityUnits",
            metric: "DynamoDBWriteCapacityUtilization",
            band: (1, 10),
        },
    ]
}

/// The single plan `DescribeScalingPlans` reports under `name`, or a failure naming what it
/// answered instead.
async fn only_plan(emulator: &Emulator, case: &str, name: &str) -> Value {
    let described = emulator
        .ok("DescribeScalingPlans", json!({ "ScalingPlanNames": [name] }))
        .await;
    let plans = described["ScalingPlans"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    assert_eq!(
        plans.len(),
        1,
        "case {case:?}: the plan the create stored must be reported, got {described}"
    );
    plans[0].clone()
}

/// RULE: a created plan is reported at once and settles `Active`, for an instruction over
/// any of the scalable resources the model lists.
#[tokio::test]
async fn a_created_plan_is_reported_whatever_resource_it_instructs() {
    for (index, row) in rows().into_iter().enumerate() {
        // A fresh emulator per row, so the only plan in the store is this row's and
        // "one scaling plan per application source" cannot colour the result.
        let emulator = Emulator::new();
        let name = format!("plan-{index}");
        let source = if index % 2 == 0 {
            json!({ "TagFilters": [{ "Key": "app", "Values": [row.label] }] })
        } else {
            stack_source(index)
        };
        let (min, max) = row.band;
        let written = vec![instruction(
            row.namespace,
            row.resource_id,
            row.dimension,
            min,
            max,
            row.metric,
            45.0,
        )];

        let created = emulator
            .ok(
                "CreateScalingPlan",
                json!({
                    "ScalingPlanName": name,
                    "ApplicationSource": source,
                    "ScalingInstructions": written,
                }),
            )
            .await;
        assert_eq!(
            created.get("ScalingPlanVersion"),
            Some(&json!(ONLY_VERSION)),
            "case {:?}: expected the plan at version {ONLY_VERSION}, got {created}",
            row.label
        );

        // Reported from the moment it is created: the creation is still in flight, so the
        // transient status is what a caller reading straight away sees.
        let plan = only_plan(&emulator, row.label, &name).await;
        assert_eq!(
            plan.get("StatusCode"),
            Some(&json!(STATUS_CREATING)),
            "case {:?}: a plan whose creation is in flight reports {STATUS_CREATING}, got \
             {plan}",
            row.label
        );

        // And once the transition the clock owes is due, the same read reports it applied,
        // with the instruction the request wrote and the source it named.
        emulator.make_all_due();
        let plan = only_plan(&emulator, row.label, &name).await;
        assert_eq!(
            (
                plan.get("StatusCode"),
                plan.get("ScalingInstructions"),
                plan.get("ApplicationSource"),
            ),
            (
                Some(&json!(STATUS_ACTIVE)),
                Some(&json!(written)),
                Some(&reported_source(&source)),
            ),
            "case {:?}: expected the applied plan to read back as written, got {plan}",
            row.label
        );

        // The resource the instruction names is one the plan covers, so the plan is applied
        // and not merely stored.
        let resources = emulator
            .ok(
                "DescribeScalingPlanResources",
                json!({
                    "ScalingPlanName": name,
                    "ScalingPlanVersion": ONLY_VERSION,
                }),
            )
            .await;
        let covered = &resources["ScalingPlanResources"];
        assert_eq!(
            (
                covered.as_array().map(Vec::len),
                covered[0]["ResourceId"].as_str(),
                covered[0]["ServiceNamespace"].as_str(),
                covered[0]["ScalableDimension"].as_str(),
            ),
            (
                Some(1),
                Some(row.resource_id),
                Some(row.namespace),
                Some(row.dimension),
            ),
            "case {:?}: expected the one resource the instruction names, got {resources}",
            row.label
        );
    }
}
