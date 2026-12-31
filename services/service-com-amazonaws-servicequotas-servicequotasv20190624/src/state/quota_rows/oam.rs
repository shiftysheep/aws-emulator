// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Observability Access Manager's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's API call counts under, which is the `Service`
/// dimension of every metered row below.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metrics the recorded
/// default-quota listing of `oam` carries on its rate rows. It is NOT the display name the
/// integrated-service inventory registers the code under (see [`aws_usage_metric`]): the
/// dimension is the key a client puts in a `GetMetricData` query, so it is held once here
/// rather than derived from the `ServiceName`.
const OAM_USAGE_SERVICE: &str = "Observability Access Manager";

/// One per-API REQUEST-RATE quota of this service: the requests per second it serves calls of
/// one operation at.
///
/// Every member of such a row but the operation's own name and the rate is the same across the
/// class — the name is `Rate of <Api> requests`, the window is one second, the metric is that
/// operation's `AWS/Usage` `CallCount` ([`call_count_metric`]) and this service publishes the
/// class as NOT adjustable — so one constructor fills them and two rows of the class cannot
/// drift apart, the way [`super::request_rate`] does for the services whose rate rows word the
/// same fact their own way.
///
/// The row's `Description` is the sentence this service publishes for the whole class: the
/// operation the rate throttles and the per-second, per-account plane its requests are counted
/// on, with the Region worded in lower case after a comma.
///
/// SOURCE: the recorded default-quota listing of `oam`, which states that sentence for its rate
/// rows with that row's own operation in it, beside the name form, the window, the call count
/// and the adjustability of the class.
fn oam_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .code(code)
        .period(1, "SECOND")
        .metric(call_count_metric(OAM_USAGE_SERVICE, api_name))
        .fixed()
        .describe(&format!(
            "Maximum number of {api_name} requests you can make per second, in this account in \
             the current region"
        ))
}

/// The requests per second this service publishes its per-API rates at.
///
/// SOURCE: the recorded default-quota listing of `oam`, which publishes every rate row it
/// states a figure for at this rate. It is held once here so a row of the class whose own figure
/// that evidence does not state carries the class's rate rather than a number chosen per row,
/// and such a row is replaced the moment its own figure can be sourced.
const OAM_REQUEST_RATE: f64 = 10.0;

/// Amazon CloudWatch Observability Access Manager's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `oam` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code oam` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` throttles which operation,
/// the rate published under it, its one-second window, its `None` unit, that the class is
/// published as not adjustable, the `AWS/Usage` call count each row is metered by and the
/// sentence the class is published with.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs past these rows, and the rest of it
/// names no code this catalog can cite for the operation it throttles — the throttled operation
/// is what every member of a row of this class is built from — so those rows are left to the
/// default-quota-set gap rather than published under a guessed operation, the way
/// [`super::application_signals_quotas`] leaves the rest of that service's catalog.
pub(in crate::state) fn oam_quotas() -> Vec<QuotaRow> {
    vec![
        // The LINK plane's delete and read rates, and the two SINK-plane rates: the sinks a
        // monitoring account may list and the delete of one sink. Every one of them, and the
        // TAG removal beside them, is published at the same ten requests a second.
        oam_request_rate("L-022081A8", "ListSinks", OAM_REQUEST_RATE),
        oam_request_rate("L-0C9B84F1", "GetLink", OAM_REQUEST_RATE),
        oam_request_rate("L-143B6A4E", "DeleteSink", OAM_REQUEST_RATE),
        oam_request_rate("L-1DA9A53C", "DeleteLink", OAM_REQUEST_RATE),
        // The LISTING of the links attached to one sink, published under the code the evidence
        // behind this catalog states the operation of. Its own figure that evidence does not
        // state, so the row carries the rate this service publishes the class at
        // ([`OAM_REQUEST_RATE`]) rather than a number chosen here.
        oam_request_rate("L-7EEA7BFD", "ListAttachedLinks", OAM_REQUEST_RATE),
        oam_request_rate("L-AB9CB007", "UntagResource", OAM_REQUEST_RATE),
    ]
}
