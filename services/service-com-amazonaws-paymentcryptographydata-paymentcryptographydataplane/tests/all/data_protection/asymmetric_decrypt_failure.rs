// SPDX-License-Identifier: CC0-1.0

//! How this data plane states an asymmetric decryption that did not produce a plaintext,
//! end to end over the wire.
//!
//! The rule: a ciphertext the key the request named cannot unwrap under the padding type it
//! named is the modelled `ValidationException` (HTTP 400) stating ONE sentence with no
//! variable part at all — neither the key, nor the padding type, nor anything else of the
//! request. A ciphertext carries nothing that says which key or which padding produced it,
//! so a refusal that named either would let a caller probe, one call at a time, which key
//! and padding combination a ciphertext it holds belongs to.
//!
//! The table spans the class the rule generalises over: every modelled `PaddingType` read
//! under each of the others, and a ciphertext of another key pair read under the padding
//! that did produce it.

use serde_json::json;

use super::{
    create_key_of_class, data, decrypt_uri, encrypt_uri, encrypt_decrypt, error_code,
    error_message, hex_data, ok_data, string, CLASS_ASYMMETRIC_PAIR, PADDING_TYPE_VALUES,
    USAGE_ASYMMETRIC_DATA_ENCRYPTION,
};

/// The one sentence an asymmetric decryption that produced no plaintext is refused with,
/// as AWS words it: fixed text, with nothing of the request in it.
const DECRYPT_FAILED: &str = "Asymmetric decrypt operation failed. Please try again with the \
                              correct ciphertext and decryption parameters.";

/// What the modelled `PaddingType` values of the OAEP schemes begin with
/// (`smithy_query(query="shape",shape="PaddingType")`: PKCS1, OAEP_SHA1, OAEP_SHA256,
/// OAEP_SHA512) — the schemes whose own hash check makes a failed unwrap certain.
const OAEP: &str = "OAEP_";

#[tokio::test]
async fn an_asymmetric_decrypt_that_recovers_nothing_states_one_value_free_sentence() {
    let router = emulator_with_pairs().await;
    let (router, first, second) = router;
    let plain_text = hex_data(16);

    for padding_type in PADDING_TYPE_VALUES {
        let sealed = ok_data(
            &router,
            &encrypt_uri(&first.arn),
            &json!({
                "PlainText": plain_text,
                "EncryptionAttributes": {"Asymmetric": {"PaddingType": padding_type}},
            }),
        )
        .await;
        let cipher_text = string(&sealed, "CipherText").to_string();

        // Every OTHER OAEP scheme over the same ciphertext, and the scheme that did seal it
        // over another key pair's private half.
        //
        // The refusal is asserted for the OAEP schemes alone, whose own hash check makes the
        // failure certain. PKCS #1 v1.5 unpadding carries no such check, so opening a
        // ciphertext of another key or scheme under it can by chance yield a well-formed
        // block — which is the very reason an asymmetric ciphertext says nothing about which
        // key or padding produced it, and so why this refusal names neither.
        let mut rows: Vec<(String, String, String)> = PADDING_TYPE_VALUES
            .iter()
            .filter(|other| *other != padding_type && other.starts_with(OAEP))
            .map(|other| {
                (
                    format!("a {padding_type} ciphertext read as {other}"),
                    first.arn.clone(),
                    (*other).to_string(),
                )
            })
            .collect();
        if padding_type.starts_with(OAEP) {
            rows.push((
                format!("a {padding_type} ciphertext read under another key pair"),
                second.arn.clone(),
                (*padding_type).to_string(),
            ));
        }

        for (case, key_arn, read_as) in rows {
            let (status, parsed) = data(
                &router,
                &decrypt_uri(&key_arn),
                &json!({
                    "CipherText": cipher_text,
                    "DecryptionAttributes": {"Asymmetric": {"PaddingType": read_as}},
                }),
            )
            .await;
            assert_eq!(
                (status, error_code(&parsed).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected a 400 ValidationException, got {status} {parsed}"
            );
            assert_eq!(
                error_message(&parsed),
                DECRYPT_FAILED,
                "case {case:?}: expected the one value-free sentence, got {parsed}"
            );
            for disclosed in [key_arn.as_str(), read_as.as_str(), cipher_text.as_str()] {
                assert!(
                    !error_message(&parsed).contains(disclosed),
                    "case {case:?}: the sentence must disclose nothing of the request, yet it \
                     carries {disclosed}"
                );
            }
        }
    }
}

/// An emulator with two RSA key pairs of the same algorithm and usage: the key a case seals
/// to, and another whose private half opens nothing of it.
async fn emulator_with_pairs() -> (
    smithy_server_runtime::MultiServiceRouter,
    super::Key,
    super::Key,
) {
    let router = super::emulator();
    let first = create_key_of_class(
        &router,
        CLASS_ASYMMETRIC_PAIR,
        "RSA_2048",
        USAGE_ASYMMETRIC_DATA_ENCRYPTION,
        encrypt_decrypt(),
    )
    .await;
    let second = create_key_of_class(
        &router,
        CLASS_ASYMMETRIC_PAIR,
        "RSA_2048",
        USAGE_ASYMMETRIC_DATA_ENCRYPTION,
        encrypt_decrypt(),
    )
    .await;
    (router, first, second)
}
