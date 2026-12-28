// SPDX-License-Identifier: CC0-1.0

//! The REFUSAL SENTENCES four control-plane checks answer with, each the fixed text API
//! Gateway states for its own condition rather than one this emulator composes.
//!
//! The rule the rows assert, one per test: **a refusal's message is part of the contract. API
//! Gateway words each of these four conditions with ONE sentence — fixed text for the
//! condition, carrying only the identifiers the service interpolates into it — so a client
//! matching on the sentence reads the same words whichever request of the class drew the
//! refusal, and the refused request changes nothing.**
//!
//! * a `cacheKeyParameters` entry the method does not declare as a request parameter:
//!   `Invalid cache key parameter specified`, naming neither the entry nor the method;
//! * a tag call addressed at the ARN of a stage no record answers to: `Stage <stageName> on
//!   RestApi <restApiId> was not found`, with the pair read off the submitted ARN;
//! * a `/parentId` naming the resource itself or one of its descendants: `Resources cannot be
//!   cyclical.`;
//! * a `properties` value that is no JSON content map: `Documentation part properties must be
//!   a valid JSON.`
//!
//! Every row drives the real wire path through the mounted service, so what is asserted is
//! what a client sees.

use serde_json::{json, Value};

use crate::documentation_parts::{create_part, created_part_id, get_part};
use crate::method_integration::{put_integration, resource_with_a_method};
use crate::patch_updates::{op, patch, replace};
use crate::rest_api_lifecycle::{
    assert_failure, create_api, create_resource, string_member, Answer, Gateway,
};
use crate::stage_lifecycle::create_deployed_stage;
use crate::tag_reads_by_arn::{apigateway_arn, encode_label, get_tags};

/// The fixed sentence a `cacheKeyParameters` entry the method does not declare earns.
const INVALID_CACHE_KEY_PARAMETER: &str = "Invalid cache key parameter specified";

/// The fixed sentence a `/parentId` inside the resource's own subtree earns.
const RESOURCES_CANNOT_BE_CYCLICAL: &str = "Resources cannot be cyclical.";

/// The fixed sentence a `properties` value that is no JSON content map earns.
const INVALID_PROPERTIES: &str = "Documentation part properties must be a valid JSON.";

/// The message a refused answer carries.
fn message(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Assert `answer` is the modelled refusal `status`/`code` carrying exactly `expected`.
fn assert_sentence(answer: &Answer, status: u16, code: &str, expected: &str, case: &str) {
    assert_failure(answer, status, code, case);
    assert_eq!(
        message(answer),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got {:?}",
        message(answer)
    );
}

#[tokio::test]
async fn an_undeclared_cache_key_parameter_is_refused_with_one_fixed_sentence() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "cache-key-parameter-sentence").await;

    // Rows differ along what the rule generalises over: the LOCATION the undeclared
    // parameter travels in (the three a method request parameter may name), the verb of the
    // method the integration is put on, how many entries the list carries, and whether the
    // method declares request parameters at all — the sentence is the same text for every
    // one of them, and quotes none of it back.
    let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
        (
            "a query string parameter the method does not declare",
            "GET",
            json!({ "method.request.querystring.breed": true }),
            vec!["method.request.querystring.shade"],
        ),
        (
            "a header the method does not declare",
            "POST",
            json!({ "method.request.header.X-Trace": false }),
            vec!["method.request.header.X-Other"],
        ),
        (
            "a path parameter the method does not declare",
            "DELETE",
            json!({}),
            vec!["method.request.path.petId"],
        ),
        (
            "a declared entry beside an undeclared one",
            "PUT",
            json!({ "method.request.querystring.breed": true }),
            vec![
                "method.request.querystring.breed",
                "method.request.querystring.city",
            ],
        ),
        (
            "an expression that names no request parameter at all",
            "PATCH",
            json!({}),
            vec!["breed"],
        ),
    ];

    for (index, (case, verb, request_parameters, cache_keys)) in rows.iter().enumerate() {
        let resource = resource_with_a_method(
            &gateway,
            &api,
            &root,
            &format!("pets{index}"),
            verb,
            request_parameters.clone(),
        )
        .await;
        let answer = put_integration(
            &gateway,
            &api,
            &resource,
            verb,
            json!({ "type": "MOCK", "cacheKeyParameters": cache_keys }),
        )
        .await;
        assert_sentence(
            &answer,
            400,
            "BadRequestException",
            INVALID_CACHE_KEY_PARAMETER,
            case,
        );

        // The refused integration was not stored, so the sentence is a refusal and not a
        // report on a record that was written anyway.
        let read = gateway
            .call(
                "GET",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                None,
            )
            .await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused PutIntegration must store nothing, got {} with {:?}",
            read.status, read.body
        );
    }

    // ...and the same entry on a method that DOES declare it is served, so the rows above
    // are refused for the parameter and not for the member.
    let resource = resource_with_a_method(
        &gateway,
        &api,
        &root,
        "declared",
        "GET",
        json!({ "method.request.querystring.breed": true }),
    )
    .await;
    let served = put_integration(
        &gateway,
        &api,
        &resource,
        "GET",
        json!({
            "type": "MOCK",
            "cacheKeyParameters": ["method.request.querystring.breed"],
        }),
    )
    .await;
    assert_eq!(
        served.status, 201,
        "case \"a declared cache key parameter\": expected 201 from PutIntegration, got {} with \
         {:?}",
        served.status, served.body
    );
}

