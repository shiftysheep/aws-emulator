// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the `ProtocolType` gate on the apis a custom domain name's
//! statements may name.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request`, against an emulator holding BOTH of API Gateway's control planes — so
//! what is asserted is the wire behaviour a client sees, not a handler called directly.
//!
//! The rule asserted here, one level above the recorded case (one routing rule naming one HTTP
//! api on one custom domain name):
//!
//! > API Gateway serves the ROUTING RULES of a custom domain name for REST APIs alone. A rule
//! > whose `invokeApi` action names an api the account holds whose protocol type is not the REST
//! > one is refused `BadRequestException` (400) with the fixed sentence `Invalid API protocol
//! > type. Only the REST protocol type is supported.`, by every writer of the resource
//! > (`CreateRoutingRule`, `PutRoutingRule`) and whichever plane holds the domain name; and an
//! > api of such a protocol may not be ASSOCIATED with a record whose `routingMode` evaluates
//! > rules at all, so `CreateApiMapping` and `UpdateApiMapping` refuse it there with the fixed
//! > sentence `Currently, APIs with a protocol type of HTTP or WEBSOCKET cannot be associated to
//! > domains that have a routingMode that uses RoutingRules.` A refused write stores nothing:
//! > the record holds exactly the statements it held before.
//!
//! The rows vary what the rule generalises over: the protocol of the api the statement names
//! (both of this service's own, the other plane's REST one, and an identifier no plane holds,
//! which names no protocol at all), which plane holds the custom domain name, every `routingMode`
//! either plane spells, and which writer of each resource the request reaches.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    ROUTING_RULES_DOMAIN_API_PROTOCOL, ROUTING_RULE_TARGET_PROTOCOL,
};

use crate::api_lifecycle::{
    as_str, call_in_region, emulator_with_rest_apis, error_code, routing_rule_target_api,
};

/// The region every request in this suite is signed for. Deliberately NOT the emulator's
/// `us-east-1` default, so nothing region-derived can be hardcoded.
const REGION: &str = "eu-west-3";

/// The stage every seeded api carries, and the stage every statement names.
const STAGE: &str = "live";

/// Send one request signed for [`REGION`] and answer `(status, body)`.
async fn call(
    emulator: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    call_in_region(emulator, REGION, method, uri, body).await
}

/// Which control plane a custom domain name was created through — a routing rule and an api
/// mapping are both written through THIS service, whichever plane holds the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plane {
    /// This service: `POST /v2/domainnames`.
    HttpApis,
    /// The older control plane that owns REST APIs: `POST /domainnames`.
    RestApis,
}

/// Create the custom domain name `domain` through `plane`, in `routing_mode` where the row names
/// one, and assert the 201 both planes bind to their create.
async fn seed_domain_name(
    emulator: &MultiServiceRouter,
    plane: Plane,
    domain: &str,
    routing_mode: Option<&str>,
) {
    let certificate_arn = engine::emulator_arn("acm", REGION, &format!("certificate/{domain}"));
    let mut request = match plane {
        Plane::HttpApis => json!({
            "domainName": domain,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn,
                "endpointType": "REGIONAL",
            }],
        }),
        Plane::RestApis => json!({
            "domainName": domain,
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": certificate_arn,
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
        "seeding {domain:?} through {plane:?}: expected 201 from CreateDomainName, got {status} \
         {body}"
    );
}

/// Create one api of THIS service carrying [`STAGE`], of the protocol `protocol_type`, and answer
/// its `ApiId`.
async fn seed_own_api(emulator: &MultiServiceRouter, name: &str, protocol_type: &str) -> String {
    let mut request = json!({ "name": name, "protocolType": protocol_type });
    if protocol_type == "WEBSOCKET" {
        // A WebSocket api names the expression its routes are selected by; an HTTP api's is the
        // service's own fixed one.
        request["routeSelectionExpression"] = json!("$request.body.action");
    }
    let (status, body) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "seeding the {protocol_type} api {name:?}: expected 201 from CreateApi, got {status} \
         {body}"
    );
    let api_id = as_str(&body, "apiId");
    let (status, stage) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": STAGE })),
    )
    .await;
    assert_eq!(
        status, 201,
        "seeding stage {STAGE:?} of the {protocol_type} api {name:?}: expected 201 from \
         CreateStage, got {status} {stage}"
    );
    api_id
}

