// SPDX-License-Identifier: CC0-1.0

//! AWS Migration Hub Orchestrator's published default-quota catalog.

use super::*;

/// AWS Migration Hub Orchestrator's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `migrationhuborchestrator` service
/// code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code migrationhuborchestrator`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, its `None` unit, that
/// the planes are adjustable and the sentence published under each code.
///
/// These are the whole of that listing: every quota the service publishes is published here,
/// each under the `L-` code AWS mints for it and in the order the listing publishes them.
pub(in crate::state) fn migrationhuborchestrator_quotas() -> Vec<QuotaRow> {
    vec![
        // The step plane of ONE step group, and the step-group plane of ONE workflow, which
        // this service publishes at the same limit as each other.
        quota("Maximum steps per step group", 15.0)
            .code("L-71F71C2E")
            .describe("The maximum number of step in a given step group"),
        // The workflow plane of the account, which sits between the two per-workflow planes
        // in the order the listing publishes them.
        quota("Maximum workflows", 50.0)
            .code("L-9E55B371")
            .describe("The maximum number of workflows for a given account in a given region"),
        quota("Maximum step groups per workflow", 15.0)
            .code("L-FD489B05")
            .describe("The maximum number of step groups in a given workflow"),
    ]
}
