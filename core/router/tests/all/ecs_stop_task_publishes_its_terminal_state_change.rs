// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it was a second driving, on a router this test
//! assembled, of a rule the OWNING crate pins over a wider table on a router its own test
//! target assembles.
//!
//! What it read: a `StopTask` keeping the task's own `ECS Task State Change` stream going
//! through to the terminal envelope — the status the stop put the task in and the `STOPPED`
//! the clock then owed it both published, each carrying a `Task$version` strictly greater than
//! the preceding envelope's, the terminal one carrying the `stopCode` of an operator-initiated
//! stop and the `stoppedReason` the call supplied, while a `StopTask` on a task that had
//! already stopped moved nothing and published nothing further.
//!
//! Where that rule is pinned, in the crate that owns the service publishing it
//! (`services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/`),
//! which mounts EventBridge and Amazon SQS beside Amazon ECS on one engine exactly as
//! `core/router/src/lib.rs` mounts them:
//!
//! * `task_state_change_events.rs` spans the same stream over the doors that move a task,
//!   `StopTask` among them, and over the rules that match and those that cannot;
//! * `task_exit_code_event_routing.rs` reads the `Task$version` counter rising from one
//!   envelope to the next and the `stopCode`/`stoppedReason` a terminal envelope carries;
//! * `task_status_scoped_event_routing.rs` reads what a pattern scoped to one status is
//!   delivered, which is how a terminal envelope is told from the one before it.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a second driving
//! of a rule the owning crate already pins is what goes first.
//!
//! What is left is this file, and only because the fixer tool set that retired it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a file should delete it.
