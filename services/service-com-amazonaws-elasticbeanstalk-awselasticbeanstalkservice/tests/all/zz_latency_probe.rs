// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and the next change's to delete.
//!
//! What stood here was a PROBE rather than a suite: a measurement of how long a
//! worker-tier launch takes to settle and of what one call costs as the store
//! fills with worker environments, written to answer a question and read once. It
//! pinned no rule, so it is not kept — the rules of the worker tier live in the
//! suites named for them (`all/worker_tier_daemon.rs`,
//! `all/worker_tier_configured_queue_tasks.rs`, `all/worker_tier_queues.rs`,
//! `all/lifecycle_settles_in_a_filled_store.rs`).
//!
//! This path carries no test and nothing reads it: it is left here only because
//! the tooling this change was made with can create and rewrite a file but cannot
//! remove one.
