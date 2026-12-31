// SPDX-License-Identifier: CC0-1.0

//! How geo-places REFUSES a request its input does not satisfy: which rule it
//! states, which fields it names, and which `ValidationExceptionReason` it carries.
//!
//! Three rules of the request-validation layer, each driven over the whole class it
//! belongs to rather than over one recorded request:
//!
//! 1. An operation whose search-area group is REQUIRED refuses a request that names
//!    none of the group, naming every member of it — and serves a request that names
//!    exactly one, whichever of the three that is.
//! 2. A value that breaks the rule of the MEMBER it arrived on — a declared bound, or
//!    an opaque handle or cursor this service cannot read back — is refused with
//!    `Reason` `FieldValidationFailed`, the field-level reason;
//!    `CannotParse` states something else (a request that could not be read at all),
//!    so no member rule carries it.
//! 3. A group refusal names the group's members in the order the request shape
//!    DECLARES them, which is the order AWS words it in.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::catalog_coverage_and_position_resolution::{
    any_circle, assert_refusal, REASON_FIELD_VALIDATION_FAILED,
};
use crate::places_catalog::{assert_success, items, text, Emulator, WORLD_BOX};

/// `ValidationExceptionReason$CANNOT_PARSE`: the reason a request the service could
/// not read at all carries, and therefore the one no member rule may carry.
const REASON_CANNOT_PARSE: &str = "CannotParse";

/// The members of the search-area group, in the order every request shape that
/// declares it declares them — which is the order a refusal names them in.
const AREA_GROUP: [&str; 3] = ["BiasPosition", "Filter.BoundingBox", "Filter.Circle"];

/// The refusal an operation that REQUIRES one of the area group words.
const EXACTLY_ONE_AREA: &str = "Exactly one of the following fields must be set: \
                                'BiasPosition', 'Filter.BoundingBox', 'Filter.Circle'.";

/// `body` with the one member of [`AREA_GROUP`] at `position` set, or with none of
/// them when `position` is `None`.
fn with_area(body: &Value, position: Option<usize>) -> Value {
    let mut body = body.clone();
    let members = body.as_object_mut().expect("an object body");
    match position {
        None => {}
        Some(0) => {
            members.insert("BiasPosition".to_string(), json!([-122.3493, 47.6205]));
        }
        Some(1) => {
            members.insert("Filter".to_string(), json!({"BoundingBox": WORLD_BOX}));
        }
        Some(_) => {
            members.insert("Filter".to_string(), json!({"Circle": any_circle()}));
        }
    }
    body
}

/// Every operation whose request REQUIRES one of the search-area group, with the
/// rest of a request it would otherwise serve.
fn operations_requiring_an_area() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("Suggest", "/v2/suggest", json!({"QueryText": "Seattl"})),
        (
            "SearchText",
            "/v2/search-text",
            json!({"QueryText": "Seattle"}),
        ),
    ]
}

/// An operation that requires a search area refuses a request naming NONE of the
/// group — with every member of the group named, because any one of them could have
/// satisfied the rule — and serves one that names exactly one of them.
///
/// The rows are every operation that requires the group crossed with naming none of
/// it and with naming each of its three members alone, so the refusal cannot come
/// from matching one request's shape. Autocomplete, which declares the same group
/// without requiring it, is the contrast row.
#[tokio::test]
async fn an_operation_that_requires_a_search_area_refuses_a_request_that_names_none() {
    let emulator = Emulator::new();
    for (operation, path, body) in operations_requiring_an_area() {
        let call = emulator.post(path, &with_area(&body, None)).await;
        let named: Vec<(String, String)> = AREA_GROUP
            .iter()
            .map(|member| ((*member).to_string(), EXACTLY_ONE_AREA.to_string()))
            .collect();
        assert_refusal(
            &format!("{operation}-no-area"),
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            EXACTLY_ONE_AREA,
            &named,
        );

        for (position, member) in AREA_GROUP.iter().enumerate() {
            let case = format!("{operation}-{member}");
            let call = emulator.post(path, &with_area(&body, Some(position))).await;
            assert_success(&case, &call);
        }
    }

    // Autocomplete declares the same group and does NOT require it, so a request
    // naming none of it is answered.
    let call = emulator
        .post("/v2/autocomplete", &json!({"QueryText": "Seattl"}))
        .await;
    assert_success("Autocomplete-no-area", &call);
}

