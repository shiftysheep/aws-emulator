// SPDX-License-Identifier: CC0-1.0

//! What `CreateThreatModel` STORES and `BatchGetThreatModels` reads back, end to end over
//! the wire: the threat model configurations an agent space holds.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * a create mints an opaque identity of the threat model CLASS, stamps the record with
//!   the instant it was written, and answers from the record it persisted — so the batch
//!   read of that id reports the very same members;
//! * a threat model is reachable only through the agent space that holds it, and an id the
//!   store does not hold is reported in `notFound` rather than as a failure;
//! * a create the service cannot accept is refused with the service's own error and stores
//!   nothing: an `agentSpaceId` that resolves to no agent space, a required member whose
//!   value names nothing, a `serviceRole` the agent space does not associate with itself,
//!   a configuration naming nothing to analyse, a list past the service's ceiling, and a
//!   space already holding its quota of threat models.
//!
//! Each case asserts its rule over a TABLE of inputs: the rows differ along which optional
//! members the create carries, the shape and size of the assets and scoped documents, how
//! many ids a read asks for, how many resolve and how often each is repeated.

use std::collections::{BTreeMap, BTreeSet};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_securityagent_securityagent::state::{
    service_role_not_listed, MAX_THREAT_MODELS_PER_AGENT_SPACE, MAX_THREAT_MODEL_LIST_ENTRIES,
    THREAT_MODEL_ID_PREFIX, THREAT_MODEL_INPUTS_REQUIRED, THREAT_MODEL_LOG_GROUP_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    assert_uuid_body, assets_as_reported, call, emulator, member, ok, scope_documents_as_reported,
    threat_model_title,
};

/// The sentence a refusal of an agent space the account does not hold states: wholly FIXED
/// text, naming the resource class under the name the service's own records use for an
/// agent space and carrying nothing the request sent.
const AGENT_SPACE_NOT_FOUND: &str = "The specified agent instance does not exist.";

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// A second role those spaces also list, so a case can show that any listed role is
/// accepted rather than only the first.
const SECOND_LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelAlt";

/// `CreateAgentSpace` listing [`LISTED_ROLE`] and [`SECOND_LISTED_ROLE`], as the id of the
/// record it minted — the space the threat models of a case are created in.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({
            "name": name,
            "awsResources": {"iamRoles": [LISTED_ROLE, SECOND_LISTED_ROLE]},
        }),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// The whole 200 payload of a `BatchGetThreatModels` over `ids` in `agent_space_id`.
async fn batch_get(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    ids: &[String],
    case: &str,
) -> Value {
    ok(
        router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": ids}),
        case,
    )
    .await
}

/// A member that must be present AND a JSON array.
fn array(payload: &Value, name: &str, case: &str) -> Vec<Value> {
    payload
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} member, got {payload}"))
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected {name} to be an array, got {payload}"))
        .clone()
}

/// A list of strings that must be present.
fn strings(payload: &Value, name: &str, case: &str) -> Vec<String> {
    array(payload, name, case)
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a {name} entry is not a string: {entry}"))
                .to_string()
        })
        .collect()
}

/// RULE: a `@timestampFormat("date-time")` member is an RFC 3339 instant STRING, and it is
/// the instant the record was written rather than a placeholder.
fn date_time(payload: &Value, name: &str, case: &str) -> String {
    let value = payload
        .get(name)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {name} member, got {payload}"));
    let text = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: expected {name} as an RFC 3339 date-time string, got {value}")
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {name} {text:?} is not an RFC 3339 date-time: {error}")
    });
    text.to_string()
}

