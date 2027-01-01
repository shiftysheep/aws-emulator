// SPDX-License-Identifier: CC0-1.0

//! AWS Parallel Computing Service's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's resource counts under, which is the `Service`
/// dimension of its metered row.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `ResourceCount` metric the recorded
/// default-quota listing of `pcs` carries on its cluster plane. It is the service's `AWS/Usage`
/// DISPLAY name (see [`aws_usage_metric`]), which for this service is the short product
/// abbreviation rather than the longer name its inventory entry registers.
const PCS_USAGE_SERVICE: &str = "PCS";

/// AWS Parallel Computing Service's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `pcs` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code pcs` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` the quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that it is published as
/// adjustable, and the `AWS/Usage` resource count and five-minute window its usage is published
/// over.
///
/// The sentence AWS publishes under this code is not among the data available here, so the row
/// carries the sentence of its own CLASS — the one a metered count of a plane in use is published
/// with ([`resource_count_plane`]), with this quota's own counted phrase in it — rather than a
/// wording chosen for this one row, and it is replaced the moment its own sentence can be
/// sourced.
///
/// This service's catalog runs past this row, and the rest of it names no code this catalog can
/// cite for the quota it publishes, so those rows are left to the default-quota-set gap rather
/// than published under a guessed binding.
pub(in crate::state) fn pcs_quotas() -> Vec<QuotaRow> {
    vec![
        // The CLUSTER plane of the account: a count of RESOURCES, so it is metered by that
        // plane's own `AWS/Usage` resource count and carries the window those counts are
        // published over rather than a rate window.
        resource_count_plane(
            "L-0ADE95E3",
            "Clusters",
            5.0,
            PCS_USAGE_SERVICE,
            "Cluster",
            "clusters",
        ),
    ]
}
