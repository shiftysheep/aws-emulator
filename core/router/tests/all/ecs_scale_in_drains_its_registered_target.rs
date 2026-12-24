// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the table it drove now lives in the crate that OWNS
//! the drain, and the half that needs ECS beside it is pinned by the sibling named below.
//!
//! What it held: a load-balanced Amazon ECS service scaled to NO tasks, with the target
//! group's `deregistration_delay.timeout_seconds` written at a span the attribute's
//! documented range admits at its bottom (`0`), one in the middle, its published top
//! (`3600`) and the documented default a caller wrote nothing for (`300`) — every row
//! asserting that the stopped task's registration is reported `draining` for exactly that
//! span and leaves the group only once it is over.
//!
//! Where each half is read now:
//!
//! * the DRAIN itself — that a deregistration holds a registration in `draining` for the
//!   span the attribute CARRIES, which is the value a caller wrote and otherwise the
//!   documented default a read of the group reports, and that only a drain of no length at
//!   all releases it at once — is tabled over the same spans, and over a target group no
//!   load balancer forwards to, by the owning crate:
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/\
//!   all/target_deregistration_and_health_spans.rs` and
//!   `…/tests/all/registration_restatement_and_drain_spans.rs`, whose test target links that
//!   crate alone;
//! * that a task an ECS service STOPS is deregistered by that very state machine, scoped to
//!   the tasks the reduction stopped, is pinned beside it by
//!   [`crate::ecs_partial_scale_in_drains_only_the_stopped_tasks`], which stands up the same
//!   three-service topology and reads the same `DescribeTargetHealth`; the registration a
//!   RUNNING task owes is [`crate::ecs_task_registration_precedes_its_health_verdict`]'s.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget the merge gate enforces: a table that reads ONE service's rule belongs in that
//! service's own test binary, which is where it now is.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
