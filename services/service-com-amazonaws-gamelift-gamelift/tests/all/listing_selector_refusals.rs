// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a LISTING whose selectors cannot be combined, and how it words the
//! refusals a client matches on, over the wire.
//!
//! THE RULES UNDER TEST:
//!
//! * Two selectors that narrow one listing by DIFFERENT properties are stated at most one at a
//!   time: `ListAliases` filters by alias name or by routing strategy type, and a request
//!   carrying both is refused with the modelled `InvalidRequestException`. So is a
//!   `DescribeMatchmakingRuleSets` that states `Names` — which SELECTS the rule sets to report —
//!   beside the pagination parameters that walk the collection.
//! * Every paginated listing of this service answers a `NextToken` it never issued with the one
//!   message, naming no token, so one client matcher recognises the refusal whichever listing
//!   answered it.
//! * A matchmaking rule set's body cannot be changed once it is created, so a second create
//!   under a name a rule set holds is refused with a message naming THAT name.
//!
//! The harness (`GameLift`, `error_code`, `error_message`) is the one `hosting_loop.rs` defines
//! and drives the production dispatch path with.

use serde_json::{json, Value};

use crate::hosting_loop::{error_code, error_message, GameLift};

/// The smallest body that conforms to the FlexMatch rule language: the version it is written in
/// and the one team a match is built from.
fn rule_set_body(team: &str) -> String {
    json!({
        "ruleLanguageVersion": "1.0",
        "teams": [{"name": team, "minPlayers": 1, "maxPlayers": 2}],
    })
    .to_string()
}

/// The status, error code and message of a call that must be refused.
async fn refusal(gamelift: &GameLift, operation: &str, request: Value) -> (u16, String, String) {
    let (status, answered) = gamelift.call(operation, &request).await;
    (
        status,
        error_code(&answered),
        error_message(&answered).to_string(),
    )
}

/// `ListAliases` filters by alias name OR by routing strategy type, never by both at once: a
/// request carrying both is refused, each filter on its own is served, and the refused call
/// leaves the collection exactly as it was.
///
/// The rows differ along what the rule generalises over: which routing type the pair names, and
/// whether the name is one an alias carries, one no alias carries, or one two aliases share.
#[tokio::test]
async fn the_alias_listing_refuses_the_two_filters_together() {
    let gamelift = GameLift::new();
    // "Alias names do not need to be unique", so one name carries both routing types here and
    // a filter pair over it would otherwise narrow to one of them.
    let shared = "live";
    for (name, routing) in [
        (shared, json!({"Type": "SIMPLE", "FleetId": "fleet-listing"})),
        (
            shared,
            json!({"Type": "TERMINAL", "Message": "this alias is retired"}),
        ),
        (
            "own-name",
            json!({"Type": "SIMPLE", "FleetId": "fleet-other"}),
        ),
    ] {
        gamelift
            .ok(
                "CreateAlias",
                json!({"Name": name, "RoutingStrategy": routing}),
            )
            .await;
    }
    let whole = gamelift.ok("ListAliases", json!({})).await;

    // The one message AWS words this refusal with: fixed text that carries no value from the
    // request or from the store.
    let expected_message = "Only one of 'name' or 'routingStrategyType' attributes can be \
                            specified at the same time when listing aliases.";
    let pairs: Vec<(&str, Value)> = vec![
        (
            "a shared name beside the TERMINAL type",
            json!({"Name": shared, "RoutingStrategyType": "TERMINAL"}),
        ),
        (
            "a shared name beside the SIMPLE type",
            json!({"Name": shared, "RoutingStrategyType": "SIMPLE"}),
        ),
        (
            "a name only one alias carries beside its own routing type",
            json!({"Name": "own-name", "RoutingStrategyType": "SIMPLE"}),
        ),
        (
            "a name no alias carries beside a routing type",
            json!({"Name": "no-alias-of-this-name", "RoutingStrategyType": "TERMINAL"}),
        ),
        (
            "both filters beside the pagination parameters",
            json!({"Name": shared, "RoutingStrategyType": "SIMPLE", "Limit": 1}),
        ),
    ];
    for (case, request) in pairs {
        let (status, code, message) = refusal(&gamelift, "ListAliases", request).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: a listing carrying both filters must be refused, got {status} {code}"
        );
        assert_eq!(
            message, expected_message,
            "case {case:?}: the refusal must read as the service words it, got {message:?}"
        );
    }

    // Each filter ON ITS OWN still narrows the listing, and no filter at all reports the whole
    // collection: the refusal is about the PAIR.
    for (case, request, expected) in [
        ("the name filter alone", json!({"Name": shared}), 2),
        (
            "the routing type filter alone",
            json!({"RoutingStrategyType": "SIMPLE"}),
            2,
        ),
        ("no filter at all", json!({}), 3),
    ] {
        let listed = gamelift.ok("ListAliases", request).await;
        let reported = listed["Aliases"].as_array().map_or(0, Vec::len);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {expected} aliases, got {listed}"
        );
    }

    // The refused calls stored nothing and reported nothing.
    assert_eq!(
        gamelift.ok("ListAliases", json!({})).await,
        whole,
        "the refused calls must leave the collection as it was"
    );
}

