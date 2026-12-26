// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHICH custom domain name a `RoutingRule` operation resolves:
//! the account's, whichever of API Gateway's two control planes created it.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request`, against an emulator holding BOTH control planes — so what is
//! asserted is the wire behaviour a client sees, not a handler called directly.
//!
//! The rules asserted here, each over a TABLE rather than over one request:
//!
//! * **A custom domain name is ONE resource of the account**, and the `RoutingRule` collection
//!   is modelled only on this service, so every routing-rule operation resolves the
//!   `{DomainName}` its path names against the domain names the account holds in EITHER plane:
//!   the records this service creates (`CreateDomainName`, `POST /v2/domainnames`) and the
//!   records the older control plane that owns REST APIs creates (`apigateway:CreateDomainName`,
//!   `POST /domainnames`). A create on a name either plane holds and a readable domain name is
//!   the same call.
//! * The whole collection follows the same resolution: what a create reports is what
//!   `GetRoutingRule` and `ListRoutingRules` report, `PutRoutingRule` rewrites it in place and
//!   `DeleteRoutingRule` removes it, wherever the domain name lives.
//! * **Only a name NEITHER plane holds** is refused `NotFoundException` (404) with the fixed
//!   sentence `Invalid domain name identifier specified` — including a name whose record was
//!   deleted, and a request whose `DomainNameId` is not that record's own.
//! * A rule lives WITH the domain name it was created against: the rules of one domain name are
//!   never reported for another, a name BOTH planes hold resolves to this service's own record,
//!   and a deleted domain name takes its rules with it rather than leaving orphans a later
//!   create of the same name would inherit.
//!
//! The rows vary what the rule generalises over: which plane holds the domain name, the routing
//! mode that record was created with, the endpoint type and certificate member it carries, and
//! the form of the rule written on it (base-path and header conditions, one or two actions, the
//! `StripBasePath` setting, both published bounds of `RoutingRulePriority`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    ARN_SERVICE, INVALID_DOMAIN_NAME_IDENTIFIER, ROUTING_RULE_NOT_FOUND,
};

use crate::api_lifecycle::{
    as_str, assert_minted_id, call_in_region, emulator_with_rest_apis_and_engine, error_code,
};
use crate::routing_rule_strip_base_path_default::served_actions;

/// The region every request in this suite is signed for. Deliberately NOT the emulator's
/// `us-east-1` default, so nothing region-derived (the rule's ARN) can be hardcoded.
const REGION: &str = "ap-southeast-2";

/// The published bounds of `RoutingRulePriority` (`range` 1..1000000), from
/// `smithy_query(query="shape", shape="RoutingRulePriority")`.
const PRIORITY_MIN: i64 = 1;
const PRIORITY_MAX: i64 = 1_000_000;

/// Send one request signed for [`REGION`] and answer `(status, body)`.
async fn call(
    emulator: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    call_in_region(emulator, REGION, method, uri, body).await
}

/// Which control plane a custom domain name was created through — the two stores a
/// routing-rule path's `{DomainName}` is resolved against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plane {
    /// This service: `POST /v2/domainnames`.
    HttpApis,
    /// The older control plane that owns REST APIs: `POST /domainnames`.
    RestApis,
}

impl Plane {
    /// The path that plane's `GetDomainName` reads the record back at.
    fn domain_name_path(self, domain: &str) -> String {
        match self {
            Plane::HttpApis => format!("/v2/domainnames/{domain}"),
            Plane::RestApis => format!("/domainnames/{domain}"),
        }
    }
}

/// A well-formed ARN of a Certificate Manager certificate for `domain`.
///
/// No certificate manager is mounted in this suite, so nothing resolves it — what it is here
/// for is that a custom domain name of either plane PRESENTS a certificate, and the member that
/// names one takes an ARN.
fn certificate_arn(domain: &str) -> String {
    engine::emulator_arn("acm", REGION, &format!("certificate/{domain}"))
}

