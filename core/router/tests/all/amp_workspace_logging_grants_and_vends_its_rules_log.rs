// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the delivery grant a workspace's rules-and-alerting logging configuration
//! leaves on the CloudWatch Logs group it names, and the records the workspace's ruler vends
//! into that group for every rule evaluation that fails — needs Amazon Managed Service for
//! Prometheus and CloudWatch Logs and nothing else: it mounted exactly those two on a router of
//! its own rather than on the assembled one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-amp-amazonprometheusservice/tests/all/workspace_logging_grants_and_vends_its_rules_log.rs`,
//! where that crate's tests already mount CloudWatch Logs beside it on one shared engine —
//! `query_logging_destination_resolution.rs` does — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite that needs ONE service and the owner of the resource it names belongs in that
//! service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
