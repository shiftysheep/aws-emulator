// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `KeyId`/`EncryptionAlgorithm` PARAMETER-COMBINATION rule the
//! operations that open a ciphertext apply, driven over the wire through the shared
//! [`super::harness`].
//!
//! The rule under test: the key identifier of such an operation is optional only because a
//! ciphertext a SYMMETRIC key sealed names its own key — "this parameter is required only
//! when the ciphertext was encrypted under an asymmetric KMS key"
//! (`smithy_query(query="doc",shape="DecryptRequest",member="KeyId")`, which
//! `ReEncryptRequest$SourceKeyId` repeats) — and the algorithm member is what says the
//! ciphertext was one: "SYMMETRIC_DEFAULT … the only supported algorithm that is valid for
//! symmetric encryption KMS keys"
//! (`smithy_query(query="doc",shape="DecryptRequest",member="EncryptionAlgorithm")`). So a
//! request naming any OTHER algorithm must name the key, and because that is decided from
//! the request alone it is decided BEFORE the ciphertext is examined at all: such a request
//! is refused `ValidationException` whatever bytes it carries, while a request naming
//! neither member — or naming the symmetric default — is well formed and has its ciphertext
//! read.
//!
//! The rows span what the rule generalises over: every value of `EncryptionAlgorithmSpec`
//! (`smithy_query(query="shape",shape="EncryptionAlgorithmSpec")`), both operations that
//! take the pair, and the ciphertext the request carries — a blob an asymmetric key really
//! produced, a symmetric envelope, bytes that are no ciphertext of this service at all, and
//! no blob at all.

use serde_json::{json, Value};

use super::harness::{b64, call, create_key, error_code, error_message, ok, text, REGION};

/// The asymmetric encryption algorithms, which are every `EncryptionAlgorithmSpec` value
/// other than the symmetric default
/// (`smithy_query(query="shape",shape="EncryptionAlgorithmSpec")`).
const ASYMMETRIC_ALGORITHMS: [&str; 3] = ["RSAES_OAEP_SHA_1", "RSAES_OAEP_SHA_256", "SM2PKE"];

/// The algorithm a symmetric encryption KMS key uses, which is the value the member
/// defaults to.
const SYMMETRIC_DEFAULT: &str = "SYMMETRIC_DEFAULT";

/// How KMS refuses a request that names an encryption algorithm and no key: fixed text
/// naming the member that had to carry one.
fn must_not_be_null(member: &str) -> String {
    format!("{member} must not be null")
}

/// A ciphertext of `plaintext` under `key_id`, sealed with `algorithm` when one is given.
async fn sealed(
    router: &smithy_server_runtime::MultiServiceRouter,
    key_id: &str,
    algorithm: Option<&str>,
    plaintext: &[u8],
) -> Value {
    let mut request = json!({"KeyId": key_id, "Plaintext": b64(plaintext)});
    if let Some(algorithm) = algorithm {
        request["EncryptionAlgorithm"] = json!(algorithm);
    }
    ok(router, "Encrypt", &request).await["CiphertextBlob"].clone()
}

/// A request naming a non-default encryption algorithm and no key identifier is refused as
/// the malformed request it is — on `Decrypt` and on `ReEncrypt`, whatever ciphertext it
/// carries, because the pair is judged before any blob is read.
#[tokio::test]
async fn a_non_default_algorithm_without_a_key_identifier_is_refused() {
    let (router, rsa_metadata, symmetric_metadata) = router_with_keys().await;
    let rsa = text("setup", &rsa_metadata, "Arn");
    let symmetric = text("setup", &symmetric_metadata, "KeyId");

    // The ciphertexts a row can carry: one the asymmetric key really produced, one the
    // symmetric key sealed, bytes that are no ciphertext of this service, and none at all.
    let asymmetric_blob = sealed(
        &router,
        &rsa,
        Some("RSAES_OAEP_SHA_256"),
        b"combination rule",
    )
    .await;
    let symmetric_blob = sealed(&router, &symmetric, None, b"combination rule").await;
    let blobs: [(&str, Value); 4] = [
        ("a ciphertext the asymmetric key produced", asymmetric_blob),
        ("a ciphertext the symmetric key sealed", symmetric_blob),
        ("bytes that are no ciphertext at all", json!(b64(b"not a ciphertext"))),
        ("no ciphertext at all", Value::Null),
    ];

    // Rows: the operation, its key-identifier member and its algorithm member.
    let operations: [(&str, &str, &str); 2] = [
        ("Decrypt", "KeyId", "EncryptionAlgorithm"),
        ("ReEncrypt", "SourceKeyId", "SourceEncryptionAlgorithm"),
    ];

    for (operation, key_member, algorithm_member) in operations {
        for algorithm in ASYMMETRIC_ALGORITHMS {
            for (blob_case, blob) in &blobs {
                let case = format!("{operation} with {algorithm} and {blob_case}");
                let mut request = json!({algorithm_member: algorithm});
                if !blob.is_null() {
                    request["CiphertextBlob"] = blob.clone();
                }
                // `ReEncrypt` always names a destination key; the rule is about the SOURCE
                // half, so the destination is a key that exists.
                if operation == "ReEncrypt" {
                    request["DestinationKeyId"] = json!(symmetric);
                }
                let (status, payload) = call(&router, REGION, operation, &request).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {payload}"
                );
                assert_eq!(
                    error_code(&payload),
                    "ValidationException",
                    "case {case:?}: the parameter combination is a malformed request, got \
                     {payload}"
                );
                assert_eq!(
                    error_message(&payload),
                    must_not_be_null(key_member),
                    "case {case:?}: expected the member to be named, got {payload}"
                );
            }
        }
    }
}