/// Create the custom domain name `domain` through `plane`, with the routing mode `routing_mode`
/// where the row names one, and assert the 201 both planes bind to their create.
async fn seed_domain_name(
    emulator: &MultiServiceRouter,
    plane: Plane,
    domain: &str,
    routing_mode: Option<&str>,
) {
    let mut request = match plane {
        Plane::HttpApis => json!({
            "domainName": domain,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn(domain),
                "endpointType": "REGIONAL",
            }],
        }),
        Plane::RestApis => json!({
            "domainName": domain,
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": certificate_arn(domain),
        }),
    };
    if let Some(routing_mode) = routing_mode {
        request["routingMode"] = json!(routing_mode);
    }
    let path = match plane {
        Plane::HttpApis => "/v2/domainnames",
        Plane::RestApis => "/domainnames",
    };
    let (status, body) = call(emulator, "POST", path, Some(request)).await;
    assert_eq!(
        status, 201,
        "seeding {domain:?} through {plane:?}: expected 201 from CreateDomainName, \
         got {status} {body}"
    );

    // The record is READABLE through the plane that created it: what follows is about a domain
    // name the account demonstrably holds, not about one a create silently dropped.
    let (status, read) = call(emulator, "GET", &plane.domain_name_path(domain), None).await;
    assert_eq!(
        status, 200,
        "seeding {domain:?} through {plane:?}: expected 200 from GetDomainName, got {status} {read}"
    );
    assert_eq!(
        as_str(&read, "domainName"),
        domain,
        "seeding {domain:?} through {plane:?}: expected GetDomainName to report the record, \
         got {read}"
    );
}

/// Create one REST api of API Gateway's other control plane with one stage and answer
/// `(RestApiId, StageName)` — the reference a rule's `invokeApi` action names, since a matched
/// request is routed to a REST api alone.
async fn seed_api(emulator: &MultiServiceRouter, name: &str) -> (String, String) {
    let stage = "prod".to_string();
    let api_id = crate::api_lifecycle::routing_rule_target_api(emulator, name, &[&stage]).await;
    (api_id, stage)
}

async fn create_routing_rule(
    emulator: &MultiServiceRouter,
    domain: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        &format!("/v2/domainnames/{domain}/routingrules"),
        Some(request.clone()),
    )
    .await
}

async fn get_routing_rule(
    emulator: &MultiServiceRouter,
    domain: &str,
    routing_rule_id: &str,
    query: &str,
) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/routingrules/{routing_rule_id}{query}"),
        None,
    )
    .await
}

async fn list_routing_rules(emulator: &MultiServiceRouter, domain: &str, query: &str) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/routingrules{query}"),
        None,
    )
    .await
}

async fn put_routing_rule(
    emulator: &MultiServiceRouter,
    domain: &str,
    routing_rule_id: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "PUT",
        &format!("/v2/domainnames/{domain}/routingrules/{routing_rule_id}"),
        Some(request.clone()),
    )
    .await
}

async fn delete_routing_rule(
    emulator: &MultiServiceRouter,
    domain: &str,
    routing_rule_id: &str,
) -> (u16, Value) {
    call(
        emulator,
        "DELETE",
        &format!("/v2/domainnames/{domain}/routingrules/{routing_rule_id}"),
        None,
    )
    .await
}

/// The rules a listing reports, in the order it reported them.
fn listed(body: &Value) -> Vec<Value> {
    body["routingRules"].as_array().cloned().unwrap_or_default()
}

/// The ARN a rule of `routing_rule_id` under `domain` is named by, built here from the
/// account-and-region form every resource of this service is named by rather than from the
/// handler's own builder.
fn expected_arn(domain: &str, routing_rule_id: &str) -> String {
    engine::emulator_arn(
        ARN_SERVICE,
        REGION,
        &format!("/domainnames/{domain}/routingrules/{routing_rule_id}"),
    )
}

/// Assert that `body` reports the rule `request` describes.
fn assert_reports_rule(case: &str, what: &str, body: &Value, request: &Value) {
    assert_eq!(
        body["priority"], request["priority"],
        "case {case:?}: expected {what} to report priority {:?}, got {body}",
        request["priority"]
    );
    assert_eq!(
        body["conditions"], request["conditions"],
        "case {case:?}: expected {what} to report conditions {:?}, got {body}",
        request["conditions"]
    );
    assert_eq!(
        body["actions"],
        served_actions(&request["actions"]),
        "case {case:?}: expected {what} to report the served actions {:?}, got {body}",
        served_actions(&request["actions"])
    );
}

