// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty, and the next change's to delete.
//!
//! What stood here was a PROBE rather than a suite: a measurement of what one
//! long-lived store costs per call as it fills with environments, written to
//! answer a question and read once. It pinned no rule, so it is not kept — the
//! rules of this service's lifecycle live in the suites named for them
//! (`all/lifecycle.rs`, `all/state_guard_refusals.rs`,
//! `all/delete_application_environment_statuses.rs`).
//!
//! This path carries no test and nothing reads it: it is left here only because
//! the tooling this change was made with can create and rewrite a file but
//! cannot remove one.
