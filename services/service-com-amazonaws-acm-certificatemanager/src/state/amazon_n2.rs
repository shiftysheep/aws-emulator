// SPDX-License-Identifier: CC0-1.0

//! Amazon N2 certificates: the ROOT HIERARCHY ACM issues one from, and the Extended
//! Key Usage profile it carries.
//!
//! "If you omit this parameter, ACM issues a standard public certificate"
//! (`RequestCertificateRequest$RootHierarchyType` doc), so the root hierarchy a
//! request named is what makes the certificate it creates an Amazon N2 one — and the
//! two members such a certificate reports "exist only for Amazon N2 certificates"
//! (`CertificateDetail$RootHierarchyType` / `$CertificateUsage` docs), which is why
//! each is stored as an option on the record and reported exactly where the record
//! carries it.
//!
//! Everything a root hierarchy decides about the certificate lives here: the
//! parameters a request may combine with it, the `CertificateUsage` the certificate
//! ends up with, the validity window its issuance opens, and the key purposes its
//! Extended Key Usage extension asserts.

use super::*;

/// `RootHierarchyType` of "an Amazon N2 certificate that chains to an Amazon N2 root"
/// (`RootHierarchyType` doc).
pub const ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED: &str = "N2_AMAZON_MANAGED";

/// `RootHierarchyType` of "an Amazon N2 certificate that chains to an Amazon N2 root
/// cross-signed by Starfield G2" (`RootHierarchyType` doc).
pub const ROOT_HIERARCHY_TYPE_N2_SFG2_AMAZON_MANAGED: &str = "N2_SFG2_AMAZON_MANAGED";

/// `CertificateUsage` of an Amazon N2 certificate whose request named none: "Default:
/// CLIENT_AND_SERVER_AUTH" (`RequestCertificateRequest$CertificateUsage` doc), which
/// "authenticates both the client and the server" and is "valid for both N2 root
/// hierarchy types".
pub const DEFAULT_CERTIFICATE_USAGE: &str = "CLIENT_AND_SERVER_AUTH";

/// `CertificateUsage` that "authenticates only the client" and is "valid only for
/// N2_AMAZON_MANAGED" (`RequestCertificateRequest$CertificateUsage` doc).
pub const CERTIFICATE_USAGE_CLIENT_AUTH_ONLY: &str = "CLIENT_AUTH_ONLY";

/// `CertificateUsage` that authenticates only the server: a profile the member ADMITS and
/// that ACM issues no Amazon N2 certificate under, no root hierarchy being documented as
/// valid for it ([`ISSUED_CERTIFICATE_USAGE_PROFILES`]). Recorded behaviour, and the reason a
/// value set and the profiles a hierarchy is issued under are two different readings of this
/// member.
pub const CERTIFICATE_USAGE_SERVER_AUTH_ONLY: &str = "SERVER_AUTH_ONLY";

/// Every `CertificateUsage` the member ADMITS, in the order this service states the set in
/// when it refuses a value outside it.
///
/// The SERVICE's value set, not this model's: ACM admits the server-authentication profile
/// beside the two the on-disk `CertificateUsage` enum declares
/// (`CERTIFICATE_USAGE_VALUES` in `ops::types`), which is behind the wire. Where the model
/// and the values the service really takes disagree, the service's are the contract — the
/// same reading [`crate::state::KEY_ALGORITHM_VALUE_SET`] is carried under — so the member
/// is held to THIS set and states it when it refuses, which is how a caller discovers the
/// profiles there are.
///
/// Admitting a value is not issuing a certificate under it: WHICH root hierarchy each profile
/// is valid for is a separate reading of the member
/// ([`ISSUED_CERTIFICATE_USAGE_PROFILES`]), exactly as the root hierarchies ACM issues from
/// are a separate reading of theirs ([`ISSUABLE_ROOT_HIERARCHY_TYPES`]).
///
/// The ORDER is ACM's own, the one its refusals list the set in: neither the model's
/// declaration order nor a sort of the values, and the one the fleet's derivation of the
/// front door's own table gives for these three values (asserted in the tests below).
pub const CERTIFICATE_USAGE_VALUE_SET: [&str; 3] = [
    CERTIFICATE_USAGE_SERVER_AUTH_ONLY,
    DEFAULT_CERTIFICATE_USAGE,
    CERTIFICATE_USAGE_CLIENT_AUTH_ONLY,
];

