// SPDX-License-Identifier: CC0-1.0

//! What a placement a cluster could not make REPORTS about each host it was rejected on —
//! driven end to end over the shared wire harness in [`crate::ecs_wire`], so every value
//! asserted is read back through `RunTask` and `StartTask`.
//!
//! # The rule under test
//!
//! > `Failure` carries `arn`, `reason` AND `detail` ("the details of the failure"), so a
//! > placement failure states WHAT ran out on the host it names: for an amount of a resource,
//! > the figures the placement was decided on — what the task asked for and what that host had
//! > left — and for a placement constraint the host did not satisfy, the constraint that was
//! > not satisfied. Each entry is attributed to the host that earned it.
//!
//! # What the rows span
//!
//! The reading spans both operations that place onto a cluster's registered capacity (`RunTask`,
//! which chooses the host, and `StartTask`, whose caller names it) and both kinds of rejection:
//! a host short of an amount, and a host the placement's own constraint excluded.

use serde_json::{json, Value};

use crate::ecs_wire::{
    identity_document, identity_document_signature, list, ok, service, string,
};

/// The cluster every placement below is made against.
const CLUSTER: &str = "placementdetail";

/// The memory, in MiB, the agent of every host below registers — the pool its tasks reserve
/// from, which is what a placement short of memory is short of.
const REGISTERED_MEMORY_MIB: i64 = 8192;

/// Register ONE container instance into `cluster` reporting the memory above, through the
/// agent's own operation, and answer its ARN. A registration that reports NO resources leaves
/// the host held to nothing by them, which is no placement decision at all.
async fn register_host(
    router: &smithy_server_runtime::MultiServiceRouter,
    cluster: &str,
    instance_id: &str,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RegisterContainerInstance",
        json!({
            "cluster": cluster,
            "instanceIdentityDocument": identity_document(instance_id),
            "instanceIdentityDocumentSignature": identity_document_signature(),
            "totalResources": [
                {
                    "name": "MEMORY",
                    "type": "INTEGER",
                    "integerValue": REGISTERED_MEMORY_MIB,
                },
            ],
        }),
        case,
    )
    .await;
    string(&body["containerInstance"], "containerInstanceArn", case)
}

/// The attribute the constrained placements below select a host by, and the value the one
/// attributed host carries.
const STAGE_ATTRIBUTE: &str = "stage";
const GOLD: &str = "gold";

/// `Failure$reason` of a host a `memberOf` constraint excluded, which is also the detail it
/// carries: the constraint that was not satisfied is the whole of what there is to say.
const MEMBER_OF_UNSATISFIED: &str = "MemberOf placement constraint unsatisfied.";

/// `Failure$reason` of a host short of the memory a task reserves.
const RESOURCE_MEMORY: &str = "RESOURCE:MEMORY";

/// Register one revision of `family` whose single container reserves `memory` MiB.
async fn register_sized(
    router: &smithy_server_runtime::MultiServiceRouter,
    family: &str,
    memory: i64,
    case: &str,
) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{
                "name": "app",
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": memory,
            }],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// The amount of `resource` the container instance `arn` has LEFT, as
/// `DescribeContainerInstances` reports it.
async fn remaining(
    router: &smithy_server_runtime::MultiServiceRouter,
    arn: &str,
    resource: &str,
    case: &str,
) -> i64 {
    let body = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": CLUSTER, "containerInstances": [arn] }),
        case,
    )
    .await;
    let instance = list(&body, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the instance back, got {body}"));
    instance["remainingResources"]
        .as_array()
        .and_then(|resources| {
            resources
                .iter()
                .find(|held| held["name"].as_str() == Some(resource))
        })
        .and_then(|held| held["integerValue"].as_i64())
        .unwrap_or_else(|| panic!("case {case:?}: expected the remaining {resource}, got {body}"))
}

