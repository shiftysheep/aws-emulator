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

/// The resource type the per-brand-profile plane of this service is counted on, which is the
/// `ContextScopeType` every record of that quota reports.
///
/// SOURCE: the recorded default-quota listing of `end-user-messaging`, whose attributes row
/// names this type beside the per-resource level an increase may be asked at.
const END_USER_MESSAGING_BRAND_PROFILE: &str = "AWS::EndUserMessaging::BrandProfile";

/// One COUNTED plane of this service: how many resources of one kind the account may hold.
///
/// Every member of such a row but the plane's own name, the phrase its sentence counts and the
/// limit is the same across the class — the plane is named by the resource it counts, published
/// as adjustable with `Unit` `None`, metered by that plane's own `AWS/Usage` resource count
/// ([`super::usage_metric`]) and over the window those counts are published on, and described
/// by the sentence this service publishes for an account plane
/// ([`end_user_messaging_plane_description`]) around that plane's own phrase — so one
/// constructor fills it and two rows of the class cannot drift apart. The plane's name is also
/// the `Resource` dimension its count is published under, which is what the recorded rows of
/// this service state.
///
/// SOURCE: the recorded default-quota listing of `end-user-messaging` for each of those
/// members.
fn end_user_messaging_plane(
    code: &str,
    counted_plane: &str,
    counted: &str,
    limit: f64,
) -> QuotaRow {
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
        .describe(&end_user_messaging_plane_description(counted))
}

/// The sentence this service publishes for an ACCOUNT plane: what the plane counts, created in
/// this account in the current Region.
///
/// SOURCE: the recorded default-quota listing of `end-user-messaging`, which carries exactly
/// this sentence — with the word for the Region capitalised — for its brand-profile plane and
/// for its notify-code-configuration plane. It is the wording of that whole class, so one
/// constructor fills it and two rows of the class cannot drift apart; a row of ANOTHER class of
/// this service (a plane counted inside one resource rather than created in the account) is not
/// of it and publishes no sentence instead of borrowing this one.
fn end_user_messaging_plane_description(counted: &str) -> String {
    format!("The maximum number of {counted} that you can create in this account in the current Region.")
}

/// AWS End User Messaging's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `end-user-messaging` service code, which
/// states the `QuotaCode` each of these planes is published under, the resource it counts,
/// the name AWS words it with, its limit, its adjustability, its usage series and the window
/// those counts are published over, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it: the two ACCOUNT planes that
/// listing publishes, and the plane counted inside ONE BRAND PROFILE — the attributes a brand
/// profile may carry, which that listing publishes as raisable for an individual brand profile
/// and names that resource type on, so every record of it reports the resource context rather
/// than an account-wide one. That row's own sentence no source available here states, and it is
/// not of the account-plane class whose wording this module sources, so it publishes none
/// rather than another class's sentence (see the module header of [`super`]).
pub(in crate::state) fn end_user_messaging_quotas() -> Vec<QuotaRow> {
    vec![
        end_user_messaging_plane(
            "L-983B073D",
            "BrandProfiles",
            "brand profiles",
            END_USER_MESSAGING_CLASS_COUNT,
        ),
        end_user_messaging_plane(
            "L-DFB27F64",
            "NotifyCodeConfigurations",
            "notify code configurations",
            END_USER_MESSAGING_CLASS_COUNT,
        ),
        quota("AttributesPerBrandProfile", 100.0)
            .code("L-5EA12AFB")
            .adjustable_at(LEVEL_PER_RESOURCE, END_USER_MESSAGING_BRAND_PROFILE)
            .metric(usage_metric(
                END_USER_MESSAGING_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "AttributesPerBrandProfile"),
                    ("Type", "Resource"),
                ],
            )),
    ]
}
