// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a PROBE, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a one-shot container program written as a retry loop that leaves itself on
//! success and reports with a format, driven over `aws sns publish` as the task role — one arm
//! whose role carries `sns:Publish` and one whose role does not, with the grant then attached to
//! the SAME role between two launches.
//!
//! Who holds that rule now, each over a wider table and through the same real reads
//! (`DescribeTasks` for `exitCode`, `GetLogEvents` for the lines, Amazon SQS's `ReceiveMessage`
//! for the delivery):
//!
//! * [`crate::ecs_task_role_signs_container_aws_calls`] — that an AWS call a container's program
//!   makes is signed as the task role the launch resolved and decided by the policies in force on
//!   it, including the arms a grant for another action and no task role at all;
//! * [`crate::ecs_task_role_documents_in_force_at_each_launch`] — the same decision for `aws sns
//!   publish` itself, in every form and direction the documents can be in force in, with the CLI's
//!   own words for the refusal;
//! * [`crate::ecs_task_role_denial_is_repaired_by_its_grant`] — the repair half, over the account
//!   shape a client really stands up.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A probe that drives a rule
//! three siblings already pin is where that reach is bought most cheaply. It asserts nothing, on
//! purpose.
