// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaLive's published default-quota catalog.

use super::*;

/// The sentence AWS Elemental MediaLive words a published REGION plane with.
///
/// SOURCE: the three sentences the recorded default-quota listing of this service code states
/// — the channels, the CloudWatch alarm templates and the EventBridge rule template groups of
/// the current Region — which are one wording with the plane swapped: the maximum number of
/// the plane that can be CREATED in the current region, with the plane spelled in the lower
/// case the sentence states it in rather than the case the quota's own name carries.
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
        // The INPUT planes of the account: the inputs backed by a link device, which the
        // recorded listing publishes as adjustable at the limit stated here, and the inputs
        // backed by an AWS Elemental MediaConnect flow.
        // UNSOURCED MEMBER: the MediaConnect input row's limit is stated by no source
        // available here, so it carries the limit this service publishes its other input plane
        // at rather than a figure chosen here.
        quota("Device Inputs", 100.0)
            .code("L-BDF24E14")
            .describe(&region_plane_sentence("device inputs")),
        quota("MediaConnect Inputs", 100.0)
            .code("L-FBCE2FC3")
            .describe(&region_plane_sentence("mediaconnect inputs")),
        // The clusters of the account's on-premises plane, at the limit the recorded listing
        // states for this code.
        quota("Clusters", 100.0)
            .code("L-7BC53EAF")
            .describe(&region_plane_sentence("clusters")),
    ]
}