/// The `(reason, detail)` the failure naming the container instance `instance_id` carries, out
/// of the `failures` of `body`.
fn failure_of(body: &Value, instance_id: &str, case: &str) -> (String, String) {
    let entry = list(body, "failures", case)
        .into_iter()
        .find(|failure| {
            failure["arn"]
                .as_str()
                .is_some_and(|arn| arn.ends_with(instance_id))
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a failure naming {instance_id}, got {body}")
        });
    (
        entry["reason"].as_str().unwrap_or_default().to_string(),
        entry["detail"].as_str().unwrap_or_default().to_string(),
    )
}

/// The id segment of a container instance ARN, which is what its failure names it by.
fn instance_id_of(arn: &str) -> String {
    arn.rsplit('/').next().unwrap_or_default().to_string()
}

#[tokio::test]
async fn a_placement_failure_states_what_ran_out_on_each_host() {
    let router = service();
    let case = "a cluster whose only candidate is out of memory";
    crate::ecs_wire::create_cluster(&router, CLUSTER, case).await;
    let attributed = register_host(&router, CLUSTER, "i-0a1b2c3d4e5f60001", case).await;
    let other = register_host(&router, CLUSTER, "i-0a1b2c3d4e5f60002", case).await;
    let attributed_id = instance_id_of(&attributed);
    let other_id = instance_id_of(&other);

    // One host carries the attribute the constrained placements select by.
    ok(
        &router,
        "PutAttributes",
        json!({
            "cluster": CLUSTER,
            "attributes": [{
                "name": STAGE_ATTRIBUTE,
                "value": GOLD,
                "targetId": attributed.clone(),
            }],
        }),
        case,
    )
    .await;

    // A filler task on the attributed host, placed there by the same constraint, so that host
    // has less memory left than the next task reserves.
    let registered = remaining(&router, &attributed, "MEMORY", case).await;
    let filler = (registered / 2).max(1);
    register_sized(&router, "placementfiller", filler, case).await;
    let placed = ok(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": "placementfiller",
            "count": 1,
            "launchType": "EC2",
            "placementConstraints": [{
                "type": "memberOf",
                "expression": format!("attribute:{STAGE_ATTRIBUTE} == {GOLD}"),
            }],
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&placed, "failures", case),
        Vec::<Value>::new(),
        "case {case:?}: expected the filler to be placed, got {placed}"
    );
    let available = remaining(&router, &attributed, "MEMORY", case).await;

    // A task reserving MORE than that host has left, which the other host could take but the
    // constraint excludes: one failure per candidate, each naming what that host failed on.
    let wanted = available + 1;
    register_sized(&router, "placementbig", wanted, case).await;
    let refused = ok(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": "placementbig",
            "count": 1,
            "launchType": "EC2",
            "placementConstraints": [{
                "type": "memberOf",
                "expression": format!("attribute:{STAGE_ATTRIBUTE} == {GOLD}"),
            }],
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&refused, "tasks", case),
        Vec::<Value>::new(),
        "case {case:?}: expected no task to be placed, got {refused}"
    );
    assert_eq!(
        failure_of(&refused, &attributed_id, case),
        (
            RESOURCE_MEMORY.to_string(),
            format!("Insufficient memory available ({wanted} requested, {available} available)."),
        ),
        "case {case:?}: expected the attributed host to be short of memory, got {refused}"
    );
    assert_eq!(
        failure_of(&refused, &other_id, case),
        (
            MEMBER_OF_UNSATISFIED.to_string(),
            MEMBER_OF_UNSATISFIED.to_string(),
        ),
        "case {case:?}: expected the other host to be excluded by the constraint, got {refused}"
    );

    // The same reading when the CALLER names the hosts: the host that cannot take the task
    // reports the shortfall, and the one that can takes it.
    let started = ok(
        &router,
        "StartTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": "placementbig",
            "containerInstances": [attributed.clone(), other.clone()],
        }),
        case,
    )
    .await;
    assert_eq!(
        failure_of(&started, &attributed_id, case),
        (
            RESOURCE_MEMORY.to_string(),
            format!("Insufficient memory available ({wanted} requested, {available} available)."),
        ),
        "case {case:?}: expected the reserved host to report the shortfall, got {started}"
    );
    assert_eq!(
        list(&started, "tasks", case).len(),
        1,
        "case {case:?}: expected the free host to take the task, got {started}"
    );
}