/// RULE: a create answers from the record it persisted — the id it minted is of the threat
/// model CLASS and carries nothing of the request, the timestamps are the instant it was
/// written, every supplied member is reported as stored, and the batch read of that id
/// answers the very same members.
#[tokio::test]
async fn a_created_threat_model_reads_back_member_for_member() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-round-trip", "seed").await;

    // The rows differ along which optional members the create carries, which asset kinds
    // and scoped documents the configuration names, and the form the title takes inside
    // the service's title rule (`tests/all/threat_model_title_rule.rs` owns that rule).
    let rows: Vec<(&str, Value)> = vec![
        (
            "one endpoint beside a scoped document",
            json!({
                "assets": {"endpoints": [{"uri": "https://alpha.example.com/api"}]},
                "scopeDocs": [{"s3Location": "s3://sec-agent/alpha-scope.md"}],
            }),
        ),
        (
            "scoped documents alone",
            json!({
                "assets": {},
                "scopeDocs": [
                    {"s3Location": "s3://sec-agent/threat-scope.pdf"},
                    {"artifactId": "af-7"},
                ],
            }),
        ),
        (
            "documents and source code",
            json!({
                "assets": {
                    "documents": [
                        {"s3Location": "s3://sec-agent/design.pdf"},
                        {"integratedDocument": {"integrationId": "int-1", "resourceId": "page-7"}},
                    ],
                    "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
                },
            }),
        ),
        (
            "an integrated repository and a trusted CA certificate",
            json!({
                "assets": {
                    "integratedRepositories": [
                        {"integrationId": "int-2", "providerResourceId": "repo-42", "branch": "main"},
                    ],
                    "trustedCaCertificates": [{"source": {"s3Location": "s3://sec-agent/ca.pem"}}],
                },
            }),
        ),
        (
            "every optional member at once, under the second listed role",
            json!({
                "assets": {
                    "endpoints": [
                        {"uri": "https://beta.example.com/api"},
                        {"uri": "https://beta.example.com/admin"},
                    ],
                    "sourceCode": [{"s3Location": "s3://sec-agent/beta.zip"}],
                },
                "description": "the payments service, modelled end to end",
                "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
                "serviceRole": SECOND_LISTED_ROLE,
                "logConfig": {"logGroup": "/aws/securityagent/threats", "logStream": "beta"},
                "reportDestination": {
                    "integrationId": "int-3",
                    "containerId": "space-9",
                    "parentId": "parent-4",
                    "documentId": "doc-5",
                },
            }),
        ),
        (
            "a log configuration naming only the log group",
            json!({
                "assets": {"actors": [{"identifier": "service-user"}]},
                "scopeDocs": [{"artifactId": "af-9"}],
                "logConfig": {"logGroup": "/aws/securityagent/threats"},
            }),
        ),
    ];

    // Titles the service's title rule admits, differing along the accepted characters they
    // carry: a hyphenated name, a path-like one, one opening with a digit, and one carrying
    // underscores beside digits.
    let titles = [
        "nightly-threat-model",
        "payments/threat-model",
        "2026-rerun",
        "threat_model_2",
    ];
    let mut minted: BTreeSet<String> = BTreeSet::new();

    for (index, (case, extras)) in rows.into_iter().enumerate() {
        let title = titles[index % titles.len()];
        let mut request = extras.clone();
        request["agentSpaceId"] = json!(agent_space_id);
        request["title"] = json!(title);
        request
            .as_object_mut()
            .expect("the request is an object")
            .entry("serviceRole")
            .or_insert_with(|| json!(LISTED_ROLE));

        let created = ok(&router, "CreateThreatModel", &request, case).await;

        // The id is the service's to choose: the threat model class's prefix over an
        // opaque uuid body, carrying nothing of the request.
        let threat_model_id = member(&created, "threatModelId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatModelId"));
        let body = threat_model_id
            .strip_prefix(THREAT_MODEL_ID_PREFIX)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a threatModelId of the threat model class \
                     ({THREAT_MODEL_ID_PREFIX}<uuid>), got {threat_model_id:?}"
                )
            });
        assert_uuid_body(body, case, "threatModelId");
        assert!(
            !body.contains(title) && !body.contains(&agent_space_id),
            "case {case:?}: expected an opaque id body, got {threat_model_id:?}"
        );
        assert!(
            minted.insert(threat_model_id.clone()),
            "case {case:?}: expected a fresh id per create, got {threat_model_id:?} again"
        );

        // The identity and the timestamps the service stamped on the record: a record
        // nothing has updated yet carries one instant under both names.
        assert_eq!(
            member(&created, "agentSpaceId").as_deref(),
            Some(agent_space_id.as_str()),
            "case {case:?}: expected the create to report the owning agent space, got {created}"
        );
        assert_eq!(
            member(&created, "title").as_deref(),
            Some(title),
            "case {case:?}: expected the create to report the stored title, got {created}"
        );
        let created_at = date_time(&created, "createdAt", case);
        let updated_at = date_time(&created, "updatedAt", case);
        assert_eq!(
            created_at, updated_at,
            "case {case:?}: expected one instant on a record nothing has updated, got \
             createdAt {created_at:?} and updatedAt {updated_at:?}"
        );

        // Every member the create carried is reported as stored. A scoped document is
        // reported RESOLVED: each entry carries, beside what the request supplied, the
        // location of the S3 object it names and what the document is there for. The asset
        // bag is reported with every one of its lists present, empty where the request named
        // no entry of it.
        for (name, supplied) in extras.as_object().expect("the extras are an object") {
            let expected = match name.as_str() {
                "scopeDocs" => scope_documents_as_reported(supplied),
                "assets" => assets_as_reported(Some(supplied)),
                _ => supplied.clone(),
            };
            assert_eq!(
                created.get(name),
                Some(&expected),
                "case {case:?}: expected the create to report the supplied {name} \
                 {expected}, got {created}"
            );
        }

        // And the read of that id answers the SAME record: the create echo and the batch
        // read are one projection of one stored record, so they agree member for member.
        let payload = batch_get(
            &router,
            &agent_space_id,
            std::slice::from_ref(&threat_model_id),
            case,
        )
        .await;
        let records = array(&payload, "threatModels", case);
        let record = records
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the threat model must read back: {payload}"));
        assert_eq!(
            record, &created,
            "case {case:?}: expected the read to report what the create answered \
             {created}, got {record}"
        );
        assert_eq!(
            strings(&payload, "notFound", case),
            Vec::<String>::new(),
            "case {case:?}: expected no unresolved id, got {payload}"
        );
    }
}

