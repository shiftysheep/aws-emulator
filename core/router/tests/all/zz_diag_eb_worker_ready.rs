// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of the fixture the worker-tier leg on the started binary used,
//! kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the caller's own network (a VPC, a public subnet and an internet gateway,
//! created through Amazon EC2) and the caller's own IAM records (an instance profile carrying
//! a role of another name, and an Elastic Beanstalk service role), built against the STARTED
//! binary for [`super::elasticbeanstalk_worker_tier_on_a_started_emulator`] — the only module
//! that called it, now a husk itself.
//!
//! Who builds those records now: the Elastic Beanstalk crate's own
//! `tests/all/application_lifecycle_guard.rs`, whose `caller_network` and `caller_roles` the
//! worker-tier and tier-matrix suites of that crate share, over the same services mounted on
//! one engine.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a fixture nothing calls is reach spent on nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change to touch this directory should delete it.
