// SPDX-License-Identifier: CC0-1.0

//! AWS License Manager Linux Subscriptions' published default-quota catalog.

use super::*;

/// AWS License Manager Linux Subscriptions' published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `license-manager-linux-subscriptions`
/// service code, which publishes ONE quota — the discovered-resource ceiling of the account —
/// and states the `QuotaCode` it is published under, the name AWS words it with, its limit,
/// its `Unit`, that it cannot be raised and the sentence published under the code.
pub(in crate::state) fn license_manager_linux_subscriptions_quotas() -> Vec<QuotaRow> {
    vec![quota("Number of discovered resources", 5000.0)
        .code("L-5373D1AB")
        .fixed()
        .describe(
            "The total number of resources (EC2 instances) that can be discovered and \
             displayed.",
        )]
}
