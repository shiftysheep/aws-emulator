// SPDX-License-Identifier: CC0-1.0

//! How a `@length` violation is WORDED, and how many rules one element is told.
//!
//! A value outside a modelled `@length` is refused with the member at fault and
//! the bound it crossed — `'<member path>' must have length at least <N>` /
//! `'<member path>' must have length at most <N>` — in the top-level `Message` and
//! in that element's `FieldList` entry alike. Only the member path (the request's
//! own member, dotted through the structures the path descended and carrying the
//! position of a failing list element) and the bound (the `@length` the model
//! declares) vary; the rest of the sentence is fixed.
//!
//! And one element states its rules ONCE EACH: a member is held to several
//! constraints at once, a value can be outside more than one of them, and each is
//! reported as its own `FieldList` entry pointing at that element, while the
//! top-level `Message` states the FIRST of them — the rule the refusal is about —
//! rather than a list of sentences. Violations of DIFFERENT elements are each
//! reported too, because each is a separate thing the caller has to fix.
//!
//! The rows span what the rule generalises over: which end of the bound broke
//! (floor, ceiling), what kind of value carries it (a string, a list's entry
//! count, one entry of a list), how deep the member sits (a request member, a
//! member of a filter or query-components structure, an element of a list), where
//! the value arrived (a JSON body member, an HTTP label), and the operation that
//! read it.

use serde_json::{json, Value};

use crate::places_catalog::{
    assert_member_refusal, assert_stated_clauses, Call, Emulator, WORLD_BOX,
};

/// A position the catalog covers, for a request that is here to be refused on
/// another member and still has to carry the `@required` one.
const SEATTLE: [f64; 2] = [-122.3493, 47.6205];

/// One request outside a modelled `@length`, and the refusal it must be told.
struct Row {
    case: &'static str,
    path: String,
    /// The JSON body to POST, or `None` for an operation read from the URI.
    body: Option<Value>,
    /// The request element the refusal has to name.
    field: &'static str,
    /// The rule that element broke, without the quoted member.
    rule: String,
}

/// A list of `n` business-chain ids: `FilterBusinessChainList` is `@length 1..10`,
/// so a list longer than that crosses the LIST's own entry-count ceiling.
fn chain(n: usize) -> Vec<String> {
    (0..n).map(|index| format!("chain-{index}")).collect()
}

