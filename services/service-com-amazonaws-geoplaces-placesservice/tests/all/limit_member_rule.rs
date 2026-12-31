// SPDX-License-Identifier: CC0-1.0

//! The ONE limit-member rule, driven through both kinds of limit member this
//! service declares.
//!
//! A limit member is answered the same way whichever member it is: the value the
//! caller named, that member's documented default where the caller named none,
//! held inside the modelled `range` of the member itself — and a value outside
//! that range is refused with a `ValidationException` NAMING that member and the
//! bound it broke. `MaxResults` (every search operation) and
//! `MaxQueryRefinements` (Suggest) are both served from that one statement of the
//! rule, so the ceiling a count is sized by and the ceiling a request is held to
//! are the same ceiling for each member.
//!
//! The rows differ along the member the limit arrived in, the operation that read
//! it, the default/ceiling pair that member publishes (a member whose model
//! documents no default is served its ceiling), the kind of list the limit bounds
//! (results, refinements), and the limit asked for — none, the bottom of the
//! range, sizes between, the documented default, the ceiling, and one past each
//! published bound.
//!
//! SOURCE of each pair below: the named member of that operation's request shape
//! (`smithy_query` query="shape"
//! shape="AutocompleteRequest,SearchTextRequest,SuggestRequest"), whose `range`
//! and "Default value"
//! documentation are what the rows restate.

use serde_json::{json, Value};

use crate::places_catalog::{
    assert_member_refusal, assert_success, items, with_world_search_area, Emulator, WORLD_BOX,
};

/// How many entries of the list a limit bounds a response carries.
fn result_items(body: &Value) -> usize {
    items(body).len()
}

/// `QueryRefinements`, the list `MaxQueryRefinements` bounds.
fn query_refinements(body: &Value) -> usize {
    body.get("QueryRefinements")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default()
}

/// One limit member of one operation, and the contract it publishes.
struct LimitMember {
    /// The operation and member, as a case name spells it.
    case: &'static str,
    /// The operation's route, from this crate's `OPERATIONS.md`.
    path: &'static str,
    /// The input member the limit is named in, which is also the field a refusal
    /// must name.
    member: &'static str,
    /// The request every row drives the operation with, minus the limit.
    request: Value,
    /// What a request naming no limit is served: the member's documented "Default
    /// value", or its ceiling where the model documents none.
    default: i64,
    /// The inclusive top of the member's modelled `range`.
    ceiling: i64,
    /// The length of the list this member bounds.
    length: fn(&Value) -> usize,
}

/// Every limit member this service declares, with the pair it publishes.
fn limit_members() -> Vec<LimitMember> {
    vec![
        LimitMember {
            // `AutocompleteRequest$MaxResults`: "Default value: 5", `range 1..20`.
            case: "autocomplete-max-results",
            path: "/v2/autocomplete",
            member: "MaxResults",
            request: json!({"QueryText": "Seattle"}),
            default: 5,
            ceiling: 20,
            length: result_items,
        },
        LimitMember {
            // `SuggestRequest$MaxResults`: "Default value: 20", `range 1..100`.
            case: "suggest-max-results",
            path: "/v2/suggest",
            member: "MaxResults",
            request: json!({"QueryText": "coffee"}),
            default: 20,
            ceiling: 100,
            length: result_items,
        },
        LimitMember {
            // `SuggestRequest$MaxQueryRefinements`: `range 1..10`, and no
            // documented default — so a request that asks for no narrower bound is
            // served as many refinements as the modelled list carries.
            case: "suggest-max-query-refinements",
            path: "/v2/suggest",
            member: "MaxQueryRefinements",
            request: json!({"QueryText": "Spac Nee"}),
            default: 10,
            ceiling: 10,
            length: query_refinements,
        },
        LimitMember {
            // The same member read by a SearchText request: a search operation
            // whose request must also name a search area, which the row supplies
            // so the limit is the only thing under test.
            case: "search-text-max-results",
            path: "/v2/search-text",
            member: "MaxResults",
            request: json!({"QueryText": "coffee", "Filter": {"BoundingBox": WORLD_BOX}}),
            default: 20,
            ceiling: 100,
            length: result_items,
        },
    ]
}

/// `member`'s request with the limit added when the row names one.
///
/// The body passes through [`with_world_search_area`]: an operation that requires
/// a search area still requires one in a row that is about the limit.
fn body(member: &LimitMember, asked: Option<i64>) -> Value {
    let mut body = member.request.clone();
    if let Some(asked) = asked {
        body[member.member] = json!(asked);
    }
    with_world_search_area(member.path, body)
}

/// How long the bounded list is when `member` is asked for `asked`.
async fn length(
    emulator: &Emulator,
    case: &str,
    member: &LimitMember,
    asked: Option<i64>,
) -> usize {
    let call = emulator.post(member.path, &body(member, asked)).await;
    assert_success(case, &call);
    (member.length)(&call.json())
}

/// Whichever member a limit arrives in, the list it bounds holds the value the
/// caller named, that member's documented default where the caller named none,
/// and never more entries than the request had to report.
#[tokio::test]
async fn every_limit_member_is_served_the_value_asked_for_or_its_documented_default() {
    let emulator = Emulator::new();
    for member in limit_members() {
        // What the operation has to report, read from the operation itself at this
        // member's own ceiling, so no row asserts a count typed out by hand.
        let available = length(
            &emulator,
            &format!("{}-at-the-ceiling", member.case),
            &member,
            Some(member.ceiling),
        )
        .await;
        assert!(
            available >= 2,
            "case {}: this request must report at least two entries for a limit to be \
             observable, got {available}",
            member.case
        );

        for asked in [
            None,
            Some(1),
            Some(2),
            Some(member.default),
            Some(member.ceiling),
        ] {
            let wanted = asked.unwrap_or(member.default) as usize;
            let expected = wanted.min(available);
            let case = match asked {
                Some(asked) => format!("{}-{asked}", member.case),
                None => format!("{}-absent", member.case),
            };
            let served = length(&emulator, &case, &member, asked).await;
            assert_eq!(
                served, expected,
                "case {case}: expected {expected} entries for {} {asked:?} over \
                 {available} available, got {served}",
                member.member
            );
        }
    }
}

/// The ceiling a limit member is SIZED by is the ceiling it is REFUSED against,
/// and the refusal names the member the value arrived in.
#[tokio::test]
async fn every_limit_member_is_refused_outside_its_own_modelled_range() {
    let emulator = Emulator::new();
    for member in limit_members() {
        for (suffix, asked, rule) in [
            (
                "above-the-ceiling",
                member.ceiling + 1,
                format!(
                    "'{}' must not be greater than {}",
                    member.member, member.ceiling
                ),
            ),
            (
                "below-the-floor",
                0,
                format!("'{}' must not be less than 1", member.member),
            ),
        ] {
            let case = format!("{}-{suffix}", member.case);
            let call = emulator
                .post(member.path, &body(&member, Some(asked)))
                .await;
            assert_member_refusal(&case, &call, member.member, &rule);
        }
    }
}