/// One routing rule naming `api_id`'s [`STAGE`] at `priority`.
fn rule(api_id: &str, priority: i64) -> Value {
    json!({
        "priority": priority,
        "conditions": [{ "matchHeaders": { "anyOf": [
            { "header": "x-version", "valueGlob": "beta*" }
        ] } }],
        "actions": [{ "invokeApi": { "apiId": api_id, "stage": STAGE } }],
    })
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

/// Every `(Priority, ApiId)` the rules of `domain` report, in the order the listing reported
/// them — what a refused write must have left untouched.
async fn listed_rules(emulator: &MultiServiceRouter, domain: &str) -> Vec<(i64, String)> {
    let (status, body) = call(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/routingrules"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from ListRoutingRules on {domain:?}, got {status} {body}"
    );
    body["routingRules"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|reported| {
            (
                reported["priority"].as_i64().unwrap_or_default(),
                as_str(&reported["actions"][0]["invokeApi"], "apiId"),
            )
        })
        .collect()
}

/// Assert that `body` is the 400 `BadRequestException` carrying exactly `sentence`.
fn assert_refused(case: &str, what: &str, status: u16, body: &Value, sentence: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {what}, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        "BadRequestException",
        "case {case:?}: expected the modelled BadRequestException from {what}, got {body}"
    );
    assert_eq!(
        as_str(body, "message"),
        sentence,
        "case {case:?}: expected the fixed sentence {sentence:?} from {what}, got {body}"
    );
}

/// One row of the routing-rule target table: the api a rule's action names and whether the
/// writers accept it.
struct TargetRow {
    case: &'static str,
    /// The protocol of the api the row seeds, or `None` for a row naming an identifier no plane
    /// holds.
    protocol: Option<&'static str>,
    accepted: bool,
}

/// The rows span every protocol either plane reports for an api, and an identifier naming no api
/// of the account at all.
fn target_rows() -> Vec<TargetRow> {
    vec![
        TargetRow {
            case: "a REST api of the other control plane",
            protocol: Some("REST"),
            accepted: true,
        },
        TargetRow {
            case: "an HTTP api of this control plane",
            protocol: Some("HTTP"),
            accepted: false,
        },
        TargetRow {
            case: "a WebSocket api of this control plane",
            protocol: Some("WEBSOCKET"),
            accepted: false,
        },
        TargetRow {
            case: "an identifier no control plane holds",
            protocol: None,
            accepted: true,
        },
    ]
}