/// One row of the table: a domain name created through one plane, with one routing mode, and
/// the rule written on it.
struct Row {
    label: &'static str,
    plane: Plane,
    domain: &'static str,
    /// The `routingMode` the record is created with, where the row names one. The member's
    /// values are each plane's own spelling of the modes (`BASE_PATH_MAPPING`/`API_MAPPING`), so
    /// a row names the one its plane admits.
    routing_mode: Option<&'static str>,
    /// The rule body, with `{api}`/`{stage}` standing in for the seeded api's own values.
    rule: Value,
    /// The body the rule is REWRITTEN with, in the same form.
    rewrite: Value,
}

/// The rows span both planes, the routing modes a record carries, and the forms a rule takes.
fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "a REST-plane domain name evaluating rules then base path mappings",
            plane: Plane::RestApis,
            domain: "rest-then-mapping.example.com",
            routing_mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            rule: json!({
                "priority": 10,
                "actions": [{ "invokeApi": { "apiId": "{api}", "stage": "{stage}" } }],
                "conditions": [{ "matchHeaders": { "anyOf": [
                    { "header": "x-tenant", "valueGlob": "beta-*" }
                ] } }],
            }),
            rewrite: json!({
                "priority": PRIORITY_MAX,
                "actions": [{
                    "invokeApi": { "apiId": "{api}", "stage": "{stage}", "stripBasePath": true }
                }],
                "conditions": [{ "matchBasePaths": { "anyOf": ["widgets", "gadgets/v2"] } }],
            }),
        },
        Row {
            label: "a REST-plane domain name evaluating rules only",
            plane: Plane::RestApis,
            domain: "rest-rules-only.example.com",
            routing_mode: Some("ROUTING_RULE_ONLY"),
            rule: json!({
                "priority": PRIORITY_MIN,
                "actions": [
                    { "invokeApi": { "apiId": "{api}", "stage": "{stage}", "stripBasePath": false } },
                    { "invokeApi": { "apiId": "{api}", "stage": "{stage}", "stripBasePath": true } },
                ],
                "conditions": [
                    { "matchBasePaths": { "anyOf": ["orders"] } },
                    { "matchHeaders": { "anyOf": [
                        { "header": "x-channel", "valueGlob": "web" },
                        { "header": "x-channel", "valueGlob": "mobile-*" },
                    ] } },
                ],
            }),
            rewrite: json!({
                "priority": 500,
                "actions": [{ "invokeApi": { "apiId": "{api}", "stage": "{stage}" } }],
                "conditions": [{ "matchHeaders": { "anyOf": [
                    { "header": "x-tenant", "valueGlob": "*" }
                ] } }],
            }),
        },
        Row {
            label: "a REST-plane domain name created with no routing mode at all",
            plane: Plane::RestApis,
            domain: "rest-default-mode.example.com",
            routing_mode: None,
            rule: json!({
                "priority": PRIORITY_MAX,
                "actions": [{
                    "invokeApi": { "apiId": "{api}", "stage": "{stage}", "stripBasePath": true }
                }],
                "conditions": [{ "matchBasePaths": { "anyOf": ["v1", "v2", "v3"] } }],
            }),
            rewrite: json!({
                "priority": PRIORITY_MIN,
                "actions": [{ "invokeApi": { "apiId": "{api}", "stage": "{stage}" } }],
                "conditions": [{ "matchBasePaths": { "anyOf": ["v1"] } }],
            }),
        },
        Row {
            label: "a domain name of this plane",
            plane: Plane::HttpApis,
            domain: "http-rules-only.example.com",
            routing_mode: Some("ROUTING_RULE_ONLY"),
            rule: json!({
                "priority": 42,
                "actions": [{ "invokeApi": { "apiId": "{api}", "stage": "{stage}" } }],
                "conditions": [{ "matchBasePaths": { "anyOf": ["orders"] } }],
            }),
            rewrite: json!({
                "priority": 43,
                "actions": [{
                    "invokeApi": { "apiId": "{api}", "stage": "{stage}", "stripBasePath": true }
                }],
                "conditions": [{ "matchHeaders": { "anyOf": [
                    { "header": "x-stage", "valueGlob": "canary" }
                ] } }],
            }),
        },
    ]
}

