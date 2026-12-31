// SPDX-License-Identifier: CC0-1.0

//! Which `KeyAlgorithm` ACM ISSUES a certificate under when it is asked to request one,
//! as opposed to the wider set a certificate may be IMPORTED under.
//!
//! "Algorithms supported for an ACM certificate request include: RSA_2048,
//! EC_prime256v1, EC_secp384r1 … Other listed algorithms are for imported certificates
//! only" (`RequestCertificateRequest$KeyAlgorithm` doc). Read the sentence verbatim with:
//!
//! ```text
//! smithy_query(query="doc", shape="com.amazonaws.acm#RequestCertificateRequest",
//!     member="KeyAlgorithm",
//!     model_path="services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json")
//! ```
//!
//! So the member's value set is what a request may NAME and this set is what ACM will
//! issue under: a request naming one of the import-only algorithms describes a
//! certificate ACM does not create, and is refused before anything is stored.
//!
//! The same three algorithms are the ones an Amazon N2 request may use
//! ([`crate::state::N2_KEY_ALGORITHMS`]), which that hierarchy's own doc sentence states
//! and which is refused under that sentence's own wording
//! ([`crate::state::amazon_n2_request_refusal`]) — this module words the refusal of the
//! PUBLIC path, where no root hierarchy and no private certificate authority is named.

/// The `KeyAlgorithm` values ACM issues a REQUESTED certificate under: "algorithms
/// supported for an ACM certificate request include: RSA_2048, EC_prime256v1,
/// EC_secp384r1" (`RequestCertificateRequest$KeyAlgorithm` doc, quoted in this module's
/// own doc).
///
/// The same three the model names as the key algorithms ACM's own PUBLIC authority issues
/// under, in the enum it declares for them
/// (`smithy_query(query="shape", shape="com.amazonaws.acm#PublicKeyAlgorithm")` ->
/// `[RSA_2048, EC_prime256v1, EC_secp384r1]`), which is the authority a request naming
/// neither a root hierarchy nor a private certificate authority is answered by.
pub const REQUESTABLE_KEY_ALGORITHMS: &[&str] = &["RSA_2048", "EC_prime256v1", "EC_secp384r1"];

/// The `KeyAlgorithm` values the model declares for the member
/// (`crate::ops::types::KEY_ALGORITHM_VALUES`) that are "for imported certificates only"
/// (same doc sentence): every declared value this service issues no requested certificate
/// under.
///
/// Read off the MODEL's own value set rather than off the service's wider one
/// ([`crate::state::KEY_ALGORITHM_VALUE_SET`], which carries the post-quantum parameter
/// sets the model is behind the wire on), because the sentence is about the algorithms
/// that member LISTS.
pub fn is_import_only_key_algorithm(key_algorithm: &str) -> bool {
    crate::ops::types::KEY_ALGORITHM_VALUES.contains(&key_algorithm)
        && !REQUESTABLE_KEY_ALGORITHMS.contains(&key_algorithm)
}

/// The key algorithms ACM withholds PER ACCOUNT rather than per Region: the refusal of a
/// request naming one states the caller's own account as the scope it is not offered in,
/// where every other withheld algorithm's refusal states the caller's Region
/// ([`unrequestable_key_algorithm_message`]). Recorded behaviour, as the whole sentence is.
pub const ACCOUNT_SCOPED_KEY_ALGORITHMS: &[&str] = &["RSA_4096"];

/// The sentence that refuses a PUBLIC certificate request naming a key algorithm ACM
/// issues no requested certificate under ([`is_import_only_key_algorithm`]).
///
/// ACM reads such a value as an algorithm it does not offer where the request was made
/// rather than as a value outside a set, so the refusal states the algorithm the request
/// asked for and the scope it is not offered in. Both come from the request: the algorithm
/// is its own, and the scope is the one the algorithm is withheld at — the caller's account
/// for an algorithm ACM withholds per account ([`ACCOUNT_SCOPED_KEY_ALGORITHMS`]) and the
/// Region the caller signed for otherwise.
pub fn unrequestable_key_algorithm_message(key_algorithm: &str, scope: &str) -> String {
    format!("Encryption Algorithm {key_algorithm} is not supported in {scope} region")
}

/// The scope the refusal of `key_algorithm` names, for a caller in `region` whose account
/// is `account_id` ([`unrequestable_key_algorithm_message`]).
pub fn withheld_key_algorithm_scope<'a>(
    key_algorithm: &str,
    region: &'a str,
    account_id: &'a str,
) -> &'a str {
    if ACCOUNT_SCOPED_KEY_ALGORITHMS.contains(&key_algorithm) {
        account_id
    } else {
        region
    }
}