/// The `KeyAlgorithm` values an Amazon N2 certificate request may name: "algorithms
/// supported for an N2 certificate request include: RSA_2048, EC_prime256v1,
/// EC_secp384r1" (`RequestCertificateRequest$RootHierarchyType` doc). Read the sentence
/// verbatim with:
///
/// ```text
/// smithy_query(query="doc", shape="com.amazonaws.acm#RequestCertificateRequest",
///     member="RootHierarchyType",
///     model_path="services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json")
/// ```
pub const N2_KEY_ALGORITHMS: &[&str] = &["RSA_2048", "EC_prime256v1", "EC_secp384r1"];

/// The one `ValidationMethod` an Amazon N2 certificate request may name: "an Amazon N2
/// certificate request must specify a ValidationMethod of DNS"
/// (`RequestCertificateRequest$RootHierarchyType` doc).
pub const N2_VALIDATION_METHOD: &str = VALIDATION_METHOD_DNS;

/// How long an Amazon N2 certificate that chains to an Amazon N2 root cross-signed by
/// Starfield G2 is valid for.
///
/// A DOCUMENTED span, not a chosen one: for `N2_SFG2_AMAZON_MANAGED` "the maximum
/// validity period, which is also the default, is 98 days"
/// (`RequestCertificateRequest$RootHierarchyType` doc). The other root hierarchy's
/// documented maximum and default is 395 days, which is the span every other
/// certificate ACM issues here carries ([`CERTIFICATE_VALIDITY`]).
pub const N2_SFG2_CERTIFICATE_VALIDITY: Duration = Duration::from_secs(98 * 24 * 60 * 60);

/// The key purposes the Extended Key Usage extension of a certificate whose
/// `CertificateUsage` is [`CERTIFICATE_USAGE_CLIENT_AUTH_ONLY`] asserts: client
/// authentication alone, since that profile "authenticates only the client"
/// (`RequestCertificateRequest$CertificateUsage` doc).
pub const CLIENT_AUTH_ONLY_EXTENDED_KEY_USAGE_OIDS: &[&str] =
    &[EXTENDED_KEY_USAGE_OID_CLIENT_AUTH];

impl Certificate {
    /// Whether this record is an Amazon N2 certificate: one ACM issued from an N2 root
    /// hierarchy, which is what a request naming a `RootHierarchyType` asks for — and
    /// so the condition under which the members that "exist only for Amazon N2
    /// certificates" are reported at all.
    pub fn is_amazon_n2(&self) -> bool {
        self.root_hierarchy_type.is_some()
    }

    /// The span between the `NotBefore` and the `NotAfter` of this certificate once ACM
    /// issues it, which the root hierarchy it is issued from decides: 98 days for a
    /// certificate chaining to the cross-signed Amazon N2 root
    /// ([`N2_SFG2_CERTIFICATE_VALIDITY`]) and the 395 days every other certificate ACM
    /// issues carries ([`CERTIFICATE_VALIDITY`]).
    pub(super) fn issued_validity(&self) -> Duration {
        if self.root_hierarchy_type.as_deref() == Some(ROOT_HIERARCHY_TYPE_N2_SFG2_AMAZON_MANAGED) {
            N2_SFG2_CERTIFICATE_VALIDITY
        } else {
            CERTIFICATE_VALIDITY
        }
    }

    /// The key purposes this certificate's Extended Key Usage extension asserts once
    /// ACM has issued it.
    ///
    /// `CertificateUsage` IS "the Extended Key Usage profile of the certificate"
    /// (`CertificateDetail$CertificateUsage` doc), so a certificate whose profile
    /// authenticates only the client asserts client authentication alone; every other
    /// certificate this service issues is a TLS server certificate and asserts both
    /// purposes ([`ISSUED_EXTENDED_KEY_USAGE_OIDS`]).
    pub(super) fn issued_extended_key_usage_oids(&self) -> &'static [&'static str] {
        if self.certificate_usage.as_deref() == Some(CERTIFICATE_USAGE_CLIENT_AUTH_ONLY) {
            CLIENT_AUTH_ONLY_EXTENDED_KEY_USAGE_OIDS
        } else {
            ISSUED_EXTENDED_KEY_USAGE_OIDS
        }
    }
}

