// SPDX-License-Identifier: CC0-1.0

//! `CreateKnowledgeBase` resolves the AppIntegrations DataIntegration its
//! `sourceConfiguration.appIntegrations.appIntegrationArn` names, with the service that
//! OWNS that resource, before it stores a knowledge base referring to it.
//!
//! The rule under test, asserted over a TABLE of references rather than one recorded
//! request: a create whose `appIntegrationArn` satisfies the modelled shape but names a
//! DataIntegration Amazon AppIntegrations does not hold is refused with the modelled
//! `ValidationException` (HTTP 400) and the sentence this endpoint words that class with,
//! and nothing is stored for it — while a create naming a DataIntegration that service
//! really holds is served and the source reads back out of the stored record. The OTHER
//! source this model declares (a managed web crawler) names no resource of another service,
//! so there is nothing to resolve for it and it is served whatever that store holds.
//!
//! Every reference is resolved against the OWNING service's own state: the integration a
//! served case names is created through `CreateDataIntegration`, and the dangling rows
//! include one that service held until `DeleteDataIntegration` removed it, so the rule is
//! exercised against live state rather than against the shape of an ARN.
//!
//! Both services are mounted on ONE engine and driven through the same
//! [`MultiServiceRouter`] the production emulator mounts; only the HTTP status, the
//! `x-amzn-errortype` header and the JSON body are inspected.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_qconnect_wisdomservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::app_integrations_data_integration as data_integrations;

/// The region every request in this suite is signed for.
const REGION: &str = "eu-west-2";

/// The sentence this endpoint answers a create whose `appIntegrationArn` names a
/// DataIntegration AppIntegrations does not hold. Written out as the literal rather than
/// imported from the implementation, so the assertion pins the wording a client reads.
const MESSAGE_DATA_INTEGRATION_DOES_NOT_EXIST: &str = "DataIntegration does not exist.";

/// One wire answer, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: Value,
}

impl Reply {
    fn field(&self, pointer: &str) -> Option<&Value> {
        self.body.pointer(pointer).filter(|value| !value.is_null())
    }

    fn string(&self, pointer: &str) -> Option<String> {
        self.field(pointer)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    fn message(&self) -> Option<String> {
        self.string("/message").or_else(|| self.string("/Message"))
    }
}

/// An emulator with this service and Amazon AppIntegrations mounted on one engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what these tests are about; the router still routes by the
        // SigV4 credential scope below, which is also where an ARN's region comes from.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        data_integrations::mount(&mut router, &engine);
        Self { router }
    }

    /// A DataIntegration Amazon AppIntegrations really holds, by the ARN it minted.
    async fn data_integration(&self, name: &str) -> String {
        data_integrations::create(&self.router, REGION, name).await
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/wisdom/aws4_request, \
             SignedHeaders=host, Signature=not-verified-in-this-suite"
        );
        let builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("wisdom.{REGION}.amazonaws.com"))
            .header("authorization", authorization);
        let request = match &body {
            Some(value) => builder
                .header("content-type", "application/json")
                .body(Bytes::from(
                    serde_json::to_vec(value).expect("serialize body"),
                ))
                .expect("build request"),
            None => builder.body(Bytes::new()).expect("build request"),
        };
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    async fn create_knowledge_base(&self, name: &str, kind: &str, source: Option<Value>) -> Reply {
        let mut body = json!({ "name": name, "knowledgeBaseType": kind });
        if let Some(source) = source {
            body["sourceConfiguration"] = source;
        }
        self.send("POST", "/knowledgeBases", Some(body)).await
    }

    async fn knowledge_base_count(&self) -> usize {
        let listed = self.send("GET", "/knowledgeBases", None).await;
        listed
            .field("/knowledgeBaseSummaries")
            .and_then(Value::as_array)
            .map_or(0, Vec::len)
    }
}

/// The `appIntegrations` source naming `arn`, as a create carries it. `objectFields` is the
/// other member of that shape (`ObjectFieldsList`, `@length 1..100`), carried on some rows
/// so the rule is not tested on the bare member alone.
fn app_integrations_source(arn: &str, object_fields: Option<Vec<&str>>) -> Value {
    let mut configuration = json!({ "appIntegrationArn": arn });
    if let Some(fields) = object_fields {
        configuration["objectFields"] = json!(fields);
    }
    json!({ "appIntegrations": configuration })
}