/// The rule is about the COMBINATION and nothing else: a request that names the symmetric
/// default, or no algorithm at all, has its ciphertext read — and one that does name the key
/// is served.
#[tokio::test]
async fn a_request_that_names_a_key_or_the_default_algorithm_reaches_its_ciphertext() {
    let (router, rsa_metadata, symmetric_metadata) = router_with_keys().await;
    let rsa = text("setup", &rsa_metadata, "Arn");
    let symmetric = text("setup", &symmetric_metadata, "KeyId");

    let plaintext = b"combination rule";
    let asymmetric_blob = sealed(&router, &rsa, Some("RSAES_OAEP_SHA_256"), plaintext).await;
    let symmetric_blob = sealed(&router, &symmetric, None, plaintext).await;

    // Rows: the case, the request, and the answer it earns — a success, or the refusal the
    // CIPHERTEXT earns once it has been read.
    let cases: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "the key named beside the algorithm",
            json!({
                "KeyId": &rsa,
                "CiphertextBlob": asymmetric_blob.clone(),
                "EncryptionAlgorithm": "RSAES_OAEP_SHA_256",
            }),
            None,
        ),
        (
            "neither member, over the envelope that names its own key",
            json!({"CiphertextBlob": symmetric_blob.clone()}),
            None,
        ),
        (
            "the symmetric default named explicitly, over that envelope",
            json!({
                "CiphertextBlob": symmetric_blob.clone(),
                "EncryptionAlgorithm": SYMMETRIC_DEFAULT,
            }),
            None,
        ),
        (
            "neither member, over bytes no symmetric key sealed",
            json!({"CiphertextBlob": asymmetric_blob.clone()}),
            Some("InvalidCiphertextException"),
        ),
        (
            "the symmetric default named explicitly, over those bytes",
            json!({
                "CiphertextBlob": asymmetric_blob.clone(),
                "EncryptionAlgorithm": SYMMETRIC_DEFAULT,
            }),
            Some("InvalidCiphertextException"),
        ),
    ];

    for (case, request, refusal) in cases {
        let (status, payload) = call(&router, REGION, "Decrypt", &request).await;
        match refusal {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the ciphertext to be opened, got {payload}"
                );
                assert_eq!(
                    payload["Plaintext"],
                    json!(b64(plaintext)),
                    "case {case:?}: expected the plaintext that was sealed, got {payload}"
                );
            }
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {payload}"
                );
                assert_eq!(
                    error_code(&payload),
                    expected,
                    "case {case:?}: expected {expected}, got {payload}"
                );
            }
        }
    }
}

/// A router holding one asymmetric encryption key and one symmetric encryption key, with
/// each key's metadata.
async fn router_with_keys() -> (smithy_server_runtime::MultiServiceRouter, Value, Value) {
    let router = super::harness::router();
    let rsa = create_key(
        &router,
        &json!({"KeySpec": "RSA_2048", "KeyUsage": "ENCRYPT_DECRYPT"}),
    )
    .await;
    let symmetric = create_key(&router, &json!({"Description": "symmetric"})).await;
    (router, rsa, symmetric)
}
