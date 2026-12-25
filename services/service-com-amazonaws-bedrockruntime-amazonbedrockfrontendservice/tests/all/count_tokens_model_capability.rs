// SPDX-License-Identifier: CC0-1.0

//! Which identifiers `CountTokens` answers a count for, end to end over the router.
//!
//! The rule under test: **the count is the TOKENIZER's of the foundation model it is made
//! for, so `CountTokens` is served only where `modelId` names, by its model id, a
//! foundation model whose tokenizer Amazon Bedrock counts with, and every other
//! identifier that resolves to a model is refused with the operation's modelled
//! `ValidationException` (400) carrying the fixed capability sentence.** Three kinds of
//! identifier are outside it: one naming a model whose tokenizer is not published for
//! counting, one naming its model THROUGH an inference profile — a routing resource,
//! which has no tokenizer of its own — and one naming it by ARN, which names a resource
//! of an account rather than the model id this operation counts for, where this
//! operation's `modelId` is "the unique identifier or ARN of the foundation model to use
//! for token counting" (`smithy_query(query="operation",operation="CountTokens")`, whose
//! member targets `FoundationModelVersionIdentifier` while the inference operations take
//! `ConversationalModelId`).
//!
//! What the rule does NOT change is identifier resolution itself: an identifier naming no
//! model at all is still the invalid-identifier refusal, and one naming a model past its
//! end of life is still that resource not being found — those refusals are decided before
//! any capability is, and are pinned here beside the capability rows so the three classes
//! cannot collapse into one another.
//!
//! The rows span what the rule generalises over: how the identifier names its model (bare
//! id, `foundation-model` ARN, cross-region profile id, `inference-profile` ARN), and which
//! model it names (a counting model, a text model of another family, a model of another
//! modality, a retired one, none at all).

use serde_json::{json, Value};
use service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::state;

use crate::bedrock_runtime_inference::{emulator, encode_path, post_json};

/// A model whose tokenizer this emulator's inventory publishes the count for, and the same
/// model named every other way a `modelId` may name it.
const COUNTING_MODEL: &str = "anthropic.claude-3-5-sonnet-20241022-v2:0";

/// What a `CountTokens` request names its input with, in both the forms the union admits.
fn converse_input() -> Value {
    json!({ "input": { "converse": {
        "system": [{ "text": "Answer in one word." }],
        "messages": [{ "role": "user", "content": [{ "text": "Name one planet." }] }],
    } } })
}

/// The same prompt as an `InvokeModel` body, base64 as the `@httpPayload` blob is carried.
/// The codec is the one the wire protocol itself uses, from `aws-smithy-types`.
fn invoke_model_input() -> Value {
    let body = br#"{"anthropic_version":"bedrock-2023-05-31","max_tokens":64,"system":"Answer in one word.","messages":[{"role":"user","content":[{"type":"text","text":"Name one planet."}]}]}"#;
    json!({ "input": { "invokeModel": {
        "body": ::aws_smithy_types::base64::encode(body),
    } } })
}

/// One identifier, and what `CountTokens` answers for it.
struct Row {
    case: &'static str,
    model_id: &'static str,
    status: u16,
    /// The modelled error code, empty for a row that is served.
    code: &'static str,
    /// The message the refusal carries, where the service's message for the class is a
    /// fixed one.
    message: Option<&'static str>,
}

/// The table. Every refused row names a model the service RESOLVES — the capability rows
/// name the very model the first rows are served for — so each row is refused for the
/// reason its case states and not for an identifier the service cannot read.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the bare id of a model whose tokenizer is published for counting",
            model_id: COUNTING_MODEL,
            status: 200,
            code: "",
            message: None,
        },
        Row {
            case: "the foundation-model ARN of that same model",
            model_id:
                "arn:aws:bedrock:us-east-1::foundation-model/anthropic.claude-3-5-sonnet-20241022-v2:0",
            status: 400,
            code: "ValidationException",
            message: Some(state::COUNT_TOKENS_UNSUPPORTED_MESSAGE),
        },
        Row {
            case: "that same model named through a cross-region inference profile",
            model_id: "us.anthropic.claude-3-5-sonnet-20241022-v2:0",
            status: 400,
            code: "ValidationException",
            message: Some(state::COUNT_TOKENS_UNSUPPORTED_MESSAGE),
        },
        Row {
            case: "that same model named through an inference-profile ARN",
            model_id:
                "arn:aws:bedrock:us-east-1:000000000000:inference-profile/eu.anthropic.claude-3-5-sonnet-20241022-v2:0",
            status: 400,
            code: "ValidationException",
            message: Some(state::COUNT_TOKENS_UNSUPPORTED_MESSAGE),
        },
        Row {
            case: "a text model of another family, whose tokenizer is not published for \
                   counting",
            model_id: "amazon.nova-lite-v1:0",
            status: 400,
            code: "ValidationException",
            message: Some(state::COUNT_TOKENS_UNSUPPORTED_MESSAGE),
        },
        Row {
            case: "a model of another modality altogether",
            model_id: "amazon.titan-embed-text-v2:0",
            status: 400,
            code: "ValidationException",
            message: Some(state::COUNT_TOKENS_UNSUPPORTED_MESSAGE),
        },
        Row {
            case: "a model past its end of life, which is the resource not being found",
            model_id: "anthropic.claude-v2",
            status: 404,
            code: "ResourceNotFoundException",
            message: Some(state::END_OF_LIFE_MESSAGE),
        },
        Row {
            case: "an identifier naming no model at all",
            model_id: "nobody.such-model-v1",
            status: 400,
            code: "ValidationException",
            message: Some(state::INVALID_MODEL_IDENTIFIER_MESSAGE),
        },
    ]
}

