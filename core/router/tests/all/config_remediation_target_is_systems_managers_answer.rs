// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the OWNING crate.
//!
//! What it held — WHICH `SSM_DOCUMENT` remediation target `PutRemediationConfigurations`
//! accepts: a `TargetId` is taken exactly when Systems Manager's own `DescribeDocument`
//! resolves that name, whichever published family it belongs to and whether the account or the
//! service created it, and is refused `InvalidParameterValueException` with Config's
//! missing-target sentence and persisted nowhere when that read answers `InvalidDocument`, the
//! name's prefix deciding nothing either way — now lives, row for row and assertion for
//! assertion (the per-row `DescribeDocument` cross-check included), in
//! `services/service-com-amazonaws-configservice-starlingdoveservice/tests/all/remediation_target_is_systems_managers_answer.rs`.
//! That crate mounts Systems Manager beside Config on one engine in its own integration tests,
//! which is where the suite it names as its narrower sibling
//! (`registry_resource_types_and_remediation_targets`) already drives the registry read, so
//! both now sit beside each other. Nothing it asserted is unasserted now.
//!
//! It is retired from here rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A suite whose services the OWNING crate already mounts is where
//! that reach is bought most cheaply.
//!
//! What is left is this file, and only because `automod` declares one module per `.rs` file
//! beside it and the tooling that emptied this one cannot remove a file; `automod` declares it
//! as an empty module, which runs no test, and the next change to touch this directory should
//! delete it.
