// SPDX-License-Identifier: CC0-1.0

//! Migration Hub Strategy Recommendations' published default-quota catalog.

use super::*;

/// Migration Hub Strategy Recommendations' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `migrationhubstrategy` service code
/// (what
/// `aws service-quotas list-aws-default-service-quotas --service-code migrationhubstrategy`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, its `None` unit, that
/// every one of these planes is adjustable and that each is counted per Region rather than
/// account-wide.
///
/// These are the whole of that listing: every quota the service publishes is published here,
/// each under the `L-` code AWS mints for it and in the order the listing publishes them,
/// with the sentence published under its own code.
///
/// The sentences are the service's own voice rather than a form shared with another catalog:
/// each names the plane its own code counts — the servers of one assessment, the assessments
/// of the AWS account, the assessments and the import tasks that may be ACTIVE at once — and
/// closes with no full stop, which is how this service publishes them. They are stated per row
/// rather than built from the row's name, because the name and the sentence of a row of this
/// catalog word the same plane differently (`Maximum Server per Assessment` against the servers
/// per assessment its sentence words).
pub(in crate::state) fn migrationhubstrategy_quotas() -> Vec<QuotaRow> {
    vec![
        // The SERVER plane of one assessment: the servers one assessment may cover.
        quota("Maximum Server per Assessment", 300.0)
            .code("L-649F667C")
            .describe("The maximum number of servers per assessment"),
        // The assessment planes of the account: the assessments it may have RUNNING at once,
        // and the assessments it may hold at all — the second of which its sentence words as a
        // plane of the AWS ACCOUNT rather than of the Region the row is counted per.
        quota("Active Assessment Maximum", 1.0)
            .code("L-A80C6746")
            .describe("The maximum number of concurrent active assessments"),
        quota("Assessment Maximum", 50.0)
            .code("L-7571197D")
            .describe("The maximum number of assessments per AWS account"),
        // The IMPORT plane of the account, counted over the imports in flight, which this
        // service's sentence words as the import TASKS that may be active at once.
        quota("Active Import Maximum", 5.0)
            .code("L-33C4B34A")
            .describe("The maximum number of concurrent active import tasks"),
    ]
}
