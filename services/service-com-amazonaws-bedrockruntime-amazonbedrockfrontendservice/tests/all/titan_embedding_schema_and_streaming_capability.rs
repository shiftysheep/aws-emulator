// SPDX-License-Identifier: CC0-1.0

//! The Amazon Titan Text Embeddings request object and the streaming capability gate, over
//! this service's own wire.
//!
//! RULE 1: the embedding request object of a Titan Text Embeddings model is CLOSED around
//! the members that model publishes — a key it does not declare is refused rather than
//! dropped, `inputText` carries the published number of characters, and `dimensions` names
//! one of the published sizes — each refusal being a `ValidationException` (400) in that
//! provider's own wording for the class.
//!
//! RULE 2: the answer reports the vector under every published representation the request
//! asked for under `embeddingTypes`, with the top-level `embedding` carrying the
//! floating-point one and carrying it only where that representation was asked for.
//!
//! RULE 3: a model whose answer is ONE value rather than a turn generated in increments is
//! served by `InvokeModel` and refused by `InvokeModelWithResponseStream` on the streaming
//! CAPABILITY — not as an identifier the service does not know, which the same identifier
//! being served by `InvokeModel` would contradict.
//!
//! The rows span what each rule generalises over: which key is extraneous, which bound the
//! text breaks, which size and which representation the request names, and which provider's
//! embedding model the streaming action was called on.

use serde_json::{json, Value};

use crate::bedrock_runtime_inference::{emulator, encode_path, post_json, send};

/// The current Amazon text-embedding model, which publishes both a choice of vector size and
/// a choice of representation.
const TITAN_V2: &str = "amazon.titan-embed-text-v2:0";

/// The published maximum characters of one `inputText` ("Amazon Titan Text Embeddings" in
/// the Amazon Bedrock User Guide).
const MAX_INPUT_CHARACTERS: usize = 50_000;

/// One `InvokeModel` call against a model, with the raw bytes of the provider's request
/// object.
async fn invoke(
    router: &smithy_server_runtime::MultiServiceRouter,
    model_id: &str,
    body: Vec<u8>,
) -> crate::bedrock_runtime_inference::Call {
    send(
        router,
        "POST",
        &format!("/model/{}/invoke", encode_path(model_id)),
        &[("content-type", "application/json")],
        body,
    )
    .await
}

/// RULE: a Titan Text Embeddings body outside the published request object is refused with
/// `ValidationException` (400) and that provider's own sentence for the class.
#[tokio::test]
async fn a_titan_embedding_body_outside_the_published_request_object_is_refused() {
    let router = emulator();
    let over_long = "a".repeat(MAX_INPUT_CHARACTERS + 1);
    // (case, the body, the whole refusal owed)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "an empty text",
            json!({"inputText": "", "dimensions": 256}),
            "Malformed input request: expected minLength: 1, actual: 0, please reformat your \
             input and try again."
                .to_string(),
        ),
        (
            "a text one character past the published maximum",
            json!({"inputText": over_long, "dimensions": 256}),
            format!(
                "Malformed input request: expected maxLength: {MAX_INPUT_CHARACTERS}, actual: \
                 {}, please reformat your input and try again.",
                MAX_INPUT_CHARACTERS + 1
            ),
        ),
        (
            "a text-generation parameter mixed into an embedding body",
            json!({"inputText": "lantern", "dimensions": 256, "maxTokenCount": 5}),
            "Malformed input request: extraneous key [maxTokenCount] is not permitted, please \
             reformat your input and try again."
                .to_string(),
        ),
        (
            "another provider's member in a Titan body",
            json!({"inputText": "lantern", "truncate": "END"}),
            "Malformed input request: extraneous key [truncate] is not permitted, please \
             reformat your input and try again."
                .to_string(),
        ),
        (
            "a vector size between two the model publishes",
            json!({"inputText": "lantern", "dimensions": 384}),
            "Malformed input request: #: only 1 subschema matches out of 2, please reformat \
             your input and try again."
                .to_string(),
        ),
        (
            "a vector size above every one the model publishes",
            json!({"inputText": "lantern", "dimensions": 2048}),
            "Malformed input request: #: only 1 subschema matches out of 2, please reformat \
             your input and try again."
                .to_string(),
        ),
    ];
    for (case, body, expected) in rows {
        let call = invoke(
            &router,
            TITAN_V2,
            serde_json::to_vec(&body).expect("a serializable test body"),
        )
        .await;
        assert_eq!(
            call.status,
            400,
            "case {case:?}: expected the request to be refused, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            call.error_code()
        );
        let message = call.json()["message"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The sizes the model DOES publish are served: the published set itself is inside the
    // schema that refused the sizes above.
    for size in [256_usize, 512, 1024] {
        let call = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(TITAN_V2)),
            &json!({"inputText": "lantern", "dimensions": size, "normalize": true}),
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case \"the published size {size}\": expected the embedding to be served, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.json()["embedding"].as_array().map(Vec::len),
            Some(size),
            "case \"the published size {size}\": expected a vector of {size} values, got {}",
            call.json()
        );
    }
}