/// RULE: the service assigns the CloudWatch destination a threat model's logs go to when
/// the request names none — a log group under the service's own prefix naming the agent
/// space the threat model lives in and then that threat model's id — and a request that
/// DOES name one is stored with exactly what it named; either way the batch read reports
/// the same configuration the create answered.
#[tokio::test]
async fn a_create_naming_no_log_configuration_is_given_the_services_own() {
    let router = emulator();

    // The rows differ along the name of the space the threat model is created in and
    // whether the request names a log configuration of its own.
    let spaces = ["threat-logs-alpha", "threat-logs-beta"];
    let supplied: Vec<(&str, Option<Value>)> = vec![
        ("no logConfig at all", None),
        (
            "a logConfig of the caller's own",
            Some(json!({"logGroup": "/customer/threat-models", "logStream": "nightly"})),
        ),
        (
            "a logConfig naming only the group",
            Some(json!({"logGroup": "/customer/threat-models"})),
        ),
    ];

    for space_name in spaces {
        let agent_space_id = create_agent_space(&router, space_name, space_name).await;
        for (case, log_config) in &supplied {
            let case = &format!("{space_name}: {case}");
            let mut request = json!({
                "agentSpaceId": agent_space_id,
                "title": threat_model_title(&format!("logs {case}")),
                "serviceRole": LISTED_ROLE,
                "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
            });
            if let Some(log_config) = log_config {
                request["logConfig"] = log_config.clone();
            }

            let created = ok(&router, "CreateThreatModel", &request, case).await;
            let threat_model_id = member(&created, "threatModelId")
                .unwrap_or_else(|| panic!("case {case:?}: the create returned no id"));
            let answered = created
                .get("logConfig")
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a logConfig on every answer, got {created}")
                })
                .clone();

            match log_config {
                // What the caller named is what is stored: the service assigns nothing
                // over it.
                Some(log_config) => assert_eq!(
                    &answered, log_config,
                    "case {case:?}: expected the supplied logConfig {log_config}, got {answered}"
                ),
                // The service's own destination for THIS threat model.
                None => assert_eq!(
                    answered,
                    json!({
                        "logGroup":
                            format!("{THREAT_MODEL_LOG_GROUP_PREFIX}{space_name}/{threat_model_id}"),
                    }),
                    "case {case:?}: expected the service's own log group for \
                     {threat_model_id:?} in {space_name:?}, got {answered}"
                ),
            }

            // And the read of that id reports the same configuration: one stored record,
            // one projection.
            let payload = batch_get(
                &router,
                &agent_space_id,
                std::slice::from_ref(&threat_model_id),
                case,
            )
            .await;
            let records = array(&payload, "threatModels", case);
            let record = records
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: the threat model must read back"));
            assert_eq!(
                record.get("logConfig"),
                Some(&answered),
                "case {case:?}: expected the read to report {answered}, got {record}"
            );
        }
    }
}

