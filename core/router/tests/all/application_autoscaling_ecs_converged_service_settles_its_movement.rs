// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: both halves of what it read are pinned by the crates that
//! own them, so its rows live there and this module holds none.
//!
//! What it held: an ECS service CONVERGING on the count it was created with and on the count a
//! percentage step then set (`Service$runningCount` reaching `Service$desiredCount` with
//! `Service$pendingCount` back to zero, the `PRIMARY` deployment `COMPLETED` and `failedTasks` 0,
//! one `RUNNING` task per unit each holding its own elastic network interface in the subnet the
//! placement named), and the Application Auto Scaling activity that set that count reaching the
//! terminal `Successful` with its `EndTime` and settled message.
//!
//! Who holds those rules now:
//! * The CONVERGENCE half — the counts, the deployment's rollout report and the interface each
//!   `awsvpc` task is allocated — is the crate that owns the scheduler:
//!   `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/awsvpc_interface_subnet_and_identity.rs`,
//!   `.../tests/all/awsvpc_task_eni_reachability.rs`,
//!   `.../tests/all/awsvpc_task_interface_is_one_per_attachment.rs` and
//!   `.../tests/all/deployment_rollout_report_coupling.rs`, over wider tables than this suite's
//!   rows; that an interface Amazon ECS reports is one Amazon EC2's own view really holds is
//!   [`crate::ecs_awsvpc_task_interface_in_the_ec2_view`], and that a Fargate service converges on
//!   the count it is driven to is [`crate::ecs_fargate_service_converges_to_its_desired_count`].
//! * The SETTLE half — a movement's activity reaching `Successful` with an `EndTime` at or after
//!   its `StartTime` and the settled `StatusMessage` once the owning service holds the capacity it
//!   set, with that count and the tasks run for it read back through `DescribeServices` — is the
//!   crate that owns the ledger, over more rows than this suite carried (both directions, both
//!   policy types, a registration, two namespaces, and an estate that places the tasks beside one
//!   that can place none of them):
//!   `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/movement_fulfilment.rs`
//!   and `.../tests/all/alarm_invocation_activity.rs`.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite beside it, and the x86-64 release refuses
//! to link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release. A second driving of rules the owning crates pin more
//! widely is where that reach is bought most cheaply. `automod` declares one module per `.rs` file
//! in this directory and the tooling that emptied this one cannot remove a file; the next change
//! able to delete a path should delete it.
