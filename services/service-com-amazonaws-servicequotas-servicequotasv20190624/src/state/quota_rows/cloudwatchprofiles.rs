// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Profiles' published default-quota catalog.

use super::*;

/// The `AWS/Usage` DISPLAY name this service's call counts are published under, which is the
/// `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the recorded default-quota listing of `cloudwatchprofiles`, whose metered rows
/// carry this dimension value — the CloudWatch family's own usage display name rather than
/// this plane's `ServiceCode`, so a client's `GetMetricData` query built from a row selects
/// the series the row is measured on (see [`super::aws_usage_metric`]).
const CLOUDWATCH_USAGE_SERVICE: &str = "CloudWatch";

/// The per-API request rate this service's recorded rows publish, which is the figure of the
/// CLASS: the rate its `SelectProfileSeries`, `GetProfileLabelValues` and
/// `SelectProfileMergeStacktraces` rows are all published at.
///
/// A row carrying it for an operation whose own limit no source available here states is
/// marked where it is built, and replaced the moment its own figure can be sourced.
const PROFILES_CLASS_RATE: f64 = 5.0;

/// One per-API REQUEST-RATE quota of this service: how many calls of ONE operation a caller
/// may make per second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — named `Rate of <Api> requests`, published over the one-second window the rate
/// is measured on, metered by that operation's own `AWS/Usage` call count
/// ([`super::call_count_metric`]), as an adjustable quota, and with the sentence this service
/// publishes a request rate in ([`super::capitalised_region_commas_request_rate_description`])
/// around the operation's own name — so one constructor fills it and two rows of the class
/// cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `cloudwatchprofiles` for the name, window,
/// usage series, adjustability, limit and sentence of the class. That listing spells the word
/// for the region CAPITALISED, which is why these rows carry the capitalised form of the
/// wording rather than the lower-case one `monitoring`'s own recorded rate rows carry
/// ([`super::commas_request_rate_description`]).
fn profiles_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .code(code)
        .period(1, "SECOND")
        .metric(call_count_metric(CLOUDWATCH_USAGE_SERVICE, api_name))
        .describe(&capitalised_region_commas_request_rate_description(api_name))
}

/// Amazon CloudWatch Profiles' published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `cloudwatchprofiles` service code, which
/// states the `QuotaCode` each of these rates is published under, the operation it throttles,
/// the name AWS words it with, its limit, its window, its usage series and its adjustability,
/// in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it; the further rates that
/// listing carries, whose throttled operation no source available here names, are left to the
/// default-quota-set gap rather than published under a guessed identity.
pub(in crate::state) fn cloudwatchprofiles_quotas() -> Vec<QuotaRow> {
    vec![
        profiles_request_rate("L-F78D421D", "SelectProfileSeries", PROFILES_CLASS_RATE),
        profiles_request_rate("L-3ABA75C1", "GetProfileLabelValues", PROFILES_CLASS_RATE),
        // The profile-SERIES read: the recorded listing states the code and the operation it
        // throttles, but not the rate published under it, so the row carries the figure of
        // this service's own rate class and is replaced the moment its own figure can be
        // sourced.
        profiles_request_rate("L-A2AE7ACB", "GetProfileSeries", PROFILES_CLASS_RATE),
        profiles_request_rate(
            "L-5D83B497",
            "SelectProfileMergeStacktraces",
            PROFILES_CLASS_RATE,
        ),
        // The profile-LABEL-NAME read: the recorded listing states the code and the operation
        // it throttles, but not the rate published under it, so this row too carries the
        // figure of this service's own rate class and is replaced the moment its own figure
        // can be sourced.
        profiles_request_rate("L-3E650043", "GetProfileLabelNames", PROFILES_CLASS_RATE),
    ]
}
