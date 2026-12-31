// SPDX-License-Identifier: CC0-1.0

//! Amazon Neptune Analytics' published default-quota catalog.

use super::*;

/// One per-API REQUEST-RATE quota of Amazon Neptune Analytics: the requests of ONE operation
/// the service serves per second.
///
/// Every member of such a row but the operation it throttles and the per-second allowance is
/// the same across the class — published as NOT adjustable, counted with the `None` unit over
/// the one-second window, metered by that API's own `AWS/Usage` `CallCount` series under this
/// service's usage display name, and described by the sentence published for a quota named
/// `Rate of <Api> API requests` ([`current_region_rate_description`]) — so one constructor
/// fills them and two rows of the class cannot drift apart.
fn neptune_graph_api_rate_at(code: &str, api_name: &str, rate: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} API requests"), rate)
        .code(code)
        .fixed()
        .period(1, "SECOND")
        .metric(call_count_metric(NEPTUNE_GRAPH_USAGE_SERVICE, api_name))
        .describe(&current_region_rate_description(api_name))
}

/// One per-API request-rate quota published at the per-second allowance this service
/// publishes the class at ([`API_RATE`]).
fn neptune_graph_api_rate(code: &str, api_name: &str) -> QuotaRow {
    neptune_graph_api_rate_at(code, api_name, API_RATE)
}

/// Amazon Neptune Analytics' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `neptune-graph` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code neptune-graph`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, the sentence it is described by,
/// that the class is published as not adjustable over a one-second window, the per-second
/// allowance each row is published at, and the `AWS/Usage` display name and dimensions each
/// row's usage is metered by.
///
/// The whole of this catalog but the provisioned-memory plane is the per-API request-rate
/// class, one row per operation the service throttles. Every row is published under the `L-`
/// code AWS mints for it, in the
/// order the recorded listing publishes them; the operations whose code no source available
/// here states are left to the default-quota-set gap, because the code is the only thing that
/// says which operation a row throttles and a code minted here would resolve a quota AWS never
/// published.
pub(in crate::state) fn neptune_graph_quotas() -> Vec<QuotaRow> {
    vec![
        neptune_graph_api_rate("L-BAD55E25", "TagResource"),
        neptune_graph_api_rate("L-F4990E36", "ListGraphSnapshots"),
        // The snapshot-creation rate, which this service publishes BELOW the allowance the
        // rest of the class carries.
        neptune_graph_api_rate_at("L-ACC6671C", "CreateGraphSnapshot", 10.0),
        neptune_graph_api_rate("L-145FBBEC", "DeletePrivateGraphEndpoint"),
        // The graph-creation rate, which the recorded listing publishes at the same lower
        // allowance as the snapshot creation, and the import-task cancel, whose own allowance is
        // not among the data available here and which therefore carries the one this service
        // publishes the class at ([`API_RATE`]) rather than a figure chosen here, replaced the
        // moment its own can be sourced (see the module header of [`super`]).
        neptune_graph_api_rate_at("L-1A4D313F", "CreateGraph", 10.0),
        neptune_graph_api_rate("L-CCA6A9D0", "CancelImportTask"),
        // The PROVISIONED MEMORY one graph may be given: the one plane of this catalog that is
        // not a request rate, so it publishes no window at all, and AWS meters it with the
        // RESOURCE count of the graph's provisioned memory rather than with a call count. Its
        // own sentence is not among the data available here, and this catalog's rate wording
        // states a per-second allowance this plane has none of, so the row carries the plane its
        // own name states in the catalog-wide MAXIMUM form and is replaced the moment its own
        // sentence can be sourced (see the module header of [`super`]).
        quota("Maximum provisioned memory for each graph", 1024.0)
            .code("L-145975CA")
            .describe("The maximum provisioned memory for each graph.")
            .metric_without_period(usage_metric(
                NEPTUNE_GRAPH_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "MaxProvisionedMemory"),
                    ("Type", "Resource"),
                ],
            )),
    ]
}

/// The requests of one operation this service serves per second.
///
/// SOURCE: the recorded default-quota listing of `neptune-graph`, which publishes this
/// per-second allowance on every rate row it states but the snapshot-creation one, so it is
/// the figure the CLASS is published at rather than one row's own limit.
const API_RATE: f64 = 25.0;

/// The name `AWS/Usage` publishes Amazon Neptune Analytics' API call counts under.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metrics the recorded
/// default-quota listing of `neptune-graph` carries. It is the value a `GetMetricData` query
/// has to name, so it is held once here rather than spelled at each row.
const NEPTUNE_GRAPH_USAGE_SERVICE: &str = "NeptuneGraph";
