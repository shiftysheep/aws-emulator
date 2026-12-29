// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — kept because `automod` declares one module per `.rs` file under
//! `tests/all/`, and the next change to touch this directory should delete it.
//!
//! It asserts nothing, on purpose, and holds no code: this crate's one integration-test
//! target links every service crate of the workspace, and the x86-64 release refuses to link
//! a binary whose code reaches further than the limit the merge gate measures, so nothing is
//! put here. The rule this path briefly carried — the Elastic Beanstalk deploy loop reaching
//! a terminal reading at every step — is read in the owning crate's own test binary
//! (`tests/all/health_reporting_system_settles.rs` beside the suites named in
//! [`crate::elastic_beanstalk_source_bundle_deploy_settles`]).
