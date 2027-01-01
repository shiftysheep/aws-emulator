// SPDX-License-Identifier: CC0-1.0

//! Amazon MQ's published default-quota catalog.

use super::*;

/// The sentence Amazon MQ publishes for a plane it measures as the STORAGE CAPACITY of one
/// broker: the gigabytes that broker may take, with the storage plane and the broker size the
/// row counts on named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the storage
/// capacity of a larger broker in exactly this form. `bounded` is the storage plane as that
/// sentence names it and `broker` the broker size the row is counted on, so the two rows whose
/// own sentence is not among the data available here carry this one class wording rather than a
/// spelling of their own (see the module header of [`super`]).
fn storage_capacity_description(bounded: &str, broker: &str) -> String {
    format!("The maximum {bounded} (in GB) per {broker}.")
}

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
        // publishes measured in gigabytes rather than counted, and as NOT adjustable. Its
        // sentence is the one the recorded listing states under its code, and the form this
        // service's storage class is published in ([`storage_capacity_description`]).
        quota("Storage capacity per larger broker", 200.0)
            .code("L-B0F7ED94")
            .unit("Gigabytes")
            .fixed()
            .describe(&storage_capacity_description(
                "storage capacity",
                "mq.m5.* instance type broker",
            )),
        // The security-group plane of ONE broker, published as NOT adjustable.
        quota("Security groups per broker", 5.0)
            .code("L-8113B3FA")
            .fixed()
            .describe("The maximum number of security groups per broker."),
        // The steady RATE of the control plane, the sibling of the burst allowance above and
        // likewise published as NOT adjustable, with the sentence the recorded listing states
        // under its code: the same aggregate-API wording as the burst, which calls out that the
        // limit does not apply to broker messaging APIs.
        quota("API rate limit", 15.0)
            .code("L-D9C3728B")
            .fixed()
            .describe(
                "The API rate limit, aggregated per AWS account, across all Amazon MQ APIs to \
                 maintain service bandwidth. This doesn't apply to ActiveMQ or RabbitMQ broker \
                 messaging APIs. For example, Amazon MQ doesn't throttle the sending or \
                 receiving of messages.",
            ),
        // The WIRE-LEVEL CONNECTIONS of one larger broker instance type, which this service
        // publishes as adjustable, and the TAGS of one broker, published as a hard limit. Each
        // row's name, limit and adjustability are the ones the recorded listing states for its
        // code. The connection plane's own sentence is the one that listing states under its
        // code: it names the broker instance types by their SIZE CLASS rather than by one
        // family, and calls out the engine the limit does not apply to, as this service's
        // sentences do. The per-broker tag count's sentence is not among the data available
        // here, so it takes the form of the security-group plane above (see the module header).
        quota("Wire-level connections per larger broker", 2000.0)
            .code("L-42B434B7")
            .describe(
                "The maximum number of wire-level connections per larger broker (mq.*.*large \
                 instance type brokers). This does not apply to RabbitMQ brokers.",
            ),
        quota("Tags per broker", 50.0)
            .code("L-014B4583")
            .fixed()
            .describe("The maximum number of tags per broker."),
        // The destinations one RabbitMQ broker's metrics are published for, which this service
        // publishes as a hard limit, at the name, limit and sentence the recorded listing
        // states for its code: that sentence names what a destination IS on the engine the
        // plane belongs to, which is the qualifier the row's own name parenthesises.
        quota("Destinations monitored in CloudWatch (RabbitMQ)", 500.0)
            .code("L-2945EBE1")
            .fixed()
            .describe(
                "The maximum number of destinations (RabbitMQ queues) monitored in CloudWatch.",
            ),
        // The storage planes of a SMALLER broker instance type and the TEMPORARY storage of a
        // larger one, each measured in gigabytes like the larger broker's storage above and
        // published as NOT adjustable like it, at the names and limits the recorded listing
        // states for their codes. Neither sentence is among the data available here, so each
        // carries the wording of that sourced sibling — this service's measured storage form —
        // around the plane its own name states (see the module header).
        quota("Storage capacity per smaller broker", 20.0)
            .code("L-2757006A")
            .unit("Gigabytes")
            .fixed()
            .describe(&storage_capacity_description(
                "storage capacity",
                "smaller broker",
            )),
        quota("Temporary storage capacity per larger broker", 50.0)
            .code("L-9A922C52")
            .unit("Gigabytes")
            .fixed()
            .describe(&storage_capacity_description(
                "temporary storage capacity",
                "larger broker",
            )),
        // The WIRE-LEVEL CONNECTIONS of a smaller broker instance type, the sibling of the
        // larger broker's connection plane above, at the name and limit the recorded listing
        // states for its code and published as NOT adjustable — unlike that larger sibling, so
        // the flag is this row's own rather than the class's. Its own sentence is not among the
        // data available here, so it carries the wording of that sourced sibling — the engine
        // qualifier included — around the broker size its own name states.
        quota("Wire-level connections per smaller broker", 300.0)
            .code("L-A5C214C9")
            .fixed()
            .describe(
                "The maximum number of wire-level connections per smaller broker. This does not \
                 apply to RabbitMQ brokers.",
            ),
    ]
}
