// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read that what ONE task role may do is read again at every launch: a Fargate task whose
//! container publishes to an Amazon SNS topic is served or refused according to the documents
//! in force on its task role at the instant its own call is made, over further forms and
//! directions of that rule — a grant in force as an ATTACHED managed policy rather than as a
//! statement on the role, that grant detached again, a statement removed from the role, and a
//! statement that allows the action on ANOTHER topic of the account.
//!
//! Who holds the rule now: [`super::ecs_task_role_signs_container_aws_calls`], which is LIVE —
//! five tests, among them `the_task_role_decides_what_a_containers_own_aws_call_may_do` and
//! `the_task_roles_grant_decides_the_exit_status_a_stopped_task_reports` — and drives the same
//! reading over Amazon S3: a container of a running task signs its own AWS call as the task
//! role the launch resolved, the owning service decides it against the documents in force on
//! that role, a role carrying no statement is refused and its program reports the refusal, the
//! statement added lifts that refusal at the next launch, a role granted ANOTHER action is
//! refused this one, and a task resolving no task role locates no credentials at all — each
//! read back through `DescribeTasks`' `exitCode`, `GetLogEvents` and the owning service's own
//! read.
//!
//! What this file alone added past that reading were the further FORM a grant can be in force
//! in (an attached managed policy), the further DIRECTION (a statement taken back), the
//! wrong-RESOURCE arm, and the sentence Amazon SNS words an unauthorized publish in.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. This suite's rows, each registering a task definition, launching a task and
//! polling for its container's exit and its log stream, are among the largest single
//! contributors to that reach. `automod` declares this file as an empty module, which runs no
//! test; the next change able to remove a path should delete it.
