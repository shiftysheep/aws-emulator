// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the TAGS a job propagates to the Amazon ECS task it
//! runs as, which the OWNING crate drives over wider tables.
//!
//! What it held — `propagateTags` carrying the job definition's and the job's own tags onto the
//! task Amazon ECS runs for it, the job's value winning where both name one key, and the set
//! staying readable off the task after it has stopped — is driven by the Batch crate's own suites,
//! whose fixture mounts Batch, Amazon ECS, Amazon EC2, CloudWatch Logs and IAM on one engine:
//!
//! * `tests/all/propagated_task_tags.rs`, which drives the propagation itself and reads the set
//!   back off the task (the suite the sibling husk
//!   [`super::batch_job_settles_whatever_its_container_performed`] already names for it);
//! * `tests/all/propagated_tag_set_is_a_union_the_job_wins.rs`, over the key sets the two sources
//!   share and the one whose value wins;
//! * `tests/all/propagated_tags_follow_the_revision_the_job_runs.rs`, over the revision whose tags
//!   a submit propagates;
//! * `tests/all/propagated_tags_outlive_the_tasks_stop.rs`, over the reads a client makes after the
//!   task has stopped;
//! * and `tests/all/fargate_job_execution_role_and_task_tags.rs`, which drives the merged set
//!   beside the execution role the task is launched with.
//!
//! So nothing it asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every service
//! crate and every router suite, and the merge gate refuses a fix while that binary's code reaches
//! further than the x86-64 link limit — a binary that does not link blocks every release, and this
//! target is AT that limit. A suite driving a rule the crate which OWNS it already drives, over the
//! services that crate's own test target mounts, is where that reach is bought without losing
//! coverage, exactly as the sibling husks of this directory were bought. It asserts nothing, on
//! purpose.
//!
//! What is left is this file, because the tool set that retired it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it.
