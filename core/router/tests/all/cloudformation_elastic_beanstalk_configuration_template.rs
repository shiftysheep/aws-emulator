// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one owner's carrying of two generic CloudFormation rules its
//! siblings state whole, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack declaring an `AWS::ElasticBeanstalk::ConfigurationTemplate` creating
//! that saved configuration in Elastic Beanstalk through that service's own API, publishing the
//! value of every output declared over it, and removing it when the stack went — over rows
//! differing in how the platform was named, how many `OptionSettings` the template declared,
//! whether it declared a `Description`, whether the application was the stack's or already
//! existed, and the Region; and the refusal half, where the `ResourceStatusReason` of a failed
//! Elastic Beanstalk resource carries that service's own sentence with the diagnostic an AWS SDK
//! appends to it.
//!
//! Who holds those rules now:
//!
//! * "a resource of a type this emulator provisions is created in the service that OWNS it,
//!   through that service's own public API, and the attribute its type publishes is recorded
//!   from what that service answered" is the rule the whole `cloudformation_provisions_*` family
//!   states, each for its own owner, and that
//!   `all/cloudformation_firehose_stream_stabilisation.rs` states for a resource whose owner
//!   answers its create before the resource is usable;
//! * the refusal half — a resource whose owning service refuses the create carries that
//!   service's own sentence, with the SDK's diagnostic after it, and the stack rolls back — is
//!   stated by `all/cloudformation_relayed_refusal_sdk_service_clause.rs`, which drives it
//!   ACROSS services (Elastic Beanstalk among them) rather than for one of them, with the
//!   `cloudformation_*_refused_resource_sdk_diagnostic` family pointing there;
//! * what a saved configuration IS once created — the platform version it is for, the settings
//!   it pins, the options it resolves, its description, and the refusals its create earns — is
//!   read in the owning crate's own test binary over wider tables
//!   (`tests/all/configuration_templates.rs`, `tests/all/configuration_resolution.rs`,
//!   `tests/all/resolved_option_inventory_and_provenance.rs`,
//!   `tests/all/delete_configuration_template.rs`, `tests/all/rejection_rules.rs`).
//!
//! What is knowingly given up: those two rules driven over the Elastic Beanstalk saved
//! configuration in particular, outputs and generated names included.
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
