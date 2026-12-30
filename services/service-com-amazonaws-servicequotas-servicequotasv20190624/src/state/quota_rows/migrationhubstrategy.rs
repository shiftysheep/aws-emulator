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
/// each under the `L-` code AWS mints for it and in the order the listing publishes them. The
/// rows publish NO sentence: the text AWS publishes under these codes is not among the data
/// available here and the assessment and import planes word nothing in common, so each row
/// carries the members that are sourced rather than a sentence worded in this file, and is
/// replaced the moment its own sentence can be sourced.
pub(in crate::state) fn migrationhubstrategy_quotas() -> Vec<QuotaRow> {
    vec![
        // The SERVER plane of one assessment: the servers one assessment may cover.
        quota("Maximum Server per Assessment", 300.0).code("L-649F667C"),
        // The assessment planes of the account: the assessments it may have RUNNING at once,
        // and the assessments it may hold at all.
        quota("Active Assessment Maximum", 1.0).code("L-A80C6746"),
        quota("Assessment Maximum", 50.0).code("L-7571197D"),
        // The IMPORT plane of the account, counted over the imports in flight.
        quota("Active Import Maximum", 5.0).code("L-33C4B34A"),
    ]
}