/// `DescribeMatchmakingRuleSets` selects rule sets by `Names` OR walks the collection with the
/// pagination parameters, never both: a request stating `Names` beside `Limit` or `NextToken` is
/// refused, each of them on its own is served, and `Limit` is held to the bound the model
/// declares for it.
///
/// The rows differ along what the rule generalises over: which pagination parameter accompanies
/// the names, how many names the selection holds, and whether the names are spelled as names or
/// as the ARNs the service minted for them.
#[tokio::test]
async fn the_rule_set_describe_refuses_names_beside_the_pagination_parameters() {
    let gamelift = GameLift::new();
    let mut names: Vec<String> = Vec::new();
    let mut arns: Vec<String> = Vec::new();
    for index in 0..3 {
        let name = format!("selector-rules-{index}");
        let created = gamelift
            .ok(
                "CreateMatchmakingRuleSet",
                json!({"Name": &name, "RuleSetBody": rule_set_body("solo")}),
            )
            .await;
        arns.push(
            created["RuleSet"]["RuleSetArn"]
                .as_str()
                .unwrap_or_else(|| panic!("a created rule set reports its ARN, got {created}"))
                .to_string(),
        );
        names.push(name);
    }
    // A token this collection DID issue, so a row can state a real token beside the names.
    let issued = gamelift
        .ok("DescribeMatchmakingRuleSets", json!({"Limit": 1}))
        .await["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a bounded page of three rule sets hands back a token"))
        .to_string();

    let expected_message = "Can't specify limit or nextToken when specifying ruleSetNames";
    let rows: Vec<(&str, Value)> = vec![
        (
            "every name beside a page size",
            json!({"Names": names.clone(), "Limit": 1}),
        ),
        (
            "one name beside a page size at the modelled maximum",
            json!({"Names": [&names[0]], "Limit": 10}),
        ),
        (
            "every name beside a token this collection issued",
            json!({"Names": names.clone(), "NextToken": &issued}),
        ),
        (
            "ARNs beside a token this collection never issued",
            json!({"Names": arns.clone(), "NextToken": "not-a-token-this-service-issued"}),
        ),
        (
            "one name beside both pagination parameters",
            json!({"Names": [&arns[1]], "Limit": 2, "NextToken": &issued}),
        ),
        (
            "a name no rule set carries beside a page size",
            json!({"Names": ["no-rule-set-of-this-name"], "Limit": 1}),
        ),
    ];
    for (case, request) in rows {
        let (status, code, message) =
            refusal(&gamelift, "DescribeMatchmakingRuleSets", request).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: a by-name read carrying pagination parameters must be refused, got \
             {status} {code}"
        );
        assert_eq!(
            message, expected_message,
            "case {case:?}: the refusal must read as the service words it, got {message:?}"
        );
    }

    // Each selector ON ITS OWN is served: the names select the whole named set, and the
    // pagination parameters walk the collection.
    let selected = gamelift
        .ok(
            "DescribeMatchmakingRuleSets",
            json!({"Names": names.clone()}),
        )
        .await;
    assert_eq!(
        selected["RuleSets"].as_array().map_or(0, Vec::len),
        names.len(),
        "a by-name read must report the whole named selection, got {selected}"
    );
    let paged = gamelift
        .ok("DescribeMatchmakingRuleSets", json!({"Limit": 1}))
        .await;
    assert_eq!(
        paged["RuleSets"].as_array().map_or(0, Vec::len),
        1,
        "a page of one must report one rule set, got {paged}"
    );
    let resumed = gamelift
        .ok(
            "DescribeMatchmakingRuleSets",
            json!({"NextToken": &issued}),
        )
        .await;
    assert_eq!(
        resumed["RuleSets"].as_array().map_or(0, Vec::len),
        names.len() - 1,
        "a resumed walk must report the rest of the collection, got {resumed}"
    );

    // `Limit` is modelled `RuleSetLimit` with range 1..10 (`smithy_query
    // operation=DescribeMatchmakingRuleSets`), so each published bound is served and a value
    // past it is refused by the boundary walk in front of the handler, in the one envelope this
    // service reports a broken input constraint in.
    for limit in [1, 10] {
        let served = gamelift
            .ok("DescribeMatchmakingRuleSets", json!({"Limit": limit}))
            .await;
        assert!(
            served["RuleSets"].is_array(),
            "case Limit {limit}: a page size the model admits must be served, got {served}"
        );
    }
    for (limit, clause) in [
        (
            11,
            "Value at 'limit' failed to satisfy constraint: Member must have value less than or \
             equal to 10",
        ),
        (
            0,
            "Value at 'limit' failed to satisfy constraint: Member must have value greater than \
             or equal to 1",
        ),
    ] {
        let (status, code, message) = refusal(
            &gamelift,
            "DescribeMatchmakingRuleSets",
            json!({"Limit": limit}),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case Limit {limit}: a page size outside the modelled range must be refused, got \
             {status} {code}"
        );
        assert_eq!(
            message,
            format!("1 validation error detected: {clause}"),
            "case Limit {limit}: the refusal must report the constraint the value broke, got \
             {message:?}"
        );
    }
}

