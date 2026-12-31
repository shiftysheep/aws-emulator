// SPDX-License-Identifier: CC0-1.0

//! WHICH key specs a refusal of a key-spec member lists, and in WHICH order, driven
//! end-to-end over the awsJson1_1 wire.
//!
//! # The rule under test
//!
//! A value outside the set a key-spec member admits is refused `400 ValidationException`
//! with one clause whose bracketed list is FIXED text of the requirement: the key-spec
//! CATALOGUE the front door publishes, listed in one stable service-defined order with
//! nothing taken from the request, identically at every member that names a key spec and in
//! every operation that carries one (`crate::service::enum_value_sets`). The catalogue is
//! narrower than the member's target shape, and WHICH values the member ADMITS is still the
//! model's own: a spec the catalogue does not list is accepted and the key it mints reads
//! back carrying it.
//!
//! The rows differ along what the rule generalises over: the operation and member the clause
//! is stated at, the form of the rejected value (a near miss of a listed spec, another
//! enum's value, a spec of the shape the catalogue does not list, a listed spec in the wrong
//! case), and — for the admission half — each of the three specs the catalogue leaves out.
//!
//! The catalogue's membership is the model's `KeySpec` declaration
//! (`smithy_query(query="shape", shape="KeySpec")`) without the post-quantum `ML_KEM_*`
//! specs; the member it is stated at is `CreateKey$KeySpec`, which targets that shape, and
//! `GenerateDataKey$KeySpec`, which the front door holds to the same catalogue.

use serde_json::{json, Value};

use super::enum_value_set_listing::{outside_the_value_set, stated_listing};
use super::harness::{call, create_key, describe, error_code, error_message, text, REGION};

/// The key specs a clause lists, in the order it lists them: the model's `KeySpec`
/// declaration order with the Edwards curve beside the other elliptic-curve specs, and
/// without the three `ML_KEM_*` specs the catalogue does not publish.
const CATALOGUE: &[&str] = &[
    "RSA_2048",
    "RSA_3072",
    "RSA_4096",
    "ECC_NIST_P256",
    "ECC_NIST_P384",
    "ECC_NIST_P521",
    "ECC_SECG_P256K1",
    "ECC_NIST_EDWARDS25519",
    "SYMMETRIC_DEFAULT",
    "HMAC_224",
    "HMAC_256",
    "HMAC_384",
    "HMAC_512",
    "SM2",
    "ML_DSA_44",
    "ML_DSA_65",
    "ML_DSA_87",
];

/// The specs the model declares on `CreateKey$KeySpec` that the catalogue does not list,
/// each of which the member still ADMITS. Their `KeyUsage` is `ENCAPSULATE_DECAPSULATE`,
/// the one usage a key-encapsulation spec carries.
const UNLISTED_BUT_ADMITTED: &[&str] = &["ML_KEM_512", "ML_KEM_768", "ML_KEM_1024"];

/// A value outside a key-spec member's set earns the published catalogue, in the catalogue's
/// own order, whichever value was submitted and whichever member carried it.
#[tokio::test]
async fn a_key_spec_outside_the_set_is_refused_with_the_published_catalogue() {
    let router = super::harness::router();
    let key = create_key(&router, &json!({"Description": "key spec listings"})).await;
    let key_id = text("setup", &key, "KeyId");

    // (case, the operation, the request, the member the clause is stated at, the value)
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a near miss of a listed spec",
            "CreateKey",
            json!({"KeySpec": "SYMMETRIC_DEFAULTS"}),
            "keySpec",
            "SYMMETRIC_DEFAULTS",
        ),
        (
            "a listed spec spelled in lower case",
            "CreateKey",
            json!({"KeySpec": "rsa_2048"}),
            "keySpec",
            "rsa_2048",
        ),
        (
            "a value of another enumerated type",
            "CreateKey",
            json!({"KeySpec": "AES_256"}),
            "keySpec",
            "AES_256",
        ),
        (
            "a key length no spec names",
            "CreateKey",
            json!({"KeySpec": "RSA_1024"}),
            "keySpec",
            "RSA_1024",
        ),
        (
            // The same catalogue at the member a DATA key's spec is named by, which the
            // model points at a shape of two symmetric lengths.
            "a data key's spec, which the same catalogue is published for",
            "GenerateDataKey",
            json!({"KeyId": key_id, "KeySpec": "AES_512"}),
            "keySpec",
            "AES_512",
        ),
    ];

    for (case, operation, request, member, value) in rows {
        let (status, payload) = call(&router, REGION, operation, &request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {payload}"
        );
        let expected = outside_the_value_set(member, value, CATALOGUE);
        assert_eq!(
            error_message(&payload),
            expected,
            "case {case:?}: expected {expected:?}, got {payload}"
        );
    }
}

/// The listing is fixed text of the requirement, so the same request earns the same order
/// every time it is made rather than one the run decides.
#[tokio::test]
async fn the_listing_is_the_same_on_every_call() {
    let router = super::harness::router();

    let mut seen: Vec<Vec<String>> = Vec::new();
    for attempt in 0..4 {
        let (_, payload) = call(
            &router,
            REGION,
            "CreateKey",
            &json!({"KeySpec": "SYMMETRIC_DEFAULTS"}),
        )
        .await;
        let message = error_message(&payload);
        let listed = stated_listing(&message)
            .unwrap_or_else(|| panic!("case attempt {attempt}: expected a value set, got {message:?}"));
        let expected: Vec<String> = CATALOGUE.iter().map(|spec| (*spec).to_string()).collect();
        assert_eq!(
            listed, expected,
            "case attempt {attempt}: expected {expected:?}, got {listed:?}"
        );
        seen.push(listed);
    }
    assert!(
        seen.windows(2).all(|pair| pair[0] == pair[1]),
        "expected one stable listing on every call, got {seen:?}"
    );
}

/// The catalogue decides only what a refusal SAYS: each spec it leaves out is still admitted
/// by the member, and the key it mints reports that spec back through `DescribeKey`.
#[tokio::test]
async fn a_spec_the_catalogue_leaves_out_is_still_admitted() {
    let router = super::harness::router();

    for spec in UNLISTED_BUT_ADMITTED {
        assert!(
            !CATALOGUE.contains(spec),
            "case {spec:?}: this row is about a spec the catalogue leaves out"
        );
        let metadata = create_key(
            &router,
            &json!({"Description": "an admitted spec", "KeySpec": spec,
                    "KeyUsage": "ENCAPSULATE_DECAPSULATE"}),
        )
        .await;
        assert_eq!(
            text(spec, &metadata, "KeySpec"),
            (*spec).to_string(),
            "case {spec:?}: expected the key to carry the spec it was created with, got \
             {metadata}"
        );
        let key_id = text(spec, &metadata, "KeyId");
        let read_back = describe(&router, &key_id).await;
        assert_eq!(
            text(spec, &read_back, "KeySpec"),
            (*spec).to_string(),
            "case {spec:?}: expected the described key to carry that spec, got {read_back}"
        );
    }
}
