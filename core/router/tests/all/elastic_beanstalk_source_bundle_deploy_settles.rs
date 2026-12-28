// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one owner's carrying of the stack-settles rule its siblings
//! state whole, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the standard Elastic Beanstalk deploy loop driven through CloudFormation — a
//! stack creating an application, an application version built from a source bundle a client
//! uploaded to the Elastic Beanstalk storage location, the identities the environment runs on,
//! and an environment deploying that version — reaching a TERMINAL stack status, with the
//! environment then reporting `Ready` and a health status out of the running vocabulary. Its
//! rows differed along the health reporting system the configuration asked for, whether the
//! environment ran as a single instance or behind the documented default balancer, what the
//! uploaded bundle carried, the platform and the Region.
//!
//! Who holds those rules now:
//!
//! * "a stack whose resources the owning services accept reaches a terminal status, each
//!   resource held open until the service that owns it reports it up" is stated by
//!   `all/cloudformation_firehose_stream_stabilisation.rs` (the create side, over an owner whose
//!   create answers before the resource is usable) and
//!   `all/cloudformation_resource_removal_stabilisation.rs` (the delete side, over two owners
//!   and three deleting operations), and driven for owner after owner by the
//!   `cloudformation_provisions_*` family;
//! * the Elastic Beanstalk halves — a version built from an uploaded source bundle leaving
//!   `PROCESSING` for `PROCESSED`, a launch settling at `Ready` by tier, what
//!   `DescribeEnvironmentHealth` and `DescribeInstancesHealth` report for an environment running
//!   each health reporting system, and what a bundle no platform starts an application from
//!   does — are read in the owning crate's own test binary, in process with Amazon S3, IAM and
//!   Amazon EC2 mounted beside it, over wider tables
//!   (`tests/all/application_version_processing.rs`,
//!   `tests/all/launched_environment_settles_by_tier.rs`,
//!   `tests/all/launch_answers_beside_the_application_start.rs`,
//!   `tests/all/enhanced_health.rs`, `tests/all/bundle_provisioned_instance.rs`,
//!   `tests/all/source_bundle_download.rs`).
//!
//! What is knowingly given up: the whole loop driven as ONE stack, with CloudFormation, Elastic
//! Beanstalk, Amazon S3 and IAM agreeing in one process.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. One
//! owner's carrying of a rule its siblings state whole is where that reach is bought most
//! cheaply, which is the same trade the hundreds of husks beside this file record. It asserts
//! nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