/// The sentence that refuses a certificate request whose `KeyAlgorithm` is one ACM issues
/// no requested certificate under, or `None` for a request it issues one for.
///
/// Only the PUBLIC path is held to it. A request naming a `CertificateAuthorityArn` is
/// issued by THAT authority, whose own key pair decides which algorithm family a
/// certificate may be signed in ("the specified signing algorithm family (RSA or ECDSA)
/// must match the algorithm family of the CA's secret key", same doc), so the set ACM's
/// own public authority issues under does not bound it; a request naming a
/// `RootHierarchyType` is held to the Amazon N2 sentence instead
/// ([`crate::state::amazon_n2_request_refusal`]), which words the same restriction for
/// that hierarchy.
pub fn requested_key_algorithm_refusal(
    root_hierarchy_type: Option<&str>,
    certificate_authority_arn: Option<&str>,
    key_algorithm: &str,
    region: &str,
    account_id: &str,
) -> Option<String> {
    if root_hierarchy_type.is_some() || certificate_authority_arn.is_some() {
        return None;
    }
    is_import_only_key_algorithm(key_algorithm).then(|| {
        unrequestable_key_algorithm_message(
            key_algorithm,
            withheld_key_algorithm_scope(key_algorithm, region, account_id),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the algorithms a requested certificate is issued under are the three the
    /// member's doc names, and every OTHER value that member declares is import-only.
    #[test]
    fn every_declared_algorithm_outside_the_requestable_three_is_import_only() {
        for algorithm in crate::ops::types::KEY_ALGORITHM_VALUES {
            let requestable = REQUESTABLE_KEY_ALGORITHMS.contains(algorithm);
            assert_eq!(
                is_import_only_key_algorithm(algorithm),
                !requestable,
                "case {algorithm}: expected import-only to be {}, got {}",
                !requestable,
                is_import_only_key_algorithm(algorithm)
            );
        }
        // A value the member does not declare is not one of the algorithms the sentence
        // speaks of, so it is not refused by this rule.
        for outside in ["ML_DSA_44", "ML_DSA_65", "ML_DSA_87"] {
            assert!(
                !is_import_only_key_algorithm(outside),
                "case {outside}: a value the member does not declare is not import-only"
            );
        }
    }

    /// RULE: only the public path is held to the requestable set — a private authority's
    /// request and an Amazon N2 one are judged elsewhere.
    #[test]
    fn only_a_public_request_is_refused_for_an_import_only_algorithm() {
        let region = "us-west-2";
        let account = "000000000000";
        assert_eq!(
            requested_key_algorithm_refusal(None, None, "RSA_3072", region, account),
            Some(unrequestable_key_algorithm_message("RSA_3072", region)),
            "a public request naming an import-only algorithm is refused"
        );
        assert_eq!(
            requested_key_algorithm_refusal(None, None, "RSA_2048", region, account),
            None,
            "a public request naming a requestable algorithm is not refused"
        );
        assert_eq!(
            requested_key_algorithm_refusal(
                None,
                Some("arn:aws:acm-pca:us-west-2:000000000000:certificate-authority/ca"),
                "RSA_4096",
                region,
                account
            ),
            None,
            "a private authority's request is not held to the public set"
        );
        assert_eq!(
            requested_key_algorithm_refusal(
                Some(crate::state::ROOT_HIERARCHY_TYPE_N2_AMAZON_MANAGED),
                None,
                "RSA_4096",
                region,
                account
            ),
            None,
            "an Amazon N2 request is refused under its own hierarchy's sentence"
        );
    }

    /// RULE: the scope the refusal names is the scope the algorithm is withheld at — the
    /// caller's account for an algorithm ACM withholds per account, and the Region the
    /// caller signed for for every other one.
    #[test]
    fn the_scope_named_is_the_one_the_algorithm_is_withheld_at() {
        let region = "eu-west-1";
        let account = "000000000000";
        for algorithm in crate::ops::types::KEY_ALGORITHM_VALUES {
            let expected = if ACCOUNT_SCOPED_KEY_ALGORITHMS.contains(algorithm) {
                account
            } else {
                region
            };
            assert_eq!(
                withheld_key_algorithm_scope(algorithm, region, account),
                expected,
                "case {algorithm}: expected the scope {expected}"
            );
        }
    }
}
