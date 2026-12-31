// SPDX-License-Identifier: CC0-1.0

//! Which key a card data value is computed under, end to end over the wire for both halves
//! of the `GenerateCardValidationData`/`VerifyCardValidationData` pair.
//!
//! The rule: the `KeyUsage` a card data request may name is decided by the FAMILY of the
//! value the attribute set names, and the mode of use follows from that usage.
//!
//! * A code PRINTED on the card — a card verification value, an Amex security code — is
//!   computed under the TR-31 card verification key the card was personalised with, used to
//!   Generate on the generating half and to Verify on the verifying one.
//! * A value the card computes PER TRANSACTION — a dynamic card verification value or code,
//!   a cardholder verification value — is equally computed under the EMV issuer master key
//!   such a value is derived from, which is used to DERIVE a key rather than to generate or
//!   verify one.
//!
//! Every other key is refused with the one key-usage sentence, and a key of an admitted
//! usage that lacks the mode its half needs with the one modes-of-use sentence — neither of
//! which names the usage, the mode or the operation.

use serde_json::{json, Value};

use super::{
    create_key, data, derive_key, emulator, error_code, error_message, generate_verify,
    invalid_key_modes, invalid_key_usage, ok_data, string, USAGE_CARD_VERIFICATION,
    USAGE_DATA_ENCRYPTION,
};

/// `POST /cardvalidationdata/generate` and `POST /cardvalidationdata/verify`.
const GENERATE_URI: &str = "/cardvalidationdata/generate";
const VERIFY_URI: &str = "/cardvalidationdata/verify";

/// The account number these cases work with, within `PrimaryAccountNumberType`
/// (12..19 digits).
const CARD: &str = "4761739001010119";

/// The `KeyUsage` the EMV issuer master key for the card's other computations carries, from
/// the control plane's modelled `KeyUsage`: the IMK a card's dynamic card verification
/// values are derived from.
const USAGE_EMV_OTHER: &str = "TR31_E6_EMV_MKEY_OTHER";

/// Every member of the modelled card data unions whose value the CARD computes per
/// transaction, with the attributes it carries. Source:
/// `smithy_query(query="shape",shape="CardGenerationAttributes")` and the member shapes it
/// targets — `NumberLengthEquals2`, `HexLengthBetween2And8`, `HexLengthBetween2And4`,
/// `CardExpiryDateType` (4 digits), `ServiceCodeType` (3 digits) and `TrackDataType`.
fn transaction_families() -> Vec<(&'static str, Value)> {
    vec![
        (
            "CardHolderVerificationValue",
            json!({
                "UnpredictableNumber": "1A2B3C4D",
                "PanSequenceNumber": "01",
                "ApplicationTransactionCounter": "3A7C",
            }),
        ),
        (
            "DynamicCardVerificationCode",
            json!({
                "UnpredictableNumber": "1A2B3C4D",
                "PanSequenceNumber": "01",
                "ApplicationTransactionCounter": "3A7C",
                "TrackData": "4111111111111111309220110000",
            }),
        ),
        (
            "DynamicCardVerificationValue",
            json!({
                "PanSequenceNumber": "01",
                "CardExpiryDate": "0930",
                "ServiceCode": "201",
                "ApplicationTransactionCounter": "3A7C",
            }),
        ),
    ]
}

/// Every member whose value is a code PRINTED on the card, from the same union.
fn printed_families() -> Vec<(&'static str, Value)> {
    vec![
        (
            "CardVerificationValue1",
            json!({"CardExpiryDate": "0930", "ServiceCode": "201"}),
        ),
        ("CardVerificationValue2", json!({"CardExpiryDate": "0930"})),
        (
            "AmexCardSecurityCodeVersion1",
            json!({"CardExpiryDate": "0930"}),
        ),
        (
            "AmexCardSecurityCodeVersion2",
            json!({"CardExpiryDate": "0930", "ServiceCode": "201"}),
        ),
    ]
}

/// One member of a card data union, as a request carries it.
fn attributes(member: &str, members: &Value) -> Value {
    json!({member: members.clone()})
}

/// The `GenerateCardValidationData` body for one attribute set.
fn generate_body(key_arn: &str, attributes: &Value) -> Value {
    json!({
        "KeyIdentifier": key_arn,
        "PrimaryAccountNumber": CARD,
        "GenerationAttributes": attributes.clone(),
    })
}

