// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one owner's carrying of the stack-settles rule its siblings
//! state whole, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the standard Elastic Beanstalk deploy loop driven through CloudFormation — a
//! stack creating an application, an application version built from a source bundle a client
//! uploaded to the Elastic Beanstalk storage location, the identities the environment runs on,
//! and an environment deploying that version — reaching a TERMINAL stack status, with the
//! environment then reporting `Ready` and a health status out of the running vocabulary.
//!
//! Who holds that rule now:
//! [`crate::elastic_beanstalk_source_bundle_stack_on_a_started_emulator`], which drives the
//! same loop on the BUILT binary with every service mounted in one process and each call
//! signed and verified, over a wider table (two estates deployed at once by two clients, a
//! third client reading throughout, and a later estate deployed into the store they left
//! behind) — which is the shape the recorded client runs. The Elastic Beanstalk halves — a
//! version built from an uploaded source bundle leaving `PROCESSING`, a launch settling at
//! `Ready` by tier, and what `DescribeEnvironmentHealth` reports for an environment running
//! each health reporting system — are read in the owning crate's own test binary over wider
//! tables (`tests/all/application_version_processing.rs`,
//! `tests/all/launched_environment_settles_by_tier.rs`,
//! `tests/all/health_reporting_system_settles.rs`,
//! `tests/all/cloudformation_shaped_launch_settles.rs`).
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! second, in-process driving of a loop its started-binary sibling drives over a wider table
//! is where that reach is bought most cheaply, which is the same trade the hundreds of husks
//! beside this file record. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change to touch this directory should delete it.
