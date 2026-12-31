// SPDX-License-Identifier: CC0-1.0

//! The order ACM states an enum's value set in when it refuses a value outside it.
//!
//! A constraint clause about an enum member states WHICH values the enum admits
//! (`Member must satisfy enum value set: [<values>]`). The values are the model's, but the
//! ORDER they are listed in is neither the order the model declares them in nor a sort of
//! them: the front door in front of this service holds the admissible values in a HASH TABLE
//! keyed on each value's own text and enumerates that table rather than the type's
//! declaration, so a set is listed in ascending bucket, and a bucket holding two values reads
//! the later-DECLARED one first ([`::service_common::validation_message::hashed_enum_order`],
//! the fleet's one home for that order, whose doc states the width and the chain direction
//! and the recorded listings they come from — the sibling private-CA service's among them).
//!
//! That derivation needs the values in the order the MODEL declares them, which is the order
//! the boundary walk hands them over but not the order every seam of this service holds them
//! in: a value set this service owns rather than reads off the model is carried in the order
//! ACM states it, and the generated `*_VALUES` constants a handler reaches are sorted. So the
//! derived order is carried here as a TABLE, one row per enum, computed from the model's
//! declaration order and asserted against both the derivation and ACM's recorded listing by
//! the tests below. An enum with no row is stated as it was presented, which is the only
//! order the emulator has a source for.
//!
//! An enum is recognised by its value SET rather than by the member that carried the
//! rejected value, so every member targeting one enum — of any operation, at any depth,
//! and whichever seam refused the request (the boundary walk or a handler) — states that
//! enum's set in the one order.

use std::collections::BTreeSet;

/// The order ACM states `CertificateStatus`'s value set in.
///
/// Holds exactly the values `crate::ops::types::CERTIFICATE_STATUS_VALUES` holds — the
/// model's `CertificateStatus` enum — in the order the derivation above gives for that
/// enum's declaration order, which is the order ACM's own refusal of a status outside the
/// set lists them in.
pub(crate) const CERTIFICATE_STATUS_VALUE_SET: [&str; 7] = [
    "VALIDATION_TIMED_OUT",
    "PENDING_VALIDATION",
    "EXPIRED",
    "INACTIVE",
    "ISSUED",
    "FAILED",
    "REVOKED",
];

/// The order ACM states `CertificateType`'s value set in, on the same footing as
/// [`CERTIFICATE_STATUS_VALUE_SET`]: the values of the model's `CertificateType` enum
/// (`crate::ops::types::CERTIFICATE_TYPE_VALUES`), in the order ACM's refusal lists
/// them.
pub(crate) const CERTIFICATE_TYPE_VALUE_SET: [&str; 3] = ["PRIVATE", "IMPORTED", "AMAZON_ISSUED"];

/// The order ACM states `SearchCertificatesSortBy`'s value set in, on the same footing as
/// the two above: the values of the model's `SearchCertificatesSortBy` enum
/// (`crate::ops::types::SEARCH_CERTIFICATES_SORT_BY_VALUES`), in the order ACM's refusal
/// of a sort key outside the set lists them.
///
/// The sibling listing operation states ITS accepted sort keys in an order of the same
/// kind, which is carried with that operation's set
/// (`crate::ops::list_certificates::SORT_KEYS`); neither is the model's declaration order,
/// and the two sets differ, so each is stated as ACM states it rather than derived from
/// the other.
pub(crate) const SEARCH_CERTIFICATES_SORT_BY_VALUE_SET: [&str; 21] = [
    "EXPORT_OPTION",
    "CERTIFICATE_KEY_PAIR_ORIGIN",
    "RENEWAL_ELIGIBILITY",
    "VALIDATION_METHOD",
    "ISSUED_AT",
    "CREATED_AT",
    "NOT_BEFORE",
    "IN_USE",
    "IMPORTED_AT",
    "KEY_ALGORITHM",
    "NOT_AFTER",
    "ACME_ACCOUNT_ID",
    "STATUS",
    "EXPORTED",
    "REVOKED_AT",
    "CERTIFICATE_ARN",
    "MANAGED_BY",
    "ACME_ENDPOINT_ARN",
    "RENEWAL_STATUS",
    "TYPE",
    "COMMON_NAME",
];

