// SPDX-License-Identifier: CC0-1.0

//! Amazon Simple Email Service's published default-quota catalog.

use super::*;

/// Amazon SES's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `ses` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code ses` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` publishes which quota,
/// the name AWS words it with, its limit, the window it is published over and the `AWS/Usage`
/// series its usage is read from.
///
/// Both SENDING quotas are published over a window rather than as a count; the COUNT planes
/// are metered by this service's `AWS/Usage` resource count over the five-minute window those
/// counts are published on. The rest of this service's published catalog names no code this
/// catalog can cite for the quota it publishes, so it is left to the default-quota-set gap
/// rather than published under a code this catalog would be guessing at.
pub(in crate::state) fn ses_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Sending rate", 1.0)
            .code("L-CDEF9B6B")
            .period(1, "SECOND")
            .metric(ses_send_metric())
            .describe(
                "The maximum number of emails that Amazon SES can accept each second \
                 for this account in the current Region.",
            ),
        // The daily quota is measured over a 24-HOUR window, and against the account's send
        // usage rather than the per-second rate's own metric: SES publishes that usage in
        // `AWS/Usage` as a call count whose LARGEST value in the window is the one that
        // matters. The `Resource` dimension is the SERIES NAME SES publishes that usage
        // under, as the recorded listing of this code carries it — the value a client puts in
        // the `GetMetricData` query it builds from `UsageMetric`, so a dimension named after
        // the quota instead selects no data at all.
        quota("Sending quota", 200.0)
            .code("L-804C8AE8")
            .period(24, "HOUR")
            .metric(aws_usage_metric(
                "CallCount",
                "Maximum",
                SES_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "SendLast24Hours"),
                    ("Type", "API"),
                ],
            ))
            .describe(
                "The maximum number of emails that you can send in a 24-hour \
                 period for this account in the current Region.",
            ),
        // The COUNT planes of the Region, each metered by the service's `AWS/Usage` resource
        // count over the five-minute window those counts are published on. Their `Resource`
        // dimension is the RESOURCE TYPE the count is of, in the singular — the series name
        // SES publishes the count under, as the recorded listing of these codes carries it —
        // and not the quota's own name, which selects no data.
        ses_counted_plane("L-E7F21B4C", "Tenant count", "Tenant", "tenants", 10_000.0),
        ses_counted_plane(
            "L-10E24536",
            "Configuration set count",
            "ConfigurationSet",
            "configuration sets",
            10_000.0,
        ),
        // The EMAIL IDENTITY plane of the Region, under the code the recorded listing binds
        // that plane to, at the limit and under the whole `AWS/Usage` resource count it
        // states for it — a row of the same counted class as the two above, so it carries
        // that class's five-minute window. Its SENTENCE is the one that listing states under
        // this code, which scopes the plane to THIS ACCOUNT in the current Region rather than
        // to the Region alone, so it is cited here rather than taken from the class.
        ses_counted_plane(
            "L-5C01A92C",
            "Email identity count",
            "EmailIdentity",
            "email identities",
            10_000.0,
        )
        .describe(
            "The maximum number of email identities that can exist for this account in the \
             current Region.",
        ),
    ]
}

/// One COUNTED plane of Amazon SES: the resources of one plane that may exist in a Region.
///
/// Every member of such a row but the plane's own name, series, limit and sentence is the
/// shared metered-count class ([`resource_count_plane`] builds it): counted, published as
/// adjustable, metered by the plane's `AWS/Usage` `ResourceCount` series under this service's
/// display name over the window those counts are published on. What this service words its own
/// way is the SENTENCE — the resources that may EXIST WITHIN the current Region rather than the
/// shared class's "in this account in the current Region" — so this constructor is that class
/// with this service's sentence over it, and two rows of it cannot drift apart.
///
/// `resource` is the dimension VALUE CloudWatch publishes the count under (the series name in
/// the singular) and `counted` is the plane as its own sentence words it.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// tenant plane under exactly that name, series and sentence.
fn ses_counted_plane(
    code: &str,
    quota_name: &str,
    resource: &str,
    counted: &str,
    resources: f64,
) -> QuotaRow {
    resource_count_plane(
        code,
        quota_name,
        resources,
        SES_USAGE_SERVICE,
        resource,
        counted,
    )
    .describe(&format!(
        "{} that can exist within the current Region.",
        maximum_number_phrase(counted)
    ))
}
