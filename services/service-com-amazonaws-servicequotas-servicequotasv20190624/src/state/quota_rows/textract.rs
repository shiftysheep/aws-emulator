// SPDX-License-Identifier: CC0-1.0

//! Amazon Textract's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes Amazon Textract's call counts under,
/// which is the `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this dimension
/// value on the rows it states a usage metric for.
const TEXTRACT_USAGE_SERVICE: &str = "Textract";

/// One Amazon Textract API THROTTLE-LIMIT quota: `<api> throttle limit in transactions
/// per second`, the most calls of that one operation the service serves per second.
///
/// Textract publishes a throttle limit for each of its API operations, and every member
/// of such a row but the operation's own name and the limit is the same across the class:
/// the `QuotaName` is the operation's name followed by `throttle limit in transactions
/// per second`, the limit is counted in the countable `None` unit, the window is one
/// second, the usage metric is that operation's `AWS/Usage` `CallCount`
/// ([`call_count_metric`]) under the service's `AWS/Usage` display name, and AWS publishes
/// the row as adjustable. Those are the quota's PUBLISHED members, so one constructor fills
/// them and two rows of the class cannot drift apart.
///
/// The per-second LIMIT is not a fact of the class: it belongs to the one operation the
/// row is published for, so it is passed per row and a row whose own limit no source
/// available here states is left unpublished rather than filled in from a neighbour's. So
/// is the `Description`, which this service words around the plane the transactions are
/// counted on ([`textract_async_api_description`],
/// [`textract_api_description`]).
///
/// SOURCE: the recorded default-quota listing of `textract`, which states this name form,
/// this one-second window, the call count each row is metered by and the limit of each row
/// below.
fn textract_throttle_limit(api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second"),
        transactions_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(TEXTRACT_USAGE_SERVICE, api_name))
}

/// The sentence Amazon Textract publishes for the throttle limit of one of its
/// ASYNCHRONOUS API operations: the transactions per second of that operation, and the
/// account-and-region plane they are counted on.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states exactly this
/// sentence for the asynchronous text-detection start (`L-AE9E2453`, followed by the
/// further sentence that row publishes, see [`TEXTRACT_QUOTA_CALCULATOR_SENTENCE`]) and for
/// the lending-analysis read (`L-78993479`).
fn textract_async_api_description(api_name: &str) -> String {
    format!(
        "The maximum number of transactions per second for the {api_name} asynchronous API \
         that you can perform in this account in the current region."
    )
}

/// The sentence this catalog publishes for the throttle limit of a Textract operation that
/// is NOT one of its asynchronous APIs.
///
/// No source available here states the sentence such a row is published with. It is the
/// sentence of the same CLASS as [`textract_async_api_description`] — the service's own
/// wording for a per-operation transactions-per-second limit — with the qualifier that
/// names the asynchronous APIs left out, because the operation it is built for is not one
/// of them. That omission is a choice of this catalog rather than a published fact, marked
/// here, and such a row is replaced the moment its own sentence can be sourced.
fn textract_api_description(api_name: &str) -> String {
    format!(
        "The maximum number of transactions per second for the {api_name} API that you can \
         perform in this account in the current region."
    )
}

/// The second sentence Amazon Textract publishes after the throttle sentence of the
/// asynchronous text-detection start: where a caller works out the value it needs.
///
/// SOURCE: the recorded default-quota listing of `textract`, which states it under
/// `L-AE9E2453` and under no other code of this catalog, which is why it is added to that
/// one row rather than to the class.
const TEXTRACT_QUOTA_CALCULATOR_SENTENCE: &str =
    "You can use Textract Service quota calculator \
     (https://console.aws.amazon.com/textract/home#/quotaCalculator) to estimate the \
     required value of this limit.";

/// Amazon Textract's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `textract` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code textract` reports, which
/// is the "Quotas" page of the Amazon Textract Developer Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which operation's
/// throttle limit, what that limit is and what the row's own sentence states.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — Textract publishes one
/// throttle row per API operation and the code is the only thing that says which operation
/// a row is for — so they are left to the default-quota-set gap rather than bound to an
/// operation guessed at here.
pub(in crate::state) fn textract_quotas() -> Vec<QuotaRow> {
    vec![
        // The LENDING-ANALYSIS read, published under the code the recorded listing states
        // the operation, the limit, the call count and the row's own sentence of — one of
        // this service's asynchronous APIs.
        textract_throttle_limit("GetLendingAnalysis", 25.0)
            .code("L-78993479")
            .describe(&textract_async_api_description("GetLendingAnalysis")),
        // The asynchronous TEXT-DETECTION start, published under the code that listing
        // states the operation, the one-second window, the limit, the call count and the
        // row's own text of — the class's sentence followed by the second sentence this row
        // alone publishes.
        textract_throttle_limit("StartDocumentTextDetection", 50.0)
            .code("L-AE9E2453")
            .describe(&format!(
                "{} {TEXTRACT_QUOTA_CALCULATOR_SENTENCE}",
                textract_async_api_description("StartDocumentTextDetection")
            )),
        // The ADAPTER-VERSION create, published under the code that listing states the
        // operation, the one-second window, the limit, the call count and the hard limit of.
        // It is not one of this service's asynchronous APIs, so its sentence is the class's
        // own without that qualifier ([`textract_api_description`]), a choice of this
        // catalog rather than a published fact.
        textract_throttle_limit("CreateAdapterVersion", 1.0)
            .code("L-F94EF855")
            .fixed()
            .describe(&textract_api_description("CreateAdapterVersion")),
    ]
}
