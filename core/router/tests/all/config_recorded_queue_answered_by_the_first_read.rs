// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the OWNING crate.
//!
//! What it held — that a RECORDING customer managed configuration recorder owes a
//! configuration item for the state every resource of a covered type is in, so the FIRST
//! `GetResourceConfigHistory`, `BatchGetResourceConfig` and `SelectResourceConfig` call about
//! an Amazon SQS queue answers it with no second attempt, over rows differing in when the
//! queue came to be relative to the start of recording and in how it is configured, with the
//! recorder's own processed-event status and the refusal of a key the account recorded
//! nothing for beside them — now lives, row for row and assertion for assertion, in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/recorded_queue_answered_by_the_first_read.rs`.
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