/// The `CertificateUsage` the certificate a request creates carries: the profile the
/// request named, the documented default for one that named none, and NOTHING for a
/// request that asked for no Amazon N2 root hierarchy — "this value exists only for
/// Amazon N2 certificates" (`CertificateDetail$CertificateUsage` doc).
pub fn requested_certificate_usage(
    root_hierarchy_type: Option<&str>,
    certificate_usage: Option<&str>,
) -> Option<String> {
    root_hierarchy_type.map(|_| {
        certificate_usage
            .unwrap_or(DEFAULT_CERTIFICATE_USAGE)
            .to_string()
    })
}

/// The root hierarchies ACM ISSUES a certificate from: the two the model declares, which
/// are the only values a request may ask a certificate to chain to
/// (`RootHierarchyType` doc). A root hierarchy ACM knows but issues no certificate from
/// is refused for THAT ([`unissuable_root_hierarchy_message`]) rather than for being
/// outside a value set.
pub const ISSUABLE_ROOT_HIERARCHY_TYPES: &[&str] = &[
    ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED,
    ROOT_HIERARCHY_TYPE_N2_SFG2_AMAZON_MANAGED,
];

/// The sentence that refuses a request naming a root hierarchy ACM issues no certificate
/// from ([`ISSUABLE_ROOT_HIERARCHY_TYPES`]).
///
/// ACM reads a root hierarchy beyond the issuance set as a NAMED hierarchy it will not
/// issue from rather than as a value outside a set, so the refusal states the issuance
/// rule and the hierarchy the request asked for — the one part of the sentence that comes
/// from the request.
pub fn unissuable_root_hierarchy_message(root_hierarchy_type: &str) -> String {
    format!("Root hierarchy type {root_hierarchy_type} is not supported for certificate issuance.")
}

/// The sentence that refuses an Amazon N2 certificate request whose `KeyAlgorithm` is
/// outside the algorithms that hierarchy is issued under ([`N2_KEY_ALGORITHMS`]).
///
/// ACM states the PAIRING the request asked for — the algorithm it named and the root
/// hierarchy it named it for — rather than the set it had to be drawn from, so a caller
/// reads back which of its own two values the refusal is about. Both come from the
/// request; nothing else in the sentence does.
pub fn n2_key_algorithm_message(key_algorithm: &str, root_hierarchy_type: &str) -> String {
    format!(
        "Key algorithm {key_algorithm} is not supported for root hierarchy type \
         {root_hierarchy_type}."
    )
}

/// The Extended Key Usage profiles ACM ISSUES a certificate under, each beside the root
/// hierarchies it is documented as valid for.
///
/// "`CLIENT_AND_SERVER_AUTH` authenticates both the client and the server. Valid for both N2
/// root hierarchy types. `CLIENT_AUTH_ONLY` authenticates only the client. Valid only for
/// `N2_AMAZON_MANAGED`" (`RequestCertificateRequest$CertificateUsage` doc): WHICH hierarchy a
/// profile may be named for is documented per profile, so the pairing is read from this
/// table. A profile the member admits but no hierarchy is documented for
/// ([`CERTIFICATE_USAGE_SERVER_AUTH_ONLY`]) has no row, so it is a profile ACM issues nothing
/// under — refused for THAT ([`unissued_certificate_usage_message`]) rather than for being
/// outside a value set ([`CERTIFICATE_USAGE_VALUE_SET`]), the same reading a root hierarchy
/// outside the issuance set is given ([`ISSUABLE_ROOT_HIERARCHY_TYPES`]).
pub const ISSUED_CERTIFICATE_USAGE_PROFILES: &[(&str, &[&str])] = &[
    (DEFAULT_CERTIFICATE_USAGE, ISSUABLE_ROOT_HIERARCHY_TYPES),
    (
        CERTIFICATE_USAGE_CLIENT_AUTH_ONLY,
        &[ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED],
    ),
];

/// Whether ACM issues a certificate under the profile `certificate_usage` from the root
/// hierarchy `root_hierarchy_type` ([`ISSUED_CERTIFICATE_USAGE_PROFILES`]).
pub fn issues_certificate_usage(certificate_usage: &str, root_hierarchy_type: &str) -> bool {
    ISSUED_CERTIFICATE_USAGE_PROFILES
        .iter()
        .any(|(profile, hierarchies)| {
            *profile == certificate_usage && hierarchies.contains(&root_hierarchy_type)
        })
}

