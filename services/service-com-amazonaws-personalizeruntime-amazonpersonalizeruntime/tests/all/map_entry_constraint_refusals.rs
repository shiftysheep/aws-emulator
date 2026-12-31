// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints on a MAP's entries, applied at the request boundary.
//!
//! The rule, over every map this service's inputs declare rather than over one recorded
//! request:
//!
//! 1. a KEY outside the `@length` or the `@pattern` its map's key shape declares is refused
//!    with HTTP 400 `ValidationException` in AWS's validation envelope, naming the MAP MEMBER
//!    — never the key the caller chose — and carrying the key shape's WHOLE declared
//!    requirement set, maximum length then minimum then the expression;
//! 2. that refusal is a fact about the REQUEST, so it is answered BEFORE any campaign,
//!    recommender or filter the request names is resolved: a malformed map earns it whether or
//!    not the registry holds the resource the request addresses;
//! 3. a map nested inside a list entry is named by the path that entry's own members are
//!    named by (`promotions.<position>.member.filterValues`), so a caller can resolve the path
//!    back to the member it sent.
//!
//! The constraints themselves are the model's
//! (`smithy_query(query="shape",shape="Context,FilterValues,MetadataColumns")`): `Context`'s
//! key is `AttributeName` (`@length` 0..150, `@pattern` `^[A-Za-z\d_]+$`), `FilterValues`'s is
//! `FilterAttributeName` (`@length` 0..50, `@pattern` `^[A-Za-z0-9_]+$`) and
//! `MetadataColumns`'s is `DatasetType` (`@length` 0..256, no expression).

use serde_json::{json, Value};

use crate::support::{Emulator, ACTION_RECOMMENDATIONS, PERSONALIZE_RANKING, RECOMMENDATIONS};

/// A well-formed campaign ARN the registry does not hold, so a request that gets past the
/// boundary is refused for the campaign and nothing else — which is what tells a boundary
/// refusal from one taken after resolution.
const UNREGISTERED_CAMPAIGN: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/never-created";

/// A well-formed filter ARN the registry does not hold either, for the rows that bind one.
const UNREGISTERED_FILTER: &str = "arn:aws:personalize:us-east-1:000000000000:filter/never-created";

/// The refusal a request naming [`UNREGISTERED_CAMPAIGN`] earns once it is past the boundary.
fn unresolvable_campaign() -> String {
    format!("{UNREGISTERED_CAMPAIGN} does not exist or is not active yet.")
}

/// One map member of this service, as the model constrains its KEYS.
struct KeyShape {
    /// The `@length` maximum of the key shape.
    max_length: usize,
    /// Its `@pattern` as a NESTED requirement quotes it: the model's text without the
    /// `^`/`$` pair a whole-value expression is written with, which is the rendering a
    /// bracketed constraint set carries (`refusal_wording.rs` owns the rendering a clause about
    /// a member's own value carries, which keeps the opening anchor).
    quoted_pattern: Option<&'static str>,
}

/// `AttributeName`, the key shape of `Context`.
const CONTEXT_KEY: KeyShape = KeyShape {
    max_length: 150,
    quoted_pattern: Some(r"[A-Za-z\d_]+"),
};

/// `FilterAttributeName`, the key shape of `FilterValues`.
const FILTER_VALUES_KEY: KeyShape = KeyShape {
    max_length: 50,
    quoted_pattern: Some(r"[A-Za-z0-9_]+"),
};

/// `DatasetType`, the key shape of `MetadataColumns`, which declares no expression at all.
const METADATA_COLUMNS_KEY: KeyShape = KeyShape {
    max_length: 256,
    quoted_pattern: None,
};

/// The whole refusal a map at `member_path` holding an inadmissible key earns: the envelope,
/// the clause at the map member and the key shape's whole requirement set.
///
/// Written out here rather than read off the implementation, so a clause that lost a
/// requirement, reordered the set or renamed the member fails the row.
fn key_refusal(member_path: &str, shape: &KeyShape) -> String {
    let mut requirements = vec![
        format!(
            "Member must have length less than or equal to {}",
            shape.max_length
        ),
        "Member must have length greater than or equal to 0".to_string(),
    ];
    if let Some(pattern) = shape.quoted_pattern {
        requirements.push(format!(
            "Member must satisfy regular expression pattern: {pattern}"
        ));
    }
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: Map \
         keys must satisfy constraint: [{}]",
        requirements.join(", ")
    )
}

