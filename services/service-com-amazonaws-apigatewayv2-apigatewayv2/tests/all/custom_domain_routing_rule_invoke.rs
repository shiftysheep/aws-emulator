// SPDX-License-Identifier: CC0-1.0

//! Which apis of the account a CUSTOM DOMAIN NAME of this control plane may route to, over a
//! real connection to the address the domain name publishes.
//!
//! The rule these cases assert, one level above the recorded case (one routing rule naming one
//! HTTP api on one custom domain name in `ROUTING_RULE_THEN_BASE_PATH_MAPPING`):
//!
//! > API Gateway serves the ROUTING RULES of a custom domain name for REST APIs alone: a rule
//! > whose `invokeApi` action names an api the account holds whose protocol type is not the REST
//! > one is refused `BadRequestException` (400) with the fixed sentence `Invalid API protocol
//! > type. Only the REST protocol type is supported.`, and an api of such a protocol may not be
//! > ASSOCIATED with a record whose `routingMode` evaluates rules at all, so a mapping of one onto
//! > such a record is refused `BadRequestException` (400) with the fixed sentence `Currently,
//! > APIs with a protocol type of HTTP or WEBSOCKET cannot be associated to domains that have a
//! > routingMode that uses RoutingRules.` The record stores neither statement, so a request its
//! > front door is asked for reaches no api at all; an HTTP api of this service is reached
//! > through the API MAPPINGS of a record whose mode admits them, which is what serves it.
//!
//! Nothing here is a value this emulator fills in: every served row is answered by a FUNCTION
//! that ran, which is why AWS Lambda is mounted beside this service, and the handler reports
//! which api, which stage and which path it was given — so a row proves WHICH stage served it,
//! and under WHICH path, rather than merely that something answered.
//!
//! The rows span what the rule generalises over: the protocol of the api the statement names, the
//! form of the rule refused (one base path, two base paths with `stripBasePath`, a base-path and
//! a header condition together, each at its own `Priority`), which writer of each resource the
//! request reaches, and every `RoutingMode` value — including the one that admits the record's
//! mappings, where the api IS served.
//!
//! The REST api a rule of such a record DOES invoke, served at the address the record published,
//! is `routing_rule_target_protocol.rs`'s; the whole matching table a rule is selected by — base
//! paths, header globs, priority order and `stripBasePath` — is
//! `rest_custom_domain_routing_rule_invoke.rs`'s, on a record of the other control plane. The
//! api-mapping half of this front door is `custom_domain_mapping_invoke.rs`'s, and the
//! control-plane surface of a domain name and its rules is `domain_name_lifecycle.rs`'s,
//! `routing_rule_lifecycle.rs`'s and `routing_rule_read_back.rs`'s. None is restated here.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    ROUTING_RULES_DOMAIN_API_PROTOCOL, ROUTING_RULE_TARGET_PROTOCOL,
};

use crate::custom_domain_mapping_invoke::{
    control, given_domain_name_in_mode, request_as, ECHO,
};
use crate::http_api_backend_dispatch::{
    emulator_with_lambda, given_api, given_function, lambda_integration,
};

/// The status a request a statement of the record serves is answered with: the function's own.
const SERVED: u16 = 200;

/// The status and body the domain name's front door turns a request away with when nothing the
/// record states answers it — the refusal API Gateway answers a request that reaches no api of
/// the account with, in the `{"message": …}` envelope every answer of this data plane carries.
const NO_RULE: u16 = 403;
const NO_RULE_MESSAGE: &str = "Forbidden";

/// The status a refused write takes: the modelled `BadRequestException`, whose own sentence is
/// what each row asserts.
const REFUSED: u16 = 400;

/// The three values of `RoutingMode` (`smithy_query(query="shape", shape="RoutingMode")`).
const API_MAPPING_ONLY: &str = "API_MAPPING_ONLY";
const ROUTING_RULE_ONLY: &str = "ROUTING_RULE_ONLY";
const ROUTING_RULE_THEN_API_MAPPING: &str = "ROUTING_RULE_THEN_API_MAPPING";

/// Create the custom domain name in `routing_mode` and answer the ADDRESS this emulator
/// serves it at, through the one create-and-read-the-served-address helper the suites that
/// drive a custom domain name's front door share
/// (`custom_domain_mapping_invoke::given_domain_name_in_mode`).
async fn given_domain_name(
    emulator: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    domain: &str,
    routing_mode: &str,
) -> String {
    given_domain_name_in_mode(emulator, engine, case, domain, Some(routing_mode)).await
}

/// Ask for one routing rule of `domain` and answer `(status, body)` — the outcome is what each
/// row below asserts, so nothing is asserted here.
async fn routing_rule(
    emulator: &MultiServiceRouter,
    domain: &str,
    request: Value,
) -> (u16, Value) {
    control(
        emulator,
        "POST",
        &format!("/v2/domainnames/{domain}/routingrules"),
        Some(request),
    )
    .await
}

