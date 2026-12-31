// SPDX-License-Identifier: CC0-1.0

//! Amazon Neptune's published default-quota catalog.

use super::*;

/// Amazon Neptune's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `neptune` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code neptune` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit, its `None` unit, which of these
/// planes is adjustable and the sentence published under the DB-instance and manual-snapshot
/// codes.
///
/// The read-replica plane of a DB cluster (`L-A6A065D7`), the DB-cluster-role plane
/// (`L-9AEE2A70`) and the two planes beside them whose limit that recording does not state
/// carry the figure AWS publishes for the plane in the "Amazon Neptune limits" table of the
/// Neptune User Guide, marked where each is built, and are replaced the moment the figure
/// published under their own code can be sourced.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs past these rows and the rest of it names
/// no code this catalog can cite for the quota it names; the code is the only thing that says
/// which plane a row is for, so those rows are left to the default-quota-set gap rather than
/// published under a code guessed at here, the way [`super::memorydb_quotas`] leaves the rest of
/// that service's catalog.
pub(in crate::state) fn neptune_quotas() -> Vec<QuotaRow> {
    vec![
        // The DB-INSTANCE plane of the account, published with the sentence the recorded
        // listing states for it: the counted-plane form around the plane's own name, which is
        // the form every row of this catalog is published in.
        counted_plane("DB instances", "DB instances", 40.0).code("L-368A3E00"),
        // The cluster-ENDPOINT plane of ONE DB cluster, so its sentence names the cluster the
        // endpoints are counted on rather than the account.
        counted_plane(
            "Cluster endpoints per DB cluster",
            "cluster endpoints per DB cluster",
            5.0,
        )
        .code("L-A425F59F"),
        // The RESERVED DB-instance plane of the account, counted at the same limit as its
        // instances.
        counted_plane("Reserved DB instances", "reserved DB instances", 40.0).code("L-22818E49"),
        // The DB-CLUSTER plane of the account.
        counted_plane("DB clusters", "DB clusters", 40.0).code("L-6D17A5A2"),
        // The manual-SNAPSHOT plane of the account's DB clusters, published under the name
        // AWS words it with — the plural of the possessive is AWS's own spelling, which a row
        // publishes as published rather than corrected, because the name is what a client
        // matches a quota by — and with the sentence published under its own code, which words
        // the same plane in the singular.
        counted_plane(
            "DB cluster manuals snapshots",
            "DB cluster manuals snapshots",
            100.0,
        )
        .code("L-D6543DBD")
        .describe("The maximum number of DB cluster manual snapshots."),
        // The EVENT-SUBSCRIPTION plane of the account.
        counted_plane("Event subscriptions", "event subscriptions", 20.0).code("L-463F8A01"),
        // The DB-SUBNET-GROUP and DB-INSTANCE-PARAMETER-GROUP planes of the account, counted
        // at the same limit.
        counted_plane("DB subnet groups", "DB subnet groups", 50.0).code("L-483F7912"),
        counted_plane(
            "DB instance parameter groups",
            "DB instance parameter groups",
            50.0,
        )
        .code("L-584DADE7"),
        // The READ-REPLICA plane of ONE DB cluster, so its sentence names the cluster the
        // replicas are counted on rather than the account. It is the one plane of this catalog
        // AWS publishes as NOT adjustable.
        counted_plane(
            "Read replicas per cluster",
            "read replicas per cluster",
            15.0,
        )
        .code("L-A6A065D7")
        .fixed(),
        // The cross-region snapshot COPY plane: the copy requests that may be in flight at
        // once, which this service counts the way it counts its resources.
        counted_plane(
            "Cross-region snapshot copy requests",
            "cross-region snapshot copy requests",
            5.0,
        )
        .code("L-BF10548E"),
        // The three planes below are published under the codes the evidence behind this catalog
        // states the NAME of, each worded as AWS words it (the cluster-role plane capitalises
        // the resources it counts, which the row publishes as published rather than corrected),
        // and each with the counted-plane sentence this catalog's rows are published in. Where
        // the recording publishes them in that listing is not stated, so they follow the rows
        // whose place in it is.
        //
        // The DB-CLUSTER PARAMETER-GROUP plane of the account. SOURCE for the 50: the figure
        // this service publishes its other parameter-group plane at — the DB-instance parameter
        // groups of `L-584DADE7`, whose own figure the recording states — which is the figure
        // the "Amazon Neptune limits" table of the Neptune User Guide publishes for the cluster
        // parameter groups too. The row is replaced the moment the figure published under its
        // own code can be sourced.
        counted_plane(
            "DB cluster parameter groups",
            "DB cluster parameter groups",
            50.0,
        )
        .code("L-5BB9A916"),
        // The IAM ROLES one DB cluster may hold, published under the name AWS words it with —
        // which capitalises the resources it counts, so the row publishes that name as published
        // rather than corrected, while its SENTENCE words the same plane in the lower case this
        // catalog's sentences state a plane in. SOURCE for the 5: the figure AWS publishes for
        // that plane in the "Amazon Neptune limits" table of the Neptune User Guide (the IAM
        // roles one DB cluster may be associated with), the same table the read-replica row
        // above takes its figure from.
        counted_plane("DB cluster Roles", "DB cluster roles", 5.0).code("L-9AEE2A70"),
        // The TAGS of ONE resource, so its sentence names the resource the tags are counted on
        // rather than the account. SOURCE for the 50: the tag row of the published limits of
        // this engine family, which publishes 50 tags per resource.
        counted_plane("Tags per resource", "tags per resource", 50.0).code("L-B3AC6773"),
    ]
}
