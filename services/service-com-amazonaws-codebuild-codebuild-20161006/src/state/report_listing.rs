// SPDX-License-Identifier: CC0-1.0

//! WHICH report runs a LISTING of them reports, and in what order.
//!
//! # The rule this module implements
//!
//! A report run is a record of the account, and the operations that list runs differ only in
//! WHICH of them they report: `ListReports` is "a list of ARNs for the reports in the current
//! Amazon Web Services account" and `ListReportsForReportGroup` is "a list of ARNs for the
//! reports that belong to a ReportGroup" — the same runs, one selection narrower. So the
//! selection and its ORDER live here once, and each listing reports the slice it addresses:
//! every run the account holds, most recent first, which is what a `sortOrder` of
//! `DESCENDING` ("return reports in the reverse chronological order based on their creation
//! date") asks for and the order the other value reverses.
//!
//! The instant a run is placed by is its own `Report$created` ("the date and time this report
//! run occurred"); the run's ARN breaks a tie, so two runs recorded in the same millisecond
//! still have exactly one order, and a run carrying no instant at all sorts oldest, there
//! being no instant to place it after one that states its own.

use super::*;

impl ComAmazonawsCodebuildCodebuild20161006State {
    /// Every report run this account HOLDS, most recent first.
    ///
    /// The whole series a listing of the account's runs reports, and the one
    /// [`Self::reports_of_report_group`] narrows to a single group.
    pub fn account_reports(&self) -> Vec<&Report> {
        let mut reports: Vec<&Report> = self
            .reports
            .values()
            .map(|stored| &stored.report)
            .collect();
        reports.sort_by(|left, right| {
            report_created_key(right)
                .cmp(&report_created_key(left))
                .then_with(|| left.arn.cmp(&right.arn))
        });
        reports
    }
}