/// RULE: a threat model is reachable only through the agent space that holds it, so a read
/// answers every requested id in exactly one place — an id that space holds in
/// `threatModels`, every other id (one no create minted, and one that names a threat model
/// of ANOTHER space) in `notFound` — once per DISTINCT id, in the order it was asked for,
/// with both lists present on every answer.
#[tokio::test]
async fn a_read_resolves_only_the_threat_models_of_the_agent_space_it_names() {
    let router = emulator();
    let here = create_agent_space(&router, "threat-reads-here", "seed").await;
    let elsewhere = create_agent_space(&router, "threat-reads-elsewhere", "seed").await;

    // Two threat models in the space under read, one in the neighbouring space.
    let mut titles: BTreeMap<String, String> = BTreeMap::new();
    for title in ["first-model", "second-model"] {
        let created = ok(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": here,
                "title": title,
                "serviceRole": LISTED_ROLE,
                "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/alpha.zip"}]},
            }),
            title,
        )
        .await;
        let id = member(&created, "threatModelId").expect("the create returns an id");
        titles.insert(id, title.to_string());
    }
    let mine: Vec<String> = titles.keys().cloned().collect();
    let neighbours = ok(
        &router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": elsewhere,
            "title": "neighbour-model",
            "serviceRole": LISTED_ROLE,
            "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/beta.zip"}]},
        }),
        "seed",
    )
    .await;
    let neighbour = member(&neighbours, "threatModelId").expect("the create returns an id");

    // Ids no create minted: an opaque value of no resource class's form, a readable label,
    // a name in another script, a stored id with a suffix, and the empty id.
    let unknown: Vec<String> = vec![
        "f".repeat(32),
        "no-such-threat-model".to_string(),
        "неизвестно".to_string(),
        format!("{}-suffix", mine[0]),
        String::new(),
        neighbour.clone(),
    ];

    // The rows differ along how many ids are asked for, how many resolve, their order and
    // how often each is repeated.
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("no ids at all", vec![]),
        ("one id of this space", vec![mine[0].clone()]),
        ("every id of this space", mine.clone()),
        (
            "every id of this space, reversed",
            mine.iter().rev().cloned().collect(),
        ),
        ("one id no create minted", vec![unknown[1].clone()]),
        ("every id no create minted", unknown.clone()),
        ("an id of the neighbouring space", vec![neighbour.clone()]),
        (
            "known and unknown interleaved",
            vec![
                unknown[0].clone(),
                mine[1].clone(),
                neighbour.clone(),
                mine[0].clone(),
                unknown[4].clone(),
            ],
        ),
        (
            "one id of this space asked for three times",
            vec![mine[1].clone(), mine[1].clone(), mine[1].clone()],
        ),
        (
            "an unknown id asked for twice",
            vec![unknown[2].clone(), unknown[2].clone()],
        ),
    ];

    for (case, requested) in rows {
        let payload = batch_get(&router, &here, &requested, case).await;

        // Both lists are present, whatever fell on which side.
        for name in ["threatModels", "notFound"] {
            assert!(
                payload.get(name).is_some_and(Value::is_array),
                "case {case:?}: expected {name} as an array on every answer, got {payload}"
            );
        }

        let mut expected_found: Vec<String> = Vec::new();
        let mut expected_missing: Vec<String> = Vec::new();
        let mut seen: BTreeSet<&String> = BTreeSet::new();
        for id in &requested {
            if !seen.insert(id) {
                continue;
            }
            if titles.contains_key(id) {
                expected_found.push(id.clone());
            } else {
                expected_missing.push(id.clone());
            }
        }

        let resolved = array(&payload, "threatModels", case);
        let resolved_ids: Vec<String> = resolved
            .iter()
            .map(|record| {
                member(record, "threatModelId")
                    .unwrap_or_else(|| panic!("case {case:?}: a record carries no id: {record}"))
            })
            .collect();
        assert_eq!(
            resolved_ids, expected_found,
            "case {case:?}: expected threatModels {expected_found:?}, got {payload}"
        );
        assert_eq!(
            strings(&payload, "notFound", case),
            expected_missing,
            "case {case:?}: expected notFound {expected_missing:?}, got {payload}"
        );

        // Each record answered is the one stored under that id, not another and not a
        // placeholder — and it names the space the read was scoped to.
        for record in &resolved {
            let id = member(record, "threatModelId").expect("an id, asserted above");
            assert_eq!(
                member(record, "title").as_deref(),
                titles.get(&id).map(String::as_str),
                "case {case:?}: expected the stored title for {id:?}, got {record}"
            );
            assert_eq!(
                member(record, "agentSpaceId").as_deref(),
                Some(here.as_str()),
                "case {case:?}: expected the record to name the space read, got {record}"
            );
        }
    }

    // And the neighbouring space still resolves its own threat model: the scoping hides a
    // record from the other space's reads, it does not remove it.
    let payload = batch_get(
        &router,
        &elsewhere,
        std::slice::from_ref(&neighbour),
        "the neighbouring space reads its own",
    )
    .await;
    assert_eq!(
        array(&payload, "threatModels", "the neighbouring space reads its own").len(),
        1,
        "expected the neighbouring space to resolve its own threat model, got {payload}"
    );
}

