// SPDX-License-Identifier: CC0-1.0

//! AWS Panorama's published default-quota catalog.

use super::*;

/// The rate AWS Panorama publishes for the DEPLOYMENT plane of a device.
///
/// SOURCE: the recorded default-quota listing of `panorama`, which publishes the deployment
/// plane at this figure.
const PANORAMA_DEPLOYMENT_RATE: f64 = 200.0;

/// The requests per second AWS Panorama publishes for the rate of ONE of its control-plane
/// APIs.
///
/// SOURCE: the recorded default-quota listing of `panorama`, which publishes the package read
/// and the device provisioning at this figure. It is held once here so every row of the class
/// carries the rate this service publishes for the class rather than a number chosen per row.
const PANORAMA_API_REQUEST_RATE: f64 = 1.0;

/// One plane AWS Panorama publishes as a COUNT, with the sentence this service words such a
/// plane in.
///
/// Panorama publishes every row of its catalog as NOT adjustable and describes it in the
/// `The maximum number of <plane>` voice closed with a stop — the voice its SOURCED rate
/// sentence is published in ([`api_rate_description`]) — so one constructor fills the class
/// and two counted rows cannot drift apart. `counted` is the plane as the sentence words it.
fn panorama_counted_plane(code: &str, quota_name: &str, counted: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .fixed()
        .describe(&format!("{}.", maximum_number_phrase(counted)))
}

/// One control-plane API's REQUEST RATE, as AWS Panorama publishes the class: the operation's
/// own name in the `Rate of <Api> API requests` form, this service's per-API rate
/// ([`PANORAMA_API_REQUEST_RATE`]) and the sentence the class is published with
/// ([`api_rate_description`]), published as not adjustable and over no window at all — the
/// recorded rows of this catalog carry none.
fn panorama_api_rate(code: &str, api_name: &str) -> QuotaRow {
    quota(
        format!("Rate of {api_name} API requests"),
        PANORAMA_API_REQUEST_RATE,
    )
    .code(code)
    .fixed()
    .describe(&api_rate_description(api_name))
}

/// AWS Panorama's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `panorama` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code panorama` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, the `Gigabytes` unit of the one row published
/// as a SIZE beside the unitless counts, that the class is published as NOT adjustable, that a
/// row of this catalog publishes no window and no usage series, and that the sentence the
/// package read is published with is the `The maximum number of <plane>` form every row below
/// is worded in.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them.
///
/// This service's catalog runs past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names — the code is the only thing that says which plane a row is
/// for — so those rows are left to the default-quota-set gap rather than published under a code
/// guessed at here.
pub(in crate::state) fn panorama_quotas() -> Vec<QuotaRow> {
    vec![
        // The node-PACKAGE plane of the account.
        panorama_counted_plane("L-060C17BA", "Node packages", "node packages per account", 50.0),
        // The application plane of ONE DEVICE, counted on the appliance rather than on the
        // account.
        panorama_counted_plane(
            "L-90577688",
            "Applications per device",
            "application instances per device",
            10.0,
        ),
        // The SIZE of one package's artifact, which this service publishes in gigabytes rather
        // than as a count — so its sentence states the published maximum SIZE of that artifact
        // rather than a number of them.
        quota("Package artifact size", 8.0)
            .code("L-BB504503")
            .unit("Gigabytes")
            .fixed()
            .describe("The maximum size of a node package artifact."),
        // The DEPLOYMENT plane of one device.
        panorama_counted_plane(
            "L-F66DA511",
            "Rate of deployments",
            "deployments per day per device",
            PANORAMA_DEPLOYMENT_RATE,
        ),
        // The rate of the package READ, and the rate of DEVICE PROVISIONING: the two
        // control-plane APIs this catalog publishes a rate for.
        panorama_api_rate("L-02C701B0", "DescribePackage"),
        // The ASSET plane of one package.
        panorama_counted_plane("L-2D9523BB", "Assets per package", "assets per package", 50.0),
        panorama_api_rate("L-BFD4B771", "ProvisionDevice"),
    ]
}
