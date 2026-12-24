// SPDX-License-Identifier: CC0-1.0

//! What a DEPLOYMENT counts when its scheduler cannot place the tasks the service wants.
//!
//! The rule under test: a launch attempt the service scheduler cannot place — because the
//! capacity the placement resolves to cannot host the task — is a FAILED task launch of the
//! rollout that asked for it. `Deployment$failedTasks` is "the number of consecutively failed
//! tasks in the deployment. A task is considered a failure if the service scheduler can't
//! launch the task, the task doesn't transition to a `RUNNING` state, or if it fails any of its
//! defined health checks and is stopped", so such an attempt is counted even though no task
//! record is left behind (a placement with nowhere to go is not made at all). While the
//! shortfall lasts the deployment therefore accumulates failures, keeps the `desiredCount` it
//! was asked for with nothing running and nothing pending, and stays `IN_PROGRESS` — "when a
//! service deployment is started, it begins in an `IN_PROGRESS` state. When the service reaches
//! a steady state, the deployment transitions to a `COMPLETED` state" — so a client polling
//! `DescribeServices` can tell a service that is failing to launch its tasks from an idle,
//! healthy one. Where that run of failures ENDS is the same doc's note, and the suite in
//! [`crate::unplaceable_capacity_provider_deployment`] pins it.
//!
//! The rows differ along what the rule generalises over: WHICH capacity the placement resolves
//! to and cannot be hosted by (a capacity provider that will not scale its Auto Scaling group,
//! and each of the two launch types whose capacity is registered to the cluster, of which the
//! cluster holds none), the CALL that asked for the tasks (a create that asks up front and an
//! update that scales up later), and how MANY tasks it asked for — beside the rows whose
//! placement CAN be made, which count nothing.
//!
//! Every value asserted is read back through `DescribeServices` over the shared wire harness
//! in [`crate::ecs_wire`], so a counter that is not computed from persisted state cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    count, create_auto_scaling_group, create_cluster, list, ok, poll_until, register_capacity,
    register_definition, service, string,
};

/// The family every service in these two suites runs.
pub(crate) const FAMILY: &str = "unplaceablefamily";

/// The name every service in them carries.
pub(crate) const SERVICE: &str = "web";

/// `Service$runStatus` of a service whose capacity provider holds no capacity for its tasks.
pub(crate) const ERROR_CAPACITY_PROVIDER_EMPTY: &str = "Error.CapacityProviderEmpty";

/// `Service$runStatus` of a service whose cluster holds no container instance for them.
const ERROR_CLUSTER_EMPTY: &str = "Error.ClusterEmpty";

/// Where a row's placement takes its capacity from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Capacity {
    /// A launch type whose capacity is registered to the cluster, with nothing registered —
    /// the members of `LaunchType` that run on it
    /// (`smithy_query(query="shape", shape="LaunchType")` -> EC2, FARGATE, EXTERNAL,
    /// MANAGED_INSTANCES).
    Empty(&'static str),
    /// An Auto Scaling group capacity provider whose managed scaling is off, so no capacity is
    /// coming for the cluster either.
    UnscaledProvider,
    /// That same launch type with one container instance registered, so the placement is made.
    Registered(&'static str),
}

/// Whether the row asks for its tasks in the create or scales up to them afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AskedBy {
    Create,
    Update,
}

/// One row of the table.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    pub(crate) capacity: Capacity,
    pub(crate) asked_by: AskedBy,
    /// How many tasks the service ends up wanting.
    pub(crate) desired: i64,
    /// The `runStatus` the service reports while the shortfall lasts, or `None` for a row
    /// whose placement is made.
    pub(crate) run_status: Option<&'static str>,
}

/// One service as `DescribeServices` reports it.
pub(crate) async fn describe(router: &MultiServiceRouter, cluster: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [SERVICE] }),
        case,
    )
    .await;
    list(&body, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one described service, got {body}"))
}

