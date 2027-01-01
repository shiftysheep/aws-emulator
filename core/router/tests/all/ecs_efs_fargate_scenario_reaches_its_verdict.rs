// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the shared-EFS Fargate chain. Every arm it
//! held is driven by a live suite named below; the arms no sibling held are MOVED, in this same
//! change, into the crate that owns the task record and the revision.
//!
//! What it held — a file system, mount target and access point polled to `available`, placements
//! polled to `STOPPED` with their `stopCode`, timestamps, `awsvpc` attachment and container
//! `exitCode`, each container's output read out of its `awslogs` stream, one volume read as ONE
//! namespace across tasks, a `readOnly` mount's write refused with the kernel's `Read-only file
//! system`, the metered size of what was written, the stored revision's echo of its
//! `efsVolumeConfiguration`, and the teardown at the end — is driven arm for arm by:
//!
//! * [`crate::ecs_efs_volume_mounts`], over four tests: the declared volume at each mount point,
//!   the volume's own namespace across a later task, and the read-only refusal that leaves the
//!   bytes as they were, on the same IAM / Amazon EC2 / Amazon EFS / CloudWatch Logs / Amazon ECS
//!   estate on one engine;
//! * [`crate::ecs_efs_volume_mounts`], whose `a_read_only_mount_refuses_every_write_and_still_
//!   serves_reads` holds the refusal arm;
//! * the Amazon ECS crate's own
//!   `tests/all/efs_volume_handover_order_and_teardown.rs`, for the metering arm
//!   (`the_metered_size_is_the_data_a_task_wrote_through_its_mount`) and for every stage being
//!   settled and fully attributed at the first read that reports it, with a second read
//!   answering the same;
//! * [`crate::ecs_efs_iam_authorized_volume_mount`], for the scoped task role whose EFS grant
//!   decides what an IAM-authorized mount may mount and write;
//! * `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`
//!   `efs_volume_handover_order_and_teardown.rs` — ADDED in the same change as this husk — for
//!   the three arms the siblings above do not hold: the hand-over ORDER read off the task
//!   records (the earlier run's `stoppedAt` no later than the later run's `startedAt`), the
//!   stored revision's echo of its `efsVolumeConfiguration` over four forms of it, and the
//!   teardown that must leave nothing a read reports. That crate depends on Amazon EFS and
//!   CloudWatch Logs already, so its own test target mounts this estate on one engine and links
//!   that crate alone.
//!
//! So nothing this file asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A driving whose every arm a live suite holds, through the largest body in this
//! directory, is where that reach is bought without losing coverage. It asserts nothing, on
//! purpose.
//!
//! What is left is this file, because the tool set that retired it can write a file but not
//! remove one. `automod` declares it as an empty module, which runs no test; the next change
//! able to delete a path should delete it.
