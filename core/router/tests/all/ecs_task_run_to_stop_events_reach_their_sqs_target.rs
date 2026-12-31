// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it was a second driving, on a router this test
//! assembled, of a rule the OWNING crate pins over a wider table on a router its own test
//! target assembles.
//!
//! What it read: a standalone task's whole unattended run reaching the Amazon SQS target of
//! the EventBridge rule matching it — every status the task moves into published once onto
//! the account's default bus as `aws.ecs` / `ECS Task State Change`, stamped with the instant
//! of the move, naming the task in `resources` and carrying the task Amazon ECS holds at that
//! instant in `detail`, in chronological order and with no further call to Amazon ECS, while
//! a rule that cannot match the cluster receives none of them.
//!
//! Where that rule is pinned, in the crate that owns the service publishing it
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`),
//! which mounts EventBridge and Amazon SQS beside Amazon ECS on one engine exactly as
//! `core/router/src/lib.rs` mounts them:
//!
//! * `task_state_change_events.rs` states the same rule and spans it over the doors that move
//!   a task (`RunTask`, `StopTask`, a service's own scheduler), the network modes and launch
//!   types a placement takes, the rules that match and the rules that cannot, and the
//!   target-side authorization a delivery is decided by;
//! * `task_status_scoped_event_routing.rs` reads the same stream through patterns scoped to
//!   one status, which is the ordering half of what this suite asserted;
//! * `task_exit_code_event_routing.rs` reads the `detail` projection and the `Task$version`
//!   counter the envelopes carry.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a second driving
//! of a rule the owning crate already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that retired it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
