// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two rules an API's `endpointConfiguration.vpcEndpointIds` is held
//! to: the ids belong to a PRIVATE API, and each one names a VPC endpoint the account has.
//!
//! `EndpointConfiguration$vpcEndpointIds` is "a list of VpcEndpointIds of an API (RestApi)
//! against which to create Route53 ALIASes. It is only supported for `PRIVATE` endpoint type",
//! so an endpoint configuration that names one without naming that type describes an API AWS
//! does not admit: the call is refused `BadRequestException` (HTTP 400) with the service's own
//! fixed sentence and NO API is created or changed. And a VPC endpoint is Amazon EC2's record,
//! so an id naming no endpoint of the account associates nothing: it is refused with the
//! sentence this service answers every unresolvable endpoint identifier with — the id the
//! request sent, then the fixed text " is not a valid VPC endpoint id".
//!
//! The rules hold for every operation that writes such a configuration, which is what the tests
//! below drive: the member `CreateRestApi` takes, the patches `UpdateRestApi` applies, and
//! the API-level `x-amazon-apigateway-endpoint-configuration` extension an imported definition
//! carries (`ImportRestApi`, which creates the API, and `PutRestApi`, which writes a definition
//! over one the account already holds).
//!
//! The rows differ along what the rules generalise over: which endpoint type the configuration
//! names (each value the surface offers, plus the one the service fills in for a request that
//! names none), how many endpoint ids it names, which of the two members a write touches —
//! the ids, or the types a record that already holds ids carries — and, for the resolution
//! rule, whether the account HAS the endpoint an id names (one it has, one it never issued, one
//! it had and removed, and a held id beside an unissued one).
//!
//! The emulator and the request builders are this crate's existing wire harness, reused from
//! `rest_api_lifecycle` and `rest_api_create_from_import`; the VPC endpoints are created
//! through Amazon EC2's OWN API, mounted beside this service on one engine, as the access
//! association suite creates them.

use serde_json::{json, Value};
use service_com_amazonaws_apigateway_backplanecontrolservice::state::VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS;

use crate::domain_name_access_association_endpoint::{execute_api_endpoint, network};
use crate::rest_api_create_from_import::{api_count, import};
use crate::rest_api_lifecycle::{assert_failure, gateway_with_ec2, page_items, Answer, Gateway};

/// Two VPC endpoint ids, as EC2 mints them: an API that is private may name several.
const FIRST_ENDPOINT: &str = "vpce-0123456789abcdef0";
const SECOND_ENDPOINT: &str = "vpce-00000000000000001";

/// One row of the create table: the endpoint types the request names, the endpoint ids it
/// names, and whether the call is refused.
struct Row {
    case: &'static str,
    types: Option<&'static [&'static str]>,
    vpc_endpoint_ids: &'static [&'static str],
    refused: bool,
}

/// The create requests the rule has to hold over: every endpoint type the surface offers, a
/// request that names none at all (and so is given the service's default, a public one), one
/// and several endpoint ids, and the two shapes that name no id at all.
fn create_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a regional api naming its own vpc endpoint",
            types: Some(&["REGIONAL"]),
            vpc_endpoint_ids: &[FIRST_ENDPOINT],
            refused: true,
        },
        Row {
            case: "an edge-optimized api naming a vpc endpoint",
            types: Some(&["EDGE"]),
            vpc_endpoint_ids: &[FIRST_ENDPOINT],
            refused: true,
        },
        Row {
            case: "an api that names no endpoint type, naming a vpc endpoint",
            types: None,
            vpc_endpoint_ids: &[FIRST_ENDPOINT],
            refused: true,
        },
        Row {
            case: "a regional api naming several vpc endpoints",
            types: Some(&["REGIONAL"]),
            vpc_endpoint_ids: &[FIRST_ENDPOINT, SECOND_ENDPOINT],
            refused: true,
        },
        Row {
            case: "a private api naming its own vpc endpoint",
            types: Some(&["PRIVATE"]),
            vpc_endpoint_ids: &[FIRST_ENDPOINT],
            refused: false,
        },
        Row {
            case: "a private api naming several vpc endpoints",
            types: Some(&["PRIVATE"]),
            vpc_endpoint_ids: &[FIRST_ENDPOINT, SECOND_ENDPOINT],
            refused: false,
        },
        Row {
            case: "a regional api naming no vpc endpoint at all",
            types: Some(&["REGIONAL"]),
            vpc_endpoint_ids: &[],
            refused: false,
        },
        Row {
            case: "a private api naming no vpc endpoint at all",
            types: Some(&["PRIVATE"]),
            vpc_endpoint_ids: &[],
            refused: false,
        },
    ]
}