/// RULE: `CountTokens` answers a count only where `modelId` names, by its model id, a
/// foundation model whose tokenizer Amazon Bedrock counts with; an identifier that
/// resolves to a model outside that set — one of another family or modality, the model
/// named through an inference profile rather than as the foundation model, or named by
/// ARN rather than by its model id — is refused with `ValidationException`
/// (400) and the capability sentence, while an identifier that resolves to no model keeps
/// the refusal resolution itself owes. Each form of the input is asserted to earn the same
/// answer, since what is decided here is the MODEL and not the input.
#[tokio::test]
async fn a_count_is_served_only_for_a_foundation_model_whose_tokenizer_is_counted_with() {
    let router = emulator();

    for row in rows() {
        for (form, input) in [
            ("the converse arm", converse_input()),
            ("the invokeModel arm", invoke_model_input()),
        ] {
            let case = format!("{} / {form}", row.case);
            let call = post_json(
                &router,
                &format!("/model/{}/count-tokens", encode_path(row.model_id)),
                &input,
            )
            .await;
            assert_eq!(
                call.status,
                row.status,
                "case {case:?}: expected HTTP {}, got {} / {}",
                row.status,
                call.status,
                String::from_utf8_lossy(&call.body)
            );
            if row.status == 200 {
                assert!(
                    call.json()["inputTokens"].as_i64().is_some_and(|count| count > 0),
                    "case {case:?}: expected a positive count, got {}",
                    call.json()
                );
                continue;
            }
            // A refusal names its error shape on the wire, which is how a client that
            // never reads the body classifies it.
            assert_eq!(
                call.error_code(),
                row.code,
                "case {case:?}: expected the refusal to name {}, got {:?}",
                row.code,
                call.error_code()
            );
            assert!(
                !call.header("x-amzn-errortype").is_empty(),
                "case {case:?}: expected the error type on the wire, got the headers {:?}",
                call.headers
            );
            if let Some(message) = row.message {
                assert_eq!(
                    call.json()["message"].as_str(),
                    Some(message),
                    "case {case:?}: expected the message {message:?}, got {}",
                    call.json()
                );
            }
        }
    }
}

/// RULE (the same one, read off the inventory rather than a hand-written list): every model
/// the inventory carries is either one this operation counts for or one it refuses with the
/// capability sentence, and naming any of them through a cross-region inference profile
/// refuses the count — so no row of the catalogue can drift out of the rule.
#[tokio::test]
async fn every_catalogued_model_is_either_counted_for_or_refused_the_count() {
    let (engine, router) = crate::bedrock_runtime_inference::emulator_with_engine();
    let state_store = state::service_state(&*engine).expect("the service state store");
    // The models this operation serves, read off the inventory that records the capability.
    let counted: Vec<String> = {
        let guard = state_store.lock();
        guard
            .models
            .values()
            .filter(|entry| entry.supports_count_tokens)
            .map(|entry| entry.model_id.clone())
            .collect()
    };
    assert!(
        !counted.is_empty(),
        "expected the inventory to publish the count for at least one model, got none"
    );

    for model_id in counted {
        let served = post_json(
            &router,
            &format!("/model/{}/count-tokens", encode_path(&model_id)),
            &converse_input(),
        )
        .await;
        assert_eq!(
            served.status,
            200,
            "case {model_id:?}: a model the inventory counts for must be served, got {} / {}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        // The SAME model, named through the cross-region profile that routes to it.
        let through_profile = post_json(
            &router,
            &format!("/model/{}/count-tokens", encode_path(&format!("us.{model_id}"))),
            &converse_input(),
        )
        .await;
        assert_eq!(
            through_profile.status,
            400,
            "case {model_id:?}: naming the model through an inference profile names no \
             foundation model to count with, got {} / {}",
            through_profile.status,
            String::from_utf8_lossy(&through_profile.body)
        );
        assert_eq!(
            through_profile.json()["message"].as_str(),
            Some(state::COUNT_TOKENS_UNSUPPORTED_MESSAGE),
            "case {model_id:?}: expected the capability sentence, got {}",
            through_profile.json()
        );
    }
}
