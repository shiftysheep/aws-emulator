// SPDX-License-Identifier: CC0-1.0

//! The LANGUAGE the text Amazon Translate answers with is written in, across the
//! two services that can show it: Amazon Translate renders the text, and Amazon
//! Comprehend's own `DetectDominantLanguage` says which language the rendering
//! is in.
//!
//! RULE: `TranslateText` "Translates input text from the source language to the
//! target language" and its `TranslatedText` member is "The translated text"
//! (`smithy_query(query="operation",operation="TranslateText")`), so for a pair
//! the service serves the answer's BODY is written in the language
//! `TargetLanguageCode` names — not in the source language, and not in prose
//! about the request.
//!
//! Only these two services together can pin it. Which language a text is in is
//! not something this suite may assert by writing the expected sentence down:
//! that would pin one rendering rather than the rule. Amazon Comprehend's
//! identification engine is the emulator's own reader of a document's language,
//! so each row asks THAT service, in the same emulator, which language the
//! translation came back in.
//!
//! The rows span what the rule generalises over: the target language (four of
//! the languages both services name), the direction of the pair (into a language
//! and back into English), the text itself (sentences of ordinary English prose,
//! of different length and subject), and the case and punctuation it is written
//! in.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `x-amz-target` prefix Amazon Translate publishes, from that crate's
/// `OPERATIONS.md`.
const TRANSLATE_TARGET_PREFIX: &str = "AWSShineFrontendService_20170701";

/// The `x-amz-target` prefix Amazon Comprehend publishes, from that crate's
/// `OPERATIONS.md`.
const COMPREHEND_TARGET_PREFIX: &str = "Comprehend_20171127";

/// One emulator carrying both services over ONE shared engine, as the production
/// router builds them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are verified by the emulator, never by a service; these cases
    // are about the language of an answered text, so they sign with a fixed
    // scope and verify nothing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_translate_awsshinefrontendservice_20170701::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_comprehend_comprehend_20171127::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call, answered with the status and the parsed body.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("https://emulator.local/")
        .header("host", "emulator.local")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/us-east-1/\
                 {signing_name}/aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(body.to_string()))
        .expect("the request builds");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// The text `TranslateText` answers for one request, asserted to be a success.
async fn translated(
    router: &MultiServiceRouter,
    case: &str,
    text: &str,
    source: &str,
    target: &str,
) -> String {
    let (status, body) = call(
        router,
        "translate",
        &format!("{TRANSLATE_TARGET_PREFIX}.TranslateText"),
        &json!({
            "Text": text,
            "SourceLanguageCode": source,
            "TargetLanguageCode": target,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: TranslateText must answer 200, got {status} {body}"
    );
    assert_eq!(
        body["TargetLanguageCode"].as_str(),
        Some(target),
        "case {case:?}: the answer echoes the target language, got {body}"
    );
    body["TranslatedText"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the answer carries TranslatedText, got {body}"))
        .to_string()
}

/// Which language Amazon Comprehend reads `text` as: the first element of its
/// `Languages` list, which "is sorted in descending order of the score (the
/// dominant language is always the first element in the array)".
async fn dominant_language(router: &MultiServiceRouter, case: &str, text: &str) -> String {
    let (status, body) = call(
        router,
        "comprehend",
        &format!("{COMPREHEND_TARGET_PREFIX}.DetectDominantLanguage"),
        &json!({"Text": text}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DetectDominantLanguage must answer 200, got {status} {body}"
    );
    body["Languages"][0]["LanguageCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a dominant language, got {body}"))
        .to_string()
}

/// RULE: the text a served translation answers with is written in the language
/// `TargetLanguageCode` names, which is what Amazon Comprehend reads it as.
#[tokio::test]
async fn a_translation_comes_back_in_the_language_it_was_asked_for() {
    struct Row {
        case: &'static str,
        text: &'static str,
        source: &'static str,
        target: &'static str,
    }

    let rows = [
        Row {
            case: "an OCR'd English page line into Spanish",
            text: "the harbor lights glow at night and the parcel arrives on the sixth of \
                   august",
            source: "en",
            target: "es",
        },
        Row {
            case: "a longer English sentence into Spanish",
            text: "The old farmer walked slowly across the green field to feed his hungry \
                   brown cows.",
            source: "en",
            target: "es",
        },
        Row {
            case: "the source language detected rather than declared",
            text: "the old bridge crosses a wide river near the village and the market is \
                   quiet in the morning",
            source: "auto",
            target: "es",
        },
        Row {
            case: "English into French",
            text: "The young teacher reads a new book in the small garden behind the old \
                   house every evening.",
            source: "en",
            target: "fr",
        },
        Row {
            case: "English into German",
            text: "The farmer brings bread and milk to the village market before the first \
                   train arrives.",
            source: "en",
            target: "de",
        },
        Row {
            case: "English into Italian",
            text: "The family eats fruit and bread in the kitchen while the rain falls on the \
                   quiet street.",
            source: "en",
            target: "it",
        },
        Row {
            case: "English into Portuguese",
            text: "The doctor and the student wait for the bus near the hospital on a cold \
                   winter morning.",
            source: "en",
            target: "pt",
        },
    ];

    let router = emulator();
    for row in &rows {
        let answer = translated(&router, row.case, row.text, row.source, row.target).await;
        let read = dominant_language(&router, row.case, &answer).await;
        assert_eq!(
            read, row.target,
            "case {:?}: expected a translation read as {:?}, got {read:?}: {answer:?}",
            row.case, row.target
        );
        assert_ne!(
            answer.to_lowercase(),
            row.text.to_lowercase(),
            "case {:?}: the source text is not its own translation, got {answer:?}",
            row.case
        );
    }
}

/// RULE: the rule holds in both directions of a pair, so a text answered in the
/// target language is read back into English — and what comes back carries the
/// content words the English text was written with rather than the intermediate.
#[tokio::test]
async fn a_translation_read_back_recovers_the_english_it_was_made_from() {
    /// The content words a round trip must recover, each of which the lexicon
    /// holds for both legs.
    const CONTENT_WORDS: [&str; 4] = ["parcel", "arrives", "harbor", "night"];

    let english = "the parcel arrives at the harbor on a cold night";
    let router = emulator();
    for target in ["es", "fr", "it", "pt"] {
        let case = format!("en -> {target} -> en");
        let forward = translated(&router, &case, english, "en", target).await;
        let back = translated(&router, &case, &forward, target, "en").await;
        let back_lowered = back.to_lowercase();
        for word in CONTENT_WORDS {
            assert!(
                back_lowered.contains(word),
                "case {case:?}: the round trip must recover {word:?}, got {back:?} from \
                 {forward:?}"
            );
        }
        let read = dominant_language(&router, &case, &back).await;
        assert_eq!(
            read, "en",
            "case {case:?}: the back translation is read as English, got {read:?}: {back:?}"
        );
    }
}