/// The order ACM states `SortField`'s value set in — the sort keys the organization's
/// Certificate inventory search accepts — on the same footing as the three above: the values
/// of the model's `SortField` enum (`crate::ops::types::SORT_FIELD_VALUES`), in the order the
/// derivation gives for that enum's declaration order (`NOT_AFTER`, `NOT_BEFORE`,
/// `USAGE_COUNT`, `SUBJECT`, `HIGHEST_FINDING_SEVERITY`), which is the order ACM's refusal of
/// a sort key outside the set lists them in.
///
/// The certificate search's own sort keys are a different enum stated in its own order
/// ([`SEARCH_CERTIFICATES_SORT_BY_VALUE_SET`]), so neither is derived from the other.
pub(crate) const SORT_FIELD_VALUE_SET: [&str; 5] = [
    "NOT_BEFORE",
    "SUBJECT",
    "HIGHEST_FINDING_SEVERITY",
    "NOT_AFTER",
    "USAGE_COUNT",
];

/// The order ACM states `TimeType`'s value set in — the unit an ACME external account
/// binding's expiration is measured in — on the same footing as the sets above: the values of
/// the model's `TimeType` enum (`MINUTES`, `HOURS`, `DAYS` in declaration order), in the
/// order the derivation gives for it.
pub(crate) const TIME_TYPE_VALUE_SET: [&str; 3] = ["HOURS", "DAYS", "MINUTES"];

/// The order ACM states `ValidationMethod`'s value set in, on the same footing as the sets
/// above: the values of the model's `ValidationMethod` enum
/// (`crate::ops::types::VALIDATION_METHOD_VALUES`), in the order the derivation gives for
/// that enum's declaration order (`EMAIL`, `DNS`, `HTTP`), which is the order ACM's refusal
/// of a validation method outside the set lists them in.
pub(crate) const VALIDATION_METHOD_VALUE_SET: [&str; 3] = ["HTTP", "DNS", "EMAIL"];

/// Every enum value set this service publishes an order for.
///
/// One row per enum whose stated order is known to differ from the order it reaches a
/// clause in; a value set absent from this table is stated as presented, because this
/// service has shown no other order for it.
const PUBLISHED_ENUM_VALUE_SETS: &[&[&str]] = &[
    &CERTIFICATE_STATUS_VALUE_SET,
    &CERTIFICATE_TYPE_VALUE_SET,
    &SEARCH_CERTIFICATES_SORT_BY_VALUE_SET,
    &SORT_FIELD_VALUE_SET,
    &TIME_TYPE_VALUE_SET,
    &VALIDATION_METHOD_VALUE_SET,
];

/// The order this service states `presented` in, when `presented` is the value set of an
/// enum whose order it publishes ([`PUBLISHED_ENUM_VALUE_SETS`]); `None` for any other
/// value set.
///
/// Matched on the SET of values, so the member, the operation and the depth the value
/// sat at do not enter into it: one enum, one stated order.
pub(crate) fn published_order(presented: &[&str]) -> Option<&'static [&'static str]> {
    let presented: BTreeSet<&str> = presented.iter().copied().collect();
    PUBLISHED_ENUM_VALUE_SETS
        .iter()
        .copied()
        .find(|published| {
            published.len() == presented.len()
                && published.iter().all(|value| presented.contains(value))
        })
}

#[cfg(test)]
mod tests {
    //! Where each published order comes from: the fleet's derivation of the order the front
    //! door's own table of a set is walked in, applied to that enum's DECLARATION order. The
    //! rows pin both halves — that the table above is that derivation's answer, and that the
    //! answer is a re-ordering of the model's values and of nothing else.

    use super::*;

    /// `com.amazonaws.acm#CertificateStatus`, in declaration order
    /// (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateStatus")`).
    const CERTIFICATE_STATUS: &[&str] = &[
        "PENDING_VALIDATION",
        "ISSUED",
        "INACTIVE",
        "EXPIRED",
        "VALIDATION_TIMED_OUT",
        "REVOKED",
        "FAILED",
    ];

    /// `com.amazonaws.acm#CertificateType`, in declaration order.
    const CERTIFICATE_TYPE: &[&str] = &["IMPORTED", "AMAZON_ISSUED", "PRIVATE"];

