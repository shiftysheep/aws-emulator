// SPDX-License-Identifier: CC0-1.0

//! Invoking a REST api through the ROUTING RULES of a custom domain name created on API
//! Gateway's REST control plane, over a real connection to the address that record publishes.
//!
//! The rule these cases assert, one level above the recorded case (one regional REST custom
//! domain name in `ROUTING_RULE_THEN_BASE_PATH_MAPPING`, one `(none)` base path mapping and two
//! header-conditioned rules):
//!
//! > A custom domain name is ONE resource of the account, so a `RoutingRule` written through the
//! > control plane that MODELS rules applies to a record created through EITHER plane, and the
//! > front door of a REST custom domain name reads it: the record's `routingMode`
//! > (`BASE_PATH_MAPPING_ONLY | ROUTING_RULE_ONLY | ROUTING_RULE_THEN_BASE_PATH_MAPPING`) says
//! > which of the record's statements answer a request, the rules are evaluated in ascending
//! > `Priority` and the first match serves on the `{apiId, stage}` its `invokeApi` action names,
//! > a header condition names its field case-insensitively and matches its `ValueGlob`
//! > case-sensitively, a base-path condition matches its value case-sensitively on a segment
//! > boundary, the conditions of one rule are ANDed, the matched base path is removed from the
//! > path the api is invoked with only where the action's `stripBasePath` asks for it, and a
//! > request no rule matches falls through to the base path mappings
//! > under `ROUTING_RULE_THEN_BASE_PATH_MAPPING`, reaches no api at all under
//! > `ROUTING_RULE_ONLY`, and is answered by the mappings alone under `BASE_PATH_MAPPING_ONLY`.
//! > Every such request is ANSWERED — served or refused — rather than left open.
//!
//! Nothing here is a value this emulator fills in: every served row is answered by the
//! INTEGRATION of the api the selection named, whose own integration response names the api it
//! belongs to, so a row proves WHICH stage served it rather than merely that something answered.
//!
//! The rows span what the rule generalises over: a glob that matches both rules (so the lower
//! `Priority` value wins), a glob only the higher-priority-number rule matches, another CASE of
//! the field name (which HTTP compares case-insensitively) and of its VALUE (which the glob does
//! not), a value no glob matches and no field at all (both of which fall through to the
//! mapping), each of the three `routingMode` values, and \u2014 for the other kind of condition a
//! rule carries \u2014 a `matchBasePaths` condition ANDed with a header one, matched on a segment
//! boundary and case-sensitively, with the matched base path kept on the path the api is given
//! and stripped off it.
//!
//! The control-plane surface of a rule written on a record of either plane is
//! `routing_rule_cross_control_plane.rs`'s and is not restated here; the same front door read
//! for an HTTP api's own custom domain name is `custom_domain_routing_rule_invoke.rs`'s.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{
    as_str, call, emulator_with_rest_apis_and_engine, publishes_an_endpoint_address, REGION,
};
use crate::published_invoke_socket_front_door::{request, Answered};

/// The stage every api below is deployed to, and the resource every row asks for.
const STAGE: &str = "live";
const RESOURCE: &str = "x";

/// The status a request a statement of the record answers is served with: the integration's own.
const SERVED: u16 = 200;

/// The status and sentence the front door of a custom domain name turns a request away with when
/// nothing the record states answers it — the refusal API Gateway answers a request that reaches
/// no api of the account with.
const NO_STATEMENT: u16 = 403;
const NO_STATEMENT_MESSAGE: &str = "Forbidden";

/// The three values of `RoutingMode` on this control plane
/// (`crate::ops::types::ROUTING_MODE_VALUES` of the REST plane's own model:
/// `BASE_PATH_MAPPING_ONLY`, `ROUTING_RULE_ONLY`, `ROUTING_RULE_THEN_BASE_PATH_MAPPING`).
const BASE_PATH_MAPPING_ONLY: &str = "BASE_PATH_MAPPING_ONLY";
const ROUTING_RULE_ONLY: &str = "ROUTING_RULE_ONLY";
const ROUTING_RULE_THEN_BASE_PATH_MAPPING: &str = "ROUTING_RULE_THEN_BASE_PATH_MAPPING";

