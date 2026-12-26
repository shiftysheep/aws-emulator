// SPDX-License-Identifier: CC0-1.0

//! Which refusal a `KmsKeyId` that resolves to no key is answered with, and in whose words —
//! read at the bound that decides between the two, and over values whose characters are not
//! one byte each.
//!
//! A `KmsKeyId` is "an alias name prefixed by `alias/`, a fully specified ARN to an alias, a
//! fully specified ARN to a key, or a globally unique identifier"
//! (`smithy_query(query="doc",shape="CreateTrailRequest",member="KmsKeyId")`), and every KMS
//! operation reads one under `KeyIdType`, whose `@length` admits 2048 characters. So a value
//! LONGER than that is no key identifier at all — no KMS endpoint of any Region or account
//! could resolve it — and the two refusals the API models for a key that resolves to nothing
//! are split on exactly that:
//!
//! * past the bound: the PARAMETER is wrong, `InvalidKmsKeyIdException` ("thrown when the KMS
//!   key ARN is not valid", HTTP 400), and the sentence names the value the request wrote,
//!   verbatim — never expanded into an ARN, because a value no endpoint could serve expands to
//!   no key's ARN;
//! * within the bound: the value IS an identifier, so what is wrong is the key it names, and
//!   the refusal is the key-not-there one, whose sentence names the identifier as the fully
//!   specified key ARN together with the trail's destination bucket.
//!
//! The bound counts CHARACTERS, not bytes — `@length` on a string counts the string's
//! characters — so a value of 2048 multi-byte characters is still an identifier while one of
//! 2049 is not, whatever either weighs on the wire.
//!
//! Both sentences are written out in full here rather than read from the handler's own
//! helpers, so this suite pins the WORDING a client keys off rather than restating whatever
//! the handler currently builds; `tests/all/trail_reference_refusal_classes.rs` covers which
//! class each identifier FORM falls in, and this suite covers the length bound between the two
//! length-decided classes and the text each one carries.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::referenced_resources as referenced;

use super::emulator::{Emulator, HOME_REGION};

/// The HTTP status CloudTrail answers every refusal in this suite with.
const REFUSED_STATUS: u16 = 400;

/// Which of the two length-decided refusals a value falls in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// Past the identifier bound: a malformed parameter, named as written.
    Malformed,
    /// Within it: an identifier naming a key this Region's KMS does not hold.
    KeyNotThere,
}

/// A multi-byte character, so a row can state a length in characters that is three times as
/// many bytes.
const WIDE: &str = "\u{2713}";

/// RULE: the identifier LENGTH bound decides which refusal a `KmsKeyId` that resolves to no
/// key is answered with, on both operations that set the member — a value past the bound is
/// `InvalidKmsKeyIdException` naming the value as the request wrote it, a value within it is
/// `KmsKeyNotFoundException` naming the key ARN and the destination bucket — and a refused
/// call leaves the trail with no key at all.
///
/// The rows differ along what the rule generalises over: how far from the bound the value
/// lies (one character past it, far past it, exactly at it, one below it) and how many bytes
/// each of its characters weighs.
#[tokio::test]
async fn the_key_identifier_length_bound_decides_which_refusal_names_the_value() {
    let emulator = Emulator::without_provisioned_destinations();
    let bucket = "key-bound-bucket";
    emulator.provision_bucket(bucket, HOME_REGION);
    const HELD: &str = "key-bound-trail";
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": HELD, "S3BucketName": bucket}),
        )
        .await
        .expect_ok("CreateTrail for the rows below");

    // The longest a key identifier may be, which is KMS's own bound on the type every one of
    // its operations takes a key identifier as.
    let bound = referenced::KEY_IDENTIFIER_MAX_LEN;
    // (case, the KmsKeyId the request carries, the refusal its length puts it in)
    let rows: Vec<(String, String, Refusal)> = vec![
        (
            format!("a value one character past the {bound}-character bound"),
            "k".repeat(bound + 1),
            Refusal::Malformed,
        ),
        (
            "a value four times that bound".to_string(),
            "k".repeat(bound * 4),
            Refusal::Malformed,
        ),
        (
            format!("a value of exactly {bound} characters"),
            "k".repeat(bound),
            Refusal::KeyNotThere,
        ),
        (
            "a value one character below the bound".to_string(),
            "k".repeat(bound - 1),
            Refusal::KeyNotThere,
        ),
        (
            format!("{bound} multi-byte characters, which is three times as many bytes"),
            WIDE.repeat(bound),
            Refusal::KeyNotThere,
        ),
        (
            "one multi-byte character past the bound".to_string(),
            WIDE.repeat(bound + 1),
            Refusal::Malformed,
        ),
    ];

    for (index, (case, key_id, refusal)) in rows.into_iter().enumerate() {
        for operation in ["CreateTrail", "UpdateTrail"] {
            let case = format!("{operation} with {case}");
            let request = if operation == "CreateTrail" {
                json!({
                    "Name": format!("key-bound-create-{index}"),
                    "S3BucketName": bucket,
                    "KmsKeyId": key_id,
                })
            } else {
                json!({"Name": HELD, "KmsKeyId": key_id})
            };
            let reply = emulator.call(operation, &request).await;
            match refusal {
                Refusal::Malformed => {
                    reply.expect_error(&case, REFUSED_STATUS, "InvalidKmsKeyIdException");
                    assert_eq!(
                        reply.message(),
                        format!("KMS key ID {key_id} is not valid."),
                        "case {case}: expected the sentence that names the value as written, \
                         got a {}-character message opening {:?}",
                        reply.message().chars().count(),
                        reply.message().chars().take(32).collect::<String>()
                    );
                    // Named VERBATIM: a value no endpoint could serve is not expanded into
                    // the key ARN the other refusal names a key by.
                    assert!(
                        !reply.message().contains("arn:aws:kms"),
                        "case {case}: expected the value named as the request wrote it, got a \
                         message opening {:?}",
                        reply.message().chars().take(48).collect::<String>()
                    );
                }
                Refusal::KeyNotThere => {
                    reply.expect_error(&case, REFUSED_STATUS, "KmsKeyNotFoundException");
                    let named = format!(
                        "arn:aws:kms:{HOME_REGION}:{}:key/{key_id}",
                        engine::emulator_account_id()
                    );
                    assert_eq!(
                        reply.message(),
                        format!(
                            "KMS key ID {named} does not exist, or s3 bucket {bucket} and key \
                             are not in the same region."
                        ),
                        "case {case}: expected the sentence that names the key ARN and the \
                         destination bucket, got a {}-character message opening {:?}",
                        reply.message().chars().count(),
                        reply.message().chars().take(32).collect::<String>()
                    );
                }
            }
        }

        // Neither refusal left a key on the trail the update named.
        let read = emulator.call("GetTrail", &json!({"Name": HELD})).await;
        let trail = read.expect_ok("GetTrail after the refusals")["Trail"].clone();
        assert_eq!(
            trail.get("KmsKeyId").cloned().unwrap_or(Value::Null),
            Value::Null,
            "case {case}: a refused identifier must leave the trail without a key, got {:?}",
            trail.get("KmsKeyId")
        );
    }
}
