// SPDX-License-Identifier: CC0-1.0

//! Amazon MemoryDB's published default-quota catalog.

use super::*;

/// Amazon MemoryDB's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `memorydb` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code memorydb` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with — this service suffixes every one of them
/// with the engine the quota belongs to — its limit, its `None` unit and that the planes are
/// adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs past these rows, and the rest of it
/// names no code this catalog can cite for the quota it names — the code is the only thing
/// that says which plane a row is for — so those rows are left to the default-quota-set gap
/// rather than published under a code guessed at here. The sentence AWS publishes under each
/// of the codes below is not among the data available here either, and this service has no
/// sourced row whose class could word one, so these rows publish none rather than a sentence
/// worded in this file.
pub(in crate::state) fn memorydb_quotas() -> Vec<QuotaRow> {
    vec![
        // The node plane of the Region, the largest of this service's published counts.
        quota("Nodes per Region (MemoryDB)", 300.0).code("L-7BC2A09E"),
        // The user plane of ONE user group, counted per group rather than per Region.
        quota("Users per User Group (MemoryDB)", 100.0).code("L-9DDCFD10"),
        // The two further per-Region planes: the subnet groups a Region may hold, counted
        // at the same limit as its nodes, and the user groups it may hold.
        quota("Subnet groups per Region (MemoryDB)", 300.0).code("L-8B9CD3D0"),
        quota("User Groups per Region (MemoryDB)", 200.0).code("L-4BFB02AA"),
    ]
}
