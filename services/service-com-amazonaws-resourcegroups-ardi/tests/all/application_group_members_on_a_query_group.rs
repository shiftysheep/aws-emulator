// SPDX-License-Identifier: CC0-1.0

//! The application-group members of a create, on a group populated by a query.
//!
//! The rule under test: `Criticality`, `Owner` and `DisplayName` describe an
//! application group, so a `CreateGroup` that names any of them beside a
//! `ResourceQuery` — which defines a group of another kind — is refused with HTTP
//! 400 `BadRequestException` and the fixed sentence "Unsupported parameter for this
//! operation", and creates NOTHING; the same request without them succeeds and the
//! group it creates reports none of the three.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the served
//! emulator uses (the harness is the sibling suites' `Emulator`), so these exercise
//! the whole restJson1 path: routing, boundary validation, the handler, and
//! serialization.
//!
//! The rows differ along what the rule generalises over: WHICH of the three members
//! the request names and how many at once, the value each carries (both bounds of
//! the modelled `Criticality` range, an empty string and a Unicode display name
//! inside the modelled `Owner`/`DisplayName` length), and the kind of query the
//! group is defined by (both values the modelled `QueryType` declares).

use serde_json::{json, Value};

use service_com_amazonaws_resourcegroups_ardi::state::GROUP_NOT_FOUND_MESSAGE;

use super::resource_group_lifecycle::{error_code, Emulator};

/// The members a create may name only for an application group, as the model spells
/// them (`smithy_query(query="operation",operation="CreateGroup")`).
const APPLICATION_GROUP_MEMBERS: [&str; 3] = ["Criticality", "Owner", "DisplayName"];

/// The sentence the refusal reports, whatever member or value earned it.
const UNSUPPORTED_PARAMETER: &str = "Unsupported parameter for this operation";

/// The two values the modelled `QueryType` declares
/// (`smithy_query(query="shape",shape="QueryType")`), each with a `Query` document
/// that defines a membership for it.
fn query_forms() -> Vec<(&'static str, Value)> {
    vec![
        (
            "TAG_FILTERS_1_0",
            json!({
                "Type": "TAG_FILTERS_1_0",
                "Query": "{\"ResourceTypeFilters\":[\"AWS::AllSupported\"],\"TagFilters\":[{\"Key\":\"Stage\",\"Values\":[\"Test\"]}]}"
            }),
        ),
        (
            "CLOUDFORMATION_STACK_1_0",
            json!({
                "Type": "CLOUDFORMATION_STACK_1_0",
                "Query": "{\"StackIdentifier\":\"arn:aws:cloudformation:us-east-1:000000000000:stack/demo/0\"}"
            }),
        ),
    ]
}

/// The member sets a create may not name beside a query, differing in which members
/// they name, how many, and the values those carry: both bounds of the modelled
/// `Criticality` range (1..10), an empty `Owner` (the modelled length starts at
/// zero) and a `DisplayName` of the Unicode letters its pattern admits.
fn refused_member_sets() -> Vec<(&'static str, Value)> {
    vec![
        ("Criticality at the most critical rank", json!({ "Criticality": 1 })),
        ("Criticality in the middle of the range", json!({ "Criticality": 2 })),
        ("Criticality at the least critical rank", json!({ "Criticality": 10 })),
        ("Owner", json!({ "Owner": "intake-team" })),
        ("an empty Owner", json!({ "Owner": "" })),
        ("DisplayName", json!({ "DisplayName": "Intake" })),
        (
            "a DisplayName of Unicode letters",
            json!({ "DisplayName": "Intake Übersicht" }),
        ),
        (
            "Criticality and Owner together",
            json!({ "Criticality": 4, "Owner": "intake-team" }),
        ),
        (
            "all three at once",
            json!({
                "Criticality": 2,
                "Owner": "intake-team",
                "DisplayName": "Intake Übersicht"
            }),
        ),
    ]
}

/// The `CreateGroup` body for `name` carrying `query` and the members `extra` names.
fn create_body(name: &str, query: &Value, extra: &Value) -> Value {
    let mut body = json!({
        "Name": name,
        "Description": "intake services",
        "ResourceQuery": query.clone()
    });
    for (member, value) in extra.as_object().expect("the row names members") {
        body[member] = value.clone();
    }
    body
}