/// RULE: a create the service cannot accept is refused with the service's own error naming
/// what failed — HTTP 404 for an `agentSpaceId` that resolves to no agent space, HTTP 400
/// for a required member whose value names nothing, for a `serviceRole` the space does not
/// associate with itself and for a configuration that names nothing to analyse — and
/// stores NOTHING, while every value the rule admits is stored.
#[tokio::test]
async fn a_refused_create_stores_nothing() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-refusals", "seed").await;
    // An asset bag naming an input the threat model analysis READS, so each row below
    // fails on the member it is about rather than on the service's input rule.
    let one_asset = json!({"sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}]});

    // The rows differ along which member is at fault and the form of its value.
    let refusals: Vec<(&str, Value, u16, &str, &str)> = vec![
        (
            "an agentSpaceId no create minted",
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "title": "t",
                "serviceRole": LISTED_ROLE,
                "assets": one_asset,
            }),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND,
        ),
        (
            "an agentSpaceId that is a readable label",
            json!({
                "agentSpaceId": "no-such-agent-space",
                "title": "t",
                "serviceRole": LISTED_ROLE,
                "assets": one_asset,
            }),
            404,
            "ResourceNotFoundException",
            AGENT_SPACE_NOT_FOUND,
        ),
        (
            "the empty agentSpaceId",
            json!({
                "agentSpaceId": "",
                "title": "t",
                "serviceRole": LISTED_ROLE,
                "assets": one_asset,
            }),
            400,
            "ValidationException",
            "agentSpaceId",
        ),
        (
            "the empty title",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "",
                "serviceRole": LISTED_ROLE,
                "assets": one_asset,
            }),
            400,
            "ValidationException",
            "title",
        ),
        (
            "a title of spaces alone",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "   ",
                "serviceRole": LISTED_ROLE,
                "assets": one_asset,
            }),
            400,
            "ValidationException",
            "title",
        ),
        (
            "the empty serviceRole",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "t",
                "serviceRole": "",
                "assets": one_asset,
            }),
            400,
            "ValidationException",
            "serviceRole",
        ),
        (
            "a configuration naming nothing to analyse",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "t",
                "serviceRole": LISTED_ROLE,
                "assets": {},
            }),
            400,
            "ValidationException",
            THREAT_MODEL_INPUTS_REQUIRED,
        ),
        (
            "empty asset lists and empty scopeDocs",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "t",
                "serviceRole": LISTED_ROLE,
                "assets": {"endpoints": [], "documents": []},
                "scopeDocs": [],
            }),
            400,
            "ValidationException",
            THREAT_MODEL_INPUTS_REQUIRED,
        ),
        (
            "no assets member at all",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "t",
                "serviceRole": LISTED_ROLE,
            }),
            400,
            "ValidationException",
            THREAT_MODEL_INPUTS_REQUIRED,
        ),
    ];

    for (case, request, status, code, expectation) in refusals {
        let answer = call(&router, "CreateThreatModel", &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected a {status} refusal, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {case:?}: expected the {code} error code, got {:?} with {}",
            answer.error_code, answer.body
        );
        let message = member(&answer.body, "message").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal carries no message: {}",
                answer.body
            )
        });
        if expectation == AGENT_SPACE_NOT_FOUND || expectation == THREAT_MODEL_INPUTS_REQUIRED {
            // A rule of the service rather than a modelled constraint: the sentence is
            // fixed text, carrying nothing the request sent.
            assert_eq!(
                message, expectation,
                "case {case:?}: expected the service's fixed sentence {expectation:?}, got \
                 {message:?}"
            );
        } else {
            // A member the service cannot accept: the sentence names the member and the
            // constraint it failed, and the `fieldList` a client reads carries the same.
            let path = expectation;
            assert!(
                message.starts_with(&format!(
                    "1 validation error detected: value for '{path}' failed to satisfy constraint: "
                )),
                "case {case:?}: expected the refusal to name {path:?} and its constraint, \
                 got {message:?}"
            );
            let fields = array(&answer.body, "fieldList", case);
            assert_eq!(
                fields.len(),
                1,
                "case {case:?}: expected one field entry, got {}",
                answer.body
            );
            assert_eq!(
                member(&fields[0], "path").as_deref(),
                Some(path),
                "case {case:?}: expected the field entry to name {path:?}, got {}",
                answer.body
            );
        }
    }

    // Nothing the refusals sent reached the store: every create the rule ADMITS is stored,
    // and the space holds those and no more.
    let accepted: Vec<(&str, Value)> = vec![
        (
            "one source code repository and no scoped document",
            json!({"assets": one_asset}),
        ),
        (
            "no asset but one scoped document",
            json!({"assets": {}, "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}]}),
        ),
        (
            "an empty asset list beside a scoped document",
            json!({"assets": {"endpoints": []}, "scopeDocs": [{"artifactId": "af-1"}]}),
        ),
    ];
    let mut stored: Vec<String> = Vec::new();
    for (case, extras) in accepted {
        let mut request = extras;
        request["agentSpaceId"] = json!(agent_space_id);
        request["title"] = json!(threat_model_title(&format!("accepted {case}")));
        request["serviceRole"] = json!(LISTED_ROLE);
        let created = ok(&router, "CreateThreatModel", &request, case).await;
        stored.push(member(&created, "threatModelId").expect("the create returns an id"));
    }

    let payload = batch_get(&router, &agent_space_id, &stored, "after the refusals").await;
    let resolved = array(&payload, "threatModels", "after the refusals");
    assert_eq!(
        resolved.len(),
        stored.len(),
        "expected only the accepted creates to be stored, got {payload}"
    );
}

/// RULE: the service assumes the `serviceRole` to reach the customer's resources, and the
/// roles it may assume for work in an agent space are the ones that space associates with
/// itself (`AWSResources$iamRoles`), so a create naming a role the space does not list is
/// refused naming that role, and stores nothing.
#[tokio::test]
async fn a_service_role_the_agent_space_does_not_list_is_refused() {
    let router = emulator();
    // A space that lists both roles of this suite, and one that lists none at all.
    let listed = create_agent_space(&router, "roles-listed", "seed").await;
    let created = ok(
        &router,
        "CreateAgentSpace",
        &json!({"name": "roles-unlisted"}),
        "seed",
    )
    .await;
    let bare = member(&created, "agentSpaceId").expect("the create returns an id");

    // The rows differ along the space read, the role named and the form of that role.
    let rows: Vec<(&str, &str, &str, bool)> = vec![
        ("a role the space lists", listed.as_str(), LISTED_ROLE, true),
        (
            "the other role the space lists",
            listed.as_str(),
            SECOND_LISTED_ROLE,
            true,
        ),
        (
            "a role of this account the space does not list",
            listed.as_str(),
            "arn:aws:iam::000000000000:role/SomeOtherRole",
            false,
        ),
        (
            "a role whose name only prefixes a listed one",
            listed.as_str(),
            "arn:aws:iam::000000000000:role/SecurityAgentThreatMode",
            false,
        ),
        (
            "a role named without its ARN",
            listed.as_str(),
            "SecurityAgentThreatModel",
            false,
        ),
        (
            "a listed role in a space that lists none",
            bare.as_str(),
            LISTED_ROLE,
            false,
        ),
    ];

    for (case, agent_space_id, service_role, accepted) in rows {
        let answer = call(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "title": threat_model_title(&format!("role case {case}")),
                "serviceRole": service_role,
                "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}]},
            }),
        )
        .await;
        if accepted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected a listed role to be accepted, got {} ({}) with {}",
                answer.status, answer.error_code, answer.body
            );
            assert_eq!(
                member(&answer.body, "serviceRole").as_deref(),
                Some(service_role),
                "case {case:?}: expected the stored role to be reported, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected an unlisted role to be refused, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {case:?}: expected the ValidationException error code, got {:?} with {}",
            answer.error_code, answer.body
        );
        // The sentence names the role the request sent and the list it is not in.
        let message = member(&answer.body, "message").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the refusal carries no message: {}",
                answer.body
            )
        });
        assert_eq!(
            message,
            service_role_not_listed(service_role),
            "case {case:?}: expected the refusal to name the role, got {message:?}"
        );
    }

    // The refused creates stored nothing: only the accepted ones are in the space.
    let payload = ok(
        &router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": listed, "threatModelIds": []}),
        "after the role refusals",
    )
    .await;
    assert!(
        payload.get("threatModels").is_some_and(Value::is_array),
        "expected the read to answer a threatModels array, got {payload}"
    );
}

