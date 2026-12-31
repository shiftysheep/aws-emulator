// SPDX-License-Identifier: CC0-1.0

//! Amazon EMR on EKS's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon EMR on EKS publishes its call counts under, which is
/// the `Service` dimension of every metered quota of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its throttle rows, which name the service as its two words
/// without the `Amazon` prefix. It is the dimension VALUE a client puts in the
/// `GetMetricData` query that reads the usage, so it is this string rather than the display
/// name the integrated-service inventory reports for the code.
const EMR_CONTAINERS_USAGE_SERVICE: &str = "EMR Containers";

/// The SUSTAINED plane of an API throttle: the calls of one operation this service processes
/// per second.
const RATE_PLANE: &str = "rate";

/// The BURST plane of an API throttle: the calls of one operation it processes at once.
const BURST_PLANE: &str = "burst";

/// The sentence this service publishes for one plane of an API throttle, with the operation
/// it throttles named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the burst
/// plane of its job-submission operation as exactly this sentence and the sustained plane of
/// its operations as the per-second form of it — a form this service words WITHOUT a relative
/// pronoun before the verb, which is how its own rate rows are published. The two sentences
/// differ only in the plane they name, so one constructor fills both and two rows of a plane
/// cannot drift apart.
fn api_throttle_description(api_name: &str, plane: &str) -> String {
    let bound = if plane == BURST_PLANE {
        "allowed to be processed in one burst"
    } else {
        "can be processed per second"
    };
    format!(
        "The maximum number of {api_name} API requests {bound} in this account in the current \
         Region."
    )
}

/// One API-THROTTLE plane of this service: how many calls of ONE operation it serves —
/// the rate a caller may keep up (`API throttle rate quota`), or the calls that may arrive
/// at once beside it (`API throttle burst quota`).
///
/// Every member of such a row but the operation's own name, the limit and which of the two
/// planes it is, is the same across the class — counted, published as adjustable, described
/// by the sentence that plane is published with and metered by that operation's `AWS/Usage`
/// `CallCount` under this service's display name, with no window of its own — so one
/// constructor fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// burst plane of its job-run and security-configuration operations with exactly that
/// metric, those names and that sentence.
fn api_throttle(code: &str, api_name: &str, plane: &str, calls: f64) -> QuotaRow {
    quota(format!("{api_name} API throttle {plane} quota"), calls)
        .code(code)
        .metric_without_period(call_count_metric(EMR_CONTAINERS_USAGE_SERVICE, api_name))
        .describe(&api_throttle_description(api_name, plane))
}

/// Amazon EMR on EKS's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `emr-containers` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, the sentence it is published with and the `AWS/Usage` series its usage is read
/// from, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all. That is also why the SUSTAINED plane of the
/// job submission is published under no row: the listing binds `L-7A243F80` to that
/// operation's BURST plane, and the code its sustained rate is published under is not among
/// the data available here.
///
/// That listing also binds `L-153AD8B0` to the BURST plane of the VIRTUAL CLUSTER creation,
/// at this service's burst figure, so that row is published below under its own code. It
/// binds four more: the SUSTAINED rate of the job-run read (`L-C321754F`, at the rate it
/// states for that code) and of the job-template creation (`L-DB01B55A`, likewise), and the
/// BURST allowance of the managed-endpoint creation (`L-7AA0FF83`) and of the virtual-cluster
/// read (`L-E68AE712`), each at the figure the burst class carries.
pub(in crate::state) fn emr_containers_quotas() -> Vec<QuotaRow> {
    vec![
        // The SUSTAINED rate of one control-plane operation, and the BURST allowance of
        // two others: this service publishes both planes of every operation it throttles,
        // each metered by that operation's own call count.
        api_throttle("L-A95AA2BC", "DeleteVirtualCluster", RATE_PLANE, 1.0),
        api_throttle("L-752AC3ED", "CancelJobRun", BURST_PLANE, BURST_CALLS),
        api_throttle(
            "L-6DDC2BC3",
            "DescribeSecurityConfiguration",
            BURST_PLANE,
            BURST_CALLS,
        ),
        // Three more SUSTAINED rates of the same class, each published under the code that
        // listing states its operation and its rate for: the managed-endpoint read and
        // creation, and the job-run cancellation. The sentence published under the
        // managed-endpoint CREATION's code is not among the data available here, so that row
        // carries the class's own per-second form and is replaced the moment its sentence can
        // be sourced (see the module header).
        api_throttle("L-BA261527", "DescribeManagedEndpoint", RATE_PLANE, 5.0),
        api_throttle("L-0E144DD3", "CreateManagedEndpoint", RATE_PLANE, 1.0),
        api_throttle("L-64915D20", "CancelJobRun", RATE_PLANE, 1.0),
        // The BURST allowance of the job SUBMISSION and of the VIRTUAL CLUSTER creation,
        // which the recorded listing publishes under these codes at the figure the burst
        // class carries.
        api_throttle("L-7A243F80", "StartJobRun", BURST_PLANE, BURST_CALLS),
        api_throttle(
            "L-153AD8B0",
            "CreateVirtualCluster",
            BURST_PLANE,
            BURST_CALLS,
        ),
        // Four more planes of the same class, each published under the code that listing
        // states its operation, its plane and its limit for: the SUSTAINED rate of the job-run
        // read (the one row of this catalog published above the class's per-second figures)
        // and of the job-template creation, beside the BURST allowance of the
        // managed-endpoint creation and of the virtual-cluster read, both at the figure the
        // burst class carries.
        api_throttle("L-C321754F", "DescribeJobRun", RATE_PLANE, 20.0),
        api_throttle("L-DB01B55A", "CreateJobTemplate", RATE_PLANE, 1.0),
        api_throttle(
            "L-7AA0FF83",
            "CreateManagedEndpoint",
            BURST_PLANE,
            BURST_CALLS,
        ),
        api_throttle(
            "L-E68AE712",
            "DescribeVirtualCluster",
            BURST_PLANE,
            BURST_CALLS,
        ),
    ]
}

/// The calls of one operation this service processes in a burst.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this same
/// figure for the burst plane of the job-run cancellation, of the security-configuration
/// read and of the job submission — so it is the figure the burst class is published at.
const BURST_CALLS: f64 = 25.0;
