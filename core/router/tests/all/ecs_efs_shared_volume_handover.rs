// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the shared-EFS HAND-OVER. The form a sibling
//! of this directory holds stays here; the form only this file held is MOVED, in this same
//! change, into the crate that owns the task record.
//!
//! What it held — one recorded scenario in which a task writes through an
//! `efsVolumeConfiguration` mount, a later task mounting the same file system reads those exact
//! bytes back, and each container's output is read out of its `awslogs` stream — is driven by:
//!
//! * [`crate::ecs_efs_volume_mounts`], whose
//!   `the_shared_file_system_scenario_runs_on_the_fargate_launch_path` takes the same estate
//!   (IAM, Amazon EC2, Amazon EFS, CloudWatch Logs and Amazon ECS on one engine) through MORE
//!   arms than this file did: the first task's write, the later task's read-and-append of those
//!   bytes, a `readOnly` mount whose write the kernel refuses while the read still serves, and a
//!   fourth task showing the refused write left no trace, each program's lines read back out of
//!   CloudWatch Logs;
//! * [`crate::ecs_efs_volume_mounts`], whose `a_read_only_mount_refuses_every_write_and_still_
//!   serves_reads` holds the refusal arm over an Amazon EFS volume;
//! * `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`
//!   `efs_volume_handover_order_and_teardown.rs` — ADDED in the same change as this husk — for
//!   the form only this file drove: the hand-over over a REUSED revision whose runs carry their
//!   program and their marker as the launch's `overrides.containerOverrides`, with the ORDER the
//!   two task records state asserted beside it.
//!
//! So nothing this file asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A second driving of a rule a sibling already pins over a wider table is where that
//! reach is bought without losing coverage. It asserts nothing, on purpose.
//!
//! What is left is this file, because the tool set that retired it can write a file but not
//! remove one. `automod` declares it as an empty module, which runs no test; the next change
//! able to delete a path should delete it.
