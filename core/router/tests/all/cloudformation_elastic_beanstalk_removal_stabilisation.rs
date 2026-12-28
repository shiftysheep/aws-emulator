// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one owner's carrying of the delete-side stabilisation rule a
//! sibling pins whole, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: a stack owning Elastic Beanstalk resources reported `DELETE_COMPLETE` only once
//! Elastic Beanstalk no longer held them — `DescribeApplications` reporting none and a call
//! naming the application refused the way that service refuses a name it holds nothing under, so
//! the name was free again. Its rows differed along how many resources the stack owned and in
//! which order they had to go, whether the template named the application or left the name to
//! CloudFormation, whether the environment named its platform by `SolutionStackName` or by
//! `PlatformArn`, the Region, and whether a configuration template made outside the stack sat on
//! the application.
//!
//! Who holds that rule now:
//!
//! * `all/cloudformation_resource_removal_stabilisation.rs` — the suite this one's own header
//!   named as the one that STATES the rule: a stack operation is not reported complete while the
//!   service owning a resource it deleted still holds that resource, read over the two owners
//!   whose delete this emulator answers with the resource still there and over three deleting
//!   operations (an update that stops declaring the resource, an update that replaces it, and the
//!   stack's own deletion);
//! * the Elastic Beanstalk half — `DeleteApplication` answering before the application is gone,
//!   what it takes with it, and the refusal a call naming a deleted application earns — is read
//!   in the owning crate's own test binary, in process, over wider tables
//!   (`tests/all/application_lifecycle_guard.rs`,
//!   `tests/all/delete_application_environment_statuses.rs`,
//!   `tests/all/held_environment_delete_order.rs`,
//!   `tests/all/terminated_environment_is_absent.rs`).
//!
//! What is knowingly given up: that rule driven over an Elastic Beanstalk estate in particular,
//! where an environment has to be terminated before its application can go.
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