/// The `basePath` of a mapping that answers every path no other mapping claims: "specify
/// '(none)' if you do not want callers to specify any base path name after the domain name"
/// (`BasePathMapping$basePath`).
const NONE_BASE_PATH: &str = "(none)";

/// The status a record reports once its endpoint is in place
/// (`DomainName$domainNameStatus`), which is when a client may dial the address it published.
const AVAILABLE: &str = "AVAILABLE";

/// How long a case waits for a condition another task settles — the record reporting
/// [`AVAILABLE`]. Generous, so a loaded machine still reaches it; nothing here reads the clock
/// or asserts on elapsed time.
const READY_DEADLINE: Duration = Duration::from_secs(60);

/// How often a case LOOKS AGAIN for that condition. A poll interval, never a bound on the
/// behaviour.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// A well-formed ARN of a Certificate Manager certificate for `domain` — the member a REGIONAL
/// record names the certificate it presents by.
fn certificate_arn(domain: &str) -> String {
    engine::emulator_arn("acm", REGION, &format!("certificate/{domain}"))
}

/// The body the api labelled `label` answers with, rendered by its own integration response — so
/// an answer carrying it came from THAT api's stage.
fn body_of(label: &str) -> String {
    format!("{{\"api\":\"{label}\"}}")
}

/// Create one REST api with `GET /x` behind a `MOCK` integration whose integration response
/// names `label`, deployed to [`STAGE`], and answer the `RestApiId` the service minted.
///
/// `pub(crate)` so a sibling suite that drives the SAME front door — the api-mapping suite that
/// writes a mapping on such a record through this plane — seeds its api the one way rather than
/// keeping a copy of it.
pub(crate) async fn given_rest_api(
    emulator: &MultiServiceRouter,
    case: &str,
    label: &str,
) -> String {
    given_rest_api_serving(emulator, case, label, &[&[RESOURCE]]).await
}