/// Every paginated listing of this service refuses a `NextToken` it never issued with the one
/// message, which names no token.
///
/// The rows differ along what the rule generalises over: WHICH paginated listing answers, and
/// what the token is — text no collection ever minted, a token of the right shape carrying
/// another collection's tag, and a token this service really issued for a DIFFERENT collection.
#[tokio::test]
async fn every_paginated_listing_words_an_unissued_token_the_same_way() {
    let gamelift = GameLift::new();
    // Two stored locations and two stored aliases, so each of those listings hands out a real
    // token of its own: a token this service issued for a collection that is not the one under
    // test.
    for index in 0..2 {
        gamelift
            .ok(
                "CreateLocation",
                json!({"LocationName": format!("custom-token-{index}")}),
            )
            .await;
        gamelift
            .ok(
                "CreateAlias",
                json!({
                    "Name": format!("token-alias-{index}"),
                    "RoutingStrategy": {"Type": "SIMPLE", "FleetId": "fleet-token"},
                }),
            )
            .await;
    }
    let location_token = gamelift.ok("ListLocations", json!({"Limit": 1})).await["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a bounded page of the locations hands back a token"))
        .to_string();
    let alias_token = gamelift.ok("ListAliases", json!({"Limit": 1})).await["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a bounded page of the aliases hands back a token"))
        .to_string();

    // The one message this service answers an unissued token with.
    let expected_message = "Invalid NextToken";
    let tokens: Vec<(&str, String)> = vec![
        (
            "text no collection minted",
            "not-a-token-this-service-issued".to_string(),
        ),
        (
            "a token of the right shape carrying no collection's tag",
            "z000000000000000".to_string(),
        ),
    ];
    // Every paginated listing of this service that pages a collection needing no other member.
    let listings = [
        "ListAliases",
        "ListBuilds",
        "ListFleets",
        "ListGameServerGroups",
        "ListLocations",
        "ListScripts",
        "DescribeFleetAttributes",
        "DescribeGameSessionQueues",
        "DescribeMatchmakingConfigurations",
        "DescribeMatchmakingRuleSets",
    ];
    for operation in listings {
        // The token of ANOTHER collection: the aliases' own token for the listing that pages the
        // locations, and the locations' for every other listing, so no row hands a listing the
        // token it issued itself.
        let foreign = if operation == "ListLocations" {
            alias_token.clone()
        } else {
            location_token.clone()
        };
        let rows: Vec<(&str, String)> = tokens
            .iter()
            .map(|(case, token)| (*case, token.clone()))
            .chain([("a token another collection issued", foreign)])
            .collect();
        for (token_case, token) in &rows {
            let (status, code, message) =
                refusal(&gamelift, operation, json!({"NextToken": token})).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidRequestException"),
                "case {operation} with {token_case}: a token this collection did not issue must \
                 be refused, got {status} {code}"
            );
            assert_eq!(
                message, expected_message,
                "case {operation} with {token_case}: every paginated listing must word the \
                 refusal the one way, got {message:?}"
            );
        }
    }
}

