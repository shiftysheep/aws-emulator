// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — an application being created only for a resource group Resource Groups
//! holds, with the refusal and the absence of a stored application asserted over a table of
//! group names, forms and regions — needs Application Insights and Resource Groups and
//! nothing else, both of which the OWNING crate's own test target links. It moved, row for
//! row, into
//! `services/service-com-amazonaws-applicationinsights-ec2windowsbarleyservice/tests/all/admission_checks.rs`,
//! where the two services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them, beside the four admission rules that suite already
//! carries — including the other half of the same rule, the create admitted when there is no
//! Resource Groups to ask. So nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
