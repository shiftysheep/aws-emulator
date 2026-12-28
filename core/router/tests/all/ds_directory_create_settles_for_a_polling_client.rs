// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the directory create Directory Service answers BEFORE the directory
//! exists, the `DirectoryStage` walk a client that only polls observes, and the data plane a
//! settled directory fronts, including the whole absent-name surface it grades — needs the
//! Directory Service control and data planes and nothing else: it mounted those two on a
//! router of its own rather than the assembled one. It moved unchanged, assertion for
//! assertion, into
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/directory_create_settles_for_a_polling_client.rs`,
//! where both planes are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures — a binary that does not link blocks every release: a suite that
//! needs ONE service's planes belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