/// One map a request carries: where it sits, the shape its keys are held to, the route that
/// takes it, how a request carrying the key `key` under it is built, and what a request whose
/// key the shape ADMITS earns once it is past the boundary.
struct CheckedMap {
    case: &'static str,
    route: &'static str,
    /// The path a clause names the map by.
    member_path: &'static str,
    shape: KeyShape,
    /// A request carrying one entry under `key`, well formed in every other respect.
    build: fn(&str) -> Value,
    /// The refusal a request whose key the shape admits earns, which is what proves the
    /// boundary let that key past.
    past_the_boundary: fn(&str) -> String,
}

/// What a request whose map key the shape admits earns: the campaign the registry does not
/// hold, reached only once the request is past the boundary.
fn unresolved_campaign(_key: &str) -> String {
    unresolvable_campaign()
}

/// The same for `metadataColumns`, whose keys carry a DOCUMENTED rule beyond the modelled
/// ones: "The map key is `ITEMS`" (`GetRecommendationsRequest$metadataColumns` doc), which the
/// handler measures once the boundary has admitted the key
/// (`request_only_refusal_order.rs` owns that rule's place in the order). Every key below is
/// one the model admits and that sentence does not, so an admitted key stops there rather than
/// reaching the campaign.
fn metadata_columns_key_rule(_key: &str) -> String {
    "Value at 'metadataColumns' failed to satisfy constraint: the map key must be ITEMS"
        .to_string()
}

fn recommendations_context(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "context": { key: "a value" },
    })
}

fn recommendations_filter_values(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "filterArn": UNREGISTERED_FILTER,
        "filterValues": { key: "a value" },
    })
}

fn recommendations_metadata_columns(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "metadataColumns": { key: ["GENRE"] },
    })
}

fn recommendations_promotion_filter_values(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "promotions": [{
            "name": "promo",
            "percentPromotedItems": 50,
            "filterArn": UNREGISTERED_FILTER,
            "filterValues": { key: "a value" },
        }],
    })
}

fn ranking_context(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "inputList": ["item-1"],
        "context": { key: "a value" },
    })
}

fn ranking_filter_values(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "inputList": ["item-1"],
        "filterArn": UNREGISTERED_FILTER,
        "filterValues": { key: "a value" },
    })
}

fn action_filter_values(key: &str) -> Value {
    json!({
        "campaignArn": UNREGISTERED_CAMPAIGN,
        "userId": "user-1",
        "filterArn": UNREGISTERED_FILTER,
        "filterValues": { key: "a value" },
    })
}

/// Every map of this service whose key shape the model constrains, on every operation that
/// takes it.
fn checked_maps() -> Vec<CheckedMap> {
    vec![
        CheckedMap {
            case: "GetRecommendations context",
            route: RECOMMENDATIONS,
            member_path: "context",
            shape: CONTEXT_KEY,
            build: recommendations_context,
            past_the_boundary: unresolved_campaign,
        },
        CheckedMap {
            case: "GetRecommendations filterValues",
            route: RECOMMENDATIONS,
            member_path: "filterValues",
            shape: FILTER_VALUES_KEY,
            build: recommendations_filter_values,
            past_the_boundary: unresolved_campaign,
        },
        CheckedMap {
            case: "GetRecommendations metadataColumns",
            route: RECOMMENDATIONS,
            member_path: "metadataColumns",
            shape: METADATA_COLUMNS_KEY,
            build: recommendations_metadata_columns,
            past_the_boundary: metadata_columns_key_rule,
        },
        CheckedMap {
            case: "GetRecommendations promotions[0].filterValues",
            route: RECOMMENDATIONS,
            member_path: "promotions.1.member.filterValues",
            shape: FILTER_VALUES_KEY,
            build: recommendations_promotion_filter_values,
            past_the_boundary: unresolved_campaign,
        },
        CheckedMap {
            case: "GetPersonalizedRanking context",
            route: PERSONALIZE_RANKING,
            member_path: "context",
            shape: CONTEXT_KEY,
            build: ranking_context,
            past_the_boundary: unresolved_campaign,
        },
        CheckedMap {
            case: "GetPersonalizedRanking filterValues",
            route: PERSONALIZE_RANKING,
            member_path: "filterValues",
            shape: FILTER_VALUES_KEY,
            build: ranking_filter_values,
            past_the_boundary: unresolved_campaign,
        },
        CheckedMap {
            case: "GetActionRecommendations filterValues",
            route: ACTION_RECOMMENDATIONS,
            member_path: "filterValues",
            shape: FILTER_VALUES_KEY,
            build: action_filter_values,
            past_the_boundary: unresolved_campaign,
        },
    ]
}

