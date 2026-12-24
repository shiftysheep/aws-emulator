// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target mounts, so it now lives there.
//!
//! What it read — that every step the CLOCK owes on a task's own lifecycle takes one of this
//! emulator's task-transition spans, the creation and attach of the elastic network interface
//! an `awsvpc` task is allocated being one such step together, as the detach and delete of it
//! are, read off the instants the task itself reports (`createdAt`, `connectivityAt`,
//! `startedAt`, `stoppingAt`, `stoppedAt`) and ending with the interface being gone from the
//! service that owns it — moved UNCHANGED, every row and every assertion, to
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/\
//! task_lifecycle_schedule.rs`. It drives Amazon ECS and Amazon EC2 over one shared engine,
//! and that crate's own test target mounts both, as its sibling suites there already do.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services the owning crate can mount itself costs that
//! budget for nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
