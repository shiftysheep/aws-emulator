// SPDX-License-Identifier: CC0-1.0

//! Amazon Recycle Bin's published default-quota catalog.

use super::*;

/// Amazon Recycle Bin's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `rbin` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code rbin` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit and that both planes are
/// published as NOT adjustable.
///
/// The rows publish NO sentence: the text AWS publishes under these codes is not among the data
/// available here, so each row carries the members that are sourced rather than a sentence
/// worded in this file, and is replaced the moment its own sentence can be sourced.
pub(in crate::state) fn rbin_quotas() -> Vec<QuotaRow> {
    vec![
        // The RULE plane of the Region, and the TAG plane of ONE rule.
        quota("Rules per Region", 250.0).code("L-629917A2").fixed(),
        quota("Tags per rule", 50.0).code("L-BCC6359E").fixed(),
    ]
}