#[tokio::test]
async fn a_tag_call_on_a_stage_arn_nothing_answers_to_names_the_stage_and_the_api() {
    let gateway = Gateway::new();
    let (api, _root) = create_api(&gateway, "tagged-stage-sentence").await;
    create_deployed_stage(&gateway, &api, "prod").await;
    create_deployed_stage(&gateway, &api, "doomed").await;
    let deleted = gateway
        .call("DELETE", &format!("/restapis/{api}/stages/doomed"), None)
        .await;
    assert_eq!(
        deleted.status, 202,
        "setup DeleteStage: expected the modelled 202, got {} with {:?}",
        deleted.status, deleted.body
    );

    // Rows differ along the pair the ARN spells and so along WHY nothing answers to it: a
    // stage name never created, one created and deleted, the stage's name in another case,
    // the API's own id as a stage name, and a stage of an API the account does not hold.
    let rows: Vec<(&str, String, String)> = vec![
        ("a stage never created", api.clone(), "later".to_string()),
        ("a stage since deleted", api.clone(), "doomed".to_string()),
        ("the stage's name in another case", api.clone(), "PROD".to_string()),
        ("the api's own id as a stage name", api.clone(), api.clone()),
        (
            "a stage of an api nothing answers to",
            "zzzzzzzzzz".to_string(),
            "prod".to_string(),
        ),
    ];

    for (case, rest_api_id, stage_name) in &rows {
        let arn = apigateway_arn(&format!("/restapis/{rest_api_id}/stages/{stage_name}"));
        let expected = format!("Stage {stage_name} on RestApi {rest_api_id} was not found");

        // Each tag operation resolves the same ARN, so each says the same thing about it:
        // the read, the write and the key removal.
        let read = get_tags(&gateway, &arn).await;
        assert_sentence(
            &read,
            404,
            "NotFoundException",
            &expected,
            &format!("GetTags / {case}"),
        );
        let written = gateway
            .call(
                "PUT",
                &format!("/tags/{}", encode_label(&arn)),
                Some(json!({ "tags": { "team": "payments" } })),
            )
            .await;
        assert_sentence(
            &written,
            404,
            "NotFoundException",
            &expected,
            &format!("TagResource / {case}"),
        );
        let removed = gateway
            .call(
                "DELETE",
                &format!("/tags/{}?tagKeys=team", encode_label(&arn)),
                None,
            )
            .await;
        assert_sentence(
            &removed,
            404,
            "NotFoundException",
            &expected,
            &format!("UntagResource / {case}"),
        );
    }

    // The ARN of the stage the API DOES have is served, so the rows above are refused for
    // the pair they spell and not for the shape of the ARN.
    let served = get_tags(
        &gateway,
        &apigateway_arn(&format!("/restapis/{api}/stages/prod")),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case \"the stage the api has\": expected 200 from GetTags, got {} with {:?}",
        served.status, served.body
    );
}