/// The keys each map is driven with: how the key is built from that map's own maximum, and
/// whether the key shape admits it.
///
/// They span what the rule generalises over — both ends of the `@length`, one and many steps
/// past the maximum, the character classes the expressions admit and several a key cannot
/// carry — and each is built from the maximum of the map under test, so no row is a constant
/// of one shape.
fn keys(shape: &KeyShape) -> Vec<(String, String, bool)> {
    let admits_any_character = shape.quoted_pattern.is_none();
    let mut rows = vec![
        ("a key the shape admits".to_string(), "DEVICE".to_string(), true),
        (
            "a key of letters, digits and underscores".to_string(),
            "DEVICE_2".to_string(),
            true,
        ),
        (
            "a key at the length maximum".to_string(),
            "K".repeat(shape.max_length),
            true,
        ),
        (
            "a key one character past the maximum".to_string(),
            "K".repeat(shape.max_length + 1),
            false,
        ),
        (
            "a key far past the maximum".to_string(),
            "K".repeat(shape.max_length * 2 + 7),
            false,
        ),
    ];
    // What the expression refuses is a fact about the maps whose key shape declares one; the
    // key shape that declares none admits every character, so the same keys are ADMITTED
    // there and the rows pin that too.
    for (case, key) in [
        ("a key carrying a hyphen", "DEVICE-TYPE".to_string()),
        ("a key carrying a dot", "device.type".to_string()),
        ("a key carrying a space", "DEVICE TYPE".to_string()),
        ("a key outside ASCII", "dispositif".to_string() + "\u{e9}"),
        ("a key of no characters at all", String::new()),
    ] {
        // A key of no characters is inside every one of these `@length` bounds (each starts at
        // 0) and is refused only by an expression that requires at least one character.
        rows.push((case.to_string(), key, admits_any_character));
    }
    rows
}

#[tokio::test]
async fn a_map_key_outside_its_shape_is_refused_at_the_map_member_before_anything_resolves() {
    let emulator = Emulator::new();

    for map in checked_maps() {
        for (form, key, admitted) in keys(&map.shape) {
            let case = format!("{} with {form}", map.case);
            let refusal = emulator.refusal(map.route, (map.build)(&key)).await;
            // An admitted key leaves the request well formed as far as the MODEL is
            // concerned, so it gets past the boundary and is answered by whatever the
            // operation measures next.
            let expected = if admitted {
                (map.past_the_boundary)(&key)
            } else {
                key_refusal(map.member_path, &map.shape)
            };
            let expected_code = if admitted {
                "InvalidInputException"
            } else {
                "ValidationException"
            };
            assert_eq!(
                (
                    refusal.status,
                    refusal.code.as_str(),
                    refusal.errortype.as_str(),
                    refusal.message.as_str(),
                ),
                (400, expected_code, expected_code, expected.as_str()),
                "case {case}: expected 400 {expected_code} {expected:?}, got {refusal:?}"
            );
            if !key.is_empty() {
                assert!(
                    !refusal.message.contains(key.as_str()),
                    "case {case}: the key the caller chose must never be quoted back, got {:?}",
                    refusal.message
                );
            }
        }
    }
}

#[tokio::test]
async fn two_maps_of_one_request_are_two_counted_validation_errors_in_one_envelope() {
    // The envelope counts the FACTS it states, one per map member: two maps of one request
    // holding inadmissible keys are two clauses, and two inadmissible keys in ONE map are one
    // clause, because the clause names the member and the whole set a key has to satisfy.
    let emulator = Emulator::new();

    let over_long_context_key = "K".repeat(CONTEXT_KEY.max_length + 1);
    let context_clause = key_refusal("context", &CONTEXT_KEY)
        .trim_start_matches("1 validation error detected: ")
        .to_string();
    let filter_values_clause = key_refusal("filterValues", &FILTER_VALUES_KEY)
        .trim_start_matches("1 validation error detected: ")
        .to_string();

    let rows: [(&str, Value, String); 2] = [
        (
            "two inadmissible keys in one map",
            json!({
                "campaignArn": UNREGISTERED_CAMPAIGN,
                "userId": "user-1",
                "context": { over_long_context_key.clone(): "a", "BAD-KEY": "b" },
            }),
            format!("1 validation error detected: {context_clause}"),
        ),
        (
            "one inadmissible key in each of two maps",
            json!({
                "campaignArn": UNREGISTERED_CAMPAIGN,
                "userId": "user-1",
                "context": { "BAD-KEY": "a" },
                "filterArn": UNREGISTERED_FILTER,
                "filterValues": { "BAD-KEY": "b" },
            }),
            format!("2 validation errors detected: {context_clause}; {filter_values_clause}"),
        ),
    ];

    for (case, body, expected) in rows {
        let refusal = emulator.refusal(RECOMMENDATIONS, body).await;
        assert_eq!(
            (refusal.status, refusal.code.as_str(), refusal.message),
            (400, "ValidationException", expected.clone()),
            "case {case}: expected 400 ValidationException {expected:?}"
        );
    }
}
