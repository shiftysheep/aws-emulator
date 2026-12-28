// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one owner's carrying of the create-side stabilisation rule a
//! sibling pins whole, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring an `AWS::ElasticBeanstalk::Environment` reported
//! `CREATE_COMPLETE` only once Elastic Beanstalk reported that environment `Ready` — the CNAME
//! prefix then taken, as `CheckDNSAvailability` reports — and the values the completed stack
//! published for the resource were the ones Elastic Beanstalk itself reports for it, so an
//! operation that service documents as needing `Ready` was accepted straight away. Its rows
//! differed along whether the template named the `CNAMEPrefix`, the published solution stack,
//! whether the environment ran behind a load balancer or as a single instance, and the Region.
//!
//! Who holds that rule now:
//!
//! * `all/cloudformation_firehose_stream_stabilisation.rs` is the suite that states the rule
//!   itself — a resource is held `CREATE_IN_PROGRESS`, under the identifier its owning service
//!   assigned, until that service reports it usable — over the owner whose create this emulator
//!   answers with the resource short of that state, with rows for how many resources one
//!   template declares, a named and a generated name, and both template languages;
//! * `all/cloudformation_resource_removal_stabilisation.rs` reads the same relation backwards,
//!   across two owners and three deleting operations;
//! * the Elastic Beanstalk half — `CreateEnvironment` answering `Launching` and the clock
//!   settling the environment to `Ready`, what the CNAME and `EndpointURL` of a launched
//!   environment are, and the operations a non-`Ready` environment refuses — is read in the
//!   owning crate's own test binary, in process, over wider tables
//!   (`tests/all/environment_operations.rs`, `tests/all/launched_environment_settles_by_tier.rs`,
//!   `tests/all/launch_phase_guard.rs`, `tests/all/dns_availability.rs`);
//! * a stack still DEPLOYS an Elastic Beanstalk environment and waits for its terminal status in
//!   `all/cloudformation_elastic_beanstalk_configuration_template.rs`, so the CloudFormation ->
//!   Elastic Beanstalk provisioning path is still driven here.
//!
//! What is knowingly given up: that rule driven over an Elastic Beanstalk environment in
//! particular, with the published-output half beside it.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. One
//! owner's carrying of a rule a sibling pins whole is where that reach is bought most cheaply,
//! which is the same trade the hundreds of husks beside this file record. It asserts nothing, on
//! purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one; the next change to touch this directory should delete it.
