// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — retired, intentionally without items, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and the fixer tool set that wrote this can write a file
//! but not remove one.
//!
//! It drove what an AWS Batch job's container RUNS when its `command` names no program: a
//! container's program is the IMAGE'S ENTRY POINT followed by the COMMAND, so a job definition
//! carrying only `["s3", "cp", …]` on the AWS CLI's official image runs the CLI with those words as
//! its arguments, makes the transfer as the job role its container names, and settles on the status
//! that program exited with — with an image whose entry point this emulator knows none of as the
//! boundary row, for which no program is invented.
//!
//! That rule is read in the crates that OWN its two halves, whose test targets link one crate each
//! rather than every service crate of the workspace:
//!
//! * the BATCH leg — a job definition that carries a `command` and no entry point, the transfer it
//!   leaves behind, the refusal outside the job role's grant and the image whose entry point is
//!   unknown — by
//!   `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/job_container_runs_the_program_its_image_declares.rs`,
//!   over the same four rows (both repositories the CLI image is published under included);
//! * the CONTAINER leg — the vector a task's container is exec'd with, the image's own entry point
//!   with the command's words as its arguments — by
//!   `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/container_reports_its_task_role_identity.rs`
//!   and the suites beside it, which drive the same image's entry point under a task definition.
//!
//! The per-child half it also drove — every child of an array job being an independent run of the
//! one program its definition declares, under an Amazon ECS task of its own — is read by that same
//! batch crate's `tests/all/array_child_writes_what_its_own_run_composed.rs` and
//! `tests/all/wide_array_fans_out_to_what_its_children_reserve.rs`, over wider arrays than this
//! suite carried.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace and its compiled code has to stay inside the x86-64 link budget:
//! a driving whose rule the owning crates already read spends that budget and proves nothing they
//! do not. It asserts nothing, on purpose; the next change able to delete a path should delete it.
