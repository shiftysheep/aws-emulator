// SPDX-License-Identifier: CC0-1.0

//! A capital is read as a NAME only where the document's own orthography does not
//! explain it.
//!
//! The rule: `PartOfSpeechTagType` draws `NOUN` and `PROPN` apart — a common noun names
//! a KIND of thing, a name names one particular thing — and which of the two a word of a
//! document is depends on the word's own class and the position it stands in, never on
//! the writer's orthography. A capital away from the start of a sentence marks a name in
//! running English text, which is why it is read as one; but where the document itself
//! put that capital there for a reason of its own — a line whose every content word
//! carries one, a title whose run of capitalised words reaches past the few words a name
//! is written with, a language that capitalises every common noun it writes — the capital
//! says nothing about any one word, so the words are read from their own classes and
//! their positions and a common noun among them comes back `NOUN`.
//!
//! The same orthography read the other way: where a document DOES mark its names with
//! capitals, a word it writes in lower case is evidence against the name reading, so a
//! form a place or given-name list also carries is the ordinary word the document used;
//! where it marks nothing — a document written in lower case — that list is what
//! tells a name there at all.
//!
//! The rows differ along the orthography that explains the capital and along the LENGTH
//! of the capitalised run, including the published bound itself and one word short of
//! it, and the rule is asserted through `DetectSyntax` and through the batched
//! `BatchDetectSyntax` over the same documents, since batching changes only how many
//! documents one request carries.

use serde_json::json;

use crate::comprehend_client::Comprehend;
// A token's reading is read the ONE way every tagging suite reads it, and asserted the
// one way, rather than with a second copy of either helper.
use crate::token_tags_entity_types_and_key_phrase_spans::{assert_tags, tags_of};

/// `(case, language, document, the (word, tag) readings the answer must carry)`.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The tags are the Universal Dependencies v2 classes the modelled
/// `PartOfSpeechTagType` values name
/// (`smithy_query(query="shape",shape="PartOfSpeechTagType",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`).
///
/// `globex` is a form no lexicon of this service carries, so nothing but a capital can
/// speak for the name reading of it; `paris` is a city and `john` a given name the
/// service's own name lexicons carry
/// (`crate::ops::detect_entities::names_an_entity`).
const ROWS: &[Row] = &[
    (
        // The control: running prose, where a capital away from the start of a sentence
        // is the only thing that marks a name and is read as one.
        "a name in running prose",
        "en",
        "The report from Globex arrived in Paris yesterday.",
        &[("Globex", "PROPN"), ("Paris", "PROPN"), ("report", "NOUN")],
    ),
    (
        // A heading in title case: every content word carries a capital and the function
        // words between them do not, which is the orthography of a title and no
        // distinction drawn on any one word.
        "a title-cased heading with lower-case function words",
        "en",
        "Annual Report of the Finance Committee on the Shipment Delays",
        &[
            ("Finance", "NOUN"),
            ("Committee", "NOUN"),
            ("Shipment", "NOUN"),
            ("Delays", "NOUN"),
        ],
    ),
    (
        // The same orthography INSIDE running text: the sentence draws a case
        // distinction, and the title quoted in it still capitalises its own words, so the
        // run that reaches past a name's few words is read from those words' classes.
        "a title set inside a sentence",
        "en",
        "The auditor filed the Annual Finance Committee Shipment Summary yesterday.",
        &[
            ("Finance", "NOUN"),
            ("Committee", "NOUN"),
            ("Shipment", "NOUN"),
            ("Summary", "NOUN"),
            ("auditor", "NOUN"),
        ],
    ),
    (
        // One word short of the bound: three capitalised words in running prose are a
        // name, which is what a name is written with, so the run is left to be read as
        // one.
        "a three-word name in running prose",
        "en",
        "The parcel reached Globex Shipment Services and stayed there.",
        &[
            ("Globex", "PROPN"),
            ("Shipment", "PROPN"),
            ("Services", "PROPN"),
            ("parcel", "NOUN"),
        ],
    ),
    (
        // The bound itself: a fourth capitalised word takes the run past a name. The
        // trade-off is deliberate — a genuine four-word organisation name reads as the
        // common nouns it is written with — because nothing in the text tells a title
        // from a long name, and a title is what the orthography of such a run states.
        "a four-word capitalised run in running prose",
        "en",
        "The parcel reached Globex Shipment Services Division and stayed there.",
        &[
            ("Shipment", "NOUN"),
            ("Services", "NOUN"),
            ("Division", "NOUN"),
            ("parcel", "NOUN"),
        ],
    ),
    (
        // A document written in lower case marks no name with a capital, so the name
        // lexicon is what tells a name there at all.
        "a document written in lower case",
        "en",
        "the report from globex arrived in paris yesterday",
        &[("paris", "PROPN"), ("globex", "NOUN"), ("report", "NOUN")],
    ),
    (
        // The other direction: this document DOES mark its names with capitals, and it
        // writes `paris` in lower case, so the word is not one of them.
        "a lower-case form in a document that marks its names",
        "en",
        "The report from Globex arrived in paris yesterday.",
        &[("Globex", "PROPN"), ("paris", "NOUN"), ("report", "NOUN")],
    ),
    (
        // The regression guard for the line rule: a clause whose only lower-case words
        // are the ones holding it together still names the things it names — it carries
        // fewer capitals than a title is written with, so the distinction stands.
        "a short clause whose lower-case words are all function words",
        "en",
        "Globex is in Paris.",
        &[("Globex", "PROPN"), ("Paris", "PROPN")],
    ),
    (
        // A language whose orthography capitalises every common noun it writes: the
        // capital is the writer's wherever it stands.
        "a language that capitalises its common nouns",
        "de",
        "Der Bericht beschreibt die Leistung der Abteilung.",
        &[("Bericht", "NOUN"), ("Leistung", "NOUN"), ("Abteilung", "NOUN")],
    ),
];

#[tokio::test]
async fn a_capital_the_documents_own_orthography_explains_is_no_name() {
    let comprehend = Comprehend::new();

    for (case, language, text, expected) in ROWS {
        let answer = comprehend
            .ok(
                "DetectSyntax",
                &json!({ "Text": text, "LanguageCode": language }),
            )
            .await;
        assert_tags(case, &tags_of(case, &answer), expected);
    }
}

#[tokio::test]
async fn the_batched_operation_reads_the_same_orthography() {
    let comprehend = Comprehend::new();

    // One batch per language, since one `LanguageCode` covers every document of a batch.
    for language in ["en", "de"] {
        let rows: Vec<&Row> = ROWS.iter().filter(|(_, code, _, _)| *code == language).collect();
        let answer = comprehend
            .ok(
                "BatchDetectSyntax",
                &json!({
                    "TextList": rows.iter().map(|(_, _, text, _)| *text).collect::<Vec<&str>>(),
                    "LanguageCode": language,
                }),
            )
            .await;
        let results = answer["ResultList"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("expected a ResultList, got {answer}"));
        assert_eq!(
            results.len(),
            rows.len(),
            "expected one result per document of the {language} batch, got {answer}"
        );
        for ((case, _, _, expected), result) in rows.iter().zip(&results) {
            assert_tags(case, &tags_of(case, result), expected);
        }
    }
}
