// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/`.
//!
//! It was the shared harness of the Clean Rooms RUN suites (the router over Clean Rooms, Glue
//! and Amazon S3 on one engine, and the calls that stage a collaboration's data, catalog tables
//! and associations), and it drove a protected query over them. Every service it mounts is
//! carried by the crate that owns the calls it makes — Glue and Amazon S3 are that crate's own
//! dependencies — so the harness and its rows now live there, row for row, assertion for
//! assertion:
//! `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/tests/all/cleanrooms_protected_query_execution.rs`.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose services ONE crate already carries is code this binary pays for and nothing in
//! it needs, so it is where that reach is bought most cheaply. It asserts nothing, on purpose.