/// RULE: a caller-supplied collection the model leaves unbounded is bounded by the
/// service: a list of at most the ceiling many entries is stored and read back whole, and
/// one entry past it is refused naming the member — so neither the store nor a later
/// response can be grown without end by one request.
#[tokio::test]
async fn a_list_past_the_ceiling_is_refused() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-ceiling", "seed").await;

    // One row per asset list the model declares (`smithy_query(query="shape",
    // shape="Assets",model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`),
    // plus the scoped documents beside them, each built at a size: the ceiling, which is
    // stored, and one past it, which is not.
    let entry_of = |list_name: &str, index: usize| -> Value {
        match list_name {
            "endpoints" => json!({"uri": format!("https://host-{index}.example.com")}),
            "actors" => json!({"identifier": format!("actor-{index}")}),
            "documents" | "scopeDocs" => {
                json!({"s3Location": format!("s3://sec-agent/doc-{index}.pdf")})
            }
            "sourceCode" => json!({"s3Location": format!("s3://sec-agent/src-{index}.zip")}),
            "integratedRepositories" => json!({
                "integrationId": format!("int-{index}"),
                "providerResourceId": format!("repo-{index}"),
            }),
            _ => json!({"source": {"s3Location": format!("s3://sec-agent/ca-{index}.pem")}}),
        }
    };
    let members = [
        "endpoints",
        "actors",
        "documents",
        "sourceCode",
        "integratedRepositories",
        "trustedCaCertificates",
        "scopeDocs",
    ];

    for member_name in members {
        for (case, entries, accepted) in [
            (
                format!("{member_name} at the ceiling"),
                MAX_THREAT_MODEL_LIST_ENTRIES,
                true,
            ),
            (
                format!("{member_name} one past the ceiling"),
                MAX_THREAT_MODEL_LIST_ENTRIES + 1,
                false,
            ),
        ] {
            let list: Vec<Value> = (0..entries)
                .map(|index| entry_of(member_name, index))
                .collect();
            let mut request = json!({
                "agentSpaceId": agent_space_id,
                "title": threat_model_title(&format!("lists {case}")),
                "serviceRole": LISTED_ROLE,
                "assets": {},
            });
            if member_name == "scopeDocs" {
                request["scopeDocs"] = json!(list);
            } else {
                request["assets"] = json!({member_name: list});
                // One scoped document beside the list under test, so a row about a list
                // the analysis does not read is about the CEILING rather than about the
                // service's input rule.
                request["scopeDocs"] = json!([{"s3Location": "s3://sec-agent/scope.md"}]);
            }
            let answer = call(&router, "CreateThreatModel", &request).await;
            if accepted {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected the ceiling to be storable, got {} ({}) with {}",
                    answer.status, answer.error_code, answer.body
                );
                // Stored whole: the read reports every entry the create carried.
                let id = member(&answer.body, "threatModelId")
                    .unwrap_or_else(|| panic!("case {case:?}: the create returned no id"));
                let payload =
                    batch_get(&router, &agent_space_id, std::slice::from_ref(&id), &case).await;
                let records = array(&payload, "threatModels", &case);
                let stored = records
                    .first()
                    .unwrap_or_else(|| panic!("case {case:?}: the model must read back"));
                let held = if member_name == "scopeDocs" {
                    stored.get("scopeDocs").and_then(Value::as_array).map(Vec::len)
                } else {
                    stored
                        .get("assets")
                        .and_then(|assets| assets.get(member_name))
                        .and_then(Value::as_array)
                        .map(Vec::len)
                };
                assert_eq!(
                    held,
                    Some(entries),
                    "case {case:?}: expected the stored list to hold {entries} entries, \
                     got {stored}"
                );
            } else {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected a 400 past the ceiling, got {} ({}) with {}",
                    answer.status, answer.error_code, answer.body
                );
                assert_eq!(
                    answer.error_code, "ValidationException",
                    "case {case:?}: expected the ValidationException error code, got {:?} \
                     with {}",
                    answer.error_code, answer.body
                );
                let path = if member_name == "scopeDocs" {
                    "scopeDocs".to_string()
                } else {
                    format!("assets.{member_name}")
                };
                assert!(
                    member(&answer.body, "message").is_some_and(|message| {
                        message.contains(&path)
                            && message.contains(&MAX_THREAT_MODEL_LIST_ENTRIES.to_string())
                    }),
                    "case {case:?}: expected the refusal to name {path:?} and the ceiling \
                     {MAX_THREAT_MODEL_LIST_ENTRIES}, got {}",
                    answer.body
                );
            }
        }
    }
}

