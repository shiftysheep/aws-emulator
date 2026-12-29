// SPDX-License-Identifier: CC0-1.0

//! `Phonemes` and `CrossReferences`: the two additional features that report what
//! the catalog records BESIDE a place's own text — how its names are pronounced
//! (`PhonemeDetails`, "how the various components of the result's address are
//! pronounced in various languages") and which third-party suppliers carry the
//! place (`CrossReference`, "a reference to a third-party supplier's identifier for
//! a place").
//!
//! The rule under test is the gating rule every additional feature of this service
//! obeys, read on these two values: the member is reported when the request names
//! the value AND the record holds something for it, and is absent otherwise — with
//! the pronunciations being those of the names the result ITSELF reports, so a
//! request that renders a result in another language is answered with the
//! pronunciations of the name it was served.
//!
//! The rows cross the four operations whose own `*AdditionalFeature` enum declares
//! both values (`GetPlaceAdditionalFeature`, `SearchTextAdditionalFeature`,
//! `SearchNearbyAdditionalFeature`, `SuggestAdditionalFeature`) with places
//! spanning how much of the data a record holds — both features, one of them, only
//! the pronunciations of its address, and none at all — and with the feature sets a
//! request can ask them in.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{text, Emulator, Place};

/// The `AdditionalFeatures` values under test, from the per-operation
/// `*AdditionalFeature` enums (`smithy_query` query="shape"
/// shape="SearchNearbyAdditionalFeature" -> TimeZone | Phonemes | Access | Contact
/// | CrossReferences).
const PHONEMES: &str = "Phonemes";
/// See [`PHONEMES`].
const CROSS_REFERENCES: &str = "CrossReferences";
/// A third value the same four operations declare, asked for beside the two under
/// test: the control that proves a feature set reached the projection at all.
const TIME_ZONE: &str = "TimeZone";

/// The result member each value asks for (`SearchNearbyResultItem$Phonemes`,
/// `SearchNearbyResultItem$CrossReferences`), and the member the control reports.
const PHONEMES_MEMBER: &str = "Phonemes";
/// See [`PHONEMES_MEMBER`].
const CROSS_REFERENCES_MEMBER: &str = "CrossReferences";
/// See [`PHONEMES_MEMBER`].
const TIME_ZONE_MEMBER: &str = "TimeZone";

/// The routes of this crate's `OPERATIONS.md`.
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`SEARCH_TEXT`].
const SUGGEST: &str = "/v2/suggest";
/// See [`SEARCH_TEXT`].
const SEARCH_NEARBY: &str = "/v2/search-nearby";
/// See [`SEARCH_TEXT`].
const PLACE: &str = "/v2/place";

/// One operation of the table: the four whose own enum declares both values.
struct Projection {
    operation: &'static str,
    path: &'static str,
}

/// See [`Projection`].
const PROJECTIONS: [Projection; 4] = [
    Projection {
        operation: "GetPlace",
        path: PLACE,
    },
    Projection {
        operation: "SearchText",
        path: SEARCH_TEXT,
    },
    Projection {
        operation: "SearchNearby",
        path: SEARCH_NEARBY,
    },
    Projection {
        operation: "Suggest",
        path: SUGGEST,
    },
];

/// One place of the table, and what the catalog records for it.
struct Row {
    /// The record's own name, which is how a row names the place it wants.
    name: &'static str,
    place_type: &'static str,
    /// Is the place's own name one the catalog records a pronunciation of?
    title_pronounced: bool,
    /// The `AddressComponentPhonemes` members the reported address must carry
    /// transcriptions under — exactly these and no others.
    components: &'static [&'static str],
    /// How many supplier references the record carries.
    references: usize,
}

/// Four seeded places spanning how much of this data a record holds: both features
/// with several references, both with one, the pronunciations of its address alone
/// (the record's own name is not one the catalog records, and no supplier carries
/// it), and a record holding none of either.
const ROWS: [Row; 4] = [
    Row {
        name: "Space Needle",
        place_type: "PointOfInterest",
        title_pronounced: true,
        components: &["Country", "Region", "SubRegion", "Locality", "District", "Street"],
        references: 2,
    },
    Row {
        name: "Pike Place Market",
        place_type: "PointOfInterest",
        title_pronounced: true,
        components: &["Country", "Region", "SubRegion", "Locality", "District", "Street"],
        references: 1,
    },
    Row {
        name: "400 Broad Street",
        place_type: "PointAddress",
        title_pronounced: false,
        components: &["Country", "Region", "SubRegion", "Locality", "District", "Street"],
        references: 0,
    },
    Row {
        // The catalog records no pronunciation of the names its entries over the
        // disputed territory are written in, and no supplier reference for them.
        name: "Сімферополь",
        place_type: "Locality",
        title_pronounced: false,
        components: &[],
        references: 0,
    },
];

