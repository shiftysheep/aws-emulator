// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Observability Admin's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this plane's API call counts under, which is the `Service`
/// dimension of every metered row below.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metric the recorded
/// default-quota listing of `observabilityadmin` carries on its metered rate row. The telemetry
/// plane is listed under a `ServiceCode` of its own while the series its rates are measured on
/// are CloudWatch's, so the dimension is CloudWatch's display name rather than this plane's
/// code or the name the inventory registers it under (see [`aws_usage_metric`]).
const OBSERVABILITY_ADMIN_USAGE_SERVICE: &str = "CloudWatch";

/// One per-API THROTTLE quota of this service: the transactions per second it serves calls of
/// one operation at, metered by that operation's `AWS/Usage` call count.
///
/// Every member of such a row but the operation's own name and the rate is the same across the
/// class — the name is `<Api> throttle limit in transactions per second`, the window is one
/// second and this service publishes the class as NOT adjustable — so one constructor fills
/// them and two rows of the class cannot drift apart, the way [`super::events_request_rate`]
/// does for the service whose rate rows carry the same name form.
///
/// The row's `Description` is the sentence this service publishes for the whole class: the
/// operation the throttle limits and the per-second plane its calls are counted on, worded per
/// account and per region.
///
/// SOURCE: the recorded default-quota listing of `observabilityadmin`, which states that
/// sentence for its throttle rows with that row's own operation in it, beside the name form, the
/// window and the adjustability of the class.
fn throttle_limit(code: &str, api_name: &str, transactions_per_second: f64) -> QuotaRow {
    throttle_limit_without_metric(code, api_name, transactions_per_second).metric(
        call_count_metric(OBSERVABILITY_ADMIN_USAGE_SERVICE, api_name),
    )
}

/// One per-API THROTTLE quota this service publishes NO usage series for: the class above
/// without its measurement block, so the row still carries the name, the window, the
/// adjustability and the sentence of the class.
fn throttle_limit_without_metric(
    code: &str,
    api_name: &str,
    transactions_per_second: f64,
) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second"),
        transactions_per_second,
    )
    .code(code)
    .period(1, "SECOND")
    .fixed()
    .describe(&format!(
        "The maximum number of {api_name} calls per second per account and per region"
    ))
}

/// The transactions per second this service publishes its per-API throttles at.
///
/// SOURCE: the recorded default-quota listing of `observabilityadmin`, whose stated rate rows are
/// published at this figure but for the enrichment STOP, which carries a figure of its own. It is
/// held once here so a row of the class whose own figure is not stated carries the class's rate
/// rather than a number chosen per row.
const OBSERVABILITY_ADMIN_THROTTLE: f64 = 5.0;

/// Amazon CloudWatch Observability Admin's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `observabilityadmin` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code observabilityadmin`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` throttles
/// which operation, the transactions per second published under it, its one-second window, its
/// `None` unit, that the class is published as not adjustable, which of the rows is metered
/// by an `AWS/Usage` call count and which publishes no usage series at all, and the sentence the
/// class is published with.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs past these rows, and the rest of it names
/// no code this catalog can cite for the operation it throttles — the throttled operation is what
/// every member of a row of this class is built from — so those rows are left to the
/// default-quota-set gap rather than published under a guessed operation.
pub(in crate::state) fn observabilityadmin_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONNECTOR listing, which the recorded listing publishes with NO usage series:
        // the row names the rate and the window it is served over and no metric at all.
        throttle_limit_without_metric("L-4E76C898", "ListConnectors", OBSERVABILITY_ADMIN_THROTTLE),
        // The PIPELINE plane of the account: the pipelines that may read from a CloudWatch Logs
        // source. It is a counted plane rather than a throttle rate, so it carries neither the
        // class's one-second window nor its per-call sentence — the sentence published under its
        // own code is not among the data available here and no sourced row of its shape states a
        // wording for it — and the row is replaced the moment that sentence can be sourced.
        quota("Pipelines with a CloudWatch Logs source", 300.0).code("L-928E7B34"),
        // The STOP of the third-party telemetry enrichment, published at the rate, over the
        // window and with the sentence the recorded listing states for its own code — the one
        // row of this class it states a rate of its own for, below the figure the rest of the
        // class is published at.
        throttle_limit("L-A819B6E7", "StopThirdPartyTelemetryEnrichment", 1.0),
        // The READ of the third-party telemetry enrichment of an account, and the LISTING of
        // the enrichments it holds, both published at the rate this service's throttle class
        // carries.
        throttle_limit(
            "L-EAAAE20E",
            "GetThirdPartyTelemetryEnrichment",
            OBSERVABILITY_ADMIN_THROTTLE,
        ),
        throttle_limit(
            "L-FF88077F",
            "ListThirdPartyTelemetryEnrichments",
            OBSERVABILITY_ADMIN_THROTTLE,
        ),
    ]
}
