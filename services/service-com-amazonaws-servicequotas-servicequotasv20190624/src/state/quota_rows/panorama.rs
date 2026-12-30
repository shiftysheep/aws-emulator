// SPDX-License-Identifier: CC0-1.0

//! AWS Panorama's published default-quota catalog.

use super::*;

/// The rate AWS Panorama publishes for the planes it publishes as a RATE.
///
/// SOURCE: the recorded default-quota listing of `panorama`, which publishes the deployment
/// rate at this figure. It is held once here so a rate row whose own figure is not stated
/// carries the rate this service publishes for its stated rate row rather than a number chosen
/// per row.
const PANORAMA_RATE: f64 = 200.0;

/// AWS Panorama's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `panorama` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code panorama` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, the `Gigabytes` unit of the one row published
/// as a SIZE beside the unitless counts, and that the class is published as NOT adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. The rows publish NO sentence: the text AWS publishes under these
/// codes is not among the data available here and the planes word nothing in common, so each
/// row carries the members that are sourced rather than a sentence worded in this file.
///
/// This service's catalog runs past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names — the code is the only thing that says which plane a row is
/// for — so those rows are left to the default-quota-set gap rather than published under a code
/// guessed at here.
pub(in crate::state) fn panorama_quotas() -> Vec<QuotaRow> {
    vec![
        // The node-PACKAGE plane of the account.
        quota("Node packages", 50.0).code("L-060C17BA").fixed(),
        // The application plane of ONE DEVICE, counted on the appliance rather than on the
        // account.
        quota("Applications per device", 10.0)
            .code("L-90577688")
            .fixed(),
        // The SIZE of one package's artifact, which this service publishes in gigabytes rather
        // than as a count.
        quota("Package artifact size", 8.0)
            .code("L-BB504503")
            .unit("Gigabytes")
            .fixed(),
        // The DEPLOYMENT rate of the account.
        quota("Rate of deployments", PANORAMA_RATE)
            .code("L-F66DA511")
            .fixed(),
        // The rate of ONE control-plane API, the package read. Its own figure is not among the
        // data available here, so it carries the rate this service publishes for its stated
        // rate row ([`PANORAMA_RATE`]) rather than a number chosen here, and the row is
        // replaced the moment its own figure can be sourced.
        quota("Rate of DescribePackage API requests", PANORAMA_RATE)
            .code("L-02C701B0")
            .fixed(),
    ]
}