/// The managed source of a web crawler, the other union member of `SourceConfiguration`,
/// which names no resource of another service.
fn managed_source() -> Value {
    json!({
        "managedSourceConfiguration": {
            "webCrawlerConfiguration": {
                "urlConfiguration": { "seedUrls": [{ "url": "https://example.test/docs" }] }
            }
        }
    })
}

/// A create naming a DataIntegration the owning service HOLDS is served, and the source it
/// named comes back out of the stored record — read back through `GetKnowledgeBase`, not
/// just out of the create's own answer.
#[tokio::test]
async fn a_source_the_owning_service_holds_is_served_and_stored() {
    let emulator = Emulator::new();

    // Rows differ along what the rule generalises over: which integration of several the
    // source names, and whether the source carries the optional `objectFields` list.
    let first = emulator.data_integration("kb-source-one").await;
    let second = emulator.data_integration("kb-source-two").await;
    let cases: Vec<(&str, &str, Option<Vec<&str>>)> = vec![
        ("the first integration, no objectFields", first.as_str(), None),
        (
            "the second integration, one objectField",
            second.as_str(),
            Some(vec!["Id"]),
        ),
        (
            "the first integration again, two objectFields",
            first.as_str(),
            Some(vec!["Id", "Name"]),
        ),
    ];

    for (index, (case, arn, object_fields)) in cases.into_iter().enumerate() {
        let source = app_integrations_source(arn, object_fields);
        let created = emulator
            .create_knowledge_base(&format!("kb-held-{index}"), "EXTERNAL", Some(source))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 for a source that exists, got {} with {}",
            created.status, created.body
        );
        let knowledge_base_id = created
            .string("/knowledgeBase/knowledgeBaseId")
            .unwrap_or_else(|| panic!("case {case:?}: no knowledgeBaseId in {}", created.body));

        let read_back = emulator
            .send("GET", &format!("/knowledgeBases/{knowledge_base_id}"), None)
            .await;
        let reported =
            read_back.string("/knowledgeBase/sourceConfiguration/appIntegrations/appIntegrationArn");
        assert_eq!(
            reported.as_deref(),
            Some(arn),
            "case {case:?}: expected the stored appIntegrationArn {arn:?}, got {reported:?} in {}",
            read_back.body
        );
    }
}

