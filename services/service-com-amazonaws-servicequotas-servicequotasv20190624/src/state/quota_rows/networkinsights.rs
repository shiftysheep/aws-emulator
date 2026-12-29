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
/// unit, that the planes are adjustable and the sentence published under each code, which
/// names what is counted and the ACCOUNT it is allowed for.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them.
pub(in crate::state) fn networkinsights_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY plane of Reachability Analyzer: the analyses that may run at once.
        quota("Reachability Analyzer concurrent Analyses", 100.0)
            .code("L-B393345A")
            .describe(
                "The maximum number of concurrently running analyses allowed for the account",
            ),
        // The two Network Access Analyzer planes: the access-scope analyses the account may
        // hold, the largest limit this catalog publishes, and the access scopes themselves.
        quota("Network Access Analyzer Access Scope Analyses", 10_000.0)
            .code("L-06B98CB1")
            .describe(
                "The maximum number of access scope analyses allowed for the account",
            ),
        quota("Network Access Analyzer Access Scopes", 1000.0)
            .code("L-72DF2E0E")
            .describe("The maximum number of access scopes allowed for the account."),
        // The path plane of Reachability Analyzer.
        quota("Reachability Analyzer Paths", 1000.0)
            .code("L-51CB2D5B")
            .describe("The maximum number of paths allowed for the account."),
        // The CONCURRENCY plane of Network Access Analyzer, the sibling of the Reachability
        // Analyzer row above — its name states the access scopes the analyses run over, so
        // the two concurrency planes are told apart by what they analyse.
        quota("Network Access Analyzer Concurrent Access Scope Analyses", 25.0)
            .code("L-2AC9F231")
            .describe(
                "The maximum number of concurrently running access scope analyses allowed \
                 for the account",
            ),
        // The analysis plane of Reachability Analyzer, counted beside its concurrency plane:
        // the analyses the account may hold at all rather than run at once.
        quota("Reachability Analyzer Analyses", 10_000.0)
            .code("L-44B7545B")
            .describe("The maximum number of analyses allowed for the account"),
    ]
}
