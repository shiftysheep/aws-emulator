// SPDX-License-Identifier: CC0-1.0

//! The OpenSearch MEMORY plane's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this plane's API call counts under, which is the `Service`
/// dimension of every metered row below.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metrics the recorded
/// default-quota listing of `osm` carries on its rate rows. It is NOT the display name the
/// integrated-service inventory registers the code under (see [`aws_usage_metric`]): the
/// dimension is the key a client puts in a `GetMetricData` query, so it is held once here rather
/// than derived from the `ServiceName`.
const OSM_USAGE_SERVICE: &str = "OpenSearch Memory";

/// One per-API REQUEST-RATE quota of this plane: the requests per second it serves calls of one
/// operation at.
///
/// Every member of such a row but the operation's own name and the rate is the same across the
/// class — the name is `Rate of <Api> requests`, the window is one second, the metric is that
/// operation's `AWS/Usage` `CallCount` ([`call_count_metric`]) and this plane publishes the
/// class as adjustable — so one constructor fills them and two rows of the class cannot drift
/// apart, the way [`super::request_rate`] does for the services whose rate rows word the same
/// fact their own way.
///
/// The row publishes NO sentence: the text AWS publishes under these codes is not among the data
/// available here and this plane states none of its own, so a row of the class carries the
/// members that are sourced rather than a sentence another service's class is worded with, and
/// each is replaced the moment its own sentence can be sourced.
fn osm_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .code(code)
        .period(1, "SECOND")
        .metric(call_count_metric(OSM_USAGE_SERVICE, api_name))
}

/// The requests per second this plane publishes for the LISTING of a plane, which is the figure
/// its stated listing rows carry.
///
/// SOURCE: the recorded default-quota listing of `osm`, which publishes the `ListEvents` and
/// `BatchGetEvents` rates at this figure. It is held once here so a row whose own figure is not
/// stated carries the rate this plane publishes for a sibling of its class rather than a number
/// chosen per row.
const OSM_LIST_REQUEST_RATE: f64 = 50.0;

/// The OpenSearch memory plane's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `osm` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code osm` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` throttles which operation,
/// the rate published under it, its one-second window, its `None` unit, that the class is
/// published as adjustable and the `AWS/Usage` call count each row is metered by.
///
/// The code is the MEMORY plane of OpenSearch, not Amazon OpenSearch Service itself: that
/// service's own quotas are published under the `es` code ([`super::es_quotas`]).
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This plane's catalog runs past these rows, and the rest of it names
/// no code this catalog can cite for the operation it throttles — the throttled operation is
/// what every member of a row of this class is built from — so those rows are left to the
/// default-quota-set gap rather than published under a guessed operation.
pub(in crate::state) fn osm_quotas() -> Vec<QuotaRow> {
    vec![
        // The EVENT plane's listing and single read: the read is served at twice the rate of
        // the listing, which is the pair of figures this plane states.
        osm_request_rate("L-5D738FD4", "ListEvents", OSM_LIST_REQUEST_RATE),
        osm_request_rate("L-7DEFFDDB", "GetEvent", 100.0),
        // The SPACE plane's create, published at the figure this plane states for its own code
        // — the tightest rate of this catalog.
        osm_request_rate("L-EED20E3E", "CreateSpace", 5.0),
        // The EVENT plane's BATCH read, published at the rate this plane states for that code.
        osm_request_rate("L-A492174B", "BatchGetEvents", OSM_LIST_REQUEST_RATE),
        // The MEMORY plane's listing. Its own figure is not among the data available here, so
        // it carries the rate this plane publishes for the listing of a plane
        // ([`OSM_LIST_REQUEST_RATE`]) rather than a number chosen here, and the row is replaced
        // the moment its own figure can be sourced.
        osm_request_rate("L-5F3F994F", "ListMemories", OSM_LIST_REQUEST_RATE),
    ]
}
