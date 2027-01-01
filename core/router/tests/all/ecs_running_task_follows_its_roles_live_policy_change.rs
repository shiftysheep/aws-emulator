// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the DIAGNOSE-THEN-REPAIR loop a client runs on a task-role permission gap without
//! touching the workload: a Fargate task whose container loops reading a flag and publishing
//! what it read keeps running while the documents in force on its task role are changed
//! underneath it, so the change decides the already-running task's NEXT call — a statement
//! added under a policy name the role did not carry yet, a document rewritten under a name it
//! already carried, and a statement taken back altogether.
//!
//! Who holds the rule now: [`super::ecs_task_role_signs_container_aws_calls`], which is LIVE —
//! five tests, among them `the_task_role_decides_what_a_containers_own_aws_call_may_do` and
//! `a_retrying_program_takes_each_attempt_and_ends` — and drives the same reading over Amazon
//! S3: a container's own AWS call is signed as the task role the launch resolved and decided by
//! the documents in force on that role, so a role carrying no statement is refused and its
//! program reports the refusal, the statement added lifts that refusal at the next launch, and
//! a role granted another action is refused this one; and
//! [`super::ecs_flag_reading_container_publishes_each_period`] keeps what such a flag-reading
//! loop publishes while the policies in force on its role never move.
//!
//! What this file alone added past those two was the INSTANT the change lands at: the task
//! under it is the one that was already running when the client made it, rather than the next
//! one launched.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. This suite's whole-estate rows, each launching a task and polling its
//! container's published readings across five services, are among the largest single
//! contributors to that reach. `automod` declares this file as an empty module, which runs no
//! test; the next change able to remove a path should delete it.
