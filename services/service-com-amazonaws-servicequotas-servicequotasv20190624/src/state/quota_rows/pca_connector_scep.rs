// SPDX-License-Identifier: CC0-1.0

//! The Private CA Connector for Simple Certificate Enrollment Protocol's published
//! default-quota catalog.

use super::*;

/// One per-API REQUEST-RATE quota of this connector: the requests per second it serves calls of
/// one operation at.
///
/// Every member of such a row but the operation's own name and the rate is the same across the
/// class — the name is `Rate of <Api> requests`, the window is one second, the unit is the
/// countable `None` and this connector publishes the class as adjustable — so one constructor
/// fills them and two rows of the class cannot drift apart, the way the sibling connector's own
/// constructor does for its catalog and [`super::request_rate`] for the services whose rate rows
/// word the same fact their own way.
///
/// The row publishes NO sentence and no usage series: neither the text AWS publishes under these
/// codes nor the `AWS/Usage` series their calls are counted on is among the data available here,
/// so a row of the class carries the members that are sourced rather than a sentence or a series
/// another service's class is built with, and each is replaced the moment its own can be sourced.
fn pca_connector_scep_request_rate(code: &str, api_name: &str, per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), per_second)
        .code(code)
        .period(1, "SECOND")
}

/// The Private CA Connector for Simple Certificate Enrollment Protocol's published default-quota
/// catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `pca-connector-scep` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code pca-connector-scep`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` throttles
/// which operation, the rate published under it, its one-second window, its `None` unit and that
/// the class is published as adjustable.
///
/// Unlike the sibling connector's catalog, this one publishes its operations at rates of their
/// own — the challenge the protocol mints is published far below the tag write — so the rate is
/// a member of each row rather than one figure held for the class.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This connector's
/// catalog runs past these rows, and the rest of it names no code this catalog can cite for the
/// operation it throttles — the throttled operation is what every member of a row of this class
/// is built from — so those rows are left to the default-quota-set gap rather than published
/// under a guessed operation.
pub(in crate::state) fn pca_connector_scep_quotas() -> Vec<QuotaRow> {
    vec![
        // The CA certificate read of the protocol's own endpoint, and the enrolment request
        // beside it, published at the same rate.
        pca_connector_scep_request_rate("L-5967BA28", "GetCACert", 20.0),
        pca_connector_scep_request_rate("L-A0B79F1B", "PKCSReq", 20.0),
        // The TAG write of the control plane, published far above them.
        pca_connector_scep_request_rate("L-F4B10249", "TagResource", 50.0),
        // The CHALLENGE the connector mints for an enrolment, published far below them.
        pca_connector_scep_request_rate("L-F76F0010", "CreateChallenge", 5.0),
    ]
}
