// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the OWNING crate.
//!
//! What it held — that a RECORDING customer managed configuration recorder records a
//! configuration item carrying the ARN and the live configuration Amazon SQS reports for every
//! queue of the account, read as the CONTROL beside a well-formed key the account recorded
//! nothing for, which the history read refuses 400 `ResourceNotDiscoveredException` and the
//! batch and query reads answer by omission, with the queue url a client of the emulator's own
//! endpoint was handed as a third case — now lives, row for row and assertion for assertion,
//! in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/recorded_queue_is_the_control_for_an_unrecorded_refusal.rs`.
//! That crate mounts IAM, Amazon S3 and Amazon SQS beside Config on one engine in its own
//! integration tests, so every leg is driven there unchanged. Nothing it asserted is
//! unasserted now.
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
