// SPDX-License-Identifier: CC0-1.0

//! Amazon MQ's published default-quota catalog.

use super::*;

/// Amazon MQ's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `mq` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code mq` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, the unit it is measured in and, where the
/// listing states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs far past these rows, and the rest of
/// it names no code this catalog can cite for the quota it names, so those rows are left to
/// the default-quota-set gap rather than published under a code guessed at here. The sentence
/// AWS publishes under each of the codes below is not among the data available here, and this
/// service has no sourced row whose class could word one, so these rows publish none rather
/// than a sentence worded in this file.
pub(in crate::state) fn mq_quotas() -> Vec<QuotaRow> {
    vec![
        // The revision plane of ONE configuration, which this service publishes as NOT
        // adjustable: a configuration's revision history is fixed.
        quota("Revisions per configuration", 300.0).code("L-5EF2BBC7").fixed(),
        // The BURST allowance of the control plane: how many API requests may arrive at
        // once rather than the steady rate they may keep up, so it is a count with no
        // window of its own.
        quota("API burst limit", 100.0).code("L-5775772E"),
        // The storage plane of one LARGER broker instance type, which this service
        // publishes measured in gigabytes rather than counted.
        quota("Storage capacity per larger broker", 200.0)
            .code("L-B0F7ED94")
            .unit("Gigabytes"),
        // The security-group plane of ONE broker.
        quota("Security groups per broker", 5.0).code("L-8113B3FA"),
    ]
}
