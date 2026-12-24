// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — a CloudFormation stack declaring an `AWS::ARCRegionSwitch::Plan` deploying
//! through ARC Region Switch's own API, the plan a client reads back from that service, the
//! identity the stack publishes, the plan's removal with the stack, and a declaration that
//! service refuses failing the resource and rolling the stack back — needs those two services
//! and nothing else: it mounted both on a router of its own rather than the assembled one. It
//! moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-arcregionswitch-arcregionswitch/tests/all/cloudformation_provisioned_plans.rs`,
//! where both are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs two services one crate's test binary can mount belongs in that binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
