// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaLive's published default-quota catalog.

use super::*;

/// The sentence AWS Elemental MediaLive words a published REGION plane with.
///
/// SOURCE: the six sentences the recorded default-quota listing of this service code states —
/// the channels, the CloudWatch alarm templates, the EventBridge rule template groups, the
/// device inputs, the MediaConnect inputs and the MediaLive Anywhere clusters of the current
/// Region — which are one wording with the plane swapped: the maximum number of the plane that
/// can be CREATED in the current region, with the plane spelled in the lower case the sentence
/// states it in rather than the case the quota's own name carries, except where the plane
/// carries a product name, which the sentence spells as AWS publishes it.
///
/// One constructor fills the class, so two rows of it cannot drift apart, and a row whose own
/// sentence no source available here states carries this class wording rather than one chosen
/// for that row (see the module header of [`super`]).
fn region_plane_sentence(counted: &str) -> String {
    format!("The maximum number of {counted} that you can create in the current region.")
}

/// AWS Elemental MediaLive's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `medialive` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with, its limit, its
/// adjustability and the sentence it is described by.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn medialive_quotas() -> Vec<QuotaRow> {
    vec![
        // The channels of the account, with the sentence the recorded listing states under
        // this code.
        quota("Channels", 5.0)
            .code("L-D1AFAF75")
            .describe(&region_plane_sentence("channels")),
        // The two TEMPLATE planes of the service's monitoring surface, each at the limit the
        // recorded listing states for its own code and with the sentence it states under that
        // code: the CloudWatch alarm templates, and the groups the EventBridge rule templates
        // are held in.
        quota("CloudWatch Alarm Templates", 200.0)
            .code("L-9E4BC4C0")
            .describe(&region_plane_sentence("cloudwatch alarm templates")),
        quota("EventBridge Rule Template Groups", 20.0)
            .code("L-019F695A")
            .describe(&region_plane_sentence("eventbridge rule template groups")),
        // The EventBridge rule templates the groups above hold, at the limit the recorded
        // listing states for this code.
        // UNSOURCED MEMBER: this row's own sentence is stated by no source available here, so
        // it carries the sentence of its own class ([`region_plane_sentence`]), as do the rows
        // below it.
        quota("EventBridge Rule Templates", 200.0)
            .code("L-A825B11C")
            .describe(&region_plane_sentence("eventbridge rule templates")),
        // The INPUT planes of the account: the inputs backed by a link device, the inputs
        // backed by an AWS Elemental MediaConnect flow and the inputs the service PULLS, each
        // with the sentence the recorded listing states under its own code — the device-input
        // one naming what a device input is, and the MediaConnect one spelling the product name
        // in the case AWS publishes it in.
        // UNSOURCED MEMBER: the MediaConnect input row's limit is stated by no source
        // available here, so it carries the limit this service publishes its other input plane
        // at rather than a figure chosen here; and the pull-input row's own sentence is stated
        // by none, so it carries the sentence of its own class.
        quota("Device Inputs", 100.0)
            .code("L-BDF24E14")
            .describe(&region_plane_sentence(
                "device inputs (an input from a device)",
            )),
        quota("MediaConnect Inputs", 100.0)
            .code("L-FBCE2FC3")
            .describe(&region_plane_sentence("MediaConnect inputs")),
        quota("Pull Inputs", 100.0)
            .code("L-4D7207DE")
            .describe(&region_plane_sentence("pull inputs")),
        // The clusters of the account's on-premises plane, at the limit the recorded listing
        // states for this code and with the sentence it states under it, which names that plane
        // by the product the clusters belong to.
        quota("Clusters", 100.0)
            .code("L-7BC53EAF")
            .describe(&region_plane_sentence("AWS MediaLive Anywhere clusters")),
        // The UHD channels of the account, a plane counted beside the channels above and
        // published at the limit the recorded listing states for this code.
        // UNSOURCED MEMBER: this row's own sentence is stated by no source available here, so
        // it carries the sentence of its own class.
        quota("UHD Channels", 1.0)
            .code("L-DDE858F0")
            .describe(&region_plane_sentence("UHD channels")),
    ]
}
