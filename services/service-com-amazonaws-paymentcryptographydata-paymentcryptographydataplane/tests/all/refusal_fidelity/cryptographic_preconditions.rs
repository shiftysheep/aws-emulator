// SPDX-License-Identifier: CC0-1.0

//! The CROSS-FIELD preconditions this data plane judges before it computes anything, end
//! to end over the wire.
//!
//! Two rules are under test, each one a request every member of which satisfies its own
//! modelled constraint and whose members are inadmissible TOGETHER:
//!
//! 1. An EMV major key derivation diversifies the issuer master key by a value of sixteen
//!    digits taken from the account number and its sequence number, and the account
//!    number's LENGTH is what selects the option that takes them: the option that takes
//!    those digits directly derives a key for an account number the value holds, and the
//!    option that hashes them for one longer than it. The other pairing is the modelled
//!    `ValidationException` (HTTP 400) stating the mode the request asked for.
//! 2. A MAC algorithm that names its own hash (`HMAC_SHA224`, `HMAC_SHA256`,
//!    `HMAC_SHA384`, `HMAC_SHA512`) is computed under a key that selects none, and the
//!    `HMAC` algorithm under a key that selects one; naming a hash against a key that
//!    selects its own is the modelled `ValidationException` (HTTP 400) stating the pair
//!    and the algorithm to use instead.
//!
//! Each rule is asserted over a table spanning the class it generalises over — every
//! account-number length the model admits, every MAC algorithm that names a hash — rather
//! than the one request a recording happened to carry.

use serde_json::{json, Value};

use super::{
    create_key, data_json, emulator, encoded, hex_data, USAGE_CMAC, USAGE_EMV_APP_CRYPTOGRAMS,
    USAGE_HMAC, USAGE_ISO_9797_3_MAC,
};

/// The `KeyUsage` of the EMV issuer master key for confidentiality, which is what an EMV
/// data encryption derives its session key from. Source: the control plane's modelled
/// `KeyUsage`.
const USAGE_EMV_CONFIDENTIALITY: &str = "TR31_E1_EMV_MKEY_CONFIDENTIALITY";

/// Every `MajorKeyDerivationMode` the model names. Source:
/// `smithy_query(query="shape",shape="MajorKeyDerivationMode")`.
const MODES: &[&str] = &["EMV_OPTION_A", "EMV_OPTION_B"];

/// How many digits of account number the diversification value both options produce
/// holds, which is the length that selects the option.
const DIVERSIFICATION_DIGITS: usize = 16;

/// The one sentence a major key derivation mode an account number's length does not
/// select is refused with.
fn invalid_pan_length(mode: &str) -> String {
    format!("PAN length is invalid for EMV major key derivation mode {mode}.")
}

/// An account number of exactly `digits` decimal digits, within the modelled
/// `PrimaryAccountNumberType` (`@pattern ^[0-9]+$`, length 12..19).
fn account_number(digits: usize) -> String {
    (0..digits)
        .map(|index| char::from_digit((index as u32 + 1) % 10, 10).expect("a decimal digit"))
        .collect()
}