/// The feature sets a request can ask the two values in: none at all (the member is
/// modeled `len 1..5`, so nothing asked for means no member), each alone, both
/// together, and both beside the control.
const ASKED: [&[&str]; 5] = [
    &[],
    &[PHONEMES],
    &[CROSS_REFERENCES],
    &[PHONEMES, CROSS_REFERENCES],
    &[PHONEMES, CROSS_REFERENCES, TIME_ZONE],
];

/// The catalog record a row names, found by the place's own name and `PlaceType`.
fn seeded(emulator: &Emulator, row: &Row) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == row.name && place.place_type == row.place_type)
        .unwrap_or_else(|| {
            panic!(
                "the catalog seeds {:?} as a {}",
                row.name, row.place_type
            )
        })
}

/// The request one operation asks `asked` in, for one place, rendered in
/// `language`: `(path, body)`. GetPlace binds its members to the query string
/// (`@httpQuery(additional-features)`, `@httpQuery(language)`), so it carries no
/// body.
fn request(
    projection: &Projection,
    place: &Place,
    asked: &[&str],
    language: Option<&str>,
) -> (String, Option<Value>) {
    if projection.operation == "GetPlace" {
        let mut path = format!("{}/{}", projection.path, place.place_id);
        let mut parameters: Vec<String> = asked
            .iter()
            .map(|feature| format!("additional-features={feature}"))
            .collect();
        if let Some(language) = language {
            parameters.push(format!("language={language}"));
        }
        if !parameters.is_empty() {
            path.push('?');
            path.push_str(&parameters.join("&"));
        }
        return (path, None);
    }
    let mut body = match projection.operation {
        "SearchNearby" => json!({
            "QueryPosition": [place.position[0], place.position[1]],
            "QueryRadius": 1,
            "MaxResults": 100,
        }),
        // The record's OWN name, which every text query of this catalog finds the
        // place by, whatever the title the place is reported under.
        _ => json!({"QueryText": place.name, "MaxResults": 100}),
    };
    if !asked.is_empty() {
        body["AdditionalFeatures"] = json!(asked);
    }
    if let Some(language) = language {
        body["Language"] = json!(language);
    }
    (projection.path.to_string(), Some(body))
}

/// Send one request, requiring a success.
async fn answered(emulator: &Emulator, case: &str, path: &str, body: Option<&Value>) -> Value {
    match body {
        Some(body) => emulator.post_ok(case, path, body).await,
        None => emulator.get_ok(case, path).await,
    }
}

/// The object a response reports FOR one place, found by the `PlaceId` it reports,
/// whichever member nests it: the GetPlace response itself, a search result item,
/// or the `Place` a suggestion nests.
fn reported_for(value: &Value, place_id: &str) -> Option<Value> {
    match value {
        Value::Object(members) => {
            if members.get("PlaceId").and_then(Value::as_str) == Some(place_id) {
                return Some(value.clone());
            }
            members
                .values()
                .find_map(|nested| reported_for(nested, place_id))
        }
        Value::Array(values) => values
            .iter()
            .find_map(|nested| reported_for(nested, place_id)),
        _ => None,
    }
}

/// What one operation reports for one place, asking for `asked`.
async fn reported(
    emulator: &Emulator,
    projection: &Projection,
    place: &Place,
    asked: &[&str],
    language: Option<&str>,
    case: &str,
) -> Value {
    let (path, body) = request(projection, place, asked, language);
    let response = answered(emulator, case, &path, body.as_ref()).await;
    reported_for(&response, &place.place_id).unwrap_or_else(|| {
        panic!("case {case}: expected the operation to report the place under test, got {response:?}")
    })
}

