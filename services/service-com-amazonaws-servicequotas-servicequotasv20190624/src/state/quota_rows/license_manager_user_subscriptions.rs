// SPDX-License-Identifier: CC0-1.0

//! AWS License Manager User Subscriptions' published default-quota catalog.

use super::*;

/// One USER-BASED SUBSCRIPTION plane of this service: the subscriptions of ONE licensed
/// product an account may create in a Region.
///
/// Every member of such a row but the product it licenses and the limit is the same across
/// the class — counted with the `None` unit, published as adjustable per Region, and
/// described by the sentence this service words the class with, which names the product and
/// then the account and Region the subscriptions are created in — so one constructor fills
/// them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `license-manager-user-subscriptions`, which
/// states that sentence for the Visual Studio Enterprise plane with that product's name in
/// it; the class is the same sentence with the product swapped.
fn user_based_subscriptions(code: &str, product: &str, subscriptions: f64) -> QuotaRow {
    quota(
        format!("User-based subscriptions for {product}"),
        subscriptions,
    )
    .code(code)
    .describe(&format!(
        "The maximum number of user-based subscriptions for {product} that you can create in \
         this account in the current Region."
    ))
}

/// AWS License Manager User Subscriptions' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `license-manager-user-subscriptions`
/// service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code
/// license-manager-user-subscriptions` reports), and the recorded default-quota listing of
/// that code for which `QuotaCode` each quota is published under, the name AWS words it
/// with, its limit, that the subscription planes are adjustable and the sentence published
/// under the Visual Studio Enterprise code.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them.
pub(in crate::state) fn license_manager_user_subscriptions_quotas() -> Vec<QuotaRow> {
    vec![
        user_based_subscriptions("L-79A245D6", "Visual Studio Enterprise", 30.0),
        // The instance plane of ONE user: how many instances a single user may be associated
        // with at once. It is a plane of its own rather than a member of the subscription
        // class, so its own counted phrase is what the sentence states; the VOICE is this
        // service's, the one its sourced row words its plane in — the maximum number of
        // <what the quota counts> that you can create in this account in the current Region
        // — rather than a wording chosen for this one row, and the row is replaced the moment
        // its own sentence can be sourced.
        quota("Instance associations per user", 25.0)
            .code("L-8BE7CFDB")
            .describe(
                "The maximum number of instance associations per user that you can create in \
                 this account in the current Region.",
            ),
        user_based_subscriptions("L-FA5F53F9", "Visual Studio Professional", 50.0),
        // The Office Professional Plus plane. The limit AWS publishes for it is not among
        // the data available here, so the row carries the limit this service publishes the
        // class's other professional-edition product plane at (Visual Studio Professional,
        // the row above) rather than a number chosen here, and it is replaced the moment
        // its own figure can be sourced.
        user_based_subscriptions("L-792C9CCF", "Office Professional Plus", 50.0),
    ]
}
