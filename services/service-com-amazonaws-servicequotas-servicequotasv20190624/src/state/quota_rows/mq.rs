// SPDX-License-Identifier: CC0-1.0

//! Amazon MQ's published default-quota catalog.

use super::*;

/// Amazon MQ's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `mq` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code mq` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, the unit it is measured in, its sentence
/// and, where the listing states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs far past these rows, and the rest of
/// it names no code this catalog can cite for the quota it names — and a code whose published
/// LIMIT no source states, and whose plane no row of this catalog shares a shape with, would
/// have to carry a number chosen here — so those rows are left to the default-quota-set gap
/// rather than published with a member invented for them.
pub(in crate::state) fn mq_quotas() -> Vec<QuotaRow> {
    vec![
        // The revision plane of ONE configuration, which this service publishes as NOT
        // adjustable: a configuration's revision history is fixed. Its sentence calls out
        // the engine the plane does not apply to, as this service's sentences do.
        quota("Revisions per configuration", 300.0)
            .code("L-5EF2BBC7")
            .fixed()
            .describe(
                "The maximum number of revisions per configuration. This does not apply to \
                 RabbitMQ brokers.",
            ),
        // The BURST allowance of the control plane: how many API requests may arrive at
        // once rather than the steady rate they may keep up, so it is a count with no
        // window of its own, and this service publishes it as NOT adjustable.
        quota("API burst limit", 100.0)
            .code("L-5775772E")
            .fixed()
            .describe(
                "The API burst limit, aggregated per AWS account, across all Amazon MQ APIs \
                 to maintain service bandwidth. This doesn't apply to ActiveMQ or RabbitMQ \
                 broker messaging APIs. For example, Amazon MQ doesn't throttle the sending \
                 or receiving of messages.",
            ),
        // The storage plane of one LARGER broker instance type, which this service
        // publishes measured in gigabytes rather than counted, and as NOT adjustable.
        quota("Storage capacity per larger broker", 200.0)
            .code("L-B0F7ED94")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum storage capacity (in GB) per mq.m5.* instance type broker.",
            ),
        // The security-group plane of ONE broker, published as NOT adjustable.
        quota("Security groups per broker", 5.0)
            .code("L-8113B3FA")
            .fixed()
            .describe("The maximum number of security groups per broker."),
        // The steady RATE of the control plane, the sibling of the burst allowance above and
        // likewise published as NOT adjustable.
        quota("API rate limit", 15.0).code("L-D9C3728B").fixed(),
    ]
}