/// The `endpointConfiguration` body a row asks for: the `vpcEndpointIds` member is omitted
/// where the row names no id, which is the shape a request that says nothing about them sends.
fn configuration(row: &Row) -> Value {
    let mut configuration = json!({});
    if let Some(types) = row.types {
        configuration["types"] = json!(types);
    }
    if !row.vpc_endpoint_ids.is_empty() {
        configuration["vpcEndpointIds"] = json!(row.vpc_endpoint_ids);
    }
    configuration
}

/// Assert `answer` is the refusal this rule earns: `BadRequestException` (400) carrying the
/// service's own fixed sentence, and nothing else quoted back.
fn assert_refused(answer: &Answer, case: &str) {
    assert_failure(answer, 400, "BadRequestException", case);
    assert_eq!(
        answer.body["message"].as_str(),
        Some(VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS),
        "case {case}: expected {VPC_ENDPOINTS_ONLY_FOR_PRIVATE_APIS:?}, got {:?}",
        answer.body
    );
}

/// The endpoint ids a `RestApi` body reports, as the strings they are.
fn reported_ids(body: &Value) -> Vec<String> {
    body["endpointConfiguration"]["vpcEndpointIds"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .map(|id| id.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Every API of the account whose `name` is `name`.
async fn named(gateway: &Gateway, case: &str, name: &str) -> Vec<Value> {
    let answer = gateway.call("GET", "/restapis?limit=500", None).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from GetRestApis, got {} with {:?}",
        answer.status, answer.body
    );
    page_items(&answer.body, case)
        .into_iter()
        .filter(|item| item["name"].as_str() == Some(name))
        .collect()
}

#[tokio::test]
async fn a_create_naming_vpc_endpoints_without_the_private_endpoint_type_is_refused() {
    let gateway = Gateway::new();
    for row in create_rows() {
        let case = row.case;
        let name = format!("vpce-rule-{}", case.replace(' ', "-"));
        let answer = gateway
            .call(
                "POST",
                "/restapis",
                Some(json!({
                    "name": name,
                    "endpointConfiguration": configuration(&row),
                })),
            )
            .await;
        if row.refused {
            assert_refused(&answer, case);
            // ...and NO api is created under that name: a refused create leaves the account
            // exactly as it was.
            let held = named(&gateway, case, &name).await;
            assert!(
                held.is_empty(),
                "case {case}: expected no api created under {name:?}, got {held:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status, 201,
            "case {case}: expected 201 from CreateRestApi, got {} with {:?}",
            answer.status, answer.body
        );
        // An accepted configuration is STORED as it was given: the ids are read back through
        // the api's own read, not only off the create's answer.
        let id = answer.body["id"].as_str().unwrap_or_default().to_string();
        let read = gateway.call("GET", &format!("/restapis/{id}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected 200 from GetRestApi, got {} with {:?}",
            read.status, read.body
        );
        let expected: Vec<String> = row
            .vpc_endpoint_ids
            .iter()
            .map(ToString::to_string)
            .collect();
        for (reported_by, body) in [("the create", &answer.body), ("the read", &read.body)] {
            let reported = reported_ids(body);
            assert_eq!(
                reported, expected,
                "case {case} ({reported_by}): expected {expected:?}, got {reported:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_that_would_leave_vpc_endpoints_on_a_public_api_is_refused() {
    let gateway = Gateway::new();
    // One api of each endpoint type the surface offers that is not private, plus the private
    // one the ids belong to: the rows below patch each of them.
    for (case, types, refused) in [
        ("a regional api", "REGIONAL", true),
        ("an edge-optimized api", "EDGE", true),
        ("a private api", "PRIVATE", false),
    ] {
        let created = gateway
            .call(
                "POST",
                "/restapis",
                Some(json!({
                    "name": format!("vpce-patch-{types}"),
                    "endpointConfiguration": { "types": [types] },
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected 201 from CreateRestApi, got {} with {:?}",
            created.status, created.body
        );
        let id = created.body["id"].as_str().unwrap_or_default().to_string();
        let answer = gateway
            .call(
                "PATCH",
                &format!("/restapis/{id}"),
                Some(json!({
                    "patchOperations": [{
                        "op": "add",
                        "path": "/endpointConfiguration/vpcEndpointIds",
                        "value": FIRST_ENDPOINT,
                    }],
                })),
            )
            .await;
        let read = gateway.call("GET", &format!("/restapis/{id}"), None).await;
        if refused {
            assert_refused(&answer, case);
            // ...and the stored api is untouched: a refused patch list writes nothing.
            let reported = reported_ids(&read.body);
            assert!(
                reported.is_empty(),
                "case {case}: expected the stored api to name no vpc endpoint, got {reported:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 from UpdateRestApi, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = reported_ids(&read.body);
        assert_eq!(
            reported,
            vec![FIRST_ENDPOINT.to_string()],
            "case {case}: expected the patched endpoint id to be read back, got {reported:?}"
        );

        // The OTHER half of the same rule: a list that names NO endpoint id specifies none, so
        // moving the api from the private endpoint type to a public one is served — and the
        // api is then reached at that endpoint, naming no VPC endpoint at all.
        let moved = gateway
            .call(
                "PATCH",
                &format!("/restapis/{id}"),
                Some(json!({
                    "patchOperations": [{
                        "op": "replace",
                        "path": "/endpointConfiguration/types/PRIVATE",
                        "value": "REGIONAL",
                    }],
                })),
            )
            .await;
        assert_eq!(
            moved.status, 200,
            "case \"a private api moved to a public endpoint type\": expected 200, got {} with \
             {:?}",
            moved.status, moved.body
        );
        let read = gateway.call("GET", &format!("/restapis/{id}"), None).await;
        for (reported_by, body) in [("the update", &moved.body), ("the read", &read.body)] {
            let reported = reported_ids(body);
            assert!(
                reported.is_empty(),
                "case \"a private api moved to a public endpoint type\" ({reported_by}): expected \
                 the api to name no vpc endpoint, got {reported:?}"
            );
            let types: Vec<&str> = body["endpointConfiguration"]["types"]
                .as_array()
                .map(|types| {
                    types
                        .iter()
                        .map(|value| value.as_str().unwrap_or_default())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                types,
                vec!["REGIONAL"],
                "case \"a private api moved to a public endpoint type\" ({reported_by}): \
                 expected the endpoint type it was migrated to, got {types:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_imported_definition_naming_vpc_endpoints_for_a_public_api_is_refused() {
    let gateway = Gateway::new();
    // The API-level extension that carries the endpoint configuration of the api a definition
    // provisions, naming one endpoint id.
    let definition = format!(
        "{{\"openapi\": \"3.0.1\", \"info\": {{\"title\": \"vpce-import\", \"version\": \
         \"2026-01-01\"}}, \"x-amazon-apigateway-endpoint-configuration\": \
         {{\"vpcEndpointIds\": [\"{FIRST_ENDPOINT}\"]}}, \"paths\": {{\"/pets\": {{\"get\": \
         {{\"responses\": {{\"200\": {{\"description\": \"ok\"}}}}}}}}}}}}\n"
    );

    // IMPORTED as a new api: the endpoint types are the ones the request's own `parameters`
    // name, over the whole catalog that parameter documents.
    for (case, endpoint_type, refused) in [
        ("an import of a regional api", Some("REGIONAL"), true),
        ("an import of an edge-optimized api", Some("EDGE"), true),
        ("an import that names no endpoint type", None, true),
        ("an import of a private api", Some("PRIVATE"), false),
    ] {
        let before = api_count(&gateway, case).await;
        let parameters: Vec<(&str, &str)> = endpoint_type
            .map(|value| vec![("endpointConfigurationTypes", value)])
            .unwrap_or_default();
        let answer = import(&gateway, &definition, false, &parameters).await;
        if refused {
            assert_refused(&answer, case);
            let after = api_count(&gateway, case).await;
            assert_eq!(
                after, before,
                "case {case}: expected a refused import to create no api, got {after} apis \
                 where there were {before}"
            );
            continue;
        }
        assert_eq!(
            answer.status, 201,
            "case {case}: expected 201 from ImportRestApi, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = reported_ids(&answer.body);
        assert_eq!(
            reported,
            vec![FIRST_ENDPOINT.to_string()],
            "case {case}: expected the declared endpoint id to be stored, got {reported:?}"
        );
    }

    // PUT over an api the account already holds: a put writes no endpoint type, so the types
    // read are the ones that api carries.
    for (case, endpoint_type, refused) in [
        ("a put over a regional api", "REGIONAL", true),
        ("a put over a private api", "PRIVATE", false),
    ] {
        let created = gateway
            .call(
                "POST",
                "/restapis",
                Some(json!({
                    "name": format!("vpce-put-{endpoint_type}"),
                    "endpointConfiguration": { "types": [endpoint_type] },
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected 201 from CreateRestApi, got {} with {:?}",
            created.status, created.body
        );
        let id = created.body["id"].as_str().unwrap_or_default().to_string();
        let answer = gateway
            .call_raw(
                "PUT",
                &format!("/restapis/{id}?mode=merge"),
                definition.as_str(),
            )
            .await;
        if refused {
            assert_refused(&answer, case);
            let read = gateway.call("GET", &format!("/restapis/{id}"), None).await;
            let reported = reported_ids(&read.body);
            assert!(
                reported.is_empty(),
                "case {case}: expected the stored api to name no vpc endpoint, got {reported:?}"
            );
            // ...and the refused put imported nothing either: the definition's path is not a
            // resource of the api.
            let resources = gateway
                .call("GET", &format!("/restapis/{id}/resources"), None)
                .await;
            let paths: Vec<String> = page_items(&resources.body, case)
                .into_iter()
                .map(|item| item["path"].as_str().unwrap_or_default().to_string())
                .collect();
            assert_eq!(
                paths,
                vec!["/".to_string()],
                "case {case}: expected a refused put to import nothing, got {paths:?}"
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case}: expected 200 from PutRestApi, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = reported_ids(&answer.body);
        assert_eq!(
            reported,
            vec![FIRST_ENDPOINT.to_string()],
            "case {case}: expected the declared endpoint id to be stored, got {reported:?}"
        );
    }
}

/// The refusal AWS answers a VPC endpoint id naming no endpoint of the account with: the id the
/// request sent, then the fixed text — the sentence this service words every unresolvable
/// endpoint identifier with.
fn not_a_valid_endpoint_id(vpc_endpoint_id: &str) -> String {
    format!("{vpc_endpoint_id} is not a valid VPC endpoint id")
}

/// Assert `answer` is that refusal for `vpc_endpoint_id`.
fn assert_unresolved(answer: &Answer, case: &str, vpc_endpoint_id: &str) {
    assert_failure(answer, 400, "BadRequestException", case);
    let expected = not_a_valid_endpoint_id(vpc_endpoint_id);
    assert_eq!(
        answer.body["message"].as_str(),
        Some(expected.as_str()),
        "case {case}: expected {expected:?}, got {:?}",
        answer.body
    );
}

#[tokio::test]
async fn an_apis_vpc_endpoint_ids_must_name_vpc_endpoints_the_account_has() {
    let gateway = gateway_with_ec2();
    let network = network(&gateway).await;
    let held = execute_api_endpoint(&gateway, &network, "the endpoint of the account").await;
    // An id of each hexadecimal width EC2 mints one under that the account never issued.
    let unissued: &[&str] = &["vpce-0123456789abcdef0", "vpce-0a1b2c3d"];

    // (case, the ids the create names, the id the refusal must name — none for an accepted one)
    type ResolutionRow = (String, Vec<String>, Option<String>);
    let rows: Vec<ResolutionRow> = vec![
        (
            "the endpoint the account has".to_string(),
            vec![held.clone()],
            None,
        ),
        (
            "an id of the full width the account never issued".to_string(),
            vec![unissued[0].to_string()],
            Some(unissued[0].to_string()),
        ),
        (
            "an id of the shorter width the account never issued".to_string(),
            vec![unissued[1].to_string()],
            Some(unissued[1].to_string()),
        ),
        (
            "a held endpoint beside an unissued one".to_string(),
            vec![held.clone(), unissued[0].to_string()],
            Some(unissued[0].to_string()),
        ),
    ];
    for (index, (case, ids, unresolved)) in rows.iter().enumerate() {
        let answer = gateway
            .call(
                "POST",
                "/restapis",
                Some(json!({
                    "name": format!("vpce-resolved-{index}"),
                    "endpointConfiguration": { "types": ["PRIVATE"], "vpcEndpointIds": ids },
                })),
            )
            .await;
        match unresolved {
            Some(unresolved) => {
                assert_unresolved(&answer, case, unresolved);
                let created = named(&gateway, case, &format!("vpce-resolved-{index}")).await;
                assert!(
                    created.is_empty(),
                    "case {case}: expected no api created, got {created:?}"
                );
            }
            None => {
                assert_eq!(
                    answer.status, 201,
                    "case {case}: expected 201 from CreateRestApi, got {} with {:?}",
                    answer.status, answer.body
                );
                let reported = reported_ids(&answer.body);
                assert_eq!(
                    reported, *ids,
                    "case {case}: expected the endpoints it was created with, got {reported:?}"
                );
            }
        }
    }

    // The same rule on the UPDATE that ASSOCIATES an endpoint with a private api: the id a
    // patch names is resolved the same way, and a refused list leaves the api as it stood.
    let created = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({
                "name": "vpce-associated",
                "endpointConfiguration": { "types": ["PRIVATE"] },
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateRestApi, got {} with {:?}",
        created.status, created.body
    );
    let api = created.body["id"].as_str().unwrap_or_default().to_string();
    let associate = |id: String| {
        let api = api.clone();
        let gateway = &gateway;
        async move {
            gateway
                .call(
                    "PATCH",
                    &format!("/restapis/{api}"),
                    Some(json!({
                        "patchOperations": [{
                            "op": "add",
                            "path": "/endpointConfiguration/vpcEndpointIds",
                            "value": id,
                        }],
                    })),
                )
                .await
        }
    };
    let refused = associate(unissued[0].to_string()).await;
    assert_unresolved(
        &refused,
        "an update naming an id the account never issued",
        unissued[0],
    );
    let read = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    let reported = reported_ids(&read.body);
    assert!(
        reported.is_empty(),
        "case \"an update naming an id the account never issued\": expected the api to name no \
         vpc endpoint, got {reported:?}"
    );
    let associated = associate(held.clone()).await;
    assert_eq!(
        associated.status, 200,
        "case \"an update naming the endpoint of the account\": expected 200, got {} with {:?}",
        associated.status, associated.body
    );
    let read = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    let reported = reported_ids(&read.body);
    assert_eq!(
        reported,
        vec![held],
        "case \"an update naming the endpoint of the account\": expected the associated \
         endpoint to be read back, got {reported:?}"
    );
}
