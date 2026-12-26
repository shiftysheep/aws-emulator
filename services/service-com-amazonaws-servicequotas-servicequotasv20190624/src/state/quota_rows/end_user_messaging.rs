// SPDX-License-Identifier: CC0-1.0

//! AWS End User Messaging's published default-quota catalog.

use super::*;

/// The `AWS/Usage` DISPLAY name this service's resource counts are published under, which is
/// the `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the recorded default-quota listing of `end-user-messaging`, whose metered rows
/// carry this dimension value — the service's usage display name rather than its
/// `ServiceCode` (see [`super::aws_usage_metric`]).
const END_USER_MESSAGING_USAGE_SERVICE: &str = "End User Messaging";

/// The limit this service's recorded rows publish for a COUNTED plane, which is the figure of
/// the CLASS: the count its brand-profile and notification-configuration planes are both
/// published at.
const END_USER_MESSAGING_CLASS_COUNT: f64 = 25.0;

/// One COUNTED plane of this service: how many resources of one kind the account may hold.
///
/// Every member of such a row but the plane's own name and the limit is the same across the
/// class — the plane is named by the resource it counts, published as adjustable with `Unit`
/// `None`, metered by that plane's own `AWS/Usage` resource count ([`super::usage_metric`])
/// and over the window those counts are published on — so one constructor fills it and two
/// rows of the class cannot drift apart. The plane's name is also the `Resource` dimension
/// its count is published under, which is what the recorded rows of this service state.
///
/// SOURCE: the recorded default-quota listing of `end-user-messaging` for each of those
/// members. The sentence published under each of this service's codes is not among the data
/// available here, and this service has no SOURCED sentence of the class to take the wording
/// from, so the rows publish none rather than a wording chosen here (see the module header of
/// [`super`]).
fn end_user_messaging_plane(code: &str, counted_plane: &str, limit: f64) -> QuotaRow {
    quota(counted_plane, limit)
        .code(code)
        .metric(usage_metric(
            END_USER_MESSAGING_USAGE_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", counted_plane),
                ("Type", "Resource"),
            ],
        ))
}

/// AWS End User Messaging's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `end-user-messaging` service code, which
/// states the `QuotaCode` each of these planes is published under, the resource it counts,
/// the name AWS words it with, its limit, its adjustability, its usage series and the window
/// those counts are published over, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The further row that listing
/// carries — a quota of the attributes of one brand profile, adjustable per resource — names
/// no quota NAME any source available here states, so it is left to the default-quota-set gap
/// rather than published under a name chosen here: a code identifies ONE quota, and a row
/// serving a name AWS does not publish under that code would answer a client's lookup with
/// another quota's identity.
pub(in crate::state) fn end_user_messaging_quotas() -> Vec<QuotaRow> {
    vec![
        end_user_messaging_plane("L-983B073D", "BrandProfiles", END_USER_MESSAGING_CLASS_COUNT),
        end_user_messaging_plane(
            "L-DFB27F64",
            "NotifyCodeConfigurations",
            END_USER_MESSAGING_CLASS_COUNT,
        ),
    ]
}
