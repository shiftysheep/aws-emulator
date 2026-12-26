// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the PARAMETER SUBSTITUTION a job's container
//! carries, which the OWNING crate drives with more rows.
//!
//! What it held — a `Ref::<name>` placeholder standing in a word of a container's `command`, in
//! an operand the program reads as a positional parameter or in the value of an `environment`
//! variable, replaced by the job's effective parameter (the submit's value over the definition's
//! default), so `DescribeJobs` reports the resolved container with no placeholder left in it and
//! the job's terminal status is the one that substituted program exits with — is driven by the
//! Batch crate's own suites:
//!
//! * `tests/all/job_parameter_substitution.rs`, over twelve rows of exactly what this rule
//!   generalises over: where the placeholder stands (a whole word, part of a longer word, an
//!   operand, an environment value, several in one program), which side decides its value (the
//!   definition's default, the submit's override, a default with no override, a placeholder no
//!   parameter names), and whether the command came from the definition or from
//!   `containerOverrides`;
//! * `tests/all/request_contracts_and_parameters.rs`, which drives the same rule again through
//!   the status the substituted program exits with;
//! * `tests/all/ecs_task_job_round_trip.rs` and
//!   `tests/all/fargate_job_execution_role_and_task_tags.rs`, which drive the OTHER half this
//!   suite composed with it — the container a placed job runs travelling to Amazon ECS as the
//!   task's own container definition, read back through that service's `DescribeTasks` — on a
//!   fixture that mounts Batch, Amazon ECS, Amazon EC2, CloudWatch Logs and IAM on one engine.
//!
//! So nothing it asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every service
//! crate and every router suite, and the merge gate refuses a fix while that binary's code reaches
//! further than the x86-64 link limit — a binary that does not link blocks every release. A suite
//! driving a rule the crate which OWNS it already drives, over the services that crate's own test
//! target mounts and with more rows, is where that reach is bought without losing coverage,
//! exactly as the sibling husks of this directory were bought. It asserts nothing, on purpose.
//!
//! What is left is this file, because the tool set that retired it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it.