/// `template` with the seeded api's own `ApiId` and `StageName` written into every action.
fn bound(template: &Value, api_id: &str, stage: &str) -> Value {
    let rendered = template
        .to_string()
        .replace("{api}", api_id)
        .replace("{stage}", stage);
    serde_json::from_str(&rendered).expect("the rule template is JSON")
}

#[tokio::test]
async fn a_routing_rule_lives_on_a_custom_domain_name_either_control_plane_holds() {
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let (api_id, stage) = seed_api(&emulator, "cross-plane-api").await;

    for row in rows() {
        let Row {
            label,
            plane,
            domain,
            routing_mode,
            rule,
            rewrite,
        } = row;
        seed_domain_name(&emulator, plane, domain, routing_mode).await;
        let rule = bound(&rule, &api_id, &stage);
        let rewrite = bound(&rewrite, &api_id, &stage);

        // The create answers the rule it stored, under an id it minted and the ARN that id
        // spells.
        let (status, created) = create_routing_rule(&emulator, domain, &rule).await;
        assert_eq!(
            status, 201,
            "case {label:?}: expected 201 from CreateRoutingRule, got {status} {created}"
        );
        let routing_rule_id = as_str(&created, "routingRuleId");
        assert_minted_id(label, "routingRuleId", &routing_rule_id);
        assert_eq!(
            as_str(&created, "routingRuleArn"),
            expected_arn(domain, &routing_rule_id),
            "case {label:?}: expected the rule's own ARN, got {created}"
        );
        assert_reports_rule(label, "CreateRoutingRule", &created, &rule);

        // And it PERSISTED it: the single-resource reader and the listing report the same rule.
        let (status, read) = get_routing_rule(&emulator, domain, &routing_rule_id, "").await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from GetRoutingRule, got {status} {read}"
        );
        assert_eq!(
            read, created,
            "case {label:?}: expected GetRoutingRule to report {created}, got {read}"
        );
        let (status, page) = list_routing_rules(&emulator, domain, "").await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from ListRoutingRules, got {status} {page}"
        );
        assert_eq!(
            listed(&page),
            vec![created.clone()],
            "case {label:?}: expected ListRoutingRules to report exactly the created rule, \
             got {page}"
        );

        // A rewrite replaces what the rule matches and serves, in place: the id and the ARN are
        // the rule's identity and the reader reports the rewritten rule under them.
        let (status, written) = put_routing_rule(&emulator, domain, &routing_rule_id, &rewrite).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from PutRoutingRule, got {status} {written}"
        );
        assert_reports_rule(label, "PutRoutingRule", &written, &rewrite);
        assert_eq!(
            as_str(&written, "routingRuleId"),
            routing_rule_id,
            "case {label:?}: expected the rewrite to keep the rule's id, got {written}"
        );
        let (status, read) = get_routing_rule(&emulator, domain, &routing_rule_id, "").await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected 200 from GetRoutingRule, got {status} {read}"
        );
        assert_reports_rule(label, "GetRoutingRule after the rewrite", &read, &rewrite);

        // And a delete removes it: the collection is empty again and the reader refuses the
        // rule the domain name no longer holds.
        let (status, deleted) = delete_routing_rule(&emulator, domain, &routing_rule_id).await;
        assert_eq!(
            status, 204,
            "case {label:?}: expected 204 from DeleteRoutingRule, got {status} {deleted}"
        );
        let (status, gone) = get_routing_rule(&emulator, domain, &routing_rule_id, "").await;
        assert_eq!(
            status, 404,
            "case {label:?}: expected 404 from GetRoutingRule after the delete, \
             got {status} {gone}"
        );
        assert_eq!(
            as_str(&gone, "message"),
            ROUTING_RULE_NOT_FOUND,
            "case {label:?}: expected the missing-rule sentence, got {gone}"
        );
        let (_, page) = list_routing_rules(&emulator, domain, "").await;
        assert!(
            listed(&page).is_empty(),
            "case {label:?}: expected no rule left on the domain name, got {page}"
        );
    }
}