/// The service's current (`PRIMARY`) deployment, which is the first one reported.
pub(crate) fn primary(service_view: &Value, case: &str) -> Value {
    let deployment = list(service_view, "deployments", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a deployment, got {service_view}"));
    assert_eq!(
        string(&deployment, "status", case),
        "PRIMARY",
        "case {case:?}: the first deployment reported is the current one, got {deployment}"
    );
    deployment
}

/// The three counts a deployment reports for the launches it has lost: `failedTasks` and the
/// two the recorded responses of the real service carry beside it.
pub(crate) fn failures(deployment: &Value, case: &str) -> (i64, i64, i64) {
    (
        count(deployment, "failedTasks", case),
        count(deployment, "failedLaunchTaskCount", case),
        count(deployment, "totalFailedTasks", case),
    )
}

/// How many launch attempts a deployment reports it could not make, read straight off the
/// answer so a poll can wait for the count to GROW.
pub(crate) fn failed_tasks(service_view: &Value, case: &str) -> i64 {
    list(service_view, "deployments", case)
        .first()
        .and_then(|deployment| deployment["failedTasks"].as_i64())
        .unwrap_or_default()
}

/// Stand up one row's cluster, revision, capacity and service.
pub(crate) async fn fixture(router: &MultiServiceRouter, row: &Row, cluster: &str) {
    let case = row.case;
    create_cluster(router, cluster, case).await;
    register_definition(router, FAMILY, case).await;
    let mut request = json!({
        "cluster": cluster,
        "serviceName": SERVICE,
        "taskDefinition": FAMILY,
        "desiredCount": match row.asked_by {
            // A row that scales up later is created wanting nothing, so the attempts counted
            // are the UPDATE's and the create cannot have counted them.
            AskedBy::Create => row.desired,
            AskedBy::Update => 0,
        },
    });
    match row.capacity {
        Capacity::Empty(launch_type) => request["launchType"] = json!(launch_type),
        Capacity::Registered(launch_type) => {
            register_capacity(router, cluster, case).await;
            request["launchType"] = json!(launch_type);
        }
        Capacity::UnscaledProvider => {
            create_auto_scaling_group(router, "asg-unplaceable", case).await;
            ok(
                router,
                "CreateCapacityProvider",
                json!({
                    "name": "unplaceable",
                    "autoScalingGroupProvider": { "autoScalingGroupArn": "asg-unplaceable" },
                }),
                case,
            )
            .await;
            ok(
                router,
                "PutClusterCapacityProviders",
                json!({
                    "cluster": cluster,
                    "capacityProviders": ["unplaceable"],
                    "defaultCapacityProviderStrategy": [],
                }),
                case,
            )
            .await;
            request["capacityProviderStrategy"] =
                json!([{ "capacityProvider": "unplaceable", "weight": 1 }]);
        }
    }
    ok(router, "CreateService", request, case).await;
    if row.asked_by == AskedBy::Update {
        ok(
            router,
            "UpdateService",
            json!({
                "cluster": cluster,
                "service": SERVICE,
                "desiredCount": row.desired,
            }),
            case,
        )
        .await;
    }
}

#[tokio::test]
async fn a_deployment_counts_every_launch_its_scheduler_cannot_place() {
    let rows: [Row; 6] = [
        Row {
            case: "a capacity provider that will not scale its group",
            capacity: Capacity::UnscaledProvider,
            asked_by: AskedBy::Create,
            desired: 1,
            run_status: Some(ERROR_CAPACITY_PROVIDER_EMPTY),
        },
        Row {
            case: "that same provider, scaled up by an update",
            capacity: Capacity::UnscaledProvider,
            asked_by: AskedBy::Update,
            desired: 2,
            run_status: Some(ERROR_CAPACITY_PROVIDER_EMPTY),
        },
        Row {
            case: "an EC2 service on a cluster that holds no instance",
            capacity: Capacity::Empty("EC2"),
            asked_by: AskedBy::Create,
            desired: 3,
            run_status: Some(ERROR_CLUSTER_EMPTY),
        },
        Row {
            case: "an EXTERNAL service on a cluster that holds no instance",
            capacity: Capacity::Empty("EXTERNAL"),
            asked_by: AskedBy::Update,
            desired: 1,
            run_status: Some(ERROR_CLUSTER_EMPTY),
        },
        Row {
            case: "an EC2 service on a cluster that holds one",
            capacity: Capacity::Registered("EC2"),
            asked_by: AskedBy::Create,
            desired: 1,
            run_status: None,
        },
        Row {
            case: "an EC2 service on a cluster that holds one, scaled up by an update",
            capacity: Capacity::Registered("EC2"),
            asked_by: AskedBy::Update,
            desired: 1,
            run_status: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = service();
        let cluster = format!("unplaceable{index}");
        fixture(&router, row, &cluster).await;

        let Some(run_status) = row.run_status else {
            // A placement the scheduler CAN make counts no failure: the rollout holds the
            // tasks it asked for, so the run of consecutive failures never starts.
            let settled = poll_until(
                case,
                "the service to hold the task its count asks for",
                || describe(&router, &cluster, case),
                |view| count(view, "runningCount", case) == row.desired,
            )
            .await;
            let deployment = primary(&settled, case);
            assert_eq!(
                failures(&deployment, case),
                (0, 0, 0),
                "case {case:?}: a rollout whose tasks are placed counts no failed launch, got \
                 {deployment}"
            );
            continue;
        };

        // The first attempt the scheduler could not place, and then a LATER one: the count is
        // not a one-off flag but a run that keeps growing while the shortfall lasts.
        for attempts in [1, 2] {
            let settled = poll_until(
                case,
                &format!("the deployment to count {attempts} launch attempt(s) it could not make"),
                || describe(&router, &cluster, case),
                |view| failed_tasks(view, case) >= attempts,
            )
            .await;
            let deployment = primary(&settled, case);
            let (failed, failed_launches, total_failed) = failures(&deployment, case);
            assert!(
                failed >= attempts,
                "case {case:?}: expected at least {attempts} failed task(s), got {deployment}"
            );
            // A launch that was never made never reached RUNNING, so the same attempts are
            // what the deployment reports as failed LAUNCHES and as failed tasks in total.
            assert_eq!(
                (failed_launches, total_failed),
                (failed, failed),
                "case {case:?}: expected the failed launches and the total to be the {failed} \
                 attempts the scheduler could not make, got {deployment}"
            );
            // And what the rollout looks like while it is failing: the count it was asked for,
            // nothing running, nothing pending, and no end reached.
            assert_eq!(
                (
                    count(&deployment, "desiredCount", case),
                    count(&deployment, "runningCount", case),
                    count(&deployment, "pendingCount", case),
                ),
                (row.desired, 0, 0),
                "case {case:?}: a failing placement keeps the requested count with nothing \
                 running, got {deployment}"
            );
            assert_eq!(
                (
                    string(&deployment, "rolloutState", case),
                    string(&deployment, "stabilityStatus", case),
                ),
                ("IN_PROGRESS".to_string(), "STABILIZING".to_string()),
                "case {case:?}: a rollout that has reached no steady state is still under way, \
                 got {deployment}"
            );
            // The code that classifies the same shortfall, so the counters and the status a
            // client keys on cannot disagree.
            assert_eq!(
                string(&settled, "runStatus", case),
                run_status,
                "case {case:?}: expected the error code of the shortfall, got {settled}"
            );
        }
    }
}