/// The `VerifyCardValidationData` body for one attribute set and the value under check.
fn verify_body(key_arn: &str, attributes: &Value, validation_data: &str) -> Value {
    json!({
        "KeyIdentifier": key_arn,
        "PrimaryAccountNumber": CARD,
        "VerificationAttributes": attributes.clone(),
        "ValidationData": validation_data,
    })
}

#[tokio::test]
async fn a_value_the_card_computes_per_transaction_is_served_under_an_issuer_master_key() {
    let router = emulator();
    // The key the recorded dCVV flow uses: an EMV issuer master key for the card's other
    // computations, whose one mode of use is DeriveKey.
    let master_key = create_key(&router, "TDES_2KEY", USAGE_EMV_OTHER, derive_key()).await;

    for (member, members) in transaction_families() {
        let set = attributes(member, &members);
        let generated = ok_data(&router, GENERATE_URI, &generate_body(&master_key.arn, &set)).await;
        let value = string(&generated, "ValidationData").to_string();
        assert_eq!(
            (
                string(&generated, "KeyArn"),
                string(&generated, "KeyCheckValue")
            ),
            (master_key.arn.as_str(), master_key.key_check_value.as_str()),
            "case {member}: the answer must carry the master key's own ARN and check value, \
             got {generated}"
        );
        assert!(
            value.chars().count() == 3 && value.chars().all(|digit| digit.is_ascii_digit()),
            "case {member}: expected three decimal digits, got {value:?}"
        );

        // The value the generating half answered is the one the verifying half recomputes
        // under the same key.
        let verified = ok_data(
            &router,
            VERIFY_URI,
            &verify_body(&master_key.arn, &set, &value),
        )
        .await;
        assert_eq!(
            (
                string(&verified, "KeyArn"),
                string(&verified, "KeyCheckValue")
            ),
            (master_key.arn.as_str(), master_key.key_check_value.as_str()),
            "case {member}: the verification must report the same key, got {verified}"
        );

        // Nothing else verifies as that value: the digits are computed from the card and the
        // transaction's own fields, not drawn.
        let (status, parsed) = data(
            &router,
            VERIFY_URI,
            &verify_body(&master_key.arn, &set, &rotated(&value)),
        )
        .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "VerificationFailedException"),
            "case {member}: another value must not verify, got {status} {parsed}"
        );
    }
}

#[tokio::test]
async fn a_card_verification_key_serves_every_family_and_an_issuer_master_key_only_its_own() {
    let router = emulator();
    let card_key = create_key(
        &router,
        "TDES_2KEY",
        USAGE_CARD_VERIFICATION,
        generate_verify(),
    )
    .await;
    let master_key = create_key(&router, "TDES_2KEY", USAGE_EMV_OTHER, derive_key()).await;
    // The same issuer master key WITHOUT the mode its family needs, and a key of a usage no
    // card data value is computed under at all.
    let master_key_no_derive =
        create_key(&router, "TDES_2KEY", USAGE_EMV_OTHER, generate_verify()).await;
    let data_key = create_key(
        &router,
        "TDES_2KEY",
        USAGE_DATA_ENCRYPTION,
        generate_verify(),
    )
    .await;

    let printed = printed_families();
    let transaction = transaction_families();
    // (case, the key, the families, the sentence the pair states for them, or none when it
    // serves them)
    type KeyUsageRow<'a> = (
        &'a str,
        &'a super::Key,
        &'a [(&'static str, Value)],
        Option<String>,
    );
    let rows: Vec<KeyUsageRow<'_>> = vec![
        (
            "a card verification key over the printed codes",
            &card_key,
            &printed,
            None,
        ),
        (
            "a card verification key over the per-transaction values",
            &card_key,
            &transaction,
            None,
        ),
        (
            "an issuer master key over the per-transaction values",
            &master_key,
            &transaction,
            None,
        ),
        (
            "an issuer master key over a code printed on the card",
            &master_key,
            &printed,
            Some(invalid_key_usage(&master_key.arn)),
        ),
        (
            "an issuer master key that cannot derive a key",
            &master_key_no_derive,
            &transaction,
            Some(invalid_key_modes(&master_key_no_derive.arn)),
        ),
        (
            "a data encryption key, which computes no card data at all",
            &data_key,
            &transaction,
            Some(invalid_key_usage(&data_key.arn)),
        ),
    ];

    for (case, key, families, refusal) in rows {
        for (member, members) in families.iter() {
            let set = attributes(member, members);
            let (status, parsed) = data(&router, GENERATE_URI, &generate_body(&key.arn, &set)).await;
            match &refusal {
                None => {
                    assert_eq!(
                        status, 200,
                        "case {case} / {member}: expected 200, got {status} {parsed}"
                    );
                    let value = string(&parsed, "ValidationData").to_string();
                    let verified =
                        ok_data(&router, VERIFY_URI, &verify_body(&key.arn, &set, &value)).await;
                    assert_eq!(
                        string(&verified, "KeyArn"),
                        key.arn,
                        "case {case} / {member}: the verification must report the key it ran \
                         under, got {verified}"
                    );
                }
                Some(sentence) => {
                    assert_eq!(
                        (status, error_code(&parsed).as_str()),
                        (400, "ValidationException"),
                        "case {case} / {member}: expected a 400 ValidationException, got \
                         {status} {parsed}"
                    );
                    assert_eq!(
                        error_message(&parsed),
                        sentence,
                        "case {case} / {member}: expected the one sentence over the key's \
                         canonical ARN, got {parsed}"
                    );
                    // The verifying half judges the key exactly as the generating half does.
                    let (status, parsed) =
                        data(&router, VERIFY_URI, &verify_body(&key.arn, &set, "123")).await;
                    assert_eq!(
                        (status, error_code(&parsed).as_str(), error_message(&parsed)),
                        (400, "ValidationException", sentence.as_str()),
                        "case {case} / {member}: the verifying half must state the same \
                         refusal, got {status} {parsed}"
                    );
                }
            }
        }
    }
}