/// One request whose value breaks the rule of the member it arrived on.
struct MemberRuleRow {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The field the refusal must name.
    field: &'static str,
}

/// The rows: every member of this service that carries an opaque handle or cursor,
/// broken both by a value this service never issued and by a value outside the
/// member's own modelled `@length`.
fn member_rule_rows() -> Vec<MemberRuleRow> {
    // `GetPlaceRequest$PlaceId` is `@length max 500`; `SearchTextRequest$QueryId` is
    // `len 1..500`; `Token` (both `NextToken` members) is `len 1..2000`.
    let past_the_place_id_ceiling = "A".repeat(501);
    let past_the_query_id_ceiling = "A".repeat(501);
    let past_the_token_ceiling = "A".repeat(2001);
    vec![
        MemberRuleRow {
            case: "get-place-unissued-handle",
            method: "GET",
            path: "/v2/place/NOTAHANDLETHISSERVICEEVERISSUED".to_string(),
            body: None,
            field: "PlaceId",
        },
        MemberRuleRow {
            case: "get-place-handle-past-its-ceiling",
            method: "GET",
            path: format!("/v2/place/{past_the_place_id_ceiling}"),
            body: None,
            field: "PlaceId",
        },
        MemberRuleRow {
            case: "search-text-unissued-query-id",
            method: "POST",
            path: "/v2/search-text".to_string(),
            body: Some(json!({"QueryId": "NOTANIDTHISSERVICEEVERISSUED"})),
            field: "QueryId",
        },
        MemberRuleRow {
            case: "search-text-query-id-past-its-ceiling",
            method: "POST",
            path: "/v2/search-text".to_string(),
            body: Some(json!({"QueryId": past_the_query_id_ceiling})),
            field: "QueryId",
        },
        MemberRuleRow {
            case: "search-nearby-unissued-next-token",
            method: "POST",
            path: "/v2/search-nearby".to_string(),
            body: Some(json!({
                "QueryPosition": [-122.3493, 47.6205],
                "NextToken": "not-a-cursor-this-service-minted",
            })),
            field: "NextToken",
        },
        MemberRuleRow {
            case: "search-nearby-next-token-past-its-ceiling",
            method: "POST",
            path: "/v2/search-nearby".to_string(),
            body: Some(json!({
                "QueryPosition": [-122.3493, 47.6205],
                "NextToken": past_the_token_ceiling.clone(),
            })),
            field: "NextToken",
        },
        MemberRuleRow {
            case: "search-text-unissued-next-token",
            method: "POST",
            path: "/v2/search-text".to_string(),
            body: Some(json!({
                "QueryText": "Seattle",
                "Filter": {"BoundingBox": WORLD_BOX},
                "NextToken": "not-a-cursor-this-service-minted",
            })),
            field: "NextToken",
        },
        MemberRuleRow {
            case: "search-text-next-token-past-its-ceiling",
            method: "POST",
            path: "/v2/search-text".to_string(),
            body: Some(json!({
                "QueryText": "Seattle",
                "Filter": {"BoundingBox": WORLD_BOX},
                "NextToken": past_the_token_ceiling,
            })),
            field: "NextToken",
        },
    ]
}