    /// `com.amazonaws.acm#SearchCertificatesSortBy`, in declaration order.
    const SEARCH_CERTIFICATES_SORT_BY: &[&str] = &[
        "CREATED_AT",
        "NOT_AFTER",
        "STATUS",
        "RENEWAL_STATUS",
        "EXPORTED",
        "IN_USE",
        "NOT_BEFORE",
        "KEY_ALGORITHM",
        "TYPE",
        "CERTIFICATE_ARN",
        "COMMON_NAME",
        "REVOKED_AT",
        "RENEWAL_ELIGIBILITY",
        "ISSUED_AT",
        "MANAGED_BY",
        "EXPORT_OPTION",
        "VALIDATION_METHOD",
        "IMPORTED_AT",
        "ACME_ENDPOINT_ARN",
        "ACME_ACCOUNT_ID",
        "CERTIFICATE_KEY_PAIR_ORIGIN",
    ];

    /// `com.amazonaws.acm#SortField`, in declaration order.
    const SORT_FIELD: &[&str] = &[
        "NOT_AFTER",
        "NOT_BEFORE",
        "USAGE_COUNT",
        "SUBJECT",
        "HIGHEST_FINDING_SEVERITY",
    ];

    /// `com.amazonaws.acm#TimeType`, in declaration order.
    const TIME_TYPE: &[&str] = &["MINUTES", "HOURS", "DAYS"];

    /// `com.amazonaws.acm#ValidationMethod`, in declaration order.
    const VALIDATION_METHOD: &[&str] = &["EMAIL", "DNS", "HTTP"];

    /// Each published order, beside the declaration order it is the derived listing of.
    const DECLARED: &[(&str, &[&str], &[&str])] = &[
        (
            "CertificateStatus",
            CERTIFICATE_STATUS,
            &CERTIFICATE_STATUS_VALUE_SET,
        ),
        ("CertificateType", CERTIFICATE_TYPE, &CERTIFICATE_TYPE_VALUE_SET),
        (
            "SearchCertificatesSortBy",
            SEARCH_CERTIFICATES_SORT_BY,
            &SEARCH_CERTIFICATES_SORT_BY_VALUE_SET,
        ),
        ("SortField", SORT_FIELD, &SORT_FIELD_VALUE_SET),
        ("TimeType", TIME_TYPE, &TIME_TYPE_VALUE_SET),
        (
            "ValidationMethod",
            VALIDATION_METHOD,
            &VALIDATION_METHOD_VALUE_SET,
        ),
    ];

    /// RULE: every published order IS the fleet's derived listing of that enum's declaration
    /// order — so the table states a derivation's answer rather than a sentence copied off
    /// one refusal, and an enum added later is derived the same way.
    ///
    /// Six enums of four sizes, two of them (the certificate statuses and the certificate
    /// search's sort keys) holding values that share a bucket, so the chain direction is
    /// asserted as well as the bucket order.
    #[test]
    fn every_published_order_is_the_derived_listing_of_the_declared_values() {
        for (name, declared, published) in DECLARED {
            let derived = ::service_common::validation_message::hashed_enum_order(declared);
            assert_eq!(
                derived,
                published.to_vec(),
                "case {name:?}: expected the derived listing of the declared values, got \
                 {derived:?}"
            );
        }
    }

    /// RULE: a published order is a RE-ORDERING of the enum's values — exactly those values,
    /// once each — and is neither the declaration order nor a sort of them, which is why it
    /// cannot be read off the model.
    #[test]
    fn every_published_order_re_orders_the_declared_values() {
        for (name, declared, published) in DECLARED {
            let mut sorted_published: Vec<&str> = published.to_vec();
            let mut sorted_declared: Vec<&str> = declared.to_vec();
            sorted_published.sort_unstable();
            sorted_declared.sort_unstable();
            assert_eq!(
                sorted_published, sorted_declared,
                "case {name:?}: the published order must hold exactly the declared values, got \
                 {published:?}"
            );
            assert_ne!(
                published.to_vec(),
                declared.to_vec(),
                "case {name:?}: the published order is not the declaration order"
            );
            assert_ne!(
                published.to_vec(),
                sorted_declared,
                "case {name:?}: the published order is not a sort of the values"
            );
        }
    }

    /// RULE: a published order is found by the SET of values, so one enum is stated alike
    /// whichever order the seam that refused the request held those values in.
    #[test]
    fn a_published_order_is_found_by_the_set_of_values() {
        for (name, declared, published) in DECLARED {
            let mut sorted: Vec<&str> = declared.to_vec();
            sorted.sort_unstable();
            for presented in [declared.to_vec(), sorted, published.to_vec()] {
                let found = published_order(&presented);
                assert_eq!(
                    found,
                    Some(*published),
                    "case {name:?} presented as {presented:?}: expected the published order"
                );
            }
        }
    }
}