/// RULE: a routing rule may invoke a REST api alone — every writer of the resource refuses a
/// target of another protocol with the one fixed sentence, whichever plane holds the domain
/// name, and the refused write leaves the record's rules exactly as they were.
#[tokio::test]
async fn a_routing_rule_may_invoke_a_rest_api_alone() {
    let emulator = emulator_with_rest_apis();
    let rest_api = routing_rule_target_api(&emulator, "protocol-gate-rest", &[STAGE]).await;
    let http_api = seed_own_api(&emulator, "protocol-gate-http", "HTTP").await;
    let websocket_api = seed_own_api(&emulator, "protocol-gate-ws", "WEBSOCKET").await;
    let unheld = "nosuchapi01";

    for (plane, domain, routing_mode) in [
        (
            Plane::HttpApis,
            "rules-v2.example.com",
            Some("ROUTING_RULE_THEN_API_MAPPING"),
        ),
        (
            Plane::RestApis,
            "rules-v1.example.com",
            Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
        ),
    ] {
        seed_domain_name(&emulator, plane, domain, routing_mode).await;

        // The rule the record holds throughout: a REST target the writers accept, which is what
        // every refusal below must have left untouched.
        let (status, seeded) = create_routing_rule(&emulator, domain, &rule(&rest_api, 10)).await;
        assert_eq!(
            status, 201,
            "seeding a REST rule on {domain:?}: expected 201 from CreateRoutingRule, got {status} \
             {seeded}"
        );
        let seeded_id = as_str(&seeded, "routingRuleId");
        let held = vec![(10, rest_api.clone())];

        for (index, row) in target_rows().iter().enumerate() {
            let case = format!("{} on a {plane:?} domain name", row.case);
            let api_id = match row.protocol {
                Some("REST") => rest_api.as_str(),
                Some("HTTP") => http_api.as_str(),
                Some("WEBSOCKET") => websocket_api.as_str(),
                _ => unheld,
            };
            // A priority of its own per row, so an accepted rule is never a second claim on one
            // the record already holds and a refusal is never one about the priority.
            let priority = 100 + i64::try_from(index).unwrap_or_default();
            let (status, created) =
                create_routing_rule(&emulator, domain, &rule(api_id, priority)).await;
            if row.accepted {
                assert_eq!(
                    status, 201,
                    "case {case:?}: expected 201 from CreateRoutingRule, got {status} {created}"
                );
                // Accepted, so it is taken back out again: what the refusal rows are weighed
                // against is the one seeded rule.
                let created_id = as_str(&created, "routingRuleId");
                let (status, deleted) = call(
                    &emulator,
                    "DELETE",
                    &format!("/v2/domainnames/{domain}/routingrules/{created_id}"),
                    None,
                )
                .await;
                assert_eq!(
                    status, 204,
                    "case {case:?}: expected 204 from DeleteRoutingRule, got {status} {deleted}"
                );
            } else {
                assert_refused(
                    &case,
                    "CreateRoutingRule",
                    status,
                    &created,
                    ROUTING_RULE_TARGET_PROTOCOL,
                );

                // The same gate answers the other writer of the resource, and the rule it
                // addresses is left exactly as it was.
                let (status, written) = call(
                    &emulator,
                    "PUT",
                    &format!("/v2/domainnames/{domain}/routingrules/{seeded_id}"),
                    Some(rule(api_id, priority)),
                )
                .await;
                assert_refused(
                    &case,
                    "PutRoutingRule",
                    status,
                    &written,
                    ROUTING_RULE_TARGET_PROTOCOL,
                );
            }

            let reported = listed_rules(&emulator, domain).await;
            assert_eq!(
                reported, held,
                "case {case:?}: expected the record to hold {held:?}, got {reported:?}"
            );
        }
    }
}

