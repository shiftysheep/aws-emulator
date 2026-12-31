// SPDX-License-Identifier: CC0-1.0

//! The ONE bounded-numeric-member rule, driven through every operation that
//! reads one.
//!
//! A numeric request member this service declares a `range` on is answered the
//! same way whichever member it is and whatever integer width it targets: a value
//! inside that member's own modelled range is served, and a value outside it is
//! refused with a `ValidationException` NAMING that member and the bound it broke.
//! `MaxResults` and `MaxQueryRefinements` target an `integer`, `QueryRadius` a
//! `long`, and all three are held to that one statement of the rule, so the bound
//! a value is refused against is the bound that member's own model declares.
//!
//! The rows differ along what the rule generalises over: the member the value
//! arrived in, the operation that read it, the integer width the member targets,
//! and the pair of published bounds it declares (a ceiling of 10, 20, 100 and
//! 21000000).
//!
//! SOURCE of each pair below: the named member of that operation's request shape
//! (`smithy_query` query="shape"
//! shape="AutocompleteRequest,GeocodeRequest,ReverseGeocodeRequest,SearchNearbyRequest,SuggestRequest"),
//! whose `range` is what the rows restate.

use serde_json::{json, Value};

use crate::places_catalog::{
    assert_member_refusal, assert_success, with_world_search_area, Emulator,
};

/// One bounded numeric member of one operation, and the range it publishes.
struct BoundedMember {
    /// The operation and member, as a case name spells it.
    case: &'static str,
    /// The operation's route, from this crate's `OPERATIONS.md`.
    path: &'static str,
    /// The input member the value is named in, which is also the field a refusal
    /// must name.
    member: &'static str,
    /// The request every row drives the operation with, minus the member.
    request: Value,
    /// The inclusive bottom of the member's modelled `range`.
    floor: i64,
    /// The inclusive top of the member's modelled `range`.
    ceiling: i64,
}

/// A position the seeded catalog covers, for the operations that query by one.
const QUERY_POSITION: [f64; 2] = [-122.349_3, 47.620_5];

/// Every bounded numeric member this service declares, with the range it
/// publishes.
fn bounded_members() -> Vec<BoundedMember> {
    vec![
        BoundedMember {
            // `GeocodeRequest$MaxResults`: `Integer`, `range 1..100`.
            case: "geocode-max-results",
            path: "/v2/geocode",
            member: "MaxResults",
            request: json!({"QueryText": "Seattle"}),
            floor: 1,
            ceiling: 100,
        },
        BoundedMember {
            // `AutocompleteRequest$MaxResults`: `Integer`, `range 1..20` — the
            // member whose ceiling is not its siblings'.
            case: "autocomplete-max-results",
            path: "/v2/autocomplete",
            member: "MaxResults",
            request: json!({"QueryText": "Seattle"}),
            floor: 1,
            ceiling: 20,
        },
        BoundedMember {
            // `SuggestRequest$MaxQueryRefinements`: `Integer`, `range 1..10`.
            case: "suggest-max-query-refinements",
            path: "/v2/suggest",
            member: "MaxQueryRefinements",
            request: json!({"QueryText": "Spac Nee"}),
            floor: 1,
            ceiling: 10,
        },
        BoundedMember {
            // `ReverseGeocodeRequest$MaxResults`: `Integer`, `range 1..100`.
            case: "reverse-geocode-max-results",
            path: "/v2/reverse-geocode",
            member: "MaxResults",
            request: json!({"QueryPosition": QUERY_POSITION}),
            floor: 1,
            ceiling: 100,
        },
        BoundedMember {
            // `ReverseGeocodeRequest$QueryRadius`: `DistanceMeters`, a `long`,
            // `range 1..21000000`.
            case: "reverse-geocode-query-radius",
            path: "/v2/reverse-geocode",
            member: "QueryRadius",
            request: json!({"QueryPosition": QUERY_POSITION}),
            floor: 1,
            ceiling: 21_000_000,
        },
        BoundedMember {
            // `SearchNearbyRequest$QueryRadius`: the same `long` member read by
            // the other operation that declares it.
            case: "search-nearby-query-radius",
            path: "/v2/search-nearby",
            member: "QueryRadius",
            request: json!({"QueryPosition": QUERY_POSITION}),
            floor: 1,
            ceiling: 21_000_000,
        },
    ]
}

/// `member`'s request carrying `value` in the member under test.
///
/// The body passes through [`with_world_search_area`]: an operation that requires
/// a search area still requires one in a row that is about something else.
fn body(member: &BoundedMember, value: i64) -> Value {
    let mut body = member.request.clone();
    body[member.member] = json!(value);
    with_world_search_area(member.path, body)
}

/// Every bounded numeric member is SERVED at both of its published bounds: the
/// bounds are inclusive, whichever member and whichever operation they belong to.
#[tokio::test]
async fn every_bounded_numeric_member_is_served_at_both_published_bounds() {
    let emulator = Emulator::new();
    for member in bounded_members() {
        for (suffix, value) in [
            ("at-the-floor", member.floor),
            ("at-the-ceiling", member.ceiling),
        ] {
            let case = format!("{}-{suffix}", member.case);
            let call = emulator.post(member.path, &body(&member, value)).await;
            assert_success(&case, &call);
        }
    }
}

/// A value one past either published bound is refused, with the bound the member
/// itself declares and the member's own name — the same refusal whatever the
/// member, the operation or the integer width it targets.
#[tokio::test]
async fn every_bounded_numeric_member_is_refused_past_either_published_bound() {
    let emulator = Emulator::new();
    for member in bounded_members() {
        let below = format!("'{}' must not be less than {}", member.member, member.floor);
        let above = format!(
            "'{}' must not be greater than {}",
            member.member, member.ceiling
        );
        // One step past each bound, and well past the ceiling. A value below the
        // TARGET shape's own floor (`DistanceMeters` is `range 0..4294967295`)
        // belongs to that shape's rule rather than the member's, so no row names
        // one.
        for (suffix, value, rule) in [
            ("one-below-the-floor", member.floor - 1, &below),
            ("one-above-the-ceiling", member.ceiling + 1, &above),
            ("far-above-the-ceiling", member.ceiling * 2, &above),
        ] {
            let case = format!("{}-{suffix}", member.case);
            let call = emulator.post(member.path, &body(&member, value)).await;
            assert_member_refusal(&case, &call, member.member, rule);
        }
    }
}
