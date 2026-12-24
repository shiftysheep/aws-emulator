// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the ROUTER's smoke test of an `AWS::Scheduler::ScheduleGroup`
//! and `AWS::Scheduler::Schedule` declaration, kept because `automod` declares one module per
//! `.rs` file under `tests/all/`.
//!
//! What it held: a stack declaring a schedule group and the schedules in it, deployed into
//! Amazon EventBridge Scheduler's own control plane, read back through that service's own
//! reads, and taken away with the stack — over the rows a declaration varies along (named or
//! generated, grouped or in the account's `default` group, `rate` and `cron` expressions, the
//! optional members, JSON and YAML, and the Region).
//!
//! Why it is empty: this crate's ONE integration-test target links every service crate of the
//! workspace, and the merge gate refuses EVERY fix while that binary's code reaches further
//! than the limit it may link — a binary that does not link blocks every release, so the
//! binary had to come down before anything else could land. The suite mounted CloudFormation
//! and EventBridge Scheduler on one engine itself rather than through `core/router/src/lib.rs`,
//! which is the same assembly the CloudFormation crate's own harness makes: its rows belong in
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`, beside the
//! provisioning suites that crate already carries for other resource types, where they cost
//! this binary nothing. Nothing else in this directory reads anything from this file.
