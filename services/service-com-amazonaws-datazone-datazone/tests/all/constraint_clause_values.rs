// SPDX-License-Identifier: CC0-1.0

//! What a DataZone constraint clause other than a reported `@pattern` STATES.
//!
//! RULE 1 — a clause about a length bound, an enum value set or a value range states the
//! requirement and the member path alone, whatever kind of value it refused (a string, a
//! number, or a collection, whose rendering is a count) — with ONE exception: the `@range`
//! clause of a search over a domain's user or group profiles states the rejected value as it
//! was sent, which is the second rule below. The reported `@pattern` is the other clause of
//! this service that shows a value, and [`crate::identifier_pattern_refusals`] is where that
//! one is pinned.
//!
//! RULE 2 — a value outside a modelled `@range` is stated in the clause by the searches over
//! a domain's USER and GROUP profiles (`Value '<v>' at '<member>' …`) and withheld by every
//! other operation of this service (`Value at '<member>' …`), wherever the member arrived: the
//! live wire states it for the user-profile search, which takes `maxResults` in the body, and
//! withholds it both for the type search, which takes that same member of that same shape in
//! the body too, and for the listings, which bind it `@httpQuery("maxResults")`.
//!
//! RULE 3 — an enum clause LISTS its value set in the order the service states it, which is
//! the order the model declares the enum's members, except for the one set the live wire
//! lists differently (`TypesSearchScope`, whose refusal names the lineage scope first).
//! Nothing is alphabetised.
//!
//! Everything else about the sentence is the one envelope every DataZone constraint refusal
//! is worded by: the count, and the clause's own requirement with the limit or the value set
//! the model declares.
//!
//! Each rule is asserted over a TABLE whose rows differ along what it generalises over:
//! which constraint is broken and which of its bounds, which operation takes the member,
//! where the member arrives (the body, a query parameter), and what kind of value broke it.
//! Every call goes over the wire through the shared [`crate::harness`] emulator, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use crate::harness::Emulator;
use serde_json::{json, Value};

/// A well-formed `DomainId` (`^dzd[-_][a-zA-Z0-9_-]{1,36}$`, smithy_query shape="DomainId")
/// that names no domain in the store: a refusal of the INPUT is answered before any handler
/// runs, so no row here needs a domain to exist.
const DOMAIN: &str = "dzd_clausevalues0";

/// A project identifier for the rows whose operation requires one; the request is refused
/// before any handler resolves it.
const PROJECT: &str = "projectclausevalues";

/// The `TypesSearchScope` value set as a refusal of `searchScope` LISTS it: the live wire
/// names the lineage scope first, where this checkout's model snapshot declares
/// `ASSET_TYPE`, `FORM_TYPE`, `LINEAGE_NODE_TYPE` (smithy_query(query="shape",
/// shape="TypesSearchScope")).
const TYPES_SEARCH_SCOPE_SET: &str = "LINEAGE_NODE_TYPE, ASSET_TYPE, FORM_TYPE";

/// The `DataSourceStatus` value set as a refusal of `status` lists it: the order the model
/// declares its members (smithy_query(query="shape", shape="DataSourceStatus")), which is
/// neither alphabetical nor reversed — a clause that sorted the set would fail here.
const DATA_SOURCE_STATUS_SET: &str =
    "CREATING, FAILED_CREATION, READY, UPDATING, FAILED_UPDATE, RUNNING, DELETING, \
     FAILED_DELETION";

/// One `match` clause of a graph query that names a lineage node: a well-formed element, so
/// a row about the list's LENGTH breaks nothing else.
fn entity_clause(node: &str) -> Value {
    json!({ "entityPattern": { "entityType": "LINEAGE_NODE", "identifier": node } })
}

/// One `relationPattern` clause of a graph query: the other well-formed element kind.
fn relation_clause(direction: &str) -> Value {
    json!({ "relationPattern": { "relationType": "LINEAGE", "relationDirection": direction } })
}

/// `count` well-formed `searchIn` items — each names one attribute, which is all
/// `SearchInItem` declares (smithy_query shape="SearchInItem") — so a row about the list's
/// length breaks nothing else.
fn search_in(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({ "attribute": format!("attribute{index}") }))
            .collect(),
    )
}

/// A `SearchTypes` body that satisfies both members the operation requires
/// (smithy_query(query="operation", operation="SearchTypes")), with `extra` merged in, so a
/// row states only the member it is about.
fn search_types_body(extra: Value) -> Value {
    let mut body = json!({ "searchScope": "ASSET_TYPE", "managed": true });
    if let (Some(target), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (member, value) in extra {
            target.insert(member.clone(), value.clone());
        }
    }
    body
}