/// A value outside a modelled `@length` is refused on the bound it crossed, in the
/// message and in its own `FieldList` entry.
#[tokio::test]
async fn a_length_violation_is_worded_as_the_bound_it_crossed() {
    let emulator = Emulator::new();
    let rows = vec![
        Row {
            // `AutocompleteRequest$BiasPosition` targets `Position`,
            // `@length 2..2`: three entries cross the ceiling.
            case: "autocomplete-bias-position-three-entries",
            path: "/v2/autocomplete".to_string(),
            body: Some(json!({"QueryText": "Spok", "BiasPosition": [-117.4, 47.66, 0.0]})),
            field: "BiasPosition",
            rule: "must have length at most 2".to_string(),
        },
        Row {
            // The SAME shape from below on another operation:
            // `SearchTextRequest$BiasPosition`, one entry.
            case: "search-text-bias-position-one-entry",
            path: "/v2/search-text".to_string(),
            body: Some(json!({
                "QueryText": "Space",
                "Filter": {"BoundingBox": WORLD_BOX},
                "BiasPosition": [-122.0],
            })),
            field: "BiasPosition",
            rule: "must have length at least 2".to_string(),
        },
        Row {
            // A STRING member reached through a structure:
            // `GeocodeQueryComponents$AddressNumber` is `@length 1..100`. The
            // value holds no `;`, so it satisfies that member's `@pattern` and
            // crosses the length ceiling alone.
            case: "geocode-address-number-past-the-ceiling",
            path: "/v2/geocode".to_string(),
            body: Some(json!({"QueryComponents": {"AddressNumber": "1".repeat(101)}})),
            field: "QueryComponents.AddressNumber",
            rule: "must have length at most 100".to_string(),
        },
        Row {
            // A value read from an HTTP LABEL rather than a body member:
            // `GetPlaceRequest$PlaceId` is `@length max 500`.
            case: "getplace-place-id-past-the-ceiling",
            path: format!("/v2/place/{}", "a".repeat(501)),
            body: None,
            field: "PlaceId",
            rule: "must have length at most 500".to_string(),
        },
        Row {
            // A LIST's entry count from below:
            // `ReverseGeocodeRequest$AdditionalFeatures` targets
            // `ReverseGeocodeAdditionalFeatureList`, `@length 1..3`.
            case: "reverse-geocode-empty-additional-features",
            path: "/v2/reverse-geocode".to_string(),
            body: Some(json!({"QueryPosition": SEATTLE, "AdditionalFeatures": []})),
            field: "AdditionalFeatures",
            rule: "must have length at least 1".to_string(),
        },
        Row {
            // The same rule on a list with a different ceiling:
            // `SuggestRequest$AdditionalFeatures` targets
            // `SuggestAdditionalFeatureList`, `@length 1..5`.
            case: "suggest-empty-additional-features",
            path: "/v2/suggest".to_string(),
            body: Some(json!({"QueryText": "Space", "AdditionalFeatures": []})),
            field: "AdditionalFeatures",
            rule: "must have length at least 1".to_string(),
        },
        Row {
            // A list reached through a filter structure:
            // `SearchNearbyFilter$IncludeBusinessChains` targets
            // `FilterBusinessChainList`, `@length 1..10`.
            case: "search-nearby-eleven-business-chains",
            path: "/v2/search-nearby".to_string(),
            body: Some(json!({
                "QueryPosition": SEATTLE,
                "Filter": {"IncludeBusinessChains": chain(11)},
            })),
            field: "Filter.IncludeBusinessChains",
            rule: "must have length at most 10".to_string(),
        },
        Row {
            // `SearchNearbyRequest$NextToken` targets `Token`, `@length 1..2000`.
            case: "search-nearby-empty-next-token",
            path: "/v2/search-nearby".to_string(),
            body: Some(json!({"QueryPosition": SEATTLE, "NextToken": ""})),
            field: "NextToken",
            rule: "must have length at least 1".to_string(),
        },
        Row {
            // `AutocompleteRequest$QueryText` is `@length 1..200`, from above.
            case: "autocomplete-query-text-past-the-ceiling",
            path: "/v2/autocomplete".to_string(),
            body: Some(json!({"QueryText": "a".repeat(201)})),
            field: "QueryText",
            rule: "must have length at most 200".to_string(),
        },
        Row {
            // And from below, on a third operation.
            case: "suggest-empty-query-text",
            path: "/v2/suggest".to_string(),
            body: Some(json!({"QueryText": ""})),
            field: "QueryText",
            rule: "must have length at least 1".to_string(),
        },
        Row {
            // `LanguageTag` is `@length 2..35`, a bound no row above carries.
            case: "geocode-one-character-language",
            path: "/v2/geocode".to_string(),
            body: Some(json!({"QueryText": "Seattle", "Language": "e"})),
            field: "Language",
            rule: "must have length at least 2".to_string(),
        },
    ];

    for row in rows {
        let call = send(&emulator, &row).await;
        assert_member_refusal(
            row.case,
            &call,
            row.field,
            &format!("'{}' {}", row.field, row.rule),
        );
    }
}

