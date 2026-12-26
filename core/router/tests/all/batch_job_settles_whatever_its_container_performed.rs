// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of how a PLACED job settles on what its container
//! performed, which the OWNING crate drives over the same dimensions.
//!
//! What it held — a job placed on the capacity behind its queue reaching a terminal `JobStatus`
//! read off the Amazon ECS task it was placed as (the status its container exited with, and the
//! detail that service reports for a container that produced NO exit status, with none invented
//! for it), with the task stopped with the job and the propagated tag set read back off it — is
//! driven by the Batch crate's own suites, whose fixture mounts Batch, Amazon ECS, Amazon EC2,
//! CloudWatch Logs and IAM on one engine:
//!
//! * `tests/all/fargate_job_execution_role_and_task_tags.rs`, over rows varying what the
//!   container declares (a utility that exits at once, a program that declares a wait of its own,
//!   a program that exits non-zero) and asserting the task the job ran as, its `exitCode` and the
//!   MERGED tag set with the job's value winning on a shared key;
//! * `tests/all/propagated_task_tags.rs`, which drives the row this suite's rule turns on — what a
//!   job whose container performed NOTHING reports, with no exit code invented for it;
//! * `tests/all/batch_ecs_orchestration.rs` and `tests/all/ecs_task_job_round_trip.rs`, which
//!   drive the placement onto a real task of the environment's cluster and read the job's end back
//!   off that task.
//!
//! So nothing it asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every service
//! crate and every router suite, and the merge gate refuses a fix while that binary's code reaches
//! further than the x86-64 link limit — a binary that does not link blocks every release. A suite
//! driving a rule the crate which OWNS it already drives, over the services that crate's own test
//! target mounts, is where that reach is bought without losing coverage, exactly as the sibling
//! husks of this directory were bought. It asserts nothing, on purpose.
//!
//! What is left is this file, because the tool set that retired it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it.
