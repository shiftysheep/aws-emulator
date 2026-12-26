// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, carrying the rows of its retired sibling
//! [`crate::lakeformation_grant_principal_resolution`] with it.
//!
//! What it held — a Lake Formation grantee being resolved against this account's IAM, by the
//! identity the `DataLakePrincipalIdentifier` names and by the path IAM holds that identity
//! under, with the identifier forms IAM is not asked about served and the batch entry naming
//! another path failing alone — needs Lake Formation and IAM and nothing else: it assembled
//! every service crate of the workspace, on a sized thread, to reach one of them. It moved
//! unchanged, assertion for assertion and row for row, into
//! `services/service-com-amazonaws-lakeformation-awslakeformation/tests/all/grant_principal_resolution.rs`,
//! where the two services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them, beside that crate's own Data Catalog harness — so
//! nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release.
//!
//! What is left is this file, because `automod` declares one module per `.rs` file under
//! `tests/all/` and the fixer tool set can write a file but not remove one; it declares an empty
//! module, which runs no test.