/// A create that names an application-group member beside a resource query is
/// refused, and creates nothing: a following `GetGroup` answers the modelled 404.
#[tokio::test]
async fn an_application_group_member_beside_a_query_is_refused_and_creates_nothing() {
    for (query_label, query) in query_forms() {
        for (index, (label, extra)) in refused_member_sets().into_iter().enumerate() {
            let case = format!("{label} on a {query_label} group");
            let emulator = Emulator::new();
            let name = format!("unsupported-{index}");
            let (status, body) = emulator
                .call("/groups", &create_body(&name, &query, &extra))
                .await;
            assert_eq!(
                (status, error_code(&body)),
                (400, "BadRequestException"),
                "case {case:?}: expected 400 BadRequestException, got {status} {body}",
            );
            assert_eq!(
                body["Message"].as_str(),
                Some(UNSUPPORTED_PARAMETER),
                "case {case:?}: expected the fixed refusal sentence, got {body}",
            );

            let (read_status, read_body) = emulator
                .call("/get-group", &json!({ "Group": name }))
                .await;
            assert_eq!(
                (read_status, error_code(&read_body)),
                (404, "NotFoundException"),
                "case {case:?}: a refused create must create nothing, got {read_status} \
                 {read_body}",
            );
            assert_eq!(
                read_body["Message"].as_str(),
                Some(GROUP_NOT_FOUND_MESSAGE),
                "case {case:?}: expected the not-found sentence, got {read_body}",
            );
            let listed = emulator.ok("/groups-list", &json!({})).await;
            assert_eq!(
                listed["GroupIdentifiers"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: a refused create must leave the store empty, got {listed}",
            );
        }
    }
}

/// The SAME create without those members succeeds, and the group it creates reports
/// none of them — through every reader, so nothing was persisted for them.
#[tokio::test]
async fn the_same_create_without_them_succeeds_and_reports_none_of_them() {
    for (query_label, query) in query_forms() {
        let emulator = Emulator::new();
        let name = "supported-create";
        let created = emulator
            .ok("/groups", &create_body(name, &query, &json!({})))
            .await;
        for member in APPLICATION_GROUP_MEMBERS {
            assert_eq!(
                created["Group"].get(member),
                None,
                "case {query_label:?}: expected CreateGroup to report no {member}, got {created}",
            );
        }
        assert_eq!(
            created["ResourceQuery"], query,
            "case {query_label:?}: expected the stored query {query}, got {created}",
        );

        let read = emulator.ok("/get-group", &json!({ "Group": name })).await;
        for member in APPLICATION_GROUP_MEMBERS {
            assert_eq!(
                read["Group"].get(member),
                None,
                "case {query_label:?}: expected GetGroup to report no {member}, got {read}",
            );
        }
        let listed = emulator.ok("/groups-list", &json!({})).await;
        for member in APPLICATION_GROUP_MEMBERS {
            assert_eq!(
                listed["GroupIdentifiers"][0].get(member),
                None,
                "case {query_label:?}: expected ListGroups to report no {member}, got {listed}",
            );
        }
    }
}

/// The refusal is about the KIND of group: the create that DOES make one an
/// application group takes the same members and reports every one of them back, so
/// the rule narrows nothing else.
#[tokio::test]
async fn an_application_group_still_takes_every_one_of_them() {
    let emulator = Emulator::new();
    for (index, (label, extra)) in refused_member_sets().into_iter().enumerate() {
        let name = format!("application-{index}");
        // A create DEFINES the group's membership, and the one definition that makes
        // the group an application group is the configuration declaring it one.
        let mut body = json!({
            "Name": name,
            "Description": "intake services",
            "Configuration": [{ "Type": "AWS::ResourceGroups::ApplicationGroup" }]
        });
        for (member, value) in extra.as_object().expect("the row names members") {
            body[member] = value.clone();
        }
        let created = emulator.ok("/groups", &body).await;
        for (member, value) in extra.as_object().expect("the row names members") {
            assert_eq!(
                created["Group"].get(member),
                Some(value),
                "case {label:?}: expected Group.{member} {value}, got {created}",
            );
        }
        let read = emulator.ok("/get-group", &json!({ "Group": name })).await;
        assert_eq!(
            read["Group"], created["Group"],
            "case {label:?}: expected GetGroup to report the created group {}, got {}",
            created["Group"], read["Group"],
        );
    }
}