/// The sentence that refuses a request pairing an Extended Key Usage profile with a root
/// hierarchy ACM does not issue that profile from ([`issues_certificate_usage`]).
///
/// ACM states the PAIRING the request asked for — the profile it named and the hierarchy it
/// named it for — rather than the set either had to be drawn from, exactly as the key
/// algorithm's own pairing sentence does ([`n2_key_algorithm_message`]). Both come from the
/// request; nothing else in the sentence does.
pub fn unissued_certificate_usage_message(
    certificate_usage: &str,
    root_hierarchy_type: &str,
) -> String {
    format!(
        "Certificate usage {certificate_usage} is not supported for root hierarchy type \
         {root_hierarchy_type}."
    )
}

/// The sentence that refuses a certificate request whose Amazon N2 parameters are
/// outside the rules those parameters are documented under, or `None` when the request
/// satisfies every one of them.
///
/// Five rules, in the order a reader of the request meets them:
///
/// * "You cannot specify RootHierarchyType together with CertificateAuthorityArn"
///   (`RequestCertificateRequest$RootHierarchyType` doc) — a private authority's
///   certificate chains to that authority, not to an Amazon N2 root.
/// * "You can specify [CertificateUsage] only when RootHierarchyType is
///   N2_AMAZON_MANAGED or N2_SFG2_AMAZON_MANAGED. If you specify CertificateUsage
///   with any other root hierarchy type, or without RootHierarchyType, the request
///   fails" (`$CertificateUsage` doc): the profile belongs to an Amazon N2 certificate,
///   so there is nothing for it to be the profile of otherwise.
/// * A root hierarchy outside the issuance set is not issued from
///   ([`unissuable_root_hierarchy_message`]).
/// * A usage profile is issued only from the root hierarchies it is documented as valid
///   for — `CLIENT_AUTH_ONLY` "only for N2_AMAZON_MANAGED" (`$CertificateUsage` doc),
///   and a profile the member admits with no documented hierarchy at all from none
///   ([`ISSUED_CERTIFICATE_USAGE_PROFILES`]) — so every other pairing of a profile with a
///   hierarchy is one ACM does not issue
///   ([`unissued_certificate_usage_message`]).
/// * "An Amazon N2 certificate request must specify a ValidationMethod of DNS", and the
///   algorithms "supported for an N2 certificate request" are
///   [`N2_KEY_ALGORITHMS`] (`$RootHierarchyType` doc). Both are read against the
///   values the request RESOLVED to — the method and algorithm the certificate would be
///   created with, defaults included — so a request that reaches a value by omission is
///   held to the same rule as one that named it.
///
/// A sentence about a PAIRING of members states the values the request paired, taken
/// verbatim from it, so a caller reads back which combination it asked for; a sentence
/// about the presence of two members alone states neither, there being no value either
/// member could have that the rule would admit.
pub fn amazon_n2_request_refusal(
    root_hierarchy_type: Option<&str>,
    certificate_usage: Option<&str>,
    certificate_authority_arn: Option<&str>,
    validation_method: &str,
    key_algorithm: &str,
) -> Option<String> {
    if root_hierarchy_type.is_some() && certificate_authority_arn.is_some() {
        return Some(
            "A root hierarchy type cannot be combined with a certificate authority ARN."
                .to_string(),
        );
    }
    let Some(root_hierarchy_type) = root_hierarchy_type else {
        return certificate_usage.map(|certificate_usage| {
            format!("Certificate usage {certificate_usage} requires an N2 root hierarchy type.")
        });
    };
    if !ISSUABLE_ROOT_HIERARCHY_TYPES.contains(&root_hierarchy_type) {
        return Some(unissuable_root_hierarchy_message(root_hierarchy_type));
    }
    if let Some(certificate_usage) = certificate_usage {
        if !issues_certificate_usage(certificate_usage, root_hierarchy_type) {
            return Some(unissued_certificate_usage_message(
                certificate_usage,
                root_hierarchy_type,
            ));
        }
    }
    if validation_method != N2_VALIDATION_METHOD {
        return Some(format!(
            "An Amazon N2 certificate request must specify a ValidationMethod of \
             {N2_VALIDATION_METHOD}."
        ));
    }
    if !N2_KEY_ALGORITHMS.contains(&key_algorithm) {
        return Some(n2_key_algorithm_message(key_algorithm, root_hierarchy_type));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the order this service states the `CertificateUsage` set in IS the fleet's
    /// derived listing of those values — the order the table in front of these services
    /// holds them in — so the set is a derivation's answer rather than a sentence copied
    /// off one refusal, and it is stated alike whichever order a seam held the values in.
    #[test]
    fn the_stated_certificate_usage_set_is_the_derived_listing_of_its_values() {
        // Every order a seam could hold the values in: the model's declaration order with
        // the profile it does not declare appended, and that order reversed.
        let orders: &[&[&str]] = &[
            &[
                "CLIENT_AND_SERVER_AUTH",
                "CLIENT_AUTH_ONLY",
                "SERVER_AUTH_ONLY",
            ],
            &[
                "SERVER_AUTH_ONLY",
                "CLIENT_AUTH_ONLY",
                "CLIENT_AND_SERVER_AUTH",
            ],
        ];
        for held in orders {
            let derived = ::service_common::validation_message::hashed_enum_order(held);
            assert_eq!(
                derived,
                CERTIFICATE_USAGE_VALUE_SET.to_vec(),
                "case {held:?}: expected the derived listing of the values, got {derived:?}"
            );
        }
    }

    /// RULE: the set this service accepts holds every value the MODEL declares beside the
    /// profile the model is behind the wire on, each once — so a value the model declares
    /// cannot be dropped from it.
    #[test]
    fn the_stated_certificate_usage_set_holds_the_modelled_values_and_the_unmodelled_one() {
        for modelled in crate::ops::types::CERTIFICATE_USAGE_VALUES {
            assert!(
                CERTIFICATE_USAGE_VALUE_SET.contains(modelled),
                "case {modelled:?}: a modelled profile must be admitted"
            );
        }
        assert!(
            CERTIFICATE_USAGE_VALUE_SET.contains(&CERTIFICATE_USAGE_SERVER_AUTH_ONLY),
            "the profile the model does not declare must be admitted too"
        );
        let mut sorted = CERTIFICATE_USAGE_VALUE_SET.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            CERTIFICATE_USAGE_VALUE_SET.len(),
            "the stated set lists each value once, got {CERTIFICATE_USAGE_VALUE_SET:?}"
        );
    }

    /// RULE: the set a refusal states and the profiles a root hierarchy is ISSUED under are
    /// two readings of this member — every profile the service admits is in the set, and only
    /// a profile documented for a hierarchy is issued from it, so a profile with no
    /// documented hierarchy is refused under each of them.
    #[test]
    fn a_profile_is_issued_only_from_the_hierarchies_it_is_documented_for() {
        // (the profile, the hierarchy, whether ACM issues that pairing)
        let rows: &[(&str, &str, bool)] = &[
            (
                DEFAULT_CERTIFICATE_USAGE,
                ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED,
                true,
            ),
            (
                DEFAULT_CERTIFICATE_USAGE,
                ROOT_HIERARCHY_TYPE_N2_SFG2_AMAZON_MANAGED,
                true,
            ),
            (
                CERTIFICATE_USAGE_CLIENT_AUTH_ONLY,
                ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED,
                true,
            ),
            (
                CERTIFICATE_USAGE_CLIENT_AUTH_ONLY,
                ROOT_HIERARCHY_TYPE_N2_SFG2_AMAZON_MANAGED,
                false,
            ),
            (
                CERTIFICATE_USAGE_SERVER_AUTH_ONLY,
                ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED,
                false,
            ),
            (
                CERTIFICATE_USAGE_SERVER_AUTH_ONLY,
                ROOT_HIERARCHY_TYPE_N2_SFG2_AMAZON_MANAGED,
                false,
            ),
        ];
        for (profile, hierarchy, issued) in rows {
            assert!(
                CERTIFICATE_USAGE_VALUE_SET.contains(profile),
                "case {profile:?}: every profile of the table is inside the stated set"
            );
            let actual = issues_certificate_usage(profile, hierarchy);
            assert_eq!(
                actual, *issued,
                "case {profile:?} under {hierarchy:?}: expected issued={issued}, got {actual}"
            );
            let refusal = amazon_n2_request_refusal(
                Some(hierarchy),
                Some(profile),
                None,
                N2_VALIDATION_METHOD,
                N2_KEY_ALGORITHMS[0],
            );
            let expected = (!issued).then(|| unissued_certificate_usage_message(profile, hierarchy));
            assert_eq!(
                refusal, expected,
                "case {profile:?} under {hierarchy:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }
}
