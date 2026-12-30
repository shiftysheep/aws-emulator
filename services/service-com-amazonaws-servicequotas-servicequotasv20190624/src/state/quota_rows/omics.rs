// SPDX-License-Identifier: CC0-1.0

//! AWS HealthOmics' published default-quota catalog.

use super::*;

/// AWS HealthOmics' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `omics` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code omics` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with — every one of them names the PLANE of the service the
/// quota belongs to, because this one code serves the workflow, storage and analytics planes
/// alike — its limit, its `None` unit and that the planes are adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. The rows publish NO sentence: the text AWS publishes under these
/// codes is not among the data available here and the three planes word nothing in common, so
/// each row carries the members that are sourced rather than a sentence worded in this file,
/// and is replaced the moment its own sentence can be sourced.
///
/// This service's catalog runs past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names — the name of a row of this catalog is the PLANE it belongs to
/// and what that plane counts, neither of which follows from the code — so those rows are left to
/// the default-quota-set gap rather than published under a name worded here.
pub(in crate::state) fn omics_quotas() -> Vec<QuotaRow> {
    vec![
        // The WORKFLOW plane's concurrency on static run storage: the runs that may be active
        // at once when a run's storage is provisioned at a fixed size.
        quota(
            "Workflows - Maximum concurrent active runs using static run storage",
            10.0,
        )
        .code("L-A30FD31B"),
        // The STORAGE plane's activation concurrency: the read-set activation jobs that may
        // run at once.
        quota("Storage - Maximum concurrent read set activation jobs", 25.0).code("L-911E26A1"),
        // The WORKFLOW plane's own holding capacity, counted over runs in any state rather
        // than the active ones: the largest limit this catalog publishes for the service.
        quota("Workflows - Maximum runs (active or inactive)", 100_000.0).code("L-C9679DBC"),
        // The ANALYTICS plane's variant and annotation stores, counted at the same limit.
        quota("Analytics - Maximum variant stores", 10.0).code("L-899DA104"),
        quota("Analytics - Maximum annotation stores", 10.0).code("L-01A419C5"),
    ]
}