#[tokio::test]
async fn a_reparent_into_the_resources_own_subtree_is_refused_with_one_fixed_sentence() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "cyclical-reparent-sentence").await;
    let dept = string_member(
        &create_resource(&gateway, &api, &root, "dept").await,
        "id",
        "dept",
    );
    let team = string_member(
        &create_resource(&gateway, &api, &dept, "team").await,
        "id",
        "team",
    );
    let member = string_member(
        &create_resource(&gateway, &api, &team, "member").await,
        "id",
        "member",
    );

    // Rows differ along WHICH resource of its own subtree the move names — itself, its
    // child, its grandchild — and along the op that names it, since both ops that write the
    // member are held to the rule.
    let rows: Vec<(&str, Vec<Value>)> = vec![
        ("the resource itself", vec![replace("/parentId", &dept)]),
        ("its own child", vec![replace("/parentId", &team)]),
        ("its own grandchild", vec![replace("/parentId", &member)]),
        (
            "its own grandchild through an add",
            vec![op("add", "/parentId", Some(&member))],
        ),
    ];

    for (case, operations) in &rows {
        let answer = patch(
            &gateway,
            &format!("/restapis/{api}/resources/{dept}"),
            operations.clone(),
        )
        .await;
        assert_sentence(
            &answer,
            400,
            "BadRequestException",
            RESOURCES_CANNOT_BE_CYCLICAL,
            case,
        );

        // The tree is left exactly as it was: the refused move changed no path.
        for (resource, path) in [
            (&dept, "/dept"),
            (&team, "/dept/team"),
            (&member, "/dept/team/member"),
        ] {
            let read = gateway
                .call("GET", &format!("/restapis/{api}/resources/{resource}"), None)
                .await;
            assert_eq!(
                read.body["path"].as_str(),
                Some(path),
                "case {case:?}: a refused move must leave {path} where it was, got {:?}",
                read.body["path"]
            );
        }
    }

    // A move to a resource OUTSIDE that subtree is served, so the rows above are refused
    // for where they point and not for the member.
    let moved = patch(
        &gateway,
        &format!("/restapis/{api}/resources/{member}"),
        vec![replace("/parentId", &dept)],
    )
    .await;
    assert_eq!(
        moved.status, 200,
        "case \"a move out of the subtree\": expected 200 from UpdateResource, got {} with {:?}",
        moved.status, moved.body
    );
}

#[tokio::test]
async fn a_properties_value_that_is_no_content_map_is_refused_with_one_fixed_sentence() {
    let gateway = Gateway::new();
    let (api, _root) = create_api(&gateway, "documentation-properties-sentence").await;
    let stored = json!({ "description": "list the pets", "summary": "pets" }).to_string();
    let part = created_part_id(
        &gateway,
        &api,
        json!({ "type": "METHOD", "path": "/pets", "method": "GET" }),
        &stored,
        "the documented method",
    )
    .await;

    // Rows differ along the FORM the value takes that is no content map: text that is no
    // JSON at all, each JSON value that is not an object, and an object the text breaks off
    // in the middle of.
    let rows: &[(&str, &str)] = &[
        ("text that is no JSON at all", "a summary"),
        ("a JSON array", r#"["pets"]"#),
        ("a JSON number", "7"),
        ("a JSON string", r#""pets""#),
        ("a JSON null", "null"),
        ("a JSON boolean", "true"),
        ("an object the text breaks off", r#"{"summary": "pets""#),
    ];

    for (case, properties) in rows {
        let patched = patch(
            &gateway,
            &format!("/restapis/{api}/documentation/parts/{part}"),
            vec![replace("/properties", properties)],
        )
        .await;
        assert_sentence(
            &patched,
            400,
            "BadRequestException",
            INVALID_PROPERTIES,
            &format!("UpdateDocumentationPart / {case}"),
        );
        // The part keeps the content map it had.
        let read = get_part(&gateway, &api, &part).await;
        assert_eq!(
            read.body["properties"].as_str(),
            Some(stored.as_str()),
            "case {case:?}: a refused patch must leave the stored content map, got {:?}",
            read.body["properties"]
        );

        // The CREATE of a part reads the member by the same rule, so it answers the same
        // sentence for the same text.
        let created = create_part(
            &gateway,
            &api,
            json!({ "type": "METHOD", "path": "/pets", "method": "POST" }),
            properties,
        )
        .await;
        assert_sentence(
            &created,
            400,
            "BadRequestException",
            INVALID_PROPERTIES,
            &format!("CreateDocumentationPart / {case}"),
        );
    }

    // A content map IS accepted on the same part, so the rows above are refused for the
    // text and not for the path.
    let replaced = json!({ "summary": "pets" }).to_string();
    let patched = patch(
        &gateway,
        &format!("/restapis/{api}/documentation/parts/{part}"),
        vec![replace("/properties", &replaced)],
    )
    .await;
    assert_eq!(
        patched.status, 200,
        "case \"a content map\": expected 200 from UpdateDocumentationPart, got {} with {:?}",
        patched.status, patched.body
    );
    let read = get_part(&gateway, &api, &part).await;
    assert_eq!(
        read.body["properties"].as_str(),
        Some(replaced.as_str()),
        "case \"a content map\": expected the replaced map stored wholesale, got {:?}",
        read.body["properties"]
    );
}