/// An element outside TWO modelled rules at once earns one `FieldList` entry PER
/// rule, pointing at the same element, while the top-level `Message` states the
/// FIRST of them — the rule the refusal is about.
///
/// The rows span the member the pair sits on (a query component the request names
/// directly, another member of that same structure, an element of a list, a scalar
/// request member), so the rule is not keyed to one member.
#[tokio::test]
async fn an_element_outside_two_rules_states_each_once_and_leads_with_the_first() {
    /// The `@pattern` `GeocodeQueryComponents`' members carry beside their
    /// `@length 1..100` (`smithy_query(query="shape",shape="GeocodeQueryComponents")`).
    const COMPONENT_PATTERN: &str = "must match regex ^[^;]+$";
    /// The `@pattern` `CountryCode` carries beside its `@length 2..3`.
    const COUNTRY_PATTERN: &str = "must match regex ^([A-Z]{2}|[A-Z]{3})$";

    let emulator = Emulator::new();
    let rows = vec![
        Clauses {
            // `GeocodeQueryComponents$AddressNumber` is `@length 1..100` AND
            // `@pattern ^[^;]+$`: the empty string is outside both, and the length
            // bound is the one the refusal leads with.
            case: "geocode-empty-address-number",
            path: "/v2/geocode",
            body: json!({"QueryComponents": {"AddressNumber": ""}}),
            expected: clauses(
                "QueryComponents.AddressNumber",
                &["must have length at least 1", COMPONENT_PATTERN],
            ),
        },
        Clauses {
            // Another member of that structure carrying the same pair
            // (`GeocodeQueryComponents$Locality`).
            case: "geocode-empty-locality",
            path: "/v2/geocode",
            body: json!({"QueryComponents": {"Locality": ""}}),
            expected: clauses(
                "QueryComponents.Locality",
                &["must have length at least 1", COMPONENT_PATTERN],
            ),
        },
        Clauses {
            // An ELEMENT of a list: `CountryCode` is `@length 2..3` and
            // `@pattern ^([A-Z]{2}|[A-Z]{3})$`, which a one-character lowercase
            // entry is outside of twice.
            case: "autocomplete-one-character-country-code",
            path: "/v2/autocomplete",
            body: json!({
                "QueryText": "Space",
                "Filter": {"IncludeCountries": ["US", "u"]},
            }),
            expected: clauses(
                "Filter.IncludeCountries[1]",
                &["must have length at least 2", COUNTRY_PATTERN],
            ),
        },
        Clauses {
            // A scalar request member carrying that same pair:
            // `SuggestRequest$PoliticalView` targets `CountryCode`.
            case: "suggest-one-character-political-view",
            path: "/v2/suggest",
            body: json!({"QueryText": "Space", "PoliticalView": "u"}),
            expected: clauses(
                "PoliticalView",
                &["must have length at least 2", COUNTRY_PATTERN],
            ),
        },
    ];

    for row in rows {
        let call = emulator.post(row.path, &row.body).await;
        assert_stated_clauses(row.case, &call, &row.expected);
    }
}

/// Two DIFFERENT elements outside their rules each earn their own entry, and the
/// `Message` still states one rule — the first — rather than a list of them.
#[tokio::test]
async fn two_elements_outside_their_rules_each_earn_an_entry() {
    let emulator = Emulator::new();
    let call = emulator
        .post(
            "/v2/suggest",
            &json!({"QueryText": "", "AdditionalFeatures": []}),
        )
        .await;
    assert_stated_clauses(
        "two-members-outside-their-length",
        &call,
        &[
            (
                "QueryText".to_string(),
                "'QueryText' must have length at least 1".to_string(),
            ),
            (
                "AdditionalFeatures".to_string(),
                "'AdditionalFeatures' must have length at least 1".to_string(),
            ),
        ],
    );
}

/// The `(name, message)` entries one request element earns, one per rule it broke.
fn clauses(field: &str, rules: &[&str]) -> Vec<(String, String)> {
    rules
        .iter()
        .map(|rule| (field.to_string(), format!("'{field}' {rule}")))
        .collect()
}

/// One request outside SEVERAL modelled rules, and the `FieldList` entries its
/// refusal must carry, in order.
struct Clauses {
    case: &'static str,
    path: &'static str,
    body: Value,
    expected: Vec<(String, String)>,
}

/// The row's request, as the operation reads it: a body POST, or a GET for an
/// operation whose member arrives in the URI.
async fn send(emulator: &Emulator, row: &Row) -> Call {
    match &row.body {
        Some(body) => emulator.post(&row.path, body).await,
        None => emulator.get(&row.path).await,
    }
}
