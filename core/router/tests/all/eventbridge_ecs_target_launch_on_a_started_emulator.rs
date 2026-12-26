// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the Amazon ECS task-target launch on the STARTED
//! binary, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: for each event a rule matches, every target naming an Amazon ECS cluster
//! invoked by RUNNING the task its `EcsParameters` describe in that cluster, as the role the
//! target names, with what the target asked to receive carried as the run's `overrides`, and
//! each task's interface holding a public address exactly when its own target asked for one.
//!
//! Who holds that rule now: [`crate::events_ecs_target_launch_on_the_started_binary`] drives
//! the started-binary axis this file gave up — the launch, the hand-over decision each
//! invocation takes, the per-task `awslogs` stream and the repair a written grant earns — and
//! it is the ONLY driving of that rule in this target: the in-process driving that stood in
//! `events_ecs_target_launch_differential_under_verified_signatures` was retired into a husk in
//! the same change, so the link budget this file was emptied for is spent once rather than
//! twice. What `AwsVpcConfiguration$assignPublicIp` decides about a task's interface stays with
//! the Amazon ECS crate's own run-task suites.
//!
//! Why this file is still empty: that successor is where the driving reads best beside the
//! suites it shares its harness with, and a second copy here would be the very budget this
//! husk exists to protect.
