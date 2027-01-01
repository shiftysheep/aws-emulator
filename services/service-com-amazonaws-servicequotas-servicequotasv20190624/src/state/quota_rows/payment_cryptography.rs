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

/// The `AWS/Usage` series CloudWatch publishes the ASYMMETRIC cryptographic operations of this
/// service's data plane under, which is the `Resource` dimension of that plane's call count.
///
/// SOURCE: the recorded default-quota listing of `payment-cryptography`, whose asymmetric
/// data-plane rate row carries this dimension value — the series the whole asymmetric half of
/// the plane is counted on, named the way the symmetric series above names its own half, rather
/// than one operation's name.
const ASYMMETRIC_CRYPTOGRAPHIC_OPERATIONS: &str = "CryptographicOperationsAsymmetric";

/// The sentence AWS Payment Cryptography words a COMBINED data-plane rate with, for the key
/// kind the rate counts the operations of.
///
/// SOURCE for the class: the sentence the recorded default-quota listing of this service code
/// states on its symmetric data-plane rate, which words the quota as the maximum number of
/// requests per second for the data-plane operations performed with a key of that kind.
///
/// UNSOURCED MEMBER: that evidence does not state where the sentence CLOSES, so the class
/// carries the clause it states and closes on the full stop this service's other sentences
/// close on, adding no clause of this file's own; a row of the class is replaced the moment its
/// own sentence can be sourced in full.
fn data_plane_rate_sentence(key_kind: &str) -> String {
    format!(
        "The maximum number of requests per second for data plane operations with a {key_kind} \
         key."
    )
}

/// AWS Payment Cryptography's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `payment-cryptography` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code payment-cryptography`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, its `None` unit, that these
/// planes are adjustable and counted per Region, the sentence each is described by and — for a
/// data-plane rate — its one-second window and the `AWS/Usage` call count it is metered by.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. The rest of that listing's codes name no quota whose published name
/// is among the data available here, so those rows are left to the default-quota-set gap rather
/// than published under a guessed binding: a code identifies ONE quota, and a row bound to a
/// code AWS publishes another quota under would misstate that quota's limit.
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
            ))
            .describe(&data_plane_rate_sentence("symmetric")),
        // The same rate for the ASYMMETRIC half of that plane, which the recorded listing
        // publishes at its own limit, over the same one-second window and metered by its own
        // call count.
        quota("Combined rate of data plane requests (asymmetric)", 20.0)
            .code("L-BBE04029")
            .period(1, "SECOND")
            .metric(call_count_metric(
                PAYMENT_CRYPTOGRAPHY_USAGE_SERVICE,
                ASYMMETRIC_CRYPTOGRAPHIC_OPERATIONS,
            ))
            .describe(&data_plane_rate_sentence("asymmetric")),
        // The KEY and ALIAS planes of the account, counted at the same limit: an alias names a
        // key, so this service publishes one allowance for both. Each carries the sentence the
        // recorded listing states under its own code, which words the plane as what the account
        // may HAVE in the current Region — and, for the keys, says that a deleted key is not
        // counted against it.
        quota("Keys", 2000.0).code("L-23280857").describe(
            "The maximum number of keys you can have in this account in the current Region, \
             excluding deleted keys.",
        ),
        quota("Aliases", 2000.0).code("L-10DEBB19").describe(
            "The maximum number of aliases you can have in this account in the current Region.",
        ),
    ]
}
