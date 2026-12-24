// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — an Amazon EC2 transit gateway route export writing the routes of the named
//! route table into the caller's Amazon S3 bucket, where a client reads the file back, narrowed
//! by each filter that operation documents — needs this emulator's EC2 service and its object
//! store and nothing else: it mounted those two on a router of its own rather than the assembled
//! one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/transit_gateway_route_export_to_s3.rs`,
//! where Amazon S3 is mounted beside Amazon EC2 on one shared engine exactly as
//! `core/router/src/lib.rs` mounts them (that crate already takes the object store as a
//! test-only dependency, for the flow-log and guest-boot suites that mount it for the same
//! reason) — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release: a suite that needs
//! ONE service and the store it writes into belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