/// The one sentence a transaction counter shorter than the whole counter is refused with:
/// the member and the length it has to carry.
const SHORT_COUNTER: &str = "ApplicationTransactionCounter should be of length 4.";

#[tokio::test]
async fn a_per_transaction_value_is_computed_over_the_whole_transaction_counter() {
    let router = emulator();
    let master_key = create_key(&router, "TDES_2KEY", USAGE_EMV_OTHER, derive_key()).await;

    // `HexLengthBetween2And4` admits two and three characters, which the boundary therefore
    // accepts; what the computation is defined over is the whole two-byte counter, so each
    // half of the pair refuses a shorter one and serves the whole one.
    // (case, the counter, whether the pair serves it)
    let counters: Vec<(&str, &str, bool)> = vec![
        ("the shortest counter the member admits", "7C", false),
        ("one character short of the whole counter", "A7C", false),
        ("the whole counter", "3A7C", true),
        ("another whole counter", "0001", true),
    ];

    for (member, members) in transaction_families() {
        for (case, counter, served) in &counters {
            let mut set = members.clone();
            if let Value::Object(target) = &mut set {
                target.insert(
                    "ApplicationTransactionCounter".to_string(),
                    json!(counter),
                );
            }
            let set = attributes(member, &set);
            let (status, parsed) = data(
                &router,
                GENERATE_URI,
                &generate_body(&master_key.arn, &set),
            )
            .await;
            if *served {
                assert_eq!(
                    status, 200,
                    "case {member} / {case}: expected 200, got {status} {parsed}"
                );
                continue;
            }
            assert_eq!(
                (status, error_code(&parsed).as_str(), error_message(&parsed)),
                (400, "ValidationException", SHORT_COUNTER),
                "case {member} / {case}: expected the one short-counter sentence, got \
                 {status} {parsed}"
            );
            // The verifying half states the same refusal, before it compares anything.
            let (status, parsed) =
                data(&router, VERIFY_URI, &verify_body(&master_key.arn, &set, "123")).await;
            assert_eq!(
                (status, error_code(&parsed).as_str(), error_message(&parsed)),
                (400, "ValidationException", SHORT_COUNTER),
                "case {member} / {case}: the verifying half must state the same refusal, got \
                 {status} {parsed}"
            );
        }
    }
}

/// `value` with each digit stepped on by one, which is a value of the same length that the
/// key computes for no request.
fn rotated(value: &str) -> String {
    value
        .chars()
        .map(|digit| match digit {
            '9' => '0',
            other => char::from_u32(u32::from(other) + 1).unwrap_or('0'),
        })
        .collect()
}