/// A value that breaks the rule of the member it arrived on is refused as a
/// FIELD-level failure, whatever shape that rule has: the `Reason` is
/// `FieldValidationFailed` and never `CannotParse`, and the `FieldList` names the
/// member.
///
/// The rows span every opaque member this service reads — a place handle, a query
/// id, a page cursor on two operations — and both ways such a value is wrong: a
/// spelling this service never issued, and a value past the member's own modelled
/// length.
#[tokio::test]
async fn a_value_that_breaks_its_members_rule_is_a_field_validation_failure() {
    let emulator = Emulator::new();
    for row in member_rule_rows() {
        let call = match row.method {
            "GET" => emulator.get(&row.path).await,
            _ => {
                emulator
                    .post(&row.path, row.body.as_ref().unwrap_or(&Value::Null))
                    .await
            }
        };
        assert_eq!(
            call.status,
            400,
            "case {}: expected HTTP 400, got {} with {}",
            row.case,
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        let reason = text(&call.json(), "reason");
        assert_eq!(
            reason, REASON_FIELD_VALIDATION_FAILED,
            "case {}: expected the field-level reason, got {reason:?}",
            row.case
        );
        assert_ne!(
            reason, REASON_CANNOT_PARSE,
            "case {}: a named member's rule is never an unreadable request",
            row.case
        );
        let named: Vec<String> = call
            .json()
            .get("fieldList")
            .and_then(Value::as_array)
            .map(|fields| fields.iter().map(|field| text(field, "name")).collect())
            .unwrap_or_default();
        assert!(
            named.iter().any(|name| name == row.field),
            "case {}: expected the field list to name {}, got {named:?}",
            row.case,
            row.field
        );
    }
}

/// A group refusal names the group's members in the order the request shape declares
/// them: `SearchTextRequest` declares `QueryText` before `QueryId`, so both the
/// message and every `FieldList` entry read in that order.
///
/// The rows are every way a request can reach the rule having named no query — with
/// each member of the search-area group, and with none of it — so the order is a
/// property of the group and not of one request.
#[tokio::test]
async fn a_group_refusal_names_its_members_in_the_order_the_model_declares_them() {
    const EXACTLY_ONE_QUERY: &str =
        "Exactly one of the following fields must be set: 'QueryText', 'QueryId'.";

    let emulator = Emulator::new();
    for position in [Some(0), Some(1), Some(2), None] {
        let case = format!("no-query-member-with-area-{position:?}");
        let call = emulator
            .post(
                "/v2/search-text",
                &with_area(&json!({"MaxResults": 5}), position),
            )
            .await;
        assert_refusal(
            &case,
            &call,
            REASON_FIELD_VALIDATION_FAILED,
            EXACTLY_ONE_QUERY,
            &[
                ("QueryText".to_string(), EXACTLY_ONE_QUERY.to_string()),
                ("QueryId".to_string(), EXACTLY_ONE_QUERY.to_string()),
            ],
        );
    }
}

/// Every operation whose filter declares `IncludeCountries`, with the rest of a
/// request it serves: `(operation, path, body)`.
fn operations_filtering_on_countries() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "Autocomplete",
            "/v2/autocomplete",
            json!({"QueryText": "Seattl"}),
        ),
        ("Geocode", "/v2/geocode", json!({"QueryText": "Seattle"})),
        (
            "SearchNearby",
            "/v2/search-nearby",
            json!({"QueryPosition": [-122.3493, 47.6205], "QueryRadius": 20000}),
        ),
        (
            "SearchText",
            "/v2/search-text",
            json!({"QueryText": "Seattle"}),
        ),
        ("Suggest", "/v2/suggest", json!({"QueryText": "Seattl"})),
    ]
}

/// `body` with a country filter naming `countries`.
fn filtered_on(body: &Value, countries: &[&str]) -> Value {
    let mut body = body.clone();
    let members = body.as_object_mut().expect("an object body");
    let filter = members.entry("Filter").or_insert_with(|| json!({}));
    filter
        .as_object_mut()
        .expect("an object filter")
        .insert("IncludeCountries".to_string(), json!(countries));
    body
}

/// "A list of countries that all results must be in"
/// (`AutocompleteFilter$IncludeCountries`) names a SET of countries: a country named
/// twice — the same code repeated, or the country's two code forms beside each other
/// — asks for what naming it once asks for, so the request is answered with exactly
/// the same results rather than refused.
///
/// The rows are every operation whose filter declares the member, crossed with every
/// way one country can be named more than once.
#[tokio::test]
async fn a_country_filter_is_the_set_of_countries_it_names() {
    let emulator = Emulator::new();
    for (operation, path, body) in operations_filtering_on_countries() {
        let once = items(
            &emulator
                .post_ok(
                    &format!("{operation}-once"),
                    path,
                    &filtered_on(&body, &["US"]),
                )
                .await,
        );
        assert!(
            !once.is_empty(),
            "case {operation}-once: the filtered query must report a place for the \
             rule to mean anything"
        );
        for (case, countries) in [
            ("twice", vec!["US", "US"]),
            ("three-times", vec!["US", "US", "US"]),
            ("both-code-forms", vec!["US", "USA"]),
            ("both-code-forms-repeated", vec!["USA", "US", "USA"]),
        ] {
            let case = format!("{operation}-{case}");
            let repeated = items(
                &emulator
                    .post_ok(&case, path, &filtered_on(&body, &countries))
                    .await,
            );
            assert_eq!(
                repeated, once,
                "case {case}: naming a country more than once must answer as naming \
                 it once does, got {repeated:?}"
            );
        }
    }
}