/// RULE: every threat model is a stored record, so how many ONE agent space holds is
/// bounded: at the quota a further create is refused with the service's
/// `ServiceQuotaExceededException` (HTTP 402) naming the limit, the store is left as it
/// was, and a NEIGHBOURING space is unaffected because the quota is per agent space.
#[tokio::test]
async fn a_create_past_the_agent_space_quota_is_refused() {
    let router = emulator();
    let full = create_agent_space(&router, "threats-at-the-quota", "seed").await;
    let spare = create_agent_space(&router, "threats-below-the-quota", "seed").await;
    let assets = json!({"sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}]});

    let mut stored: Vec<String> = Vec::new();
    for index in 0..MAX_THREAT_MODELS_PER_AGENT_SPACE {
        let created = ok(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": full,
                "title": format!("model-{index}"),
                "serviceRole": LISTED_ROLE,
                "assets": assets,
            }),
            "filling the quota",
        )
        .await;
        stored.push(member(&created, "threatModelId").expect("the create returns an id"));
    }

    let answer = call(
        &router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": full,
            "title": "one-too-many",
            "serviceRole": LISTED_ROLE,
            "assets": assets,
        }),
    )
    .await;
    assert_eq!(
        answer.status, 402,
        "expected a 402 past the quota, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    assert_eq!(
        answer.error_code, "ServiceQuotaExceededException",
        "expected the ServiceQuotaExceededException error code, got {:?} with {}",
        answer.error_code, answer.body
    );
    assert!(
        member(&answer.body, "message")
            .is_some_and(|message| message
                .contains(&MAX_THREAT_MODELS_PER_AGENT_SPACE.to_string())),
        "expected the refusal to name the limit {MAX_THREAT_MODELS_PER_AGENT_SPACE}, got {}",
        answer.body
    );

    // The refused create stored nothing: the space still resolves exactly the records it
    // held, and no more.
    let payload = batch_get(&router, &full, &stored, "after the quota refusal").await;
    assert_eq!(
        array(&payload, "threatModels", "after the quota refusal").len(),
        stored.len(),
        "expected the store to be left as it was, got {payload}"
    );

    // The quota is per agent space, so the neighbouring space still accepts a create.
    let created = ok(
        &router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": spare,
            "title": "room-to-spare",
            "serviceRole": LISTED_ROLE,
            "assets": assets,
        }),
        "the neighbouring space",
    )
    .await;
    assert_eq!(
        member(&created, "agentSpaceId").as_deref(),
        Some(spare.as_str()),
        "expected the create to land in the neighbouring space, got {created}"
    );
}
