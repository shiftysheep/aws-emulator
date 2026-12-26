// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: its rows MOVED into the crate that owns the service they
//! read.
//!
//! It drove `GrantPermissions` against this account's IAM — an identity that exists is granted
//! to, one IAM holds nothing under is refused, and an identifier IAM is not asked about (the
//! IAM-allowed group, another account's entity, a principal of another identity system) is
//! refused by nothing — over its own copy of the helpers its sibling
//! [`crate::lakeformation_grant_principal_path`] also carried. Both suites' rows now sit in one
//! table in
//! `services/service-com-amazonaws-lakeformation-awslakeformation/tests/all/grant_principal_resolution.rs`,
//! where Lake Formation and IAM are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing either file asserted is unasserted now.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that does
//! not link blocks every release. `automod` declares one module per `.rs` file under
//! `tests/all/`, so the file itself stays.
