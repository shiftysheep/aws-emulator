// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of one rule, kept because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the diagnose-then-repair loop a client runs on a task-role permission gap — a
//! Fargate task whose container publishes to an Amazon SNS topic refused while its task role
//! carries no `sns:Publish` and served once that statement is attached, with the program running
//! to its end either way, written over the account shape a client really stands up (the execution
//! role granted by attaching the managed policy AWS publishes for one, the subscriber queue's own
//! `Policy` admitting the delivering service under an `aws:SourceArn` condition, and the tasks
//! placed in the account's own default network).
//!
//! Who holds that rule now, each over a wider table, as this file's own header already stated:
//! * the GRANT DECISION itself — `TaskDefinition$taskRoleArn` is "the IAM role that grants
//!   containers in the task permission to call Amazon Web Services APIs on your behalf", so a
//!   container's own call is decided by the documents in force on that role at the instant the
//!   call is made, served on a readable `Allow` of the action on the resource the call names and
//!   refused with `AuthorizationErrorException` (HTTP 403, wire code `AuthorizationError`)
//!   otherwise — is stated and spanned by
//!   [`crate::ecs_task_role_documents_in_force_at_each_launch`], over both FORMS a grant is in
//!   force in (a statement on the role, a managed policy of the account attached to it) and both
//!   DIRECTIONS the account's last change went, with the task `STOPPED`, its essential container's
//!   `exitCode` and the lines its program wrote read back the same way;
//! * the same decision taken against a task that was ALREADY RUNNING when the client changed the
//!   role is [`crate::ecs_running_task_follows_its_roles_live_policy_change`];
//! * the execution role's own authorization out of IAM's catalogue of managed policies is
//!   [`crate::ecs_registry_authentication_is_retrieved_as_the_execution_role`], and the `awslogs`
//!   driver's stream per started container is
//!   [`crate::ecs_awslogs_driver_opens_a_stream_per_started_container`];
//! * which queues a delivery reaches under the condition their own `Policy` carries is read by the
//!   event-target suites that remain beside this one
//!   ([`crate::ecs_task_event_sqs_target_permission`]).
//!
//! So the rule is pinned; what this file added was a third driving of it through the heaviest
//! harness in this target (containers performed, logs polled, six services mounted).
//!
//! Why it is empty rather than absent: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A further
//! driving of a rule a sibling pins over a wider table is where that reach is bought most cheaply.
//! `automod` declares it as an empty module, which runs no test; the next change able to delete a
//! path should remove the file. It asserts nothing, on purpose.
