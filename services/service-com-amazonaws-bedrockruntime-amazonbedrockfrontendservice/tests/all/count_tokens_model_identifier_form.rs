// SPDX-License-Identifier: CC0-1.0

//! How `CountTokens` words a `modelId` it cannot read, end to end over the router.
//!
//! The rule under test: **a `modelId` outside the form its member publishes
//! (`FoundationModelVersionIdentifier`: `@length 1..256`,
//! `@pattern ^[a-zA-Z_\.\-/0-9:]+$`,
//! `smithy_query(query="shape",shape="FoundationModelVersionIdentifier")`) is refused
//! with the service's fixed model-identifier sentence — the same sentence an identifier
//! inside that form but naming no model earns — and that sentence quotes neither the
//! submitted value nor the requirement it broke.** So a client cannot tell a malformed
//! identifier from one that names nothing, and neither the request's value nor the
//! member's pattern leaks into a message AWS keeps opaque.
//!
//! The rows span what the rule generalises over: WHICH requirement the value breaks (a
//! character outside the set, a length past the published maximum), which character it
//! is, where in the value it sits, and whether the value is inside the form but names
//! nothing — with a served call and a value at the published length bound beside them,
//! so the sentence is not simply what every request gets.

use serde_json::{json, Value};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;

use crate::bedrock_runtime_inference::{emulator, post_json};

/// A model whose tokenizer this emulator's inventory publishes the count for.
const COUNTING_MODEL: &str = "anthropic.claude-3-5-sonnet-20241022-v2:0";

/// What a `CountTokens` request names its input with.
fn converse_input() -> Value {
    json!({ "input": { "converse": {
        "messages": [{ "role": "user", "content": [{ "text": "Name one planet." }] }],
    } } })
}

/// `value` percent-encoded for the single path segment the `modelId` label occupies.
///
/// Everything outside the unreserved set is escaped, which is what an SDK does with a
/// label: the rows below carry characters a raw URI cannot hold at all (a space, a `#`,
/// a character outside ASCII), and the point of each row is the value the service
/// DECODES, not the spelling on the wire.
fn encode_label(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.as_bytes() {
        let character = char::from(*byte);
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '~') {
            encoded.push(character);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// RULE: a `modelId` outside the form its member publishes is refused 400
/// `ValidationException` with the fixed model-identifier sentence, which carries no value
/// of the request and names no requirement; an identifier inside the form that names no
/// model earns the same sentence, and one naming a counted model is served.
#[tokio::test]
async fn a_model_identifier_outside_its_published_form_is_refused_in_one_fixed_sentence() {
    let router = emulator();
    // The character set the member publishes admits letters of either case, digits and
    // `_ . - / :` and nothing else, and the value is at most 256 characters
    // (`state::MAX_FOUNDATION_MODEL_IDENTIFIER_LENGTH`).
    let past_the_bound = "a".repeat(state::MAX_FOUNDATION_MODEL_IDENTIFIER_LENGTH + 1);
    let at_the_bound = "a".repeat(state::MAX_FOUNDATION_MODEL_IDENTIFIER_LENGTH);

    // (case, the modelId as the caller spells it, whether it is served)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "a counted model named by its model id",
            COUNTING_MODEL.to_string(),
            true,
        ),
        (
            "a character outside the set, in the middle",
            "anthropic.claude-haiku!v1:0".to_string(),
            false,
        ),
        (
            "a character outside the set, at the end",
            format!("{COUNTING_MODEL}#"),
            false,
        ),
        (
            "a space, which the set does not admit",
            "not a model id".to_string(),
            false,
        ),
        (
            "a character outside ASCII altogether",
            "anthropic.claudé-v1".to_string(),
            false,
        ),
        (
            "one character past the published length",
            past_the_bound,
            false,
        ),
        (
            "at the published length, naming no model",
            at_the_bound,
            false,
        ),
        (
            "every admitted character class, naming no model",
            "Vendor_9.model-9/line:9".to_string(),
            false,
        ),
    ];

    for (case, model_id, served) in rows {
        let call = post_json(
            &router,
            &format!("/model/{}/count-tokens", encode_label(&model_id)),
            &converse_input(),
        )
        .await;
        if served {
            assert_eq!(
                call.status,
                200,
                "case {case:?}: expected the count to be served, got {} / {}",
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            continue;
        }
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected HTTP 400, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.error_code(),
            "ValidationException",
            "case {case:?}: expected the refusal to name ValidationException, got {:?}",
            call.error_code()
        );
        let message = call.json()["message"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            message,
            state::INVALID_MODEL_IDENTIFIER_MESSAGE,
            "case {case:?}: expected the fixed identifier sentence, got {message:?}"
        );
        // The sentence is fixed text: nothing of the request and nothing of the member's
        // own requirement is in it.
        assert!(
            !message.contains(model_id.get(..8).unwrap_or(model_id.as_str()))
                && !message.contains("pattern")
                && !message.contains("validation error"),
            "case {case:?}: expected a sentence carrying neither the value nor the \
             requirement, got {message:?}"
        );
    }
}
