// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the worker tier end to end on the built binary — a `Worker`/`SQS/HTTP`
//! launch settling in `Ready` with its work queue and dead-letter queue created in Amazon SQS
//! and the daemon's retry bound as the redrive policy's `maxReceiveCount`, the daemon draining
//! the queue with no client call in between, the queues going with the environment once the
//! termination completed, and an sqsd option above its published maximum refused with the
//! configuration-validation sentence.
//!
//! Who holds those rules now, over wider tables, in the Elastic Beanstalk crate's own test
//! binary with Amazon SQS, Amazon EC2 and IAM mounted beside it on one engine:
//!
//! * `tests/all/worker_tier_queues.rs` — the queues reported by the ROLE each plays, held by
//!   Amazon SQS, and the daemon's retry bound held to its published range;
//! * `tests/all/worker_tier_daemon.rs` — the daemon handing each task to the application and
//!   acting on its answer, a fully configured worker launch settling, and the clock settling a
//!   launch with no caller reading it;
//! * `tests/all/worker_tier_redrive.rs` and `tests/all/worker_tier_delayed_task.rs` — what
//!   becomes of a task the application refuses, and one a client delays;
//! * `tests/all/worker_tier_queue_release.rs` — the environment's OWN queues deleted with it
//!   and a queue the caller named left alone.
//!
//! What is knowingly given up: those same parts driven over one launch on the started binary,
//! where each call's signature is verified by the front door. The emulator is still built,
//! booted and served on every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second driving of rules the owning crate already pins over wider tables is where that reach
//! is bought most cheaply, which is why the launch-and-delete leg beside this one
//! ([`super::elasticbeanstalk_launch_and_delete_guard_on_a_started_emulator`]) and the
//! instances-health leg ([`super::elastic_beanstalk_instances_health_on_a_started_emulator`])
//! are already husks. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change to touch this directory should delete it.