/// RULE: the published character bound of `inputText` is INCLUSIVE — a text of exactly the
/// published maximum is embedded, as one of a single character is — and a body naming no
/// vector size is answered the invoked model's own published size, as a unit vector reported
/// under the floating-point representation and the top level alike, which the same text
/// answers again on every call.
///
/// The rows are the published range's own ends; the lengths OUTSIDE it (none, and one
/// character past the maximum) are the refusal rows of
/// [`a_titan_embedding_body_outside_the_published_request_object_is_refused`], so the two
/// together read the bound from both sides.
#[tokio::test]
async fn the_published_character_bound_is_inclusive_and_the_default_size_answer_is_stable() {
    let router = emulator();
    // The values the model's own vector carries when a request names no size ("Amazon Titan
    // Text Embeddings": 1 024 for V2).
    const PUBLISHED_DIMENSIONS: usize = 1_024;
    // (case, the text, the characters it carries). The longest row is one term rather than a
    // prose text: the published character maximum is far above what the model's own context
    // window holds in WORDS, and a text past that window is a different rule's refusal.
    let rows: [(&str, String, usize); 3] = [
        ("a text of the published minimum length", "l".to_string(), 1),
        (
            "a text well inside the published bounds",
            "lantern on the quay ".repeat(100),
            2_000,
        ),
        (
            "a text of exactly the published maximum",
            "a".repeat(MAX_INPUT_CHARACTERS),
            MAX_INPUT_CHARACTERS,
        ),
    ];
    for (case, text, characters) in rows {
        assert_eq!(
            text.chars().count(),
            characters,
            "case {case:?}: the row's own text carries {characters} characters"
        );
        let body = json!({"inputText": text, "normalize": true});
        let call = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(TITAN_V2)),
            &body,
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case {case:?}: expected the embedding to be served, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        let answered = call.json();
        let vector = answered["embedding"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a vector, got {answered}"))
            .clone();
        assert_eq!(
            vector.len(),
            PUBLISHED_DIMENSIONS,
            "case {case:?}: expected the model's own {PUBLISHED_DIMENSIONS} values, got {}",
            vector.len()
        );
        assert!(
            vector
                .iter()
                .all(|value| value.as_f64().is_some_and(|value| (-1.0..=1.0).contains(&value))),
            "case {case:?}: expected every value of a unit vector to lie in -1..=1, got {answered}"
        );
        assert_eq!(
            answered["embeddingsByType"]
                .as_object()
                .map(|by_type| by_type.keys().cloned().collect::<Vec<String>>()),
            Some(vec!["float".to_string()]),
            "case {case:?}: expected the floating-point representation alone, got {answered}"
        );
        assert_eq!(
            answered["embeddingsByType"]["float"], answered["embedding"],
            "case {case:?}: expected the floating-point representation to be the top-level \
             vector, got {answered}"
        );
        assert!(
            answered["inputTextTokenCount"].as_i64().is_some_and(|count| count >= 1),
            "case {case:?}: expected the input's token count to be reported, got {answered}"
        );
        // The same text answers the same vector, which is what a client that stored a vector
        // for a text relies on.
        let again = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(TITAN_V2)),
            &body,
        )
        .await;
        assert_eq!(
            again.json()["embedding"],
            answered["embedding"],
            "case {case:?}: expected the same text to answer the same vector"
        );
    }
}

