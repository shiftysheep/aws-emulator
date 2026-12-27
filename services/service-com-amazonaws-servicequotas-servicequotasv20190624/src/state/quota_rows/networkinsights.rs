// SPDX-License-Identifier: CC0-1.0

//! Network Insights' published default-quota catalog.

use super::*;

/// Network Insights' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `networkinsights` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code networkinsights`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with — every one of them names the
/// ANALYZER the plane belongs to, because this one code serves both — its limit, its `None`
/// unit and that the planes are adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. The sentence AWS publishes under each code is not among the data
/// available here, and this service has no sourced row whose class could word one, so these
/// rows publish none rather than a sentence worded in this file.
pub(in crate::state) fn networkinsights_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY plane of Reachability Analyzer: the analyses that may run at once.
        quota("Reachability Analyzer concurrent Analyses", 100.0).code("L-B393345A"),
        // The two Network Access Analyzer planes: the access-scope analyses the account may
        // hold, the largest limit this catalog publishes, and the access scopes themselves.
        quota("Network Access Analyzer Access Scope Analyses", 10_000.0).code("L-06B98CB1"),
        quota("Network Access Analyzer Access Scopes", 1000.0).code("L-72DF2E0E"),
        // The path plane of Reachability Analyzer.
        quota("Reachability Analyzer Paths", 1000.0).code("L-51CB2D5B"),
        // The CONCURRENCY plane of Network Access Analyzer, the sibling of the Reachability
        // Analyzer row above. The limit AWS publishes for it is not among the data available
        // here, so the row carries the limit this service publishes that class at — the
        // figure its concurrent-analysis sibling states — rather than a number chosen here,
        // and it is replaced the moment its own figure can be sourced.
        quota("Network Access Analyzer concurrent Analyses", 100.0).code("L-2AC9F231"),
    ]
}