/// Every transcription of one `PhonemeTranscriptionList` is a value the model
/// carries, and exactly one of them is the preferred pronunciation
/// (`PhonemeTranscription$Preferred`: "boolean which indicates if it the preferred
/// pronunciation" — THE one).
///
/// `$Value` targets a string of `len 0..50` and `$Language` a `LanguageTag` of
/// `len 2..35` (`smithy_query` query="shape" shape="PhonemeTranscription").
fn assert_transcriptions(case: &str, what: &str, list: &Value) {
    let entries = list
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected {what} to be a list, got {list:?}"));
    assert!(
        !entries.is_empty(),
        "case {case}: expected {what} to carry a transcription, got {list:?}"
    );
    let preferred = entries
        .iter()
        .filter(|entry| entry.get("Preferred") == Some(&json!(true)))
        .count();
    assert_eq!(
        preferred, 1,
        "case {case}: expected exactly one preferred pronunciation of {what}, got \
         {preferred} in {list:?}"
    );
    for entry in entries {
        let value = text(entry, "Value");
        assert!(
            (1..=50).contains(&value.chars().count()),
            "case {case}: expected {what} to carry a transcription of 1 to 50 \
             characters, got {value:?}"
        );
        let language = text(entry, "Language");
        assert!(
            (2..=35).contains(&language.chars().count()),
            "case {case}: expected {what} to name the language it transcribes, got \
             {language:?}"
        );
    }
}

/// The `Phonemes` a result reports are the pronunciations of the names IT reports:
/// the place's own name and exactly the address components the catalog records a
/// pronunciation of.
fn assert_phonemes(case: &str, row: &Row, phonemes: &Value) {
    let title = phonemes.get("Title");
    assert_eq!(
        title.is_some(),
        row.title_pronounced,
        "case {case}: expected the title to be transcribed: {} (the catalog records \
         the pronunciation of {:?}: {}), got {title:?}",
        row.title_pronounced,
        row.name,
        row.title_pronounced
    );
    if let Some(title) = title {
        assert_transcriptions(case, "Title", title);
    }

    let address = phonemes.get("Address");
    assert_eq!(
        address.is_some(),
        !row.components.is_empty(),
        "case {case}: expected the address to be transcribed: {}, got {address:?}",
        !row.components.is_empty()
    );
    let Some(address) = address else {
        return;
    };
    let members = address
        .as_object()
        .unwrap_or_else(|| panic!("case {case}: expected a structure, got {address:?}"));
    let mut transcribed: Vec<&str> = members.keys().map(String::as_str).collect();
    transcribed.sort_unstable();
    let mut expected: Vec<&str> = row.components.to_vec();
    expected.sort_unstable();
    assert_eq!(
        transcribed, expected,
        "case {case}: expected the components the catalog records a pronunciation \
         of, got {transcribed:?}"
    );
    for (member, list) in members {
        assert_transcriptions(case, member, list);
    }
}

/// Every reported `CrossReference` names its supplier and that supplier's own id
/// for the place, and relates to the categories the result itself reports.
fn assert_cross_references(case: &str, row: &Row, item: &Value, references: &Value) {
    let entries = references
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: expected a list, got {references:?}"));
    assert_eq!(
        entries.len(),
        row.references,
        "case {case}: expected the {} supplier references the record carries, got \
         {references:?}",
        row.references
    );
    // "The list of place category identifiers this supplier reference relates to":
    // the reference stands for this place, so it relates to what this place is.
    let categories = item.get("Categories").cloned().unwrap_or(Value::Null);
    for entry in entries {
        for member in ["Source", "SourcePlaceId"] {
            assert!(
                !text(entry, member).is_empty(),
                "case {case}: expected every reference to name its {member}, got \
                 {entry:?}"
            );
        }
        assert_eq!(
            entry.get("SourceCategories").cloned().unwrap_or(Value::Null),
            categories,
            "case {case}: expected the reference to relate to the categories the \
             result reports, got {entry:?}"
        );
    }
}

