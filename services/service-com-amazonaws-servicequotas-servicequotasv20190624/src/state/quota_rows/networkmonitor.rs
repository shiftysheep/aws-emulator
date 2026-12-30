// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Network Monitor's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's resource counts under, which is the `Service`
/// dimension of every metered row below.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `ResourceCount` metric the recorded
/// default-quota listing of `networkmonitor` carries on its probe planes. It is NOT the display
/// name the integrated-service inventory registers the code under (see [`aws_usage_metric`]):
/// the dimension is the key a client puts in a `GetMetricData` query, so it is held once here
/// rather than derived from the `ServiceName`.
const NETWORK_MONITOR_USAGE_SERVICE: &str = "NetworkMonitor";

/// One PROBE plane of this service: the probes a monitor may have on one of its planes,
/// metered by that plane's `AWS/Usage` resource count.
///
/// Every member of such a row but the plane's own name, the series its count is published
/// under and the limit is the same across the class — counted with the `None` unit, published
/// as adjustable, metered over the window the `AWS/Usage` resource counts are published on
/// ([`QuotaRow::metric`]) and described by the sentence this service words the class with,
/// which names what the plane counts and the monitor it is counted on — so one constructor
/// fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `networkmonitor`, which states that sentence
/// for the per-subnet probe plane with the subnet in it; the class is the same sentence with
/// the plane the probes are counted on swapped.
fn probe_plane(
    code: &str,
    quota_name: &str,
    counted_on: &str,
    resource: &str,
    limit: f64,
) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .metric(usage_metric(
            NETWORK_MONITOR_USAGE_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", resource),
                ("Type", "Resource"),
            ],
        ))
        .describe(&format!(
            "The maximum number of probes that {counted_on} can have."
        ))
}

/// Amazon CloudWatch Network Monitor's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `networkmonitor` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code networkmonitor` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit, its `None` unit, that the planes are
/// adjustable, the `AWS/Usage` series each plane is metered by and the sentences published under
/// the per-subnet probe code and the monitor code.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them.
pub(in crate::state) fn networkmonitor_quotas() -> Vec<QuotaRow> {
    vec![
        // The probe plane of ONE SUBNET of a monitor: the tightest of this service's planes,
        // metered by the count of the probes active on a subnet.
        probe_plane(
            "L-A8FA6DFE",
            "Number of probes per subnet for each monitor",
            "a subnet in a monitor",
            "ActiveNetworkMonitorProbesPerSubnet",
            4.0,
        ),
        // The probe plane of ONE MONITOR, the same class counted across the monitor's subnets
        // rather than on one of them.
        probe_plane(
            "L-F192A8D6",
            "Number of probes per monitor",
            "a monitor",
            "ActiveNetworkMonitorProbes",
            24.0,
        ),
        // The MONITOR plane of the account in one Region, published at the limit, over the
        // window, with the series and with the sentence the recorded listing states for its own
        // code. Its sentence words the account and the Region the monitors are counted in
        // rather than the probes a plane holds, which is how it differs from the probe class
        // above, so this row publishes its own.
        quota("Number of monitors per account per AWS region", 100.0)
            .code("L-A4298AB9")
            .metric(usage_metric(
                NETWORK_MONITOR_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "ActiveNetworkMonitors"),
                    ("Type", "Resource"),
                ],
            ))
            .describe("The maximum number of monitors in an account in one AWS Region."),
    ]
}
