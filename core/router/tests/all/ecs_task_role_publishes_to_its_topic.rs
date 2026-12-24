// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of ONE rule, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a container's own `aws sns publish` under the task role the launch resolved —
//! served while the role carries `sns:Publish` on the topic, refused in the CLI's own words ("An
//! error occurred (<code>) when calling the <operation> operation: <message>") while it does not —
//! with the container's `exitCode` read through `DescribeTasks`, its lines through
//! `GetLogEvents` and the delivery through Amazon SQS's own `ReceiveMessage`.
//!
//! Who holds that rule now, each over a wider table and through those same reads:
//!
//! * [`crate::ecs_task_role_signs_container_aws_calls`] — the rule itself, that an AWS call a
//!   container's program makes is signed as the task role and decided by the policies in force on
//!   it, with the arms a grant for another action and no task role at all;
//! * [`crate::ecs_task_role_documents_in_force_at_each_launch`] — the same decision for `aws sns
//!   publish` on a topic, in every form and direction the documents can be in force in, asserting
//!   the CLI's refusal sentence for an unauthorized publish (`AuthorizationError`, HTTP 403);
//! * [`crate::ecs_task_role_denial_is_repaired_by_its_grant`] — the diagnose-then-repair loop over
//!   the account shape a client really stands up, including the subscriber queue's own `Policy`
//!   and what that queue received.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! its siblings already pin over wider tables is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
