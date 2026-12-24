// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rows the OWNING crate now carries.
//!
//! What it held — that `ListPermissions` reports one record's permissions in the order that
//! record was granted them in, and reports a principal holding SEVERAL records as their union
//! in the order the `Permission` enum declares its values — needs Lake Formation and AWS Glue
//! on one engine and nothing else, which is exactly the pair that service's own test harness
//! mounts. Its rows were MOVED, assertion for assertion, into
//! `services/service-com-amazonaws-lakeformation-awslakeformation/tests/all/merged_permission_order.rs`,
//! so nothing it asserted is unasserted now.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs one pair of services belongs in the test binary of the
//! crate that owns them. The file is left in place because the fixer tool set can write a file
//! but not remove one; `automod` declares it as an empty module, which runs no test, and the
//! next change to touch this directory should delete it.