/// A feature is reported when the request names it and the record holds something
/// for it, and is absent otherwise — and asking for one of the two says nothing
/// about the other.
///
/// The rows cross the four operations that declare both values with four seeded
/// places and the five feature sets a request can ask them in.
#[tokio::test]
async fn phonemes_and_cross_references_report_what_the_record_holds() {
    let emulator = Emulator::new();
    let mut reported_members = 0_usize;
    for row in &ROWS {
        let place = seeded(&emulator, row);
        for projection in &PROJECTIONS {
            for asked in ASKED {
                let case = format!(
                    "{}/{}/{}",
                    row.name,
                    projection.operation,
                    if asked.is_empty() {
                        "nothing-asked".to_string()
                    } else {
                        asked.join("+")
                    }
                );
                let item = reported(&emulator, projection, &place, asked, None, &case).await;

                let phonemes = item.get(PHONEMES_MEMBER);
                let wants_phonemes = asked.contains(&PHONEMES)
                    && (row.title_pronounced || !row.components.is_empty());
                assert_eq!(
                    phonemes.is_some(),
                    wants_phonemes,
                    "case {case}: expected {PHONEMES_MEMBER} to be reported: \
                     {wants_phonemes}, got {phonemes:?}"
                );
                if let Some(phonemes) = phonemes {
                    assert_phonemes(&case, row, phonemes);
                    reported_members += 1;
                }

                let references = item.get(CROSS_REFERENCES_MEMBER);
                let wants_references = asked.contains(&CROSS_REFERENCES) && row.references > 0;
                assert_eq!(
                    references.is_some(),
                    wants_references,
                    "case {case}: expected {CROSS_REFERENCES_MEMBER} to be reported: \
                     {wants_references}, got {references:?}"
                );
                if let Some(references) = references {
                    assert_cross_references(&case, row, &item, references);
                    reported_members += 1;
                }

                // The control: a feature set that also names `TimeZone` still
                // reports it, so a row cannot pass by reporting nothing at all.
                assert_eq!(
                    item.get(TIME_ZONE_MEMBER).is_some(),
                    asked.contains(&TIME_ZONE),
                    "case {case}: expected {TIME_ZONE_MEMBER} to follow the value that \
                     asks for it, got {:?}",
                    item.get(TIME_ZONE_MEMBER)
                );
            }
        }
    }
    // Every operation must actually have reported both members for the rows whose
    // records hold them, so the table cannot pass by never reporting one: per
    // operation, three rows report pronunciations in each of the three feature sets
    // that ask for them (9) and two rows report references in each of the three that
    // ask for those (6).
    assert!(
        reported_members >= PROJECTIONS.len() * 15,
        "expected the table to report both members wherever the record holds them, \
         got {reported_members}"
    );
}

/// What the response reports for one place, as a `(language, rendered title,
/// expected language of the title's pronunciation)` row.
struct Rendering {
    language: Option<&'static str>,
    title: &'static str,
    transcribed_in: &'static str,
}

/// The renderings of the catalog's Eiffel Tower record: its own name is French and
/// it holds names in three other languages, of which the catalog records the
/// pronunciation of the English and the German one. A language the entry holds no
/// name in "will be returned in the default language for the entry"
/// (`SearchTextRequest$Language`), so it is pronounced in that language too.
const RENDERINGS: [Rendering; 5] = [
    Rendering {
        language: None,
        title: "Tour Eiffel",
        transcribed_in: "fr",
    },
    Rendering {
        language: Some("fr"),
        title: "Tour Eiffel",
        transcribed_in: "fr",
    },
    Rendering {
        language: Some("en"),
        title: "Eiffel Tower",
        transcribed_in: "en",
    },
    Rendering {
        language: Some("de"),
        title: "Eiffelturm",
        transcribed_in: "de",
    },
    Rendering {
        language: Some("ja"),
        title: "Tour Eiffel",
        transcribed_in: "fr",
    },
];

/// The record the renderings are read on, and the type the seed holds it at.
const RENDERED_ROW: Row = Row {
    name: "Tour Eiffel",
    place_type: "PointOfInterest",
    title_pronounced: true,
    components: &["Country", "Region", "SubRegion", "Locality", "District", "Street"],
    references: 1,
};

/// The reported pronunciations are those of the names the result ITSELF reports:
/// a request that renders a place's name in another language is answered with the
/// pronunciation of that name, in that language.
#[tokio::test]
async fn phonemes_pronounce_the_name_the_result_reports() {
    let emulator = Emulator::new();
    let place = seeded(&emulator, &RENDERED_ROW);
    for projection in &PROJECTIONS {
        for rendering in &RENDERINGS {
            let case = format!(
                "{}/{}",
                projection.operation,
                rendering.language.unwrap_or("no-language")
            );
            let item = reported(
                &emulator,
                projection,
                &place,
                &[PHONEMES],
                rendering.language,
                &case,
            )
            .await;
            let phonemes = item
                .get(PHONEMES_MEMBER)
                .unwrap_or_else(|| panic!("case {case}: expected {PHONEMES_MEMBER}, got {item:?}"));
            assert_phonemes(&case, &RENDERED_ROW, phonemes);

            let transcribed: Vec<String> = phonemes
                .get("Title")
                .and_then(Value::as_array)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|entry| text(entry, "Language"))
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                transcribed,
                vec![rendering.transcribed_in.to_string()],
                "case {case}: the title is rendered as {:?}, so its pronunciation is \
                 the one recorded in {:?}, got {transcribed:?}",
                rendering.title,
                rendering.transcribed_in
            );
        }
    }
}
