// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the OWNING crate.
//!
//! What it held — that `StartConfigurationRecorder` answers from the control-plane record
//! alone, the account-wide inventory a configuration recorder owes being the RECORDER's own
//! work that its clock performs after the call, over rows differing in how many resources of
//! a recorded type the account already held and in how the recording group names that type —
//! now lives, row for row and assertion for assertion, in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/recorder_start_leaves_its_inventory_to_the_clock.rs`.
//! That crate mounts IAM, Amazon S3 and Amazon SQS beside Config on one engine in its own
//! integration tests, so every leg of the documented bring-up — the role, the delivery bucket
//! and its policy, the recorder, the delivery channel and the start — and every read after it
//! is driven there unchanged. Nothing it asserted is unasserted now.
//!
//! It is retired from here rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A suite whose services the OWNING crate already mounts is where
//! that reach is bought most cheaply.
//!
//! What is left is this file, and only because `automod` declares one module per `.rs` file
//! beside it and the tooling that emptied this one cannot remove a file; `automod` declares it
//! as an empty module, which runs no test, and the next change to touch this directory should
//! delete it.