#[tokio::test]
async fn only_a_domain_name_no_control_plane_holds_is_refused_as_missing() {
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let (api_id, stage) = seed_api(&emulator, "refusal-api").await;
    let rule = bound(
        &json!({
            "priority": 7,
            "actions": [{ "invokeApi": { "apiId": "{api}", "stage": "{stage}" } }],
            "conditions": [{ "matchBasePaths": { "anyOf": ["orders"] } }],
        }),
        &api_id,
        &stage,
    );

    // A record of each plane is created and then DELETED, so the rows cover a name that was
    // never held and a name that is no longer held, beside a name held under another
    // `DomainNameId` than the request addresses it by.
    let deleted_rest = "deleted-rest.example.com";
    seed_domain_name(&emulator, Plane::RestApis, deleted_rest, None).await;
    let (status, body) = call(
        &emulator,
        "DELETE",
        &Plane::RestApis.domain_name_path(deleted_rest),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "deleting {deleted_rest:?}: expected 202 from DeleteDomainName, got {status} {body}"
    );
    let held = "held-rest.example.com";
    seed_domain_name(&emulator, Plane::RestApis, held, None).await;

    // (case, the name the request addresses, the query it carries)
    let cases: &[(&str, &str, &str)] = &[
        ("a name no plane ever held", "nobody.example.com", ""),
        ("a name a plane no longer holds", deleted_rest, ""),
        (
            "a held name under a domain name id that is not its own",
            held,
            "?domainNameId=abcd1234",
        ),
    ];
    for (case, domain, query) in cases {
        let answers = vec![
            (
                "CreateRoutingRule",
                call(
                    &emulator,
                    "POST",
                    &format!("/v2/domainnames/{domain}/routingrules{query}"),
                    Some(rule.clone()),
                )
                .await,
            ),
            (
                "GetRoutingRule",
                get_routing_rule(&emulator, domain, "aaaaaa", query).await,
            ),
            (
                "ListRoutingRules",
                list_routing_rules(&emulator, domain, query).await,
            ),
            (
                "PutRoutingRule",
                call(
                    &emulator,
                    "PUT",
                    &format!("/v2/domainnames/{domain}/routingrules/aaaaaa{query}"),
                    Some(rule.clone()),
                )
                .await,
            ),
            (
                "DeleteRoutingRule",
                call(
                    &emulator,
                    "DELETE",
                    &format!("/v2/domainnames/{domain}/routingrules/aaaaaa{query}"),
                    None,
                )
                .await,
            ),
        ];
        for (operation, (status, body)) in answers {
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404 from {operation}, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "NotFoundException",
                "case {case:?}: expected NotFoundException from {operation}, got {body}"
            );
            assert_eq!(
                as_str(&body, "message"),
                INVALID_DOMAIN_NAME_IDENTIFIER,
                "case {case:?}: expected the missing-domain-name sentence from {operation}, \
                 got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_rule_belongs_to_the_one_domain_name_it_was_created_against() {
    let (emulator, engine) = emulator_with_rest_apis_and_engine();
    let (api_id, stage) = seed_api(&emulator, "ownership-api").await;
    let rule = bound(
        &json!({
            "priority": 11,
            "actions": [{ "invokeApi": { "apiId": "{api}", "stage": "{stage}" } }],
            "conditions": [{ "matchBasePaths": { "anyOf": ["orders"] } }],
        }),
        &api_id,
        &stage,
    );

    // One name held by EACH plane, and one name held by BOTH — which is still one resource of
    // the account, and the store the operation is in is the one that answers for it.
    let rest_only = "rest-only.example.com";
    let http_only = "http-only.example.com";
    let shared = "shared.example.com";
    seed_domain_name(&emulator, Plane::RestApis, rest_only, None).await;
    seed_domain_name(&emulator, Plane::HttpApis, http_only, None).await;
    seed_domain_name(&emulator, Plane::RestApis, shared, None).await;
    seed_domain_name(&emulator, Plane::HttpApis, shared, None).await;

    let mut written: Vec<(&str, String)> = Vec::new();
    for domain in [rest_only, http_only, shared] {
        let (status, created) = create_routing_rule(&emulator, domain, &rule).await;
        assert_eq!(
            status, 201,
            "case {domain:?}: expected 201 from CreateRoutingRule, got {status} {created}"
        );
        written.push((domain, as_str(&created, "routingRuleId")));
    }

    // Each domain name reports its OWN one rule, and no other's.
    for (domain, routing_rule_id) in &written {
        let (status, page) = list_routing_rules(&emulator, domain, "").await;
        assert_eq!(
            status, 200,
            "case {domain:?}: expected 200 from ListRoutingRules, got {status} {page}"
        );
        let reported: Vec<String> = listed(&page)
            .iter()
            .map(|rule| as_str(rule, "routingRuleId"))
            .collect();
        assert_eq!(
            reported,
            vec![routing_rule_id.clone()],
            "case {domain:?}: expected the domain name's own rule only, got {page}"
        );
        for (elsewhere, other_id) in &written {
            if elsewhere == domain {
                continue;
            }
            let (status, read) = get_routing_rule(&emulator, domain, other_id, "").await;
            assert_eq!(
                status, 404,
                "case {domain:?}: expected 404 for {elsewhere:?}'s rule {other_id:?}, \
                 got {status} {read}"
            );
        }
    }

    // The name BOTH planes hold resolved to this service's own record: the REST plane's record
    // of that name carries no rule, which is read off that store itself because no operation
    // reports where a rule is held.
    let rest_rules = rest_plane_rule_ids(&engine, shared);
    assert!(
        rest_rules.is_empty(),
        "expected the rule on {shared:?} to live with this service's own record, got \
         {rest_rules:?} on the REST plane's record"
    );
    let rest_rules = rest_plane_rule_ids(&engine, rest_only);
    assert_eq!(
        rest_rules.len(),
        1,
        "expected the rule on {rest_only:?} to live with the REST plane's record, got \
         {rest_rules:?}"
    );

    // A deleted domain name takes its rules with it: the name is no longer held, and a record
    // created under the same name afterwards inherits nothing.
    let (status, body) = call(
        &emulator,
        "DELETE",
        &Plane::RestApis.domain_name_path(rest_only),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "deleting {rest_only:?}: expected 202 from DeleteDomainName, got {status} {body}"
    );
    let (status, gone) = list_routing_rules(&emulator, rest_only, "").await;
    assert_eq!(
        status, 404,
        "expected 404 from ListRoutingRules on the deleted {rest_only:?}, got {status} {gone}"
    );
    seed_domain_name(&emulator, Plane::RestApis, rest_only, None).await;
    let (status, page) = list_routing_rules(&emulator, rest_only, "").await;
    assert_eq!(
        status, 200,
        "expected 200 from ListRoutingRules on the re-created {rest_only:?}, got {status} {page}"
    );
    assert!(
        listed(&page).is_empty(),
        "expected the re-created {rest_only:?} to inherit no rule, got {page}"
    );
}

/// The ids of the rules the REST control plane's own record of `domain` holds, read off that
/// store in the shared engine.
///
/// Where a rule is HELD is reported by no operation — both planes answer for the account's one
/// domain name — so the row that pins which record a rule landed in reads the store itself.
fn rest_plane_rule_ids(engine: &Arc<engine::InMemoryEngine>, domain: &str) -> Vec<String> {
    let owner = service_com_amazonaws_apigateway_backplanecontrolservice::state::service_state(
        &**engine,
    )
    .expect("the REST control plane's store");
    let store = owner.lock();
    store
        .domain_names
        .get(domain)
        .map(|entry| entry.routing_rules.rules.keys().cloned().collect())
        .unwrap_or_default()
}
