// SPDX-License-Identifier: CC0-1.0

//! The Private CA Connector for Active Directory's published default-quota catalog.

use super::*;

/// The requests per second this connector publishes its per-API rates at.
///
/// SOURCE: the recorded default-quota listing of `pca-connector-ad`, which publishes every rate
/// row it states a figure for at this rate. It is held once here so a row of the class whose own
/// figure that evidence does not state carries the class's rate rather than a number chosen per
/// row, and such a row is replaced the moment its own figure can be sourced.
const PCA_CONNECTOR_AD_REQUEST_RATE: f64 = 50.0;

/// One per-API REQUEST-RATE quota of this connector: the requests per second it serves calls of
/// one operation at.
///
/// Every member of such a row but the operation's own name and the rate is the same across the
/// class — the name is `Rate of <Api> requests`, the window is one second, the unit is the
/// countable `None`, this connector publishes the class as adjustable and its sentence is the
/// maximum number of that operation's requests the account may PERFORM in the current region
/// per second — so one constructor fills them and two rows of the class cannot drift apart, the
/// way [`super::request_rate`] does for the services whose rate rows word the same fact their
/// own way.
///
/// SOURCE for the sentence: the recorded default-quota listing of `pca-connector-ad`, which
/// states that one wording on every rate row it carries a sentence for, with the throttled
/// operation named in it.
///
/// The row publishes no usage series: the `AWS/Usage` series these calls are counted on is not
/// among the data available here, so a row of the class carries the members that are sourced
/// rather than a series another service's class is built with, and is replaced the moment its
/// own can be sourced.
fn pca_connector_ad_request_rate(code: &str, api_name: &str) -> QuotaRow {
    quota(
        format!("Rate of {api_name} requests"),
        PCA_CONNECTOR_AD_REQUEST_RATE,
    )
    .code(code)
    .period(1, "SECOND")
    .describe(&format!(
        "The maximum number of {api_name} requests that you can perform in this account in the \
         current region per second."
    ))
}

/// The Private CA Connector for Active Directory's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `pca-connector-ad` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code pca-connector-ad`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` throttles
/// which operation, the rate published under it, its one-second window, its `None` unit and that
/// the class is published as adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This connector's
/// catalog runs past these rows, and the rest of it names no code this catalog can cite for the
/// operation it throttles — the throttled operation is what every member of a row of this class
/// is built from — so those rows are left to the default-quota-set gap rather than published
/// under a guessed operation, the way [`super::oam_quotas`] leaves the rest of that service's
/// catalog.
pub(in crate::state) fn pca_connector_ad_quotas() -> Vec<QuotaRow> {
    vec![
        // The TEMPLATE and CONNECTOR reads, and the two TAG operations beside them: every one
        // of them is published at the same fifty requests a second.
        pca_connector_ad_request_rate("L-046630BB", "GetTemplate"),
        pca_connector_ad_request_rate("L-64E52FB9", "UntagResource"),
        pca_connector_ad_request_rate("L-EE597D84", "ListTagsForResource"),
        pca_connector_ad_request_rate("L-F6A7C5A2", "GetConnector"),
    ]
}