/// Ask for one api mapping of `domain` on the base path `key` — the record's OTHER kind of
/// statement — and answer `(status, body)`.
async fn api_mapping(
    emulator: &MultiServiceRouter,
    domain: &str,
    api: &str,
    stage: &str,
    key: Option<&str>,
) -> (u16, Value) {
    let mut request = json!({ "apiId": api, "stage": stage });
    if let Some(key) = key {
        request["apiMappingKey"] = json!(key);
    }
    control(
        emulator,
        "POST",
        &format!("/v2/domainnames/{domain}/apimappings"),
        Some(request),
    )
    .await
}

/// The statements `domain` holds: `(routing rules, api mappings)` as its own readers report
/// them — what a refused write must have left empty.
async fn held_statements(emulator: &MultiServiceRouter, domain: &str) -> (usize, usize) {
    let (status, rules) = control(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/routingrules"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from ListRoutingRules on {domain:?}, got {status} {rules}"
    );
    let (status, mappings) = control(
        emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/apimappings"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from GetApiMappings on {domain:?}, got {status} {mappings}"
    );
    (
        rules["routingRules"].as_array().map_or(0, Vec::len),
        mappings["items"].as_array().map_or(0, Vec::len),
    )
}

/// Assert that `body` is the 400 refusal carrying exactly `sentence`. The error SHAPE that
/// status carries is asserted where the gate's own surface is
/// (`routing_rule_target_protocol.rs`); what matters here is which sentence each writer answers.
fn assert_refused(case: &str, what: &str, status: u16, body: &Value, sentence: &str) {
    assert_eq!(
        status, REFUSED,
        "case {case:?}: expected {REFUSED} from {what}, got {status} {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(sentence),
        "case {case:?}: expected the fixed sentence {sentence:?} from {what}, got {body}"
    );
}

/// A rule's body: its priority, the conditions it selects on, and the api stage its action
/// invokes — with `stripBasePath` named only when the row asks for it, so a row also covers
/// the setting a request that names none is served under.
fn rule_body(
    priority: i32,
    conditions: Value,
    api_id: &str,
    stage: &str,
    strip_base_path: Option<bool>,
) -> Value {
    let mut invoke_api = json!({ "apiId": api_id, "stage": stage });
    if let Some(strip) = strip_base_path {
        invoke_api["stripBasePath"] = json!(strip);
    }
    json!({
        "priority": priority,
        "conditions": conditions,
        "actions": [{ "invokeApi": invoke_api }]
    })
}

/// A `matchBasePaths` condition over the base paths `any_of`.
fn base_paths(any_of: &[&str]) -> Value {
    json!([{ "matchBasePaths": { "anyOf": any_of } }])
}

/// The two apis every case here would route to, each on a NAMED stage so an answer says which
/// stage served it.
async fn given_two_apis(
    emulator: &MultiServiceRouter,
    case: &str,
    function: &str,
) -> (String, String) {
    let (alpha, _) = given_api(
        emulator,
        case,
        lambda_integration(function, "2.0"),
        "$default",
        json!({ "stageName": "prod", "autoDeploy": true }),
    )
    .await;
    let (beta, _) = given_api(
        emulator,
        case,
        lambda_integration(function, "2.0"),
        "$default",
        json!({ "stageName": "live", "autoDeploy": true }),
    )
    .await;
    (alpha, beta)
}

/// RULE: a routing rule of a custom domain name may invoke a REST api alone, so every rule
/// naming an HTTP api of this service is refused with the one fixed sentence, the record stores
/// none of them, and the paths those rules would have matched reach no api at all.
#[tokio::test(flavor = "multi_thread")]
async fn an_http_api_may_not_be_named_by_a_routing_rule_of_a_custom_domain_name() {
    let case = "three routing rules on one custom domain name";
    let (emulator, engine) = emulator_with_lambda();
    let function = given_function(&emulator, &engine, case, "domain-rule-echo", ECHO).await;
    let (alpha, beta) = given_two_apis(&emulator, case, &function).await;

    let domain = "rules.api.example.com";
    let authority = given_domain_name(&emulator, &engine, case, domain, ROUTING_RULE_ONLY).await;

    // The rows span the forms a rule takes: one base path with no `stripBasePath` named, two
    // base paths with it on, and a base-path condition ANDed with a header one at a lower
    // priority value — each naming one of the two HTTP apis.
    let rules = [
        (
            "a base-path rule naming no stripBasePath",
            rule_body(100, base_paths(&["widgets"]), &alpha, "prod", None),
        ),
        (
            "a rule over two base paths that strips the one it matched",
            rule_body(
                200,
                base_paths(&["gadgets", "gadgets/eu"]),
                &beta,
                "live",
                Some(true),
            ),
        ),
        (
            "a rule conditioned on a base path and a header",
            rule_body(
                50,
                json!([
                    { "matchBasePaths": { "anyOf": ["widgets"] } },
                    { "matchHeaders": { "anyOf": [{ "header": "x-tier", "valueGlob": "go*" }] } }
                ]),
                &beta,
                "live",
                Some(false),
            ),
        ),
    ];
    for (row, request) in rules {
        let (status, refused) = routing_rule(&emulator, domain, request).await;
        assert_refused(
            row,
            "CreateRoutingRule",
            status,
            &refused,
            ROUTING_RULE_TARGET_PROTOCOL,
        );
    }

    // Nothing was stored, in either collection of the record.
    let held = held_statements(&emulator, domain).await;
    assert_eq!(
        held,
        (0, 0),
        "case {case:?}: expected the record to hold no statement at all, got {held:?}"
    );

    // So every path such a rule would have matched reaches no api of the account: the front door
    // still ANSWERS, with the gateway's own refusal.
    for path in [
        "/widgets/42",
        "/widgets",
        "/gadgets/42",
        "/gadgets/eu/42",
        "/other/42",
        "/",
    ] {
        let answer = crate::published_invoke_socket_front_door::request(
            path,
            &authority,
            "GET",
            path,
            domain,
            &[("x-tier", "gold")],
        )
        .await;
        assert_eq!(
            (answer.status, answer.message()),
            (NO_RULE, NO_RULE_MESSAGE.to_string()),
            "case {case:?} at {path:?}: expected the refusal of a request that reaches no api, \
             got {answer:?}"
        );
    }
}