/// Create one REST api serving `GET` at each path of `paths` — each written as the path SEGMENTS
/// under the api's root resource — behind a `MOCK` integration whose integration response names
/// `label`, deployed to [`STAGE`], and answer the `RestApiId` the service minted.
///
/// An api that serves EXACTLY the paths a selection may hand it is what makes an answer carrying
/// `label` proof of the path the front door composed as well as of the api it chose: a selection
/// that handed the api any other path reaches no method of it at all. The paths of one api name
/// no shared prefix, so each segment is created once.
async fn given_rest_api_serving(
    emulator: &MultiServiceRouter,
    case: &str,
    label: &str,
    paths: &[&[&str]],
) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/restapis",
        Some(json!({
            "name": format!("routing-rules-{label}"),
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateRestApi for {label:?}, got {status} {created}"
    );
    let api_id = as_str(&created, "id");
    let root = as_str(&created, "rootResourceId");

    for segments in paths {
        let mut parent = root.clone();
        for segment in *segments {
            let (status, resource) = call(
                emulator,
                "POST",
                &format!("/restapis/{api_id}/resources/{parent}"),
                Some(json!({ "pathPart": segment })),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from CreateResource for {label:?} at {segment:?}, \
                 got {status} {resource}"
            );
            parent = as_str(&resource, "id");
        }
        let method = format!("/restapis/{api_id}/resources/{parent}/methods/GET");
        for (what, uri, body) in [
            (
                "PutMethod",
                method.clone(),
                json!({ "authorizationType": "NONE" }),
            ),
            (
                "PutIntegration",
                format!("{method}/integration"),
                json!({ "type": "MOCK" }),
            ),
            ("PutMethodResponse", format!("{method}/responses/200"), json!({})),
            (
                "PutIntegrationResponse",
                format!("{method}/integration/responses/200"),
                json!({ "responseTemplates": { "application/json": body_of(label) } }),
            ),
        ] {
            let (status, answered) = call(emulator, "PUT", &uri, Some(body)).await;
            assert_eq!(
                status, 201,
                "case {case:?}: expected 201 from {what} for {label:?} at {segments:?}, \
                 got {status} {answered}"
            );
        }
    }

    // One deployment, after every method is in place: a deployment is the snapshot of the api's
    // methods, so a stage serves only what existed when it was released.
    let (status, deployment) = call(
        emulator,
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateDeployment for {label:?}, got \
         {status} {deployment}"
    );
    api_id
}

/// Create the REGIONAL REST custom domain name `domain` in `routing_mode`, wait for it to report
/// [`AVAILABLE`], and answer the ADDRESS it published as its `regionalDomainName` — the value a
/// client of the record is handed and dials.
///
/// `pub(crate)` for the reason [`given_rest_api`] is.
pub(crate) async fn given_domain_name(
    emulator: &MultiServiceRouter,
    case: &str,
    domain: &str,
    routing_mode: &str,
) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/domainnames",
        Some(json!({
            "domainName": domain,
            "endpointConfiguration": { "types": ["REGIONAL"] },
            "regionalCertificateArn": certificate_arn(domain),
            "securityPolicy": "TLS_1_2",
            "routingMode": routing_mode,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateDomainName, got {status} {created}"
    );
    assert_eq!(
        created.get("routingMode").and_then(Value::as_str),
        Some(routing_mode),
        "case {case:?}: expected the record to carry the routing mode it was created with, \
         got {created}"
    );
    let published = as_str(&created, "regionalDomainName");
    assert!(
        publishes_an_endpoint_address(&published),
        "case {case:?}: expected regionalDomainName to be an address a client can dial, \
         got {published:?}"
    );

    // The record reports its status, and a client dials the address it published once that
    // status says the endpoint is in place. Looked at again until it holds, never waited out.
    let deadline = tokio::time::Instant::now() + READY_DEADLINE;
    loop {
        let (status, read) = call(emulator, "GET", &format!("/domainnames/{domain}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetDomainName, got {status} {read}"
        );
        if as_str(&read, "domainNameStatus") == AVAILABLE {
            assert_eq!(
                as_str(&read, "regionalDomainName"),
                published,
                "case {case:?}: expected the record to keep publishing {published:?}, got {read}"
            );
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: expected the record to reach {AVAILABLE}, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    published
}

/// Map `api`'s [`STAGE`] onto the `(none)` base path of `domain`, which answers every path no
/// other mapping claims.
async fn given_root_mapping(
    emulator: &MultiServiceRouter,
    case: &str,
    domain: &str,
    api: &str,
) {
    let (status, created) = call(
        emulator,
        "POST",
        &format!("/domainnames/{domain}/basepathmappings"),
        Some(json!({ "basePath": NONE_BASE_PATH, "restApiId": api, "stage": STAGE })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateBasePathMapping, got {status} {created}"
    );
}

/// Create one routing rule of `domain`, through the control plane that MODELS rules, conditioned
/// on the header `header` matching `value_glob`, and answer its `RoutingRuleId`.
async fn given_header_rule(
    emulator: &MultiServiceRouter,
    case: &str,
    domain: &str,
    priority: i64,
    (header, value_glob): (&str, &str),
    api: &str,
) -> String {
    given_rule(
        emulator,
        case,
        domain,
        priority,
        json!([
            { "matchHeaders": { "anyOf": [{ "header": header, "valueGlob": value_glob }] } }
        ]),
        json!({ "apiId": api, "stage": STAGE }),
    )
    .await
}

/// Create one routing rule of `domain` at `priority`, through the control plane that MODELS
/// rules, holding `conditions` and the single `invokeApi` action `invoke_api`, and answer its
/// `RoutingRuleId`.
///
/// "Each condition can only be either matchBasePaths or matchHeaders"
/// (`CreateRoutingRule$Conditions`), so a rule conditioned on both carries one entry of each.
async fn given_rule(
    emulator: &MultiServiceRouter,
    case: &str,
    domain: &str,
    priority: i64,
    conditions: Value,
    invoke_api: Value,
) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        &format!("/v2/domainnames/{domain}/routingrules"),
        Some(json!({
            "priority": priority,
            "conditions": conditions,
            "actions": [{ "invokeApi": invoke_api }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateRoutingRule at priority {priority}, \
         got {status} {created}"
    );
    as_str(&created, "routingRuleId")
}

/// One `GET /x` at the address the record published, carrying `headers`, addressed to the custom
/// domain name itself — which is the `Host` a caller that pointed its own DNS record at the
/// published address sends.
async fn asked(
    case: &str,
    published: &str,
    domain: &str,
    headers: &[(&str, &str)],
) -> Answered {
    asked_for(case, published, domain, &format!("/{RESOURCE}"), headers).await
}

/// [`asked`] for the path `path` rather than for the record's root resource — what a client that
/// addresses a base path of the domain name sends.
async fn asked_for(
    case: &str,
    published: &str,
    domain: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> Answered {
    request(case, published, "GET", path, domain, headers).await
}

/// Assert that `answer` is the api labelled `label` answering.
fn assert_served_by(case: &str, answer: &Answered, label: &str) {
    assert_eq!(
        answer.status, SERVED,
        "case {case:?}: expected {SERVED} from the selected stage, got {answer:?}"
    );
    assert_eq!(
        answer.json(),
        json!({ "api": label }),
        "case {case:?}: expected the api labelled {label:?} to answer, got {answer:?}"
    );
}

/// One row of the header table: the fields the client sends, and the api label that must answer.
struct Row {
    case: &'static str,
    headers: &'static [(&'static str, &'static str)],
    label: &'static str,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rest_custom_domains_routing_rules_decide_which_stage_answers_before_its_mappings() {
    let case = "two header rules and a (none) mapping on one REST custom domain name";
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let fallback = given_rest_api(&emulator, case, "fallback").await;
    let beta = given_rest_api(&emulator, case, "beta").await;
    let suffix = given_rest_api(&emulator, case, "suffix").await;

    let domain = "rules.rest.example.com";
    let published =
        given_domain_name(&emulator, case, domain, ROUTING_RULE_THEN_BASE_PATH_MAPPING).await;
    given_root_mapping(&emulator, case, domain, &fallback).await;
    let beta_rule = given_header_rule(
        &emulator,
        case,
        domain,
        100,
        ("x-version", "beta*"),
        &beta,
    )
    .await;
    let suffix_rule =
        given_header_rule(&emulator, case, domain, 200, ("x-version", "*a"), &suffix).await;

    // The rows span what the rule generalises over: a value BOTH globs match (so the lowest
    // priority value wins), a value only the higher one matches, another case of the field NAME
    // (compared case-insensitively) and of the VALUE (which the glob is not), a value neither
    // glob matches, and no field at all — the last two falling through to the mapping.
    let rows = [
        Row {
            case: "a value both globs match, where the lowest priority value wins",
            headers: &[("x-version", "beta")],
            label: "beta",
        },
        Row {
            case: "a value only the higher priority number's glob matches",
            headers: &[("x-version", "alpha")],
            label: "suffix",
        },
        Row {
            case: "the field name in another case, which HTTP compares case-insensitively",
            headers: &[("X-VERSION", "gamma")],
            label: "suffix",
        },
        Row {
            case: "the value in another case, which the glob matches case-sensitively",
            headers: &[("x-version", "Beta")],
            label: "suffix",
        },
        Row {
            case: "a value no glob matches, which falls through to the mapping",
            headers: &[("x-version", "bet")],
            label: "fallback",
        },
        Row {
            case: "no field at all, which falls through to the mapping",
            headers: &[],
            label: "fallback",
        },
    ];
    for row in rows {
        let answer = asked(row.case, &published, domain, row.headers).await;
        assert_served_by(row.case, &answer, row.label);
    }

    // The rules the front door read are the ones the collection reports: exactly the two that
    // were created, at the priorities and onto the apis they were created with.
    let (status, listed) = call(
        &emulator,
        "GET",
        &format!("/v2/domainnames/{domain}/routingrules"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListRoutingRules, got {status} {listed}"
    );
    let reported: Vec<(i64, String, String)> = listed["routingRules"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a page of rules, got {listed}"))
        .iter()
        .map(|rule| {
            (
                rule["priority"].as_i64().unwrap_or_default(),
                as_str(rule, "routingRuleId"),
                rule.pointer("/actions/0/invokeApi/apiId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    let mut expected = vec![
        (100, beta_rule, beta.clone()),
        (200, suffix_rule, suffix.clone()),
    ];
    expected.sort();
    let mut reported = reported;
    reported.sort();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected exactly the two rules that were created, got {listed}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_routing_mode_decides_whether_a_rest_custom_domain_reads_its_rules() {
    let case = "one header rule and one (none) mapping on a record of each routing mode";
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    let fallback = given_rest_api(&emulator, case, "fallback").await;
    let beta = given_rest_api(&emulator, case, "beta").await;

    // One record per mode, each holding the SAME rule and the SAME `(none)` mapping — so only
    // the mode differs. `served` is the label the matching request must be answered by, and
    // `unmatched` the label a request the rule does NOT match must be answered by, or `None`
    // where the mode admits no mapping to answer it.
    let modes: [(&str, &str, &str, Option<&str>); 3] = [
        (
            BASE_PATH_MAPPING_ONLY,
            "mappings.rest.example.com",
            "fallback",
            Some("fallback"),
        ),
        (
            ROUTING_RULE_ONLY,
            "rules-only.rest.example.com",
            "beta",
            None,
        ),
        (
            ROUTING_RULE_THEN_BASE_PATH_MAPPING,
            "rules-then.rest.example.com",
            "beta",
            Some("fallback"),
        ),
    ];
    for (mode, domain, served, unmatched) in modes {
        let published = given_domain_name(&emulator, mode, domain, mode).await;
        given_root_mapping(&emulator, mode, domain, &fallback).await;
        given_header_rule(&emulator, mode, domain, 100, ("x-version", "beta*"), &beta).await;

        let matched = format!("{mode}: the request the rule matches");
        let answer = asked(&matched, &published, domain, &[("x-version", "beta")]).await;
        assert_served_by(&matched, &answer, served);

        let other = format!("{mode}: a request the rule does not match");
        let answer = asked(&other, &published, domain, &[("x-version", "other")]).await;
        match unmatched {
            Some(label) => assert_served_by(&other, &answer, label),
            None => {
                assert_eq!(
                    answer.status, NO_STATEMENT,
                    "case {other:?}: expected {NO_STATEMENT} where the mode admits only the \
                     rules, got {answer:?}"
                );
                assert_eq!(
                    answer.message(),
                    NO_STATEMENT_MESSAGE,
                    "case {other:?}: expected the gateway's own sentence for a request that \
                     reaches no api, got {answer:?}"
                );
            }
        }
    }
}

/// One row of the base-path table: the base path the client addresses the custom domain name
/// under (with [`RESOURCE`] under it), the fields it sends, and the api label that must answer.
struct PathRow {
    case: &'static str,
    base: &'static str,
    headers: &'static [(&'static str, &'static str)],
    label: &'static str,
}

/// The base path two of the rules below condition on, and the same value in another case — "the
/// string of the case sensitive base path to be matched"
/// (`RoutingRuleMatchBasePaths$AnyOf`, `smithy_query(query="shape",
/// shape="RoutingRuleMatchBasePaths")`).
const BASE_PATH: &str = "shop";
const BASE_PATH_OTHER_CASE: &str = "Shop";

/// Another base path of the same record, which no rule below conditions on.
const UNCONDITIONED_BASE_PATH: &str = "other";

#[tokio::test(flavor = "multi_thread")]
async fn a_base_path_condition_and_strip_base_path_decide_which_api_serves_which_path() {
    let case = "two base-path rules and a (none) mapping on one REST custom domain name";
    let (emulator, _engine) = emulator_with_rest_apis_and_engine();
    // Each api serves GET at exactly the path a selection may hand it, so an answer carrying an
    // api's label proves BOTH which api the front door chose and which path within that api the
    // selection composed: handed any other path, the api answers no row at all.
    let stripped = given_rest_api_serving(&emulator, case, "stripped", &[&[RESOURCE]]).await;
    let kept =
        given_rest_api_serving(&emulator, case, "kept", &[&[BASE_PATH, RESOURCE]]).await;
    let fallback = given_rest_api_serving(
        &emulator,
        case,
        "fallback",
        &[
            &[UNCONDITIONED_BASE_PATH, RESOURCE],
            &[BASE_PATH_OTHER_CASE, RESOURCE],
        ],
    )
    .await;

    let domain = "basepaths.rest.example.com";
    let published =
        given_domain_name(&emulator, case, domain, ROUTING_RULE_THEN_BASE_PATH_MAPPING).await;
    given_root_mapping(&emulator, case, domain, &fallback).await;
    // The rule of the LOWER priority value conditions on the base path AND on a field, and asks
    // for the matched base path to be stripped off the path its api is invoked with; the higher
    // one conditions on the base path alone and keeps it.
    given_rule(
        &emulator,
        case,
        domain,
        100,
        json!([
            { "matchBasePaths": { "anyOf": [BASE_PATH] } },
            { "matchHeaders": { "anyOf": [{ "header": "x-mode", "valueGlob": "strip" }] } },
        ]),
        json!({ "apiId": stripped, "stage": STAGE, "stripBasePath": true }),
    )
    .await;
    given_rule(
        &emulator,
        case,
        domain,
        200,
        json!([{ "matchBasePaths": { "anyOf": [BASE_PATH] } }]),
        json!({ "apiId": kept, "stage": STAGE, "stripBasePath": false }),
    )
    .await;

    // The rows span what the rule generalises over: both conditions of the lower priority value
    // holding (so it serves, with the base path stripped), its field condition failing while the
    // base path still holds (so the higher priority number serves, with the base path kept), a
    // field value its glob does not match, a path under a base path no rule conditions on, and
    // the conditioned base path in another case — the last two falling through to the mapping.
    let rows = [
        PathRow {
            case: "both conditions of the lowest priority value hold, and it strips the base path",
            base: BASE_PATH,
            headers: &[("x-mode", "strip")],
            label: "stripped",
        },
        PathRow {
            case: "no field at all, so the base path alone holds and the base path is kept",
            base: BASE_PATH,
            headers: &[],
            label: "kept",
        },
        PathRow {
            case: "a field value the stripping rule's glob does not match",
            base: BASE_PATH,
            headers: &[("x-mode", "strict")],
            label: "kept",
        },
        PathRow {
            case: "a path under a base path no rule conditions on",
            base: UNCONDITIONED_BASE_PATH,
            headers: &[("x-mode", "strip")],
            label: "fallback",
        },
        PathRow {
            case: "the conditioned base path in another case, which it is matched in exactly",
            base: BASE_PATH_OTHER_CASE,
            headers: &[("x-mode", "strip")],
            label: "fallback",
        },
    ];
    for row in rows {
        let path = format!("/{}/{RESOURCE}", row.base);
        let answer = asked_for(row.case, &published, domain, &path, row.headers).await;
        assert_served_by(row.case, &answer, row.label);
    }
}
