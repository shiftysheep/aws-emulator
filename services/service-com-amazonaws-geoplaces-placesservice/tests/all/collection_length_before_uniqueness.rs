// SPDX-License-Identifier: CC0-1.0

//! A collection outside its modelled `@length` is refused on THAT bound alone.
//!
//! A list member of this service carries two collection rules at once: an
//! `@length` bounding how many entries it may hold and `@uniqueItems` forbidding
//! two of them from being equal (`GetPlaceAdditionalFeatureList`:
//! `@length(min: 1, max: 6)`, `@uniqueItems`). A list whose size is not one the
//! member admits is refused on its size: the entries it holds are not examined for
//! equality, so the refusal states ONE rule — one `ValidationExceptionField` for
//! that member, whose sentence is also the top-level `Message` — rather than a
//! second rule about a list the service never read that far.
//!
//! The rule is not about one member: the rows are every `AdditionalFeatures` list
//! this service declares, each at its own modelled maximum, plus a filter list of
//! another shape, and each list is driven over the three sizes its bound sorts
//! requests into — above the maximum (with a repeated value, so both collection
//! rules are broken at once), inside the bound (where the duplicate IS the only
//! rule broken and is reported), and below the minimum.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{error_message, field_entries, Call, Emulator, VALIDATION_EXCEPTION};

/// One list member of one operation: the request that carries it, the member a
/// refusal names and the `@length` maximum the model declares for it.
struct Bounded {
    case: &'static str,
    route: &'static str,
    /// The member path a refusal names (`ValidationExceptionField$Name`).
    member: &'static str,
    /// The `@length` maximum of the list, from
    /// `smithy_query(query="shape",shape="<the list shape>")`.
    maximum: usize,
    /// Values the member's element shape admits, so the only rules a case can
    /// break are the collection's own. The first `maximum` of them fill the list.
    values: &'static [&'static str],
}

/// The request one row sends, carrying `entries` under its own member.
fn body(bounded: &Bounded, entries: &[&str]) -> Value {
    let mut body = match bounded.route {
        "/v2/reverse-geocode" => json!({"QueryPosition": [-122.3493, 47.6205]}),
        "/v2/search-nearby" => json!({"QueryPosition": [-122.3493, 47.6205], "QueryRadius": 500}),
        _ => json!({"QueryText": "Space Needle"}),
    };
    match bounded.member {
        "Filter.IncludePlaceTypes" => body["Filter"] = json!({"IncludePlaceTypes": entries}),
        member => body[member] = json!(entries),
    }
    body
}

/// Every `AdditionalFeatures` list this service declares — each operation's own,
/// with the values of its own `*AdditionalFeature` enum and the maximum of its own
/// list shape — and a filter list of another shape, so the rule under test is not
/// keyed to one member.
const BOUNDED: [Bounded; 7] = [
    Bounded {
        case: "get-place-additional-features",
        route: "/v2/place",
        member: "AdditionalFeatures",
        maximum: 6,
        values: &[
            "TimeZone",
            "Phonemes",
            "Access",
            "Contact",
            "SecondaryAddresses",
            "CrossReferences",
        ],
    },
    Bounded {
        case: "suggest-additional-features",
        route: "/v2/suggest",
        member: "AdditionalFeatures",
        maximum: 5,
        values: &["Core", "TimeZone", "Phonemes", "Access", "CrossReferences"],
    },
    Bounded {
        case: "search-text-additional-features",
        route: "/v2/search-text",
        member: "AdditionalFeatures",
        maximum: 5,
        values: &["TimeZone", "Phonemes", "Access", "Contact", "CrossReferences"],
    },
    Bounded {
        case: "search-nearby-additional-features",
        route: "/v2/search-nearby",
        member: "AdditionalFeatures",
        maximum: 5,
        values: &["TimeZone", "Phonemes", "Access", "Contact", "CrossReferences"],
    },
    Bounded {
        case: "reverse-geocode-additional-features",
        route: "/v2/reverse-geocode",
        member: "AdditionalFeatures",
        maximum: 3,
        values: &["TimeZone", "Access", "Intersections"],
    },
    Bounded {
        case: "autocomplete-additional-features",
        route: "/v2/autocomplete",
        member: "AdditionalFeatures",
        maximum: 1,
        values: &["Core"],
    },
    Bounded {
        case: "autocomplete-filter-include-place-types",
        route: "/v2/autocomplete",
        member: "Filter.IncludePlaceTypes",
        maximum: 8,
        values: &[
            "Locality",
            "PostalCode",
            "Street",
            "Intersection",
            "PointAddress",
            "InterpolatedAddress",
            "Country",
            "Region",
        ],
    },
];

/// This service's wording for one broken collection rule, as
/// `crate::state`'s one composer words it.
fn length_at_most(member: &str, maximum: usize) -> String {
    format!("'{member}' must have length at most {maximum}")
}

