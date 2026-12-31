// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and the next change's to delete.
//!
//! What stood here was a PROBE rather than a suite: the worker tier driven against the
//! STARTED binary, with request authentication on — a `Worker`/`SQS/HTTP` launch with the
//! caller's own network and roles, an sqsd option above its published maximum refused, the
//! launch settling in `Ready` with its queues created in Amazon SQS, and a task sent to the
//! queue the configuration NAMED taken by the daemon, posted to the deployed application and
//! deleted on its answer. It was written to answer whether the built binary behaves as the
//! owning crate's suites say it does, and read once.
//!
//! It is not kept for the reason the husks beside it are empty
//! ([`super::elasticbeanstalk_worker_tier_on_a_started_emulator`]): this crate's one
//! integration-test target links every service crate of the workspace, and a second driving
//! of rules the owning crate already pins over wider tables is where that binary's size
//! budget is spent most cheaply. Those rules live in
//! `services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/tests/all/`
//! (`worker_tier_daemon.rs`, `worker_tier_configured_queue_tasks.rs`, `worker_tier_queues.rs`,
//! `worker_tier_queue_release.rs`).
//!
//! This path carries no test and nothing reads it: it is left here only because the tooling
//! this change was made with can create and rewrite a file but cannot remove one.
