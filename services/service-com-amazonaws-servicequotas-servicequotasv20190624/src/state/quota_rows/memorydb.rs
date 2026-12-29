// SPDX-License-Identifier: CC0-1.0

//! Amazon MemoryDB's published default-quota catalog.

use super::*;

/// One per-Region plane of Amazon MemoryDB: the resources of one kind a Region may hold.
///
/// Every member of such a row but what it counts and its limit is the same across the class —
/// counted with the `None` unit, published as adjustable, named with the engine the quota
/// belongs to and described by the sentence this service words the class with, which names
/// what is counted and then the Region and engine it is counted for — so one constructor
/// fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `memorydb`, which states that sentence for
/// the subnet-group and user-group planes of the Region with what each counts in it; the
/// class is the same sentence with the counted plane swapped.
fn per_region_plane(code: &str, counted: &str, named: &str, limit: f64) -> QuotaRow {
    quota(named, limit).code(code).describe(&format!(
        "The maximum number of {counted} you can create in a Region for MemoryDB."
    ))
}

/// Amazon MemoryDB's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `memorydb` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code memorydb` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with — this service suffixes every one of them
/// with the engine the quota belongs to — its limit, its `None` unit, that the planes are
/// adjustable and the sentence published under each code.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs past these rows, and the rest of it
/// names no code this catalog can cite for the quota it names — the code is the only thing
/// that says which plane a row is for — so those rows are left to the default-quota-set gap
/// rather than published under a code guessed at here.
pub(in crate::state) fn memorydb_quotas() -> Vec<QuotaRow> {
    vec![
        // The node plane of the Region, the largest of this service's published counts. Its
        // sentence is worded on the CLUSTERS the nodes are spread over rather than on the
        // Region's own creation plane, and the source available here states only the opening
        // of it, so the row publishes the sentence as far as it is stated and is replaced the
        // moment the rest of it can be sourced.
        quota("Nodes per Region (MemoryDB)", 300.0)
            .code("L-7BC2A09E")
            .describe("The maximum number of nodes across all MemoryDB clusters in a Region."),
        // The user plane of ONE user group, counted per group rather than per Region, so its
        // sentence names the group it is DEFINED for rather than the Region.
        quota("Users per User Group (MemoryDB)", 100.0)
            .code("L-9DDCFD10")
            .describe(
                "The maximum number of users you can define for a user group for MemoryDB.",
            ),
        // The two further sourced per-Region planes: the subnet groups a Region may hold,
        // counted at the same limit as its nodes, and the user groups it may hold.
        per_region_plane(
            "L-8B9CD3D0",
            "subnet groups",
            "Subnet groups per Region (MemoryDB)",
            300.0,
        ),
        per_region_plane(
            "L-4BFB02AA",
            "user groups",
            "User Groups per Region (MemoryDB)",
            200.0,
        ),
        // The two per-CLUSTER and per-subnet-group planes. The sentence published under the
        // subnet-group code is worded as this service words a plane counted on a parent
        // resource, with what the row counts and that parent in it; the sentence published
        // under the per-cluster code is neither stated here nor yielded by that class wording,
        // so that row publishes none rather than a sentence worded in this file.
        quota("Nodes per cluster (Cluster mode enabled) (MemoryDB)", 90.0).code("L-A1C3C09E"),
        quota("Subnets per subnet group (MemoryDB)", 20.0)
            .code("L-63EE95F8")
            .describe(
                "The maximum number of subnets you can define for a subnet group for MemoryDB.",
            ),
        // The parameter-group plane of the Region. Neither the limit AWS publishes for it nor
        // the sentence published under its code is stated outright by the data available here,
        // so the row carries both from its own CLASS as this service publishes that class —
        // the limit both of the class's stated rows carry, and the class's wording with what
        // this row counts in it — which the recorded listing of the code bears out.
        per_region_plane(
            "L-48695EA8",
            "parameter groups",
            "Parameter groups per Region (MemoryDB)",
            300.0,
        ),
    ]
}