/// RULE: the answer reports the vector under every published representation the request
/// asked for, and the top-level `embedding` carries the floating-point one alone — a request
/// that asked only for the quantized vector is answered only that vector.
#[tokio::test]
async fn the_answer_reports_the_vector_under_every_representation_the_request_asked_for() {
    let router = emulator();
    let text = "a lantern on the quay";
    // The floating-point vector the same text answers, which every representation below is
    // read against.
    let floats = post_json(
        &router,
        &format!("/model/{}/invoke", encode_path(TITAN_V2)),
        &json!({"inputText": text, "dimensions": 256}),
    )
    .await
    .json();
    assert_eq!(
        floats["embeddingsByType"]["float"], floats["embedding"],
        "case \"no representation asked for\": expected the floating-point representation to be \
         the top-level vector, got {floats}"
    );
    assert_eq!(
        floats["embeddingsByType"]
            .as_object()
            .map(|by_type| by_type.keys().cloned().collect::<Vec<String>>()),
        Some(vec!["float".to_string()]),
        "case \"no representation asked for\": expected the floating-point representation \
         alone, got {floats}"
    );

    // (case, the representations asked for, whether the top-level vector is carried, the
    // representations the answer must hold)
    let rows: [(&str, Value, bool, &[&str]); 3] = [
        (
            "the floating-point vector",
            json!(["float"]),
            true,
            &["float"],
        ),
        ("the quantized vector alone", json!(["binary"]), false, &["binary"]),
        (
            "both representations",
            json!(["float", "binary"]),
            true,
            &["float", "binary"],
        ),
    ];
    for (case, types, carries_embedding, representations) in rows {
        let call = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(TITAN_V2)),
            &json!({"inputText": text, "dimensions": 256, "embeddingTypes": types}),
        )
        .await;
        assert_eq!(
            call.status,
            200,
            "case {case:?}: expected the embedding to be served, got {} / {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        let answered = call.json();
        assert_eq!(
            answered.get("embedding").is_some(),
            carries_embedding,
            "case {case:?}: expected the top-level vector to be carried: {carries_embedding}, \
             got {answered}"
        );
        let by_type = answered["embeddingsByType"]
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected one vector per representation, got {answered}"));
        let held: Vec<String> = by_type.keys().cloned().collect();
        assert_eq!(
            held,
            representations
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the representations {representations:?}, got {held:?}"
        );
        for (name, vector) in &by_type {
            let values = vector
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected {name} to carry a vector, got {vector}"));
            assert_eq!(
                values.len(),
                256,
                "case {case:?}: expected 256 values under {name}, got {}",
                values.len()
            );
        }
        // The quantized representation is one bit per value of the floating-point vector —
        // a locality-sensitive quantization of the very vector the same text answers, whose
        // agreement is what a bit-packed index ranks by (`state::embedding`'s own tests pin
        // that ranking).
        if let Some(bits) = by_type.get("binary").and_then(Value::as_array) {
            assert_eq!(
                bits.len(),
                floats["embedding"].as_array().map_or(0, Vec::len),
                "case {case:?}: expected one bit per value of the vector, got {} bits",
                bits.len()
            );
            assert!(
                bits.iter()
                    .all(|bit| matches!(bit.as_u64(), Some(0 | 1))),
                "case {case:?}: every value of the quantized vector is one bit, got \
                 {by_type:?}"
            );
            let set = bits
                .iter()
                .filter(|bit| bit.as_u64() == Some(1))
                .count();
            assert!(
                (64..=192).contains(&set),
                "case {case:?}: expected a balanced bit string of 256 bits, got {set} set"
            );
        }
        if carries_embedding {
            assert_eq!(
                by_type["float"], answered["embedding"],
                "case {case:?}: expected the floating-point representation to be the top-level \
                 vector, got {answered}"
            );
        }
    }
}

/// RULE: `InvokeModelWithResponseStream` refuses a model whose answer is one value rather
/// than a turn delivered in increments on the streaming CAPABILITY, while `InvokeModel`
/// serves the very same identifier and body.
#[tokio::test]
async fn the_response_stream_action_refuses_a_model_its_unary_sibling_serves() {
    let router = emulator();
    // (case, the model, the body that model's provider publishes)
    let rows: [(&str, &str, Value); 3] = [
        (
            "the current Amazon text-embedding model",
            TITAN_V2,
            json!({"inputText": "lantern", "dimensions": 256, "normalize": true}),
        ),
        (
            "the first-generation Amazon text-embedding model",
            "amazon.titan-embed-text-v1",
            json!({"inputText": "lantern"}),
        ),
        (
            "another provider's text-embedding model",
            "cohere.embed-english-v3",
            json!({"texts": ["lantern"], "input_type": "search_document"}),
        ),
    ];
    for (case, model_id, body) in rows {
        // The unary action serves it, so the model is PRESENT.
        let served = post_json(
            &router,
            &format!("/model/{}/invoke", encode_path(model_id)),
            &body,
        )
        .await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected the unary action to serve the model, got {} / {}",
            served.status,
            String::from_utf8_lossy(&served.body)
        );
        let streamed = send(
            &router,
            "POST",
            &format!(
                "/model/{}/invoke-with-response-stream",
                encode_path(model_id)
            ),
            &[("content-type", "application/json")],
            serde_json::to_vec(&body).expect("a serializable test body"),
        )
        .await;
        assert_eq!(
            streamed.status,
            400,
            "case {case:?}: expected the streaming action to refuse the model, got {} / {}",
            streamed.status,
            String::from_utf8_lossy(&streamed.body)
        );
        assert_eq!(
            streamed.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            streamed.error_code()
        );
        let message = streamed.json()["message"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            message, "The model is unsupported for streaming.",
            "case {case:?}: expected the streaming-capability refusal, got {message:?}"
        );
    }

    // A model that DOES generate a turn still streams, so the refusal above is about the
    // capability and not about the action.
    let streamed = send(
        &router,
        "POST",
        &format!(
            "/model/{}/invoke-with-response-stream",
            encode_path("amazon.titan-text-lite-v1")
        ),
        &[("content-type", "application/json")],
        br#"{"inputText":"Name a colour."}"#.to_vec(),
    )
    .await;
    assert_eq!(
        streamed.status,
        200,
        "case \"a text model\": expected the stream to be served, got {} / {}",
        streamed.status,
        String::from_utf8_lossy(&streamed.body)
    );
}