/// RULE: an api of this service's own protocols is associated with a custom domain name only
/// where the record's `routingMode` evaluates its API MAPPINGS alone — a record that evaluates
/// routing rules refuses both of its kinds of statement for such an api, and holds nothing, while
/// the record that admits mappings SERVES the request through the mapping it stored.
#[tokio::test(flavor = "multi_thread")]
async fn an_http_api_is_associated_only_with_a_record_that_evaluates_its_mappings() {
    let case = "one rule and one root mapping asked of a domain name of each routing mode";
    let (emulator, engine) = emulator_with_lambda();
    let function = given_function(&emulator, &engine, case, "domain-mode-echo", ECHO).await;
    let (alpha, beta) = given_two_apis(&emulator, case, &function).await;

    // One domain name per mode, each asked for the SAME rule (over the base path `widgets`, onto
    // alpha) and the SAME root api mapping (onto beta) — so only the mode differs.
    for (mode, domain) in [
        (API_MAPPING_ONLY, "mappings.api.example.com"),
        (ROUTING_RULE_ONLY, "rules-only.api.example.com"),
        (ROUTING_RULE_THEN_API_MAPPING, "rules-then.api.example.com"),
    ] {
        let authority = given_domain_name(&emulator, &engine, mode, domain, mode).await;

        // A rule naming an HTTP api is refused whatever the mode: the gate is the TARGET's
        // protocol, not the mode the record reads its rules under.
        let (status, refused) = routing_rule(
            &emulator,
            domain,
            rule_body(100, base_paths(&["widgets"]), &alpha, "prod", None),
        )
        .await;
        assert_refused(
            mode,
            "CreateRoutingRule",
            status,
            &refused,
            ROUTING_RULE_TARGET_PROTOCOL,
        );

        // The mapping is refused only where the mode uses the record's rules.
        let (status, mapped) = api_mapping(&emulator, domain, &beta, "live", None).await;
        let admits_mappings_alone = mode == API_MAPPING_ONLY;
        if admits_mappings_alone {
            assert_eq!(
                status, 200,
                "case {mode:?}: expected the root mapping to be accepted, got {status} {mapped}"
            );
        } else {
            assert_refused(
                mode,
                "CreateApiMapping",
                status,
                &mapped,
                ROUTING_RULES_DOMAIN_API_PROTOCOL,
            );
        }

        let held = held_statements(&emulator, domain).await;
        let expected = if admits_mappings_alone { (0, 1) } else { (0, 0) };
        assert_eq!(
            held, expected,
            "case {mode:?}: expected the record to hold {expected:?} statements, got {held:?}"
        );

        // And what the record holds is what answers: the mapped stage serves every path of the
        // record, while a record holding nothing reaches no api at all.
        for path in ["/widgets/42", "/other/42"] {
            let label = format!("{mode}: {path}");
            let answer = request_as(&label, &authority, path, domain).await;
            if admits_mappings_alone {
                assert_eq!(
                    answer.status, SERVED,
                    "case {label:?}: expected {SERVED} from the mapped stage, got {answer:?}"
                );
                let served = answer.json();
                assert_eq!(
                    (
                        served.get("api").and_then(Value::as_str).unwrap_or_default(),
                        served.get("path").and_then(Value::as_str).unwrap_or_default()
                    ),
                    (beta.as_str(), path),
                    "case {label:?}: expected the mapped api to serve {path:?}, got {answer:?}"
                );
            } else {
                assert_eq!(
                    answer.status, NO_RULE,
                    "case {label:?}: expected {NO_RULE} where the record holds no statement, got \
                     {answer:?}"
                );
            }
        }
    }
}