/// See [`length_at_most`].
fn length_at_least(member: &str, minimum: usize) -> String {
    format!("'{member}' must have length at least {minimum}")
}

/// See [`length_at_most`].
fn no_duplicates(member: &str) -> String {
    format!("'{member}' must not contain duplicate values")
}

/// A refusal states exactly `expected`, as its one `FieldList` entry and as its
/// `Message`.
fn assert_states_only(case: &str, call: &Call, member: &str, expected: &str) {
    assert_eq!(
        call.status, 400,
        "case {case}: expected the request to be refused 400, got {} with {}",
        call.status,
        String::from_utf8_lossy(&call.body)
    );
    assert_eq!(
        call.error_code(),
        VALIDATION_EXCEPTION,
        "case {case}: expected a {VALIDATION_EXCEPTION}, got {:?}",
        call.error_code()
    );
    let entries = field_entries(call);
    assert_eq!(
        entries,
        vec![(member.to_string(), expected.to_string())],
        "case {case}: expected exactly the one rule the refusal is about, got {entries:?}"
    );
    let message = error_message(call);
    assert_eq!(
        message, expected,
        "case {case}: expected the stated message to be that same sentence, got \
         {message:?}"
    );
}

/// Send one request. GetPlace binds `AdditionalFeatures` to the query string
/// (`@httpQuery(additional-features)`), so its row is sent as the GET it is.
async fn refused(emulator: &Emulator, bounded: &Bounded, entries: &[&str]) -> Call {
    if bounded.route == "/v2/place" {
        let parameters: Vec<String> = entries
            .iter()
            .map(|value| format!("additional-features={value}"))
            .collect();
        // A handle no response handed out would be refused on its own, so the
        // request names one the catalog holds; the collection rule is broken
        // before any place is read either way.
        let place = emulator
            .catalog()
            .into_iter()
            .next()
            .expect("the catalog seeds places");
        let path = format!("/v2/place/{}?{}", place.place_id, parameters.join("&"));
        return emulator.get(&path).await;
    }
    emulator.post(bounded.route, &body(bounded, entries)).await
}

/// A list longer than its `@length` maximum is refused on that bound ALONE, even
/// when the entries that make it too long repeat a value its `@uniqueItems` trait
/// forbids.
#[tokio::test]
async fn a_list_over_its_length_bound_is_refused_on_the_bound_alone() {
    let emulator = Emulator::new();
    for bounded in &BOUNDED {
        // One entry past the maximum, the extra one repeating the first: the list
        // is outside its size bound AND holds a duplicate.
        let mut entries: Vec<&str> = bounded.values[..bounded.maximum].to_vec();
        entries.push(bounded.values[0]);
        let case = format!("{}/over-length-with-a-repeat", bounded.case);
        let call = refused(&emulator, bounded, &entries).await;
        assert_states_only(
            &case,
            &call,
            bounded.member,
            &length_at_most(bounded.member, bounded.maximum),
        );
    }
}

/// A list whose SIZE the member admits is read on, so a value repeated inside the
/// bound is refused on the uniqueness rule — the rule the over-length rows leave
/// unevaluated is evaluated here, which is what makes leaving it out of those
/// refusals a statement about the size and not a dropped check.
#[tokio::test]
async fn a_duplicate_inside_the_length_bound_is_refused_on_the_uniqueness_rule() {
    let emulator = Emulator::new();
    let mut checked = 0_usize;
    for bounded in &BOUNDED {
        if bounded.maximum < 2 {
            // A list of one entry cannot hold a duplicate inside its bound.
            continue;
        }
        let entries = vec![bounded.values[0], bounded.values[0]];
        let case = format!("{}/duplicate-inside-the-bound", bounded.case);
        let call = refused(&emulator, bounded, &entries).await;
        assert_states_only(&case, &call, bounded.member, &no_duplicates(bounded.member));
        checked += 1;
    }
    assert!(
        checked > 0,
        "expected the table to hold lists that can carry a duplicate inside their bound"
    );
}

/// A list below its `@length` minimum is refused on that bound, named as the
/// minimum it broke: the bound a refusal states is the end of the range the
/// request left.
#[tokio::test]
async fn a_list_under_its_length_bound_is_refused_on_the_minimum() {
    let emulator = Emulator::new();
    for bounded in &BOUNDED {
        if bounded.route == "/v2/place" {
            // An empty query string carries no `additional-features` at all,
            // which is an absent optional member rather than an empty list.
            continue;
        }
        // Every one of these lists is modelled `@length(min: 1, ...)`, so the
        // empty list is the one request below the floor.
        let case = format!("{}/empty", bounded.case);
        let call = refused(&emulator, bounded, &[]).await;
        assert_states_only(
            &case,
            &call,
            bounded.member,
            &length_at_least(bounded.member, 1),
        );
    }
}
