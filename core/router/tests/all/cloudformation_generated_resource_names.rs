// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! The rule it read — that a resource whose declaration states no name is created under the name
//! whoever names it generates (the type's own provider, or CloudFormation itself), that the
//! generated name is what the owning service really holds the resource under, and that a
//! declaration stating a name keeps it — is pinned in the CloudFormation crate's own target
//! instead, by
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/generated_resource_names.rs`,
//! over the same rows and with the same router of two services assembled the way
//! `core/router/src/lib.rs` assembles them.
//!
//! AWS Systems Manager is mounted beside CloudFormation by that crate's own harness, so nothing
//! of what this file drove needs the assembled router. It moved because this crate's `tests/all`
//! binary links every service crate and every router suite and is at the limit the x86-64
//! release can link: a suite the CloudFormation crate's own target can carry adds nothing to it.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
