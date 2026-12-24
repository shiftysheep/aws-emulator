// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an `AWS::CloudWatch::Dashboard`
//! declaration, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring a dashboard, created in CloudWatch's own control plane
//! through `PutDashboard` and read back through that service's own read, with a later
//! deployment that changes the name or the body applied through the same call — over whether
//! the template names the dashboard or leaves the name to CloudFormation and the body each row
//! declares.
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation
//! and CloudWatch on one engine itself rather than through `core/router/src/lib.rs`, which is
//! the same assembly the CloudFormation crate's own harness makes: its rows belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries for other resource types, where they cost
//! this binary nothing. Nothing else in this directory reads anything from this file.
