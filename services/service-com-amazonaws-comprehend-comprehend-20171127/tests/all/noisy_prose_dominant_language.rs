// SPDX-License-Identifier: CC0-1.0

//! What `DetectDominantLanguage` answers for prose that carries a token no language
//! writes.
//!
//! The modelled `Languages` member is an "array of languages that Amazon Comprehend
//! detected in the input text" whose "dominant language is always the first element"
//! (`smithy_query(query="operation",operation="DetectDominantLanguage",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! so the leading `LanguageCode` names the language the document is WRITTEN IN. Running
//! prose carries tokens that belong to no language at all — a typo, a build
//! identifier, a proper name, a word a reader upstream mis-recognised — and a document
//! is still written in the language of the words around them. The rule these suites
//! pin: the leading candidate is the language the document's words predominantly
//! belong to, and a MINORITY of tokens no language reads cleanly does not change it.
//!
//! The rows differ along what the rule generalises over: which language the prose is
//! in, what kind of odd token it carries, where in the sentence the token sits, how
//! many of them there are, and how long the document is. The sentence the issue
//! recorded is one row of the table.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// One document, and the language it is written in.
struct Document {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The `Text` the request carries.
    text: &'static str,
    /// The `LanguageCode` the leading candidate has to name: the language a reader of
    /// the document would say it is in.
    expected: &'static str,
}

/// Prose in one language carrying tokens that belong to none.
///
/// Every row is ordinary prose in ONE language plus odd tokens that are a minority of
/// its words: the language a reader would name is the `expected` code. The clean
/// sentence beside each noisy one is the control — the noise is what the row varies,
/// not the sentence.
const NOISY_DOCUMENTS: &[Document] = &[
    Document {
        case: "spanish, no odd token",
        text: "el paquete llega en el sexto de agosto",
        expected: "es",
    },
    Document {
        case: "spanish, one mis-recognised word in the middle",
        text: "el paroel llega en el sexto de agosto",
        expected: "es",
    },
    Document {
        case: "spanish, one mis-recognised word at the end",
        text: "el paquete llega en el sexto de agosbo",
        expected: "es",
    },
    Document {
        case: "spanish, two mis-recognised words of eight",
        text: "el paroel llega en el sexbo de agosto",
        expected: "es",
    },
    Document {
        case: "spanish, a foreign proper name",
        text: "la reunion con Zorblax empieza el martes por la manana",
        expected: "es",
    },
    Document {
        case: "english, no odd token",
        text: "the parcel arrives on the sixth of august",
        expected: "en",
    },
    Document {
        case: "english, one mis-recognised word",
        text: "the paroel arrives on the sixth of august",
        expected: "en",
    },
    Document {
        case: "english, a build identifier",
        text: "the harbor lights glow at night above the Zorblax K9 build",
        expected: "en",
    },
    Document {
        case: "portuguese, no odd token",
        text: "a encomenda chega no dia seis de agosto",
        expected: "pt",
    },
    Document {
        case: "portuguese, one mis-recognised word",
        text: "a encomenda chega no dia seis de agosbo",
        expected: "pt",
    },
    Document {
        case: "italian, one mis-recognised word",
        text: "il pacchetto arriva il sesbo giorno di agosto",
        expected: "it",
    },
    Document {
        case: "french, one mis-recognised word",
        text: "le colis arrive le sixieme jour du mois de aoub",
        expected: "fr",
    },
    Document {
        case: "german, one mis-recognised word",
        text: "das paket kommt am sechsben tag des monats august an",
        expected: "de",
    },
];

/// The leading `(LanguageCode, Score)` of a `Languages` array.
fn leading(case: &str, languages: &[Value]) -> (String, f64) {
    let first = languages
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a leading candidate, got no candidate"));
    (
        first["LanguageCode"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        first["Score"].as_f64().unwrap_or(f64::NAN),
    )
}

/// The `Languages` array `DetectDominantLanguage` answers `text` with.
async fn languages(comprehend: &Comprehend, text: &str) -> Vec<Value> {
    comprehend
        .ok("DetectDominantLanguage", &json!({ "Text": text }))
        .await["Languages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[tokio::test]
async fn a_minority_of_unreadable_tokens_does_not_change_the_dominant_language() {
    let comprehend = Comprehend::new();

    for Document {
        case,
        text,
        expected,
    } in NOISY_DOCUMENTS
    {
        let ranked = languages(&comprehend, text).await;
        let (code, score) = leading(case, &ranked);
        assert_eq!(
            code, *expected,
            "case {case:?}: the document's words are predominantly {expected:?}, so that \
             is the dominant language, got {code:?} in {ranked:?}"
        );
        assert!(
            score > 0.5,
            "case {case:?}: a document predominantly in one language is identified \
             decisively, so expected the leading Score past the 0.5 a caller gates on, \
             got {score} in {ranked:?}"
        );
    }
}

/// The other half of the same rule: the odd token is not IGNORED — it is a minority of
/// the evidence. A document whose words are MOSTLY unreadable is no longer identified
/// as decisively as the same sentence without them.
#[tokio::test]
async fn unreadable_tokens_still_weigh_against_the_identification() {
    let comprehend = Comprehend::new();

    let clean = "el paquete llega en el sexto de agosto";
    let noisy = "el paroel llega en el sexbo de agosto";
    let (clean_code, clean_score) = leading("clean", &languages(&comprehend, clean).await);
    let (noisy_code, noisy_score) = leading("noisy", &languages(&comprehend, noisy).await);

    assert_eq!(
        clean_code, noisy_code,
        "case \"noise does not move the dominant language\": expected {clean_code:?} \
         for both documents, got {noisy_code:?} for the noisy one"
    );
    assert!(
        noisy_score < clean_score,
        "case \"noise weighs against the identification\": two of the noisy document's \
         words read as no language cleanly, so it is identified less confidently than \
         the same sentence without them, got {noisy_score} against {clean_score}"
    );
}

/// The batch form is documented as this same inference over a batch of documents, so it
/// answers each document exactly what the single-document form answers it — one scorer,
/// not two that can disagree about a noisy sentence.
#[tokio::test]
async fn the_batch_form_identifies_a_noisy_document_the_same_way() {
    let comprehend = Comprehend::new();

    let text_list: Vec<&str> = NOISY_DOCUMENTS.iter().map(|row| row.text).collect();
    let batched = comprehend
        .ok(
            "BatchDetectDominantLanguage",
            &json!({ "TextList": text_list }),
        )
        .await;

    for (position, Document { case, text, .. }) in NOISY_DOCUMENTS.iter().enumerate() {
        let single = languages(&comprehend, text).await;
        let batch_entry = batched["ResultList"]
            .as_array()
            .and_then(|results| {
                results
                    .iter()
                    .find(|result| result["Index"].as_u64() == Some(position as u64))
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a batch result at index {position}, got {batched}")
            });
        assert_eq!(
            batch_entry["Languages"],
            Value::Array(single.clone()),
            "case {case:?}: the batch form shares the single-document inference, so it \
             reports the same ranked Languages, got {} against {single:?}",
            batch_entry["Languages"]
        );
    }
}