#[tokio::test]
async fn an_account_number_selects_the_major_key_derivation_option_that_derives_it() {
    let router = emulator();
    let issuer_master_key = create_key(
        &router,
        "TDES_2KEY",
        USAGE_EMV_APP_CRYPTOGRAMS,
        json!({"DeriveKey": true}),
    )
    .await;
    let confidentiality_key = create_key(
        &router,
        "TDES_2KEY",
        USAGE_EMV_CONFIDENTIALITY,
        json!({"Encrypt": true, "Decrypt": true, "DeriveKey": true}),
    )
    .await;
    let transaction_data = hex_data(8);

    // Every length the modelled `PrimaryAccountNumberType` admits: both published bounds
    // (12 and 19), the length the diversification value sets (16) and the one past it
    // (17).
    for digits in 12..=19usize {
        let pan = account_number(digits);
        for mode in MODES {
            // Every place this service derives a major key from the account number: the
            // two cryptogram operations, which read it off the session-key attributes,
            // and an EMV data encryption, which reads it off the encryption attributes.
            let requests: Vec<(&str, String, Value)> = vec![
                (
                    "GenerateAuthRequestCryptogram",
                    "/cryptogram/generate".to_string(),
                    json!({
                        "KeyIdentifier": issuer_master_key.arn,
                        "MajorKeyDerivationMode": mode,
                        "SessionKeyDerivationAttributes": {"Emv2000": {
                            "PrimaryAccountNumber": pan,
                            "PanSequenceNumber": "01",
                            "ApplicationTransactionCounter": "006D",
                        }},
                        "TransactionData": transaction_data,
                    }),
                ),
                (
                    "VerifyAuthRequestCryptogram",
                    "/cryptogram/verify".to_string(),
                    json!({
                        "KeyIdentifier": issuer_master_key.arn,
                        "MajorKeyDerivationMode": mode,
                        "SessionKeyDerivationAttributes": {"EmvCommon": {
                            "PrimaryAccountNumber": pan,
                            "PanSequenceNumber": "01",
                            "ApplicationTransactionCounter": "006D",
                        }},
                        "TransactionData": transaction_data,
                        "AuthRequestCryptogram": "00112233445566FF",
                    }),
                ),
                (
                    "EncryptData under an EMV session key",
                    format!("/keys/{}/encrypt", encoded(&confidentiality_key.arn)),
                    json!({
                        "PlainText": "0011223344556677",
                        "EncryptionAttributes": {"Emv": {
                            "MajorKeyDerivationMode": mode,
                            "PrimaryAccountNumber": pan,
                            "PanSequenceNumber": "01",
                            "SessionDerivationData": "0000000000000001",
                        }},
                    }),
                ),
            ];
            // WHICH option an account number of this length selects: the option that
            // takes those digits directly is defined for an account number the
            // sixteen-digit value holds, and the option that hashes them for a longer one.
            let defined = (*mode == "EMV_OPTION_A") == (digits <= DIVERSIFICATION_DIGITS);
            for (operation, uri, body) in requests {
                let case = format!("{operation} with a {digits}-digit account number under {mode}");
                let answer = data_json(&router, &uri, &body).await;
                if defined {
                    // The derivation is defined: whatever else the request meets, it is
                    // not refused for the account number's length. The cryptogram
                    // verification compares a cryptogram this case did not compute, so a
                    // failed comparison is the expected answer there.
                    assert_ne!(
                        answer.message(),
                        invalid_pan_length(mode),
                        "case {case}: the derivation is defined for this account number, \
                         got {answer:?}"
                    );
                    assert!(
                        answer.status == 200 || answer.code() == "VerificationFailedException",
                        "case {case}: expected the request to be served, got {answer:?}"
                    );
                } else {
                    assert_eq!(
                        (answer.status, answer.code()),
                        (400, "ValidationException"),
                        "case {case}: expected a 400 ValidationException, got {answer:?}"
                    );
                    assert_eq!(
                        answer.message(),
                        invalid_pan_length(mode),
                        "case {case}: expected the mode's own refusal, got {answer:?}"
                    );
                    assert!(
                        !answer.message().contains(pan.as_str()),
                        "case {case}: the refusal must not echo the account number, \
                         got {answer:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn a_named_hash_against_a_key_that_selects_its_own_is_refused_with_the_remediation() {
    let router = emulator();
    let generate_verify = json!({"Generate": true, "Verify": true});
    // Every MAC algorithm that names its own hash, against a key of every algorithm that
    // selects one. Source: `MacAttributes$Algorithm`, whose documentation states both
    // halves of the rule.
    let named_hashes = [
        "HMAC_SHA224",
        "HMAC_SHA256",
        "HMAC_SHA384",
        "HMAC_SHA512",
    ];
    for key_algorithm in named_hashes {
        let key = create_key(
            &router,
            key_algorithm,
            USAGE_HMAC,
            generate_verify.clone(),
        )
        .await;
        for algorithm in named_hashes {
            let expected = format!(
                "Invalid MacAlgorithm {algorithm} used with KeyAlgorithm {key_algorithm}. \
                 Please use HMAC Key with 'HMAC' MacAlgorithm."
            );
            for (operation, uri, body) in [
                (
                    "GenerateMac",
                    "/mac/generate",
                    json!({
                        "KeyIdentifier": key.arn,
                        "MessageData": hex_data(8),
                        "GenerationAttributes": {"Algorithm": algorithm},
                    }),
                ),
                (
                    "VerifyMac",
                    "/mac/verify",
                    json!({
                        "KeyIdentifier": key.arn,
                        "MessageData": hex_data(8),
                        "Mac": "00112233",
                        "VerificationAttributes": {"Algorithm": algorithm},
                    }),
                ),
            ] {
                let case = format!("{operation} {algorithm} under a {key_algorithm} key");
                let answer = data_json(&router, uri, &body).await;
                assert_eq!(
                    (answer.status, answer.code()),
                    (400, "ValidationException"),
                    "case {case}: expected a 400 ValidationException, got {answer:?}"
                );
                assert_eq!(
                    answer.message(),
                    expected,
                    "case {case}: expected the pair's own refusal, got {answer:?}"
                );
                assert!(
                    !answer.message().contains(&key.arn),
                    "case {case}: the refusal must not carry the resolved key ARN, \
                     got {answer:?}"
                );
            }
        }
        // The remediation the refusal states is what the SAME key serves: `HMAC`, under
        // which the hash that runs is the one the key selects.
        let answer = data_json(
            &router,
            "/mac/generate",
            &json!({
                "KeyIdentifier": key.arn,
                "MessageData": hex_data(8),
                "GenerationAttributes": {"Algorithm": "HMAC"},
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {key_algorithm}: the HMAC algorithm the refusal names must be served, \
             got {answer:?}"
        );
    }
}

#[tokio::test]
async fn a_named_hash_is_served_under_a_key_that_selects_no_hash_of_its_own() {
    let router = emulator();
    let generate_verify = json!({"Generate": true, "Verify": true});
    // The other half of the same rule: "the key algorithm must be TDES_2KEY, TDES_3KEY,
    // AES_128, AES_192, or AES_256" (`MacAttributes$Algorithm`) — one row per named hash,
    // spanning those key algorithms, each generated and then verified under the same pair.
    let rows: Vec<(&str, &str, &str)> = vec![
        ("HMAC_SHA224", "AES_128", USAGE_CMAC),
        ("HMAC_SHA256", "AES_192", USAGE_CMAC),
        ("HMAC_SHA384", "AES_256", USAGE_CMAC),
        ("HMAC_SHA512", "TDES_2KEY", USAGE_ISO_9797_3_MAC),
        ("HMAC_SHA256", "TDES_3KEY", USAGE_ISO_9797_3_MAC),
    ];
    for (algorithm, key_algorithm, key_usage) in rows {
        let case = format!("{algorithm} under a {key_algorithm} key");
        let key = create_key(&router, key_algorithm, key_usage, generate_verify.clone()).await;
        let message = hex_data(16);
        let generated = data_json(
            &router,
            "/mac/generate",
            &json!({
                "KeyIdentifier": key.arn,
                "MessageData": message,
                "GenerationAttributes": {"Algorithm": algorithm},
            }),
        )
        .await;
        assert_eq!(
            generated.status, 200,
            "case {case}: a key that selects no hash computes the named one, got {generated:?}"
        );
        let mac = generated.body["Mac"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: GenerateMac answered no Mac: {generated:?}"))
            .to_string();
        let verified = data_json(
            &router,
            "/mac/verify",
            &json!({
                "KeyIdentifier": key.arn,
                "MessageData": message,
                "Mac": mac,
                "VerificationAttributes": {"Algorithm": algorithm},
            }),
        )
        .await;
        assert_eq!(
            verified.status, 200,
            "case {case}: the MAC that key computed must verify under the same pair, \
             got {verified:?}"
        );
    }
}