/// One refused call: how it is addressed, the member the clause has to name, the value sent
/// for it (which the clause may not state) and the requirement the clause states.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
    rejected: String,
    requirement: String,
}

/// The whole `message` a refusal of ONE member states when the clause names the member
/// alone: the envelope over one clause, whose only variable parts are the member and the
/// requirement.
fn expected_message(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The same envelope when the clause STATES the value it refused: the value exactly as the
/// request sent it, before the member it is about.
fn expected_message_stating(member: &str, rejected: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{rejected}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// Every call the rules are asserted over. SOURCE for every constraint named below:
/// `smithy_query(query="operation", operation="Search,SearchListings,SearchTypes,QueryGraph,ListDataSources")`.
fn rows() -> Vec<Row> {
    let long_token = "a".repeat(8193);
    let long_text = "s".repeat(513);
    vec![
        // An enum value set: the member the request carries no modelled value for.
        Row {
            case: "a searchScope outside the enum value set (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(json!({ "searchScope": "TABLE_TYPE", "managed": true })),
            member: "searchScope",
            rejected: "TABLE_TYPE".to_string(),
            requirement: format!("Member must satisfy enum value set: [{TYPES_SEARCH_SCOPE_SET}]"),
        },
        // The same set, broken by the CASE of a value it holds: the set is matched exactly,
        // and the clause reads the same way.
        Row {
            case: "a searchScope of the right word in the wrong case (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(json!({ "searchScope": "asset_type", "managed": true })),
            member: "searchScope",
            rejected: "asset_type".to_string(),
            requirement: format!("Member must satisfy enum value set: [{TYPES_SEARCH_SCOPE_SET}]"),
        },
        // Another enum, on another operation, arriving as a query parameter: a set the
        // model declares in an order of its own.
        Row {
            case: "a status outside the enum value set (ListDataSources)",
            method: "GET",
            uri: format!(
                "/v2/domains/{DOMAIN}/data-sources?projectIdentifier={PROJECT}&status=NOT_A_STATUS"
            ),
            body: None,
            member: "status",
            rejected: "NOT_A_STATUS".to_string(),
            requirement: format!("Member must satisfy enum value set: [{DATA_SOURCE_STATUS_SET}]"),
        },
        // A LIST's length, at each of its bounds: the framework renders a collection as a
        // count, and no part of that rendering reaches the clause.
        Row {
            case: "a match list shorter than the modelled minimum (QueryGraph)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/graph/query"),
            body: Some(json!({ "match": [entity_clause("somelineagenode")] })),
            member: "match",
            rejected: "1 items".to_string(),
            requirement: "Member must have length greater than or equal to 2".to_string(),
        },
        Row {
            case: "a match list longer than the modelled maximum (QueryGraph)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/graph/query"),
            body: Some(json!({ "match": [
                entity_clause("somelineagenode"),
                relation_clause("IN"),
                relation_clause("OUT"),
            ] })),
            member: "match",
            rejected: "3 items".to_string(),
            requirement: "Member must have length less than or equal to 2".to_string(),
        },
        Row {
            case: "a searchIn list longer than the modelled maximum (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(search_types_body(json!({ "searchIn": search_in(11) }))),
            member: "searchIn",
            rejected: "11 items".to_string(),
            requirement: "Member must have length less than or equal to 10".to_string(),
        },
        // A STRING's length: the value a clause would have inlined is as long as the caller
        // made it, and none of it is stated.
        Row {
            case: "a searchText longer than the modelled maximum (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(search_types_body(json!({ "searchText": long_text.clone() }))),
            member: "searchText",
            rejected: long_text,
            requirement: "Member must have length less than or equal to 512".to_string(),
        },
        Row {
            case: "a nextToken longer than the modelled maximum (ListDataSources)",
            method: "GET",
            uri: format!(
                "/v2/domains/{DOMAIN}/data-sources?projectIdentifier={PROJECT}\
                 &nextToken={long_token}"
            ),
            body: None,
            member: "nextToken",
            rejected: long_token,
            requirement: "Member must have length less than or equal to 8192".to_string(),
        },
        // A NUMBER's range, at each bound, on the operations that name the member alone —
        // whether the request line carried the value or the body did. The same bound broken
        // in the body of a PROFILE search is the stating half of the rule
        // ([`value_stating_rows`]).
        Row {
            case: "a maxResults above the modelled range (ListDataSources)",
            method: "GET",
            uri: format!(
                "/v2/domains/{DOMAIN}/data-sources?projectIdentifier={PROJECT}&maxResults=51"
            ),
            body: None,
            member: "maxResults",
            rejected: "51".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        Row {
            case: "a maxResults below the modelled range (ListDataSources)",
            method: "GET",
            uri: format!(
                "/v2/domains/{DOMAIN}/data-sources?projectIdentifier={PROJECT}&maxResults=0"
            ),
            body: None,
            member: "maxResults",
            rejected: "0".to_string(),
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
        Row {
            case: "the page size of a graph query, which the URI carries (QueryGraph)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/graph/query?maxResults=100"),
            body: Some(json!({ "match": [
                entity_clause("somelineagenode"),
                relation_clause("IN"),
            ] })),
            member: "maxResults",
            rejected: "100".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        // The same member of the same shape, broken in the request BODY by an operation that
        // is no profile search: the recorded case of RULE 2's withholding half. The binding
        // the value arrived in decides nothing — the operation does.
        Row {
            case: "a maxResults above the modelled range in the body (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(search_types_body(json!({ "maxResults": 51 }))),
            member: "maxResults",
            rejected: "51".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        Row {
            case: "a maxResults below the modelled range in the body (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(search_types_body(json!({ "maxResults": 0 }))),
            member: "maxResults",
            rejected: "0".to_string(),
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
        Row {
            case: "the same member in the inventory search's body (Search)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/search"),
            body: Some(json!({ "searchScope": "ASSET", "maxResults": 51 })),
            member: "maxResults",
            rejected: "51".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        Row {
            case: "the same member in the listing search's body (SearchListings)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/listings/search"),
            body: Some(json!({ "maxResults": 51 })),
            member: "maxResults",
            rejected: "51".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        // A range member NESTED inside a body member, on an operation that is no profile
        // search: everything below a member of such an operation names the member alone too.
        // The MINIMUM is the bound stated here: this service does not apply that member's
        // modelled maximum to the value a request states — a traversal asking for more hops
        // than the maximum is served at the deepest walk the service runs
        // (`src/service/unenforced_traversal_depth.rs`), which `tests/all/graph_query.rs`
        // drives — so a value above it is no refusal to word.
        Row {
            case: "a range member nested in a match clause (QueryGraph)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/graph/query"),
            body: Some(json!({ "match": [
                entity_clause("somelineagenode"),
                json!({ "relationPattern": {
                    "relationType": "LINEAGE",
                    "relationDirection": "OUT",
                    "maxPathLength": 0,
                } }),
            ] })),
            member: "match.2.member.relationPattern.maxPathLength",
            rejected: "0".to_string(),
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
    ]
}

/// Every call RULE 2's stating half is asserted over: a `@range` broken in a search over a
/// domain's user or group profiles. SOURCE for the member and its bound:
/// `smithy_query(query="operation", operation="SearchGroupProfiles,SearchUserProfiles")`
/// reports `maxResults` targeting `MaxResults` on each, and
/// `smithy_query(query="shape", shape="MaxResults")` reports its `@range` of 1..50.
fn value_stating_rows() -> Vec<Row> {
    vec![
        // The recorded case, at each bound of the range.
        Row {
            case: "a maxResults above the modelled range (SearchUserProfiles)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/search-user-profiles"),
            body: Some(json!({ "userType": "DATAZONE_IAM_USER", "maxResults": 51 })),
            member: "maxResults",
            rejected: "51".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        Row {
            case: "a maxResults below the modelled range (SearchUserProfiles)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/search-user-profiles"),
            body: Some(json!({ "userType": "DATAZONE_IAM_USER", "maxResults": 0 })),
            member: "maxResults",
            rejected: "0".to_string(),
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
        // A value far past the bound: the clause states what was sent, not the bound.
        Row {
            case: "a maxResults far above the modelled range (SearchUserProfiles)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/search-user-profiles"),
            body: Some(json!({ "userType": "DATAZONE_IAM_USER", "maxResults": 1000 })),
            member: "maxResults",
            rejected: "1000".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        // The other search over the same plane: the profiles of a domain's GROUPS.
        Row {
            case: "a maxResults above the modelled range (SearchGroupProfiles)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/search-group-profiles"),
            body: Some(json!({ "groupType": "DATAZONE_SSO_GROUP", "maxResults": 51 })),
            member: "maxResults",
            rejected: "51".to_string(),
            requirement: "Member must have value less than or equal to 50".to_string(),
        },
        Row {
            case: "a maxResults below the modelled range (SearchGroupProfiles)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/search-group-profiles"),
            body: Some(json!({ "groupType": "DATAZONE_SSO_GROUP", "maxResults": 0 })),
            member: "maxResults",
            rejected: "0".to_string(),
            requirement: "Member must have value greater than or equal to 1".to_string(),
        },
    ]
}

#[tokio::test]
async fn a_range_clause_states_the_value_a_profile_search_refused() {
    let dz = Emulator::new();

    for Row {
        case,
        method,
        uri,
        body,
        member,
        rejected,
        requirement,
    } in value_stating_rows()
    {
        let answer = dz.call(method, &uri, body).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a value outside its modelled range is refused as input, got {} {:?}",
            answer.status,
            answer.body
        );
        let message = answer.s("message");
        let expected = expected_message_stating(member, &rejected, &requirement);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_constraint_clause_states_the_requirement_and_the_member_alone() {
    let dz = Emulator::new();

    for Row {
        case,
        method,
        uri,
        body,
        member,
        rejected,
        requirement,
    } in rows()
    {
        let answer = dz.call(method, &uri, body).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: a value outside its modelled constraint is refused as input, got \
             {} {:?}",
            answer.status,
            answer.body
        );
        let message = answer.s("message");
        let expected = expected_message(member, &requirement);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(&rejected),
            "case {case:?}: the refused value {rejected:?} must be withheld, got {message:?}"
        );
    }
}

/// One call whose value is AT a published bound rather than past it: the member it is about,
/// so no clause may name that member.
struct AdmittedRow {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
}

#[tokio::test]
async fn a_value_at_a_published_bound_is_not_refused_for_that_member() {
    let dz = Emulator::new();

    // Each bound the rows above break, taken at the published limit itself: the minimum and
    // the maximum of `maxResults` (1..50), the exact length `match` requires (2..2) and both
    // ends of `searchIn` (1..10).
    let rows = vec![
        AdmittedRow {
            case: "maxResults at the modelled minimum (ListDataSources)",
            method: "GET",
            uri: format!(
                "/v2/domains/{DOMAIN}/data-sources?projectIdentifier={PROJECT}&maxResults=1"
            ),
            body: None,
            member: "maxResults",
        },
        AdmittedRow {
            case: "maxResults at the modelled maximum (ListDataSources)",
            method: "GET",
            uri: format!(
                "/v2/domains/{DOMAIN}/data-sources?projectIdentifier={PROJECT}&maxResults=50"
            ),
            body: None,
            member: "maxResults",
        },
        AdmittedRow {
            case: "a match list of exactly the length the model requires (QueryGraph)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/graph/query"),
            body: Some(json!({ "match": [
                entity_clause("somelineagenode"),
                relation_clause("IN"),
            ] })),
            member: "match",
        },
        AdmittedRow {
            case: "a searchIn list at the modelled minimum (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(search_types_body(json!({ "searchIn": search_in(1) }))),
            member: "searchIn",
        },
        AdmittedRow {
            case: "a searchIn list at the modelled maximum (SearchTypes)",
            method: "POST",
            uri: format!("/v2/domains/{DOMAIN}/types-search"),
            body: Some(search_types_body(json!({ "searchIn": search_in(10) }))),
            member: "searchIn",
        },
    ];

    for AdmittedRow {
        case,
        method,
        uri,
        body,
        member,
    } in rows
    {
        let answer = dz.call(method, &uri, body).await;
        let message = answer.s("message");
        // A refusal states a message, so an empty one cannot be what makes a row pass.
        assert!(
            answer.status != 400 || !message.is_empty(),
            "case {case:?}: a refusal of the input must state a message, got {} {:?}",
            answer.status,
            answer.body
        );
        assert!(
            !message.contains(&format!("at '{member}'")),
            "case {case:?}: a value at the published bound must not be refused for \
             {member:?}, got {} {message:?}",
            answer.status
        );
    }
}

#[tokio::test]
async fn a_listing_at_the_published_page_size_is_served() {
    let dz = Emulator::new();

    // The bound ADMITTED, end to end: a listing of a project that exists, asked for at the
    // largest page the model declares, is answered rather than refused.
    let domain = dz.available_domain("clause-values").await;
    let project = dz.project(&domain, "clause-values").await;
    let answer = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{domain}/data-sources?projectIdentifier={project}&maxResults=50"
            ),
            None,
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "a listing at the published page size must be served, got {} {:?}",
        answer.status, answer.body
    );
}
