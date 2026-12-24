// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a tag key that reaches the provider's reserved namespace,
//! driven over the wire through the shared harness in [`super::support`].
//!
//! The rule under test: **the reservation is on ONE spelling of the prefix, so a key
//! written in it is a provider tag no caller may mutate, while a key that reaches the
//! namespace only once case is ignored is a system tag key of the wrong FORM** — refused
//! with the sentence that states the form a system tag key has and names the offending key,
//! which is the only thing telling a caller WHICH of a request's tags was rejected. The two
//! refusals carry the same code and status; what differs is the sentence, because what the
//! caller has to fix differs: its credentials in the one case, its key in the other.
//!
//! The rows span what the rule generalises over: the SPELLING of the prefix (every mixed
//! case of it, including the one the reservation names), the key that follows it, and the
//! OPERATION the key is named to — the `tags` of a create, the `Tags` of a `TagQueue` and
//! the `TagKeys` of an `UntagQueue`, which all name tag keys and so all refuse them alike.

use serde_json::{json, Value};
use service_com_amazonaws_sqs_amazonsqs::state::{
    malformed_system_tag_key_message, RESERVED_TAG_KEY_PREFIX, SYSTEM_TAG_REFUSAL,
};

use super::support::{call, create_ok, error_code, list_tags, message_of, ok};

/// The code and the status every tag-key refusal of this service carries: a tag key it does
/// not take is a parameter VALUE the service does not accept.
const CODE: &str = "InvalidParameterValue";
const STATUS: u16 = 400;

/// Every spelling of the reserved prefix this table drives, built from the reservation
/// itself rather than written out: the lower-case one it names, and each mixed case of it.
///
/// Each entry is `(the prefix as spelled, whether that spelling IS the reserved form)`.
fn prefix_spellings() -> Vec<(String, bool)> {
    let reserved = RESERVED_TAG_KEY_PREFIX;
    let mut spellings = vec![(reserved.to_string(), true)];
    // Every way the letters of the prefix can be cased, which is what "in lowercase" is a
    // rule about; the colon has no case of its own.
    let letters: Vec<char> = reserved.chars().filter(|c| c.is_alphabetic()).collect();
    for mask in 1..(1u32 << letters.len()) {
        let mut spelled = String::new();
        let mut index = 0;
        for character in reserved.chars() {
            if character.is_alphabetic() {
                let upper = mask & (1 << index) != 0;
                spelled.extend(match upper {
                    true => character.to_uppercase().collect::<Vec<char>>(),
                    false => vec![character],
                });
                index += 1;
            } else {
                spelled.push(character);
            }
        }
        spellings.push((spelled, false));
    }
    spellings
}

/// The sentence the refusal carries for a key the reservation does not admit, written out
/// here rather than taken from the service: Amazon SQS's fixed text is
/// `Invalid System Tag: ` … ` must be prefixed with "aws:" in lowercase.`, and the key the
/// request supplied is its only variable part, so a row pins the WORDING and not just the
/// branch.
fn expected_form_sentence(key: &str) -> String {
    format!("Invalid System Tag: {key} must be prefixed with \"aws:\" in lowercase.")
}

/// The sentence a key with this prefix spelling earns.
fn expected_message(key: &str, reserved_form: bool) -> String {
    match reserved_form {
        true => SYSTEM_TAG_REFUSAL.to_string(),
        false => expected_form_sentence(key),
    }
}

/// The service's own formatter states exactly that text, for any key: the rows below read
/// the sentence off the wire, and this says what the sentence has to be.
#[test]
fn the_form_refusal_is_awss_own_sentence_with_the_key_interpolated() {
    for key in ["AWS:x", "Aws:owner", "aWS:cost-centre"] {
        let stated = malformed_system_tag_key_message(key);
        assert_eq!(
            stated,
            expected_form_sentence(key),
            "case {key:?}: expected AWS's fixed text with the request's key, got {stated:?}"
        );
    }
}

/// Which member of which operation names the key, and the request it is named in.
fn requests(key: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "CreateQueue",
            "tags",
            json!({"QueueName": "tagged-at-create", "tags": {key: "value"}}),
        ),
        ("TagQueue", "Tags", json!({"Tags": {key: "value"}})),
        ("UntagQueue", "TagKeys", json!({"TagKeys": [key]})),
    ]
}

/// Every operation that names a tag key refuses a key of the reserved namespace by the FORM
/// it is written in, and the refused call adds and removes nothing.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_by_the_form_it_is_written_in() {
    let router = super::support::emulator();
    let url = create_ok(&router, "system-tag-forms", &json!({})).await;
    let kept = json!({"Environment": "production"});
    let _ = ok(&router, "TagQueue", json!({"QueueUrl": &url, "Tags": kept})).await;
    let before = list_tags(&router, &url).await;

    for (prefix, reserved_form) in prefix_spellings() {
        // A key the issue's own example does not carry, so no row is the recorded one: the
        // whole key is what the form refusal names.
        for suffix in ["owner", "cost-centre", ""] {
            let key = format!("{prefix}{suffix}");
            for (operation, member, mut request) in requests(&key) {
                if operation != "CreateQueue" {
                    request["QueueUrl"] = json!(&url);
                }
                let (status, answer) = call(&router, operation, &request).await;
                let expected = expected_message(&key, reserved_form);
                assert_eq!(
                    (status, error_code(&answer), message_of(&answer)),
                    (STATUS, CODE.to_string(), expected.clone()),
                    "case {operation}.{member} naming {key:?}: expected a {STATUS} {CODE} \
                     reading {expected:?}, got {status} with {answer}"
                );
            }
        }
    }

    let after = list_tags(&router, &url).await;
    assert_eq!(
        after, before,
        "case after every refusal: the queue must still carry the tags it carried, before \
         {before:?} and after {after:?}"
    );

    // A key outside the namespace is unaffected by the rule: the refusals above are about
    // the prefix and nothing else.
    let outside = format!("not-{RESERVED_TAG_KEY_PREFIX}owner");
    let _ = ok(
        &router,
        "TagQueue",
        json!({"QueueUrl": &url, "Tags": {&outside: "value"}}),
    )
    .await;
    let tagged = list_tags(&router, &url).await;
    assert_eq!(
        tagged.get(&outside).map(String::as_str),
        Some("value"),
        "case a key outside the reserved namespace: expected it to be stored, got {tagged:?}"
    );
}