/// RULE: the configuration the gate ADMITS is one the front door can serve — a rule of this
/// plane's own record whose action names a REST api invokes that api's stage at the address the
/// record published, and a request no rule of the record matches reaches no api at all.
///
/// The positive half of the gate: what makes refusing the other protocols right is that a REST
/// target is what a matched request is actually routed to.
///
/// The rows span the condition a rule selects on — a header the client sends and the `host` it
/// addressed the record at, which is a field like any other — and the rule `Priority` order,
/// which decides which of two matching rules serves.
#[tokio::test(flavor = "multi_thread")]
async fn a_rest_api_a_rule_invokes_serves_the_request_at_the_published_address() {
    let case = "a REST api behind a routing rule of this plane's custom domain name";
    let (emulator, engine) = crate::api_lifecycle::emulator_with_rest_apis_and_engine();
    // Two REST apis, each serving `GET /x` behind a MOCK integration whose response names it,
    // seeded through the one helper the suites that drive a REST api's own front door share.
    let versioned =
        crate::rest_custom_domain_routing_rule_invoke::given_rest_api(&emulator, case, "versioned")
            .await;
    let hosted =
        crate::rest_custom_domain_routing_rule_invoke::given_rest_api(&emulator, case, "hosted")
            .await;

    let domain = "served-rules.example.com";
    let authority = crate::custom_domain_mapping_invoke::given_domain_name_in_mode(
        &emulator,
        &engine,
        case,
        domain,
        Some("ROUTING_RULE_ONLY"),
    )
    .await;
    // The header-conditioned rule, and — at the LOWER priority value, so it takes a request from
    // the other wherever its own condition holds — one conditioned on the `host` the client
    // addressed the record at.
    for (priority, header, value_glob, api_id) in [
        (100, "x-version", "beta*", &versioned),
        (50, "host", domain, &hosted),
    ] {
        let (status, created) = create_routing_rule(
            &emulator,
            domain,
            &json!({
                "priority": priority,
                "conditions": [{ "matchHeaders": { "anyOf": [
                    { "header": header, "valueGlob": value_glob }
                ] } }],
                "actions": [{ "invokeApi": { "apiId": api_id, "stage": "live" } }],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateRoutingRule at priority {priority}, got \
             {status} {created}"
        );
    }

    // At the address the record published, where the client dials a real socket: the host rule
    // serves every request addressed to the name, whatever the other rule's field says.
    for (row, fields) in [
        ("a field the other rule's glob matches", &[("x-version", "beta2")][..]),
        ("a field value no glob matches", &[("x-version", "stable")][..]),
        ("no field but the host at all", &[][..]),
    ] {
        let answered = crate::published_invoke_socket_front_door::request(
            row, &authority, "GET", "/x", domain, fields,
        )
        .await;
        assert_eq!(
            (answered.status, answered.json()),
            (200, json!({ "api": "hosted" })),
            "case {row:?}: expected the api the host-conditioned rule names to answer, got \
             {answered:?}"
        );
    }

    // The conditions are conditions: a request whose `host` the glob does not match — the name
    // of ANOTHER record of the account, served by the wildcard record that covers it — falls to
    // the rule beside it, and reaches no api where that rule's field is absent too.
    let wildcard = "*.other.example.com";
    let other_authority = crate::custom_domain_mapping_invoke::given_domain_name_in_mode(
        &emulator,
        &engine,
        case,
        wildcard,
        Some("ROUTING_RULE_ONLY"),
    )
    .await;
    for (priority, header, value_glob, api_id) in [
        (50, "host", domain, &hosted),
        (100, "x-version", "beta*", &versioned),
    ] {
        let (status, created) = create_routing_rule(
            &emulator,
            wildcard,
            &json!({
                "priority": priority,
                "conditions": [{ "matchHeaders": { "anyOf": [
                    { "header": header, "valueGlob": value_glob }
                ] } }],
                "actions": [{ "invokeApi": { "apiId": api_id, "stage": "live" } }],
            }),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateRoutingRule on the wildcard record, got \
             {status} {created}"
        );
    }
    for (row, fields, served) in [
        (
            "a name the host glob does not match, with the other rule's field",
            &[("x-version", "beta3")][..],
            Some("versioned"),
        ),
        (
            "the same name with neither condition holding",
            &[("x-version", "stable")][..],
            None,
        ),
    ] {
        let answered = crate::published_invoke_socket_front_door::request(
            row,
            &other_authority,
            "GET",
            "/x",
            "eu.other.example.com",
            fields,
        )
        .await;
        match served {
            Some(label) => assert_eq!(
                (answered.status, answered.json()),
                (200, json!({ "api": label })),
                "case {row:?}: expected the api labelled {label:?} to answer, got {answered:?}"
            ),
            None => assert_eq!(
                (answered.status, answered.message().as_str()),
                (403, "Forbidden"),
                "case {row:?}: expected a request no rule matches to reach no api, got \
                 {answered:?}"
            ),
        }
    }
}

/// One row of the api-mapping table: the `routingMode` the record carries and whether an api of
/// another protocol may be associated with it.
struct MappingRow {
    case: &'static str,
    plane: Plane,
    domain: &'static str,
    /// The mode the record is created with, in the spelling its own plane admits, or `None` for a
    /// record that states none.
    routing_mode: Option<&'static str>,
    /// Whether a mapping to an api of this service's own protocols is accepted.
    accepted: bool,
}

/// The rows span every `routingMode` either plane spells, and a record stating none.
fn mapping_rows() -> Vec<MappingRow> {
    vec![
        MappingRow {
            case: "a record evaluating rules only",
            plane: Plane::HttpApis,
            domain: "mapping-rules-only.example.com",
            routing_mode: Some("ROUTING_RULE_ONLY"),
            accepted: false,
        },
        MappingRow {
            case: "a record evaluating rules then its mappings",
            plane: Plane::HttpApis,
            domain: "mapping-rules-then.example.com",
            routing_mode: Some("ROUTING_RULE_THEN_API_MAPPING"),
            accepted: false,
        },
        MappingRow {
            case: "a REST-plane record evaluating rules then its base path mappings",
            plane: Plane::RestApis,
            domain: "mapping-rules-then-v1.example.com",
            routing_mode: Some("ROUTING_RULE_THEN_BASE_PATH_MAPPING"),
            accepted: false,
        },
        MappingRow {
            case: "a record evaluating its mappings alone",
            plane: Plane::HttpApis,
            domain: "mapping-only.example.com",
            routing_mode: Some("API_MAPPING_ONLY"),
            accepted: true,
        },
        MappingRow {
            case: "a REST-plane record evaluating its base path mappings alone",
            plane: Plane::RestApis,
            domain: "mapping-only-v1.example.com",
            routing_mode: Some("BASE_PATH_MAPPING_ONLY"),
            accepted: true,
        },
        MappingRow {
            case: "a record stating no routing mode",
            plane: Plane::HttpApis,
            domain: "mapping-modeless.example.com",
            routing_mode: None,
            accepted: true,
        },
    ]
}

/// RULE: a record whose `routingMode` evaluates routing rules associates REST APIs alone, so
/// `CreateApiMapping` and `UpdateApiMapping` refuse an api of another protocol there with the one
/// fixed sentence — and accept it on a record that evaluates its mappings alone.
#[tokio::test]
async fn an_api_of_another_protocol_is_not_associated_with_a_record_that_evaluates_rules() {
    let emulator = emulator_with_rest_apis();
    let rest_api = routing_rule_target_api(&emulator, "mapping-gate-rest", &[STAGE]).await;
    let http_api = seed_own_api(&emulator, "mapping-gate-http", "HTTP").await;
    let websocket_api = seed_own_api(&emulator, "mapping-gate-ws", "WEBSOCKET").await;

    for row in mapping_rows() {
        seed_domain_name(&emulator, row.plane, row.domain, row.routing_mode).await;
        let mappings_uri = format!("/v2/domainnames/{}/apimappings", row.domain);

        // A REST api is associated with a record in any mode: the gate is about the OTHER
        // protocols, not about mapping a record that evaluates rules at all.
        let (status, rest_mapping) = call(
            &emulator,
            "POST",
            &mappings_uri,
            Some(json!({ "apiId": rest_api, "stage": STAGE, "apiMappingKey": "r" })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected a REST api to be mapped, got {status} {rest_mapping}",
            row.case
        );
        let rest_mapping_id = as_str(&rest_mapping, "apiMappingId");

        for (protocol, api_id) in [("HTTP", &http_api), ("WEBSOCKET", &websocket_api)] {
            let case = format!("{}, mapping a {protocol} api", row.case);
            let key = format!("k{protocol}");
            let (status, created) = call(
                &emulator,
                "POST",
                &mappings_uri,
                Some(json!({ "apiId": api_id, "stage": STAGE, "apiMappingKey": key })),
            )
            .await;
            if row.accepted {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the mapping to be accepted, got {status} {created}"
                );
            } else {
                assert_refused(
                    &case,
                    "CreateApiMapping",
                    status,
                    &created,
                    ROUTING_RULES_DOMAIN_API_PROTOCOL,
                );

                // The patch of a mapping the record already holds answers the same gate, and
                // leaves that mapping on the api it already routes to.
                let (status, patched) = call(
                    &emulator,
                    "PATCH",
                    &format!("{mappings_uri}/{rest_mapping_id}"),
                    Some(json!({ "apiId": api_id, "stage": STAGE })),
                )
                .await;
                assert_refused(
                    &case,
                    "UpdateApiMapping",
                    status,
                    &patched,
                    ROUTING_RULES_DOMAIN_API_PROTOCOL,
                );
                let (status, read) =
                    call(&emulator, "GET", &format!("{mappings_uri}/{rest_mapping_id}"), None)
                        .await;
                assert_eq!(
                    (status, as_str(&read, "apiId")),
                    (200, rest_api.clone()),
                    "case {case:?}: expected the mapping to still route to the REST api, got \
                     {status} {read}"
                );
            }
        }
    }
}