/// A create whose `appIntegrationArn` satisfies the modelled shape but names a
/// DataIntegration the owning service does not hold is refused — with the modelled
/// `ValidationException`, HTTP 400 and this endpoint's own sentence — and stores nothing.
#[tokio::test]
async fn a_source_the_owning_service_does_not_hold_is_refused() {
    let emulator = Emulator::new();

    // One integration that service really holds, so every row below differs from a served
    // reference in exactly the thing under test: what the ARN names.
    let held = emulator.data_integration("kb-source-held").await;
    let held_id = held
        .rsplit('/')
        .next()
        .expect("the ARN ends in the id AppIntegrations minted")
        .to_string();
    // ... and one it held until its own delete removed it.
    let removed = emulator.data_integration("kb-source-removed").await;
    data_integrations::delete(&emulator.router, REGION, &removed).await;

    // Rows differ along what the rule generalises over: an id never minted, the held id in
    // another account, Region, partition, vendor or resource type, an id this account held
    // until it was deleted, and the knowledge-base type the create names. Every ARN
    // satisfies the modelled `GenericArn` pattern
    // (`^arn:[a-z-]+?:[a-z-]+?:[a-z0-9-]*?:([0-9]{12})?:[a-zA-Z0-9-:/]+$`), so the shape
    // layer passes each of them through to the handler.
    let account = engine::EMULATOR_ACCOUNT_ID;
    let cases: Vec<(&str, String, &str, Option<Vec<&str>>)> = vec![
        (
            "an id no create minted",
            format!("arn:aws:app-integrations:{REGION}:{account}:data-integration/11111111-2222-3333-4444-555555555555"),
            "EXTERNAL",
            None,
        ),
        ("a deleted integration's ARN", removed.clone(), "EXTERNAL", None),
        (
            "the held id in another account",
            format!("arn:aws:app-integrations:{REGION}:123456789012:data-integration/{held_id}"),
            "EXTERNAL",
            None,
        ),
        (
            "the held id in another Region",
            format!("arn:aws:app-integrations:us-east-1:{account}:data-integration/{held_id}"),
            "EXTERNAL",
            None,
        ),
        (
            "the held id in another partition",
            format!("arn:aws-us-gov:app-integrations:{REGION}:{account}:data-integration/{held_id}"),
            "EXTERNAL",
            None,
        ),
        (
            "the held id under another vendor",
            format!("arn:aws:wisdom:{REGION}:{account}:data-integration/{held_id}"),
            "EXTERNAL",
            None,
        ),
        (
            "the held id under another resource type",
            format!("arn:aws:app-integrations:{REGION}:{account}:event-integration/{held_id}"),
            "EXTERNAL",
            None,
        ),
        (
            "a dangling id with objectFields alongside it",
            format!("arn:aws:app-integrations:{REGION}:{account}:data-integration/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
            "EXTERNAL",
            Some(vec!["Id", "Name"]),
        ),
        (
            // The source is resolved because the CALLER named it, whatever type the
            // knowledge base is: a type that needs no source still names one here.
            "a dangling id on a knowledge base of another type",
            format!("arn:aws:app-integrations:{REGION}:{account}:data-integration/bbbbbbbb-cccc-dddd-eeee-ffffffffffff"),
            "CUSTOM",
            None,
        ),
    ];

    let before = emulator.knowledge_base_count().await;
    for (index, (case, arn, kind, object_fields)) in cases.into_iter().enumerate() {
        let source = app_integrations_source(&arn, object_fields);
        let refused = emulator
            .create_knowledge_base(&format!("kb-dangling-{index}"), kind, Some(source))
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 for {arn:?}, got {} with {}",
            refused.status, refused.body
        );
        assert!(
            refused.error_type.contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {:?} with {}",
            refused.error_type,
            refused.body
        );
        let message = refused.message();
        assert_eq!(
            message.as_deref(),
            Some(MESSAGE_DATA_INTEGRATION_DOES_NOT_EXIST),
            "case {case:?}: expected the fixed sentence (the ARN is not echoed), got \
             {message:?}"
        );
        assert!(
            !refused
                .body
                .to_string()
                .contains(arn.split(':').next_back().unwrap_or_default()),
            "case {case:?}: the refusal states fixed text only, got {}",
            refused.body
        );
    }
    let after = emulator.knowledge_base_count().await;
    assert_eq!(
        after, before,
        "case {:?}: expected no knowledge base to be stored for a refused create, got \
         {before} before and {after} after",
        "every dangling reference"
    );
}

/// A source that names no resource of another service — the managed web crawler — and a
/// create that names no source at all are not held to this rule: there is nothing to
/// resolve, so each is served whatever Amazon AppIntegrations holds.
#[tokio::test]
async fn a_source_naming_no_other_services_resource_resolves_nothing() {
    let emulator = Emulator::new();

    let cases: Vec<(&str, &str, Option<Value>)> = vec![
        ("a managed web-crawler source", "MANAGED", Some(managed_source())),
        ("a create carrying no source at all", "CUSTOM", None),
        ("a quick-response knowledge base", "QUICK_RESPONSES", None),
    ];

    for (index, (case, kind, source)) in cases.into_iter().enumerate() {
        let created = emulator
            .create_knowledge_base(&format!("kb-unsourced-{index}"), kind, source)
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 for a create with nothing to resolve, got {} \
             with {}",
            created.status, created.body
        );
        let reported =
            created.string("/knowledgeBase/sourceConfiguration/appIntegrations/appIntegrationArn");
        assert_eq!(
            reported, None,
            "case {case:?}: expected no appIntegrations source to be reported, got \
             {reported:?}"
        );
    }
}
