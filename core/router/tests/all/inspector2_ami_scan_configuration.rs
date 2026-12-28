// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the sibling that reads the SAME rule.
//!
//! What it held — that `POST /configuration/update` and `POST /configuration/get` are
//! answered by `inspector2` when it is mounted beside `inspector-scan`, that the Amazon
//! Machine Image setting an update writes through the assembled router is the one a read
//! there reports, and that a request carrying `inspector-scan`'s own signing name reaches
//! neither route — is asserted, row for row, by
//! `inspector2_on_demand_scans::the_scan_configuration_routes_are_claimed_by_inspector2_alone`,
//! beside the on-demand-scan routes that are claimed by the same rule. So nothing it
//! asserted is unasserted now.
//!
//! It is merged rather than kept because it carried its OWN copy of the two-service router
//! and the signed-request helper the sibling already has, and this crate's one
//! integration-test target links every service crate of the workspace: its compiled code
//! has to stay inside the link budget, so one rule is read through one copy of its helpers.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
