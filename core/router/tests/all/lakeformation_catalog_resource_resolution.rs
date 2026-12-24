// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate now carries, for the
//! reason [`crate::lakeformation_merged_permission_order`] is empty.
//!
//! What it held — that a Lake Formation permission is recorded only on a Data Catalog resource
//! the catalog HOLDS, with the refusal naming the kind of entity it could not resolve, and that
//! a column-scoped permission is recorded as the table's "table w columns" entry beside the
//! table's own — needs Lake Formation and AWS Glue on one engine and nothing else, which is
//! exactly the pair that service's own test harness mounts. Its rows were MOVED, assertion for
//! assertion, into
//! `services/service-com-amazonaws-lakeformation-awslakeformation/tests/all/catalog_resource_resolution.rs`,
//! so nothing it asserted is unasserted now.
//!
//! It asserts nothing, on purpose.
