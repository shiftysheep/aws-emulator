// SPDX-License-Identifier: CC0-1.0

//! WHICH container instances a `StartTask` may name — the cluster SCOPE a reference has to be
//! inside — driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! THE RULE UNDER TEST: a container-instance ARN carries the cluster the registration is in
//! (`container-instance/<cluster>/<id>`), while the ID form carries no cluster at all and is
//! scoped by the request's own `cluster` member ("The container instance IDs or full ARN
//! entries for the container instances on which you would like to place your task"). So an
//! entry in the ARN form that names ANOTHER cluster states two scopes in one request, and the
//! WHOLE request is refused `InvalidParameterException` with the one sentence Amazon ECS states
//! for identifiers that disagree — nothing is placed, not even on the instances the other
//! entries name. An entry in the ID form names no cluster of its own, so an id this cluster
//! holds no registration under is a host that was not found and is reported as one `MISSING`
//! failure beside the placements the call did make, exactly as an id nothing is registered under
//! anywhere is.
//!
//! It is the same scope rule a `task` reference of another cluster is held to
//! (`crate::ecs_wire`-driven `StopTask`/`UpdateTaskProtection` suites), read for the member that
//! names a HOST.
//!
//! The rows span what the rule generalises over: the FORM of the reference (the full ARN of
//! another cluster's instance, the same instance's bare id, the ARN of this cluster's own
//! instance, an id nothing is registered under, the cluster-less ARN form), WHERE a foreign
//! entry sits in the list (alone, before and after a valid one), and how many entries the call
//! carries.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, list, ok, refusal, register_definition, register_instance,
    string};

/// The cluster every call below is made against.
const CLUSTER: &str = "hostscope";

/// The cluster whose instance is the foreign one.
const OTHER_CLUSTER: &str = "hostscopeaway";

/// The revision every placement runs.
const FAMILY: &str = "hostscopefam";

/// The sentence a request whose identifiers name two clusters is refused with.
const IDENTIFIERS_MISMATCH: &str = "Invalid identifier: cluster identifiers mismatch";

/// The error class that refusal carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The `Failure$reason` an entry that names no registration of this cluster earns.
const MISSING: &str = "MISSING";

/// The container-instance id of a container-instance ARN: its last segment, which is the other
/// form the member takes.
fn instance_id(instance_arn: &str) -> String {
    instance_arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// The same instance named by the CLUSTER-LESS ARN form
/// (`arn:aws:ecs:<region>:<account>:container-instance/<id>`), which carries no cluster segment.
fn bare_arn(instance_arn: &str) -> String {
    let (prefix, _) = instance_arn
        .split_once("container-instance/")
        .unwrap_or((instance_arn, ""));
    format!("{prefix}container-instance/{}", instance_id(instance_arn))
}

/// The tasks `cluster` holds, by ARN.
async fn listed_tasks(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<String> {
    let body = ok(router, "ListTasks", json!({ "cluster": cluster }), case).await;
    list(&body, "taskArns", case)
        .iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn a_start_task_names_container_instances_of_the_cluster_it_is_made_against() {
    let router = crate::ecs_wire::service();
    create_cluster(&router, CLUSTER, "setup").await;
    create_cluster(&router, OTHER_CLUSTER, "setup").await;
    register_definition(&router, FAMILY, "setup").await;
    let here = register_instance(&router, CLUSTER, "i-0000000000000001", "setup").await;
    let away = register_instance(&router, OTHER_CLUSTER, "i-0000000000000002", "setup").await;

    // (case, the references the call names, whether the whole request is refused, the tasks it
    // places, the failures it reports)
    let rows: [(&str, Vec<String>, bool, usize, usize); 7] = [
        (
            "this cluster's own instance, by ARN",
            vec![here.clone()],
            false,
            1,
            0,
        ),
        (
            "this cluster's own instance, by id",
            vec![instance_id(&here)],
            false,
            1,
            0,
        ),
        (
            "another cluster's instance, by ARN",
            vec![away.clone()],
            true,
            0,
            0,
        ),
        (
            "another cluster's instance by ARN, before this cluster's own",
            vec![away.clone(), here.clone()],
            true,
            0,
            0,
        ),
        (
            "another cluster's instance by ARN, after this cluster's own",
            vec![here.clone(), away.clone()],
            true,
            0,
            0,
        ),
        // The ID form carries no cluster, so it is scoped by the request alone: an id this
        // cluster holds no registration under is a host that was not found.
        (
            "another cluster's instance, by id",
            vec![instance_id(&away)],
            false,
            0,
            1,
        ),
        (
            "the cluster-less ARN form of this cluster's own instance",
            vec![bare_arn(&here)],
            false,
            0,
            1,
        ),
    ];

    for (case, references, refused, placed, failed) in rows {
        let before = listed_tasks(&router, CLUSTER, case).await;
        let request = json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "containerInstances": references,
        });
        if refused {
            let (code, message) = refusal(&router, "StartTask", request, case).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (INVALID_PARAMETER, IDENTIFIERS_MISMATCH),
                "case {case:?}: expected the request to be refused for its identifiers, got \
                 {code:?} with {message:?}"
            );
            // A refused request places NOTHING, not even on the instance of this cluster it
            // named beside the foreign one.
            let after = listed_tasks(&router, CLUSTER, case).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused request must place no task, got {after:?} after \
                 {before:?}"
            );
            continue;
        }

        let body = ok(&router, "StartTask", request, case).await;
        let tasks = list(&body, "tasks", case);
        let failures = list(&body, "failures", case);
        assert_eq!(
            (tasks.len(), failures.len()),
            (placed, failed),
            "case {case:?}: expected {placed} task(s) and {failed} failure(s), got {body}"
        );
        for failure in &failures {
            assert_eq!(
                string(failure, "reason", case),
                MISSING,
                "case {case:?}: an entry naming no registration of this cluster is reported as \
                 one that was not found, got {failure}"
            );
        }
        for task in &tasks {
            assert_eq!(
                string(task, "containerInstanceArn", case),
                here,
                "case {case:?}: a task is placed on the instance this cluster holds, got {task}"
            );
            // Stop it again, so the next row starts from the capacity this one did.
            ok(
                &router,
                "StopTask",
                json!({ "cluster": CLUSTER, "task": string(task, "taskArn", case) }),
                case,
            )
            .await;
        }
    }
}
