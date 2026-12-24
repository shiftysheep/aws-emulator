// SPDX-License-Identifier: CC0-1.0

//! Where the run of failed launches ENDS for a service placed through a capacity provider that
//! holds no capacity.
//!
//! The rule under test is the note on the counter the suite in
//! [`crate::unplaceable_launch_accounting`] pins: "Once a service deployment has one or more
//! successfully running tasks, the failed task count resets to zero and stops being evaluated"
//! (`Deployment$failedTasks`). So the failures a deployment accumulates while its scheduler can
//! place nothing are CONSECUTIVE: the moment the capacity its strategy resolves to can host the
//! task, the scheduler places it and the deployment counts none — which is what makes the
//! REPAIR of a broken placement observable to a client that polled the failure through.
//!
//! Driven end to end over the shared wire harness in [`crate::ecs_wire`]: the capacity arrives
//! through Amazon ECS's own registration, and every value asserted is read back through
//! `DescribeServices`.

use crate::ecs_wire::{count, poll_until, register_capacity, service};
use crate::unplaceable_launch_accounting::{
    describe, failed_tasks, failures, primary, AskedBy, Capacity, Row,
    ERROR_CAPACITY_PROVIDER_EMPTY,
};

#[tokio::test]
async fn the_count_ends_once_the_scheduler_can_place_the_tasks() {
    let case = "a capacity provider that holds no capacity until an instance registers";
    let router = service();
    let cluster = "unplaceablerepair";
    let row = Row {
        case,
        capacity: Capacity::UnscaledProvider,
        asked_by: AskedBy::Create,
        desired: 1,
        run_status: Some(ERROR_CAPACITY_PROVIDER_EMPTY),
    };
    crate::unplaceable_launch_accounting::fixture(&router, &row, cluster).await;

    // The rollout is visibly failing first, so the reset below is a reset of something.
    let failing = poll_until(
        case,
        "the deployment to count a launch attempt it could not make",
        || describe(&router, cluster, case),
        |view| failed_tasks(view, case) >= 1,
    )
    .await;
    assert_eq!(
        crate::ecs_wire::string(&failing, "runStatus", case),
        ERROR_CAPACITY_PROVIDER_EMPTY,
        "case {case:?}: expected the error code of the shortfall, got {failing}"
    );

    // Capacity registers, and the scheduler's own pass places the task the service was short
    // of: the deployment holds a task it is running, so it counts no failures at all.
    register_capacity(&router, cluster, case).await;
    let placed = poll_until(
        case,
        "the scheduler to place the task once capacity exists",
        || describe(&router, cluster, case),
        |view| count(view, "runningCount", case) == 1,
    )
    .await;
    let deployment = primary(&placed, case);
    assert_eq!(
        failures(&deployment, case),
        (0, 0, 0),
        "case {case:?}: a rollout with a running task counts no failed launch, got {deployment}"
    );
    assert!(
        !placed["runStatus"]
            .as_str()
            .unwrap_or_default()
            .starts_with("Error."),
        "case {case:?}: a service whose tasks are placed reports no error code, got {placed}"
    );
}
