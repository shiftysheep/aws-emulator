// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaLive's published default-quota catalog.

use super::*;

/// AWS Elemental MediaLive's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `medialive` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn medialive_quotas() -> Vec<QuotaRow> {
    vec![
        // The channels of the account.
        quota("Channels", 5.0).code("L-D1AFAF75"),
        // The two TEMPLATE planes of the service's monitoring surface, each at the limit the
        // recorded listing states for its own code: the CloudWatch alarm templates, and the
        // groups the EventBridge rule templates are held in.
        quota("CloudWatch Alarm Templates", 200.0).code("L-9E4BC4C0"),
        quota("EventBridge Rule Template Groups", 20.0).code("L-019F695A"),
    ]
}