/// A rule set name identifies one rule set whose body cannot be changed after it is created: a
/// second create under a taken name is refused with a message naming THAT name, and the stored
/// rule set is left exactly as the first create wrote it.
///
/// The rows differ along what the rule generalises over: the shape of the name the refusal has
/// to carry — a plain one, one with the dots and hyphens the modelled pattern admits, a
/// single-character one, and one at the modelled maximum length.
#[tokio::test]
async fn a_rule_set_name_reuse_is_refused_with_the_name_it_names() {
    let gamelift = GameLift::new();
    // `MatchmakingIdStringModel` is modelled len 0..128 with pattern `^[a-zA-Z0-9-\.]*$`
    // (`smithy_query operation=CreateMatchmakingRuleSet`), so the longest name a create may
    // carry is 128 characters.
    let longest = "r".repeat(128);
    let names: Vec<&str> = vec!["taken", "taken.name-1", "t", longest.as_str()];
    for name in names {
        let first = gamelift
            .ok(
                "CreateMatchmakingRuleSet",
                json!({"Name": name, "RuleSetBody": rule_set_body("solo")}),
            )
            .await;
        let stored = first["RuleSet"].clone();

        // The second create states a DIFFERENT body, so nothing but the name is what the
        // refusal can be about.
        let (status, code, message) = refusal(
            &gamelift,
            "CreateMatchmakingRuleSet",
            json!({"Name": name, "RuleSetBody": rule_set_body("duo")}),
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {name:?}: a create under a taken name must be refused, got {status} {code}"
        );
        assert_eq!(
            message,
            format!(
                "Rule Set {name} already exists and cannot be modified after creation. Please \
                 create a new Rule Set with a different name."
            ),
            "case {name:?}: the refusal must name the rule set the request asked for, got \
             {message:?}"
        );
        let described = gamelift
            .ok("DescribeMatchmakingRuleSets", json!({"Names": [name]}))
            .await;
        assert_eq!(
            described["RuleSets"],
            json!([stored]),
            "case {name:?}: the refused create must leave the stored rule set untouched, got \
             {described}"
        );
    }
}
