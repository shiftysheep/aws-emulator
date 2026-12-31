// SPDX-License-Identifier: CC0-1.0

//! AWS Payment Cryptography's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's call counts under, which is the `Service`
/// dimension of its metered row.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metric the recorded
/// default-quota listing of `payment-cryptography` carries on its data-plane rate row. It is the
/// service's `AWS/Usage` DISPLAY name (see [`aws_usage_metric`]), which for this service is the
/// same string its inventory entry registers rather than a shortened plane name.
const PAYMENT_CRYPTOGRAPHY_USAGE_SERVICE: &str = "AWS Payment Cryptography";

/// The `AWS/Usage` series CloudWatch publishes the SYMMETRIC cryptographic operations of this
/// service's data plane under, which is the `Resource` dimension of that plane's call count.
///
/// SOURCE: the recorded default-quota listing of `payment-cryptography`, which states this
/// dimension value on the combined symmetric data-plane rate. It is the series the count is
/// published under rather than one operation's name, because the quota is the COMBINED rate of
/// every symmetric operation of the plane.
const SYMMETRIC_CRYPTOGRAPHIC_OPERATIONS: &str = "CryptographicOperationsSymmetric";

/// AWS Payment Cryptography's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `payment-cryptography` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code payment-cryptography`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, its `None` unit, that these
/// planes are adjustable and counted per Region, and — for the data-plane rate — its one-second
/// window and the `AWS/Usage` call count it is metered by.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. The rows publish NO sentence: the text AWS publishes under these
/// codes is not among the data available here and the key and rate planes word nothing in
/// common, so each row carries the members that are sourced rather than a sentence worded in
/// this file, and is replaced the moment its own sentence can be sourced.
///
/// This service's catalog runs past these rows — the ASYMMETRIC data-plane rate beside the
/// symmetric one among them — and the rest of it names no code this catalog can cite for the
/// quota it publishes, so those rows are left to the default-quota-set gap rather than published
/// under a guessed binding: a code identifies ONE quota, and a row bound to a code AWS publishes
/// another quota under would misstate that quota's limit.
pub(in crate::state) fn payment_cryptography_quotas() -> Vec<QuotaRow> {
    vec![
        // The COMBINED rate of the symmetric operations of the data plane: the requests per
        // second this service serves across every symmetric cryptographic operation at once,
        // metered by that plane's own call-count series rather than by one operation's.
        quota("Combined rate of data plane requests (symmetric)", 500.0)
            .code("L-B90266F0")
            .period(1, "SECOND")
            .metric(call_count_metric(
                PAYMENT_CRYPTOGRAPHY_USAGE_SERVICE,
                SYMMETRIC_CRYPTOGRAPHIC_OPERATIONS,
            )),
        // The KEY and ALIAS planes of the account, counted at the same limit: an alias names a
        // key, so this service publishes one allowance for both.
        quota("Keys", 2000.0).code("L-23280857"),
        quota("Aliases", 2000.0).code("L-10DEBB19"),
    ]
}
