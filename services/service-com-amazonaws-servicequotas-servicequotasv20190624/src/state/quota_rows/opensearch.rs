// SPDX-License-Identifier: CC0-1.0

//! The OpenSearch APPLICATION plane's published default-quota catalog.

use super::*;

/// The OpenSearch application plane's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `opensearch` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code opensearch` reports), and
/// the recorded default-quota listing of that code for the `QuotaCode` the quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that it is counted per Region
/// rather than account-wide, that it is adjustable and the sentence published under the code.
///
/// The code is the APPLICATION plane of OpenSearch, not Amazon OpenSearch Service itself: that
/// service's own quotas are published under the `es` code ([`super::es_quotas`]), so this
/// catalog publishes the one plane this code publishes rather than borrowing the domain planes
/// of its neighbour.
pub(in crate::state) fn opensearch_quotas() -> Vec<QuotaRow> {
    vec![
        quota("OpenSearch Applications per region", 30.0)
            .code("L-B9142967")
            .describe("The maximum number of applications per account per region."),
    ]
}
