// SPDX-License-Identifier: CC0-1.0

//! The TAGS of a data-integration flow, driven end to end over the wire (restJson1 through
//! the same `MultiServiceRouter` the emulator's front door uses), so every assertion is
//! about what a client observes.
//!
//! RULE under test: a resource of this service whose create accepts `tags` is one the
//! tagging operations address by the ARN this service mints for that KIND of resource — a
//! flow's resource portion extends its instance's along the path segments its own
//! operations' URIs use (`instance/<instanceId>/data-integration-flows/<name>`), as
//! `TagResource` documents a "data flow" to be one of the resources a caller tags — so the
//! tags a create persisted are exactly the ones `ListTagsForResource` reports for that ARN,
//! `TagResource` merges into and `UntagResource` takes off, each resource's tags independent
//! of every other's, and an ARN of that form is refused as a read of the flow itself is: the
//! instance it names is authorized first, then the flow is looked up.
//!
//! `DataIntegrationFlow` carries no `tags` member
//! (`smithy_query(query="shape", shape="DataIntegrationFlow", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`),
//! so the tagging operations are the only place a flow's tags are reported — which is what
//! these cases read them through.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The canonical account id every ARN this emulator mints carries
/// (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// How a flow call refuses a name the addressed instance holds no flow under, written out
/// HERE rather than read from the crate so a drift in the service's wording fails this
/// suite instead of travelling with it: the fixed text with the flow name and the instance
/// id from the request.
fn flow_not_found_sentence(name: &str, instance_id: &str) -> String {
    format!("Flow {name} does not exist in instance {instance_id}")
}

/// How the gateway refuses a tagging call whose `resourceArn` names no resource of an
/// instance of the calling account: that step is taken before the resource is looked up, so
/// such a call is an authorization failure rather than the resource's own not-found — and
/// the ARN-addressed routes name the `resourceArn` in it, not the instance. Written
/// out here for the same reason as the sentence above.
fn resource_authorization_failure(resource_arn: &str) -> String {
    format!(
        "Authorization Failed (Public). The resourceArn {resource_arn} does not exist, or does \
         not belong to the account {ACCOUNT}"
    )
}

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise operation behaviour, not request signing.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request signed for [`REGION`] and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scn/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.{REGION}.amazonaws.com{path}"))
            .header("host", format!("scn.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self, case: &str) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: CreateInstance carried no instanceId: {body}")
            })
            .to_string()
    }

    /// A namespace of `instance_id`, created through `CreateDataLakeNamespace`.
    async fn given_namespace(&self, case: &str, instance_id: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!("/api/datalake/instance/{instance_id}/namespaces/{name}"),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateDataLakeNamespace expected 200, got {status} with {body}"
        );
    }

    /// A dataset of `instance_id`'s `namespace`, created through `CreateDataLakeDataset`.
    async fn given_dataset(&self, case: &str, instance_id: &str, namespace: &str, name: &str) {
        let (status, body) = self
            .send(
                "PUT",
                &format!(
                    "/api/datalake/instance/{instance_id}/namespaces/{namespace}/datasets/{name}"
                ),
                Some(json!({
                    "schema": {
                        "name": "Shipment",
                        "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
                    },
                })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateDataLakeDataset expected 200, got {status} with {body}"
        );
    }

    /// `CreateDataIntegrationFlow` for one (instance, name) pair, carrying `tags` when the
    /// case names any at all.
    async fn create_flow(
        &self,
        instance_id: &str,
        name: &str,
        tags: Option<Value>,
    ) -> (u16, Value) {
        let mut request = minimal_flow_request();
        if let Some(tags) = tags {
            request["tags"] = tags;
        }
        self.send("PUT", &flow_path(instance_id, name), Some(request))
            .await
    }

    /// A flow of `instance_id`, asserted to be created.
    async fn given_flow(&self, case: &str, instance_id: &str, name: &str, tags: Option<Value>) {
        let (status, body) = self.create_flow(instance_id, name, tags).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `GetDataIntegrationFlow` for one (instance, name) pair.
    async fn get_flow(&self, instance_id: &str, name: &str) -> (u16, Value) {
        self.send("GET", &flow_path(instance_id, name), None).await
    }

    /// `DeleteDataIntegrationFlow` for one (instance, name) pair.
    async fn delete_flow(&self, case: &str, instance_id: &str, name: &str) {
        let (status, body) = self
            .send("DELETE", &flow_path(instance_id, name), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteDataIntegrationFlow expected 200, got {status} with {body}"
        );
    }

    /// `ListTagsForResource` for `resource_arn`.
    async fn list_tags(&self, resource_arn: &str) -> (u16, Value) {
        self.send("GET", &format!("/api/tags/{}", encoded(resource_arn)), None)
            .await
    }

    /// `TagResource` for `resource_arn`.
    async fn tag(&self, resource_arn: &str, tags: Value) -> (u16, Value) {
        self.send(
            "POST",
            &format!("/api/tags/{}", encoded(resource_arn)),
            Some(json!({ "tags": tags })),
        )
        .await
    }

    /// `UntagResource` for `resource_arn`.
    ///
    /// `tagKeys` is an `@httpQuery("tagKeys")` list
    /// (`smithy_query(query="operation", operation="UntagResource", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`),
    /// so every key travels as its own `tagKeys=` parameter of the DELETE.
    async fn untag(&self, resource_arn: &str, tag_keys: &[String]) -> (u16, Value) {
        let query: Vec<String> = tag_keys
            .iter()
            .map(|key| format!("tagKeys={}", query_encoded(key)))
            .collect();
        let mut path = format!("/api/tags/{}", encoded(resource_arn));
        if !query.is_empty() {
            path.push('?');
            path.push_str(&query.join("&"));
        }
        self.send("DELETE", &path, None).await
    }

    /// The tags `ListTagsForResource` reports for `resource_arn`, asserting the 200.
    async fn tags_of(&self, case: &str, resource_arn: &str) -> BTreeMap<String, String> {
        let (status, body) = self.list_tags(resource_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListTagsForResource expected 200, got {status} with {body}"
        );
        let tags = body
            .get("tags")
            .and_then(Value::as_object)
            .unwrap_or_else(|| panic!("case {case:?}: the answer carries no `tags` map: {body}"));
        tags.iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value
                        .as_str()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: a tag value is not a string: {value}")
                        })
                        .to_string(),
                )
            })
            .collect()
    }
}

/// The URI every flow operation is addressed at, as the model's `http` trait spells it.
fn flow_path(instance_id: &str, name: &str) -> String {
    format!("/api/data-integration/instance/{instance_id}/data-integration-flows/{name}")
}

/// The smallest create body the model admits: one S3 source, no transformation, an S3
/// target. The pipeline is beside the point here — what each case varies is the `tags`.
fn minimal_flow_request() -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "orders",
            "s3Source": { "bucketName": "supply-landing", "prefix": "orders/" },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "S3",
            "s3Target": { "bucketName": "supply-exports", "prefix": "orders/" },
        },
    })
}

/// An ARN as ONE URI path segment: `{resourceArn}` is a non-greedy `@httpLabel`, so the
/// `:` and `/` of an ARN travel as `%3A` and `%2F` and the whole ARN stays one segment.
fn encoded(arn: &str) -> String {
    arn.replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// One query-parameter VALUE, encoded the way an SDK encodes a query value.
fn query_encoded(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// The ARN of one instance, as this service mints it.
fn instance_arn(instance_id: &str) -> String {
    format!("arn:aws:scn:{REGION}:{ACCOUNT}:instance/{instance_id}")
}

/// The ARN of one data-integration flow: the instance's resource portion extended along the
/// path segments the flow operations' URIs use.
fn flow_arn(instance_id: &str, name: &str) -> String {
    format!("{}/data-integration-flows/{name}", instance_arn(instance_id))
}

/// The same flow, in the OTHER form `AscResourceArn`'s pattern admits — the one its
/// optional `:(region):(account):instance` group leaves out.
fn account_less_flow_arn(instance_id: &str, name: &str) -> String {
    format!("arn:aws:scn/{instance_id}/data-integration-flows/{name}")
}

/// The error code a refusal envelope carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a refusal envelope carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// A tag map as the comparison form the reads are asserted against.
fn expected(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// One create whose tags a read must report back: the case's name, the flow it creates,
/// the `tags` the request carries (`None` for a request with no such member) and the tags
/// the read must then report.
struct CreateRow {
    case: &'static str,
    flow: String,
    sent: Option<Value>,
    want: BTreeMap<String, String>,
}

/// RULE: the tags `CreateDataIntegrationFlow` persisted are the ones `ListTagsForResource`
/// reports for the flow's ARN — whatever the request carried, and in either form the
/// modelled ARN admits.
///
/// Rows differ along what the rule generalises over: whether the create carried a `tags`
/// member at all, how many tags it carried (none, one, several, and the most the modelled
/// `TagMap` admits — `@length(min: 0, max: 200)` from
/// `smithy_query(query="shape", shape="TagMap", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`),
/// the FORM of the keys and values (at both published bounds of `TagKey`'s length
/// `min: 1, max: 128`, carrying the separators a URI gives meaning to, and empty), and the
/// form of the flow NAME the ARN spells, at both bounds of `DataIntegrationFlowName`'s
/// length (`min: 1, max: 256`).
#[tokio::test]
async fn a_flow_create_persists_tags_the_tag_read_reports() {
    let emulator = Emulator::new();
    let instance_id = emulator.given_instance("flow tags").await;

    let longest_key = "K".repeat(128);
    let bound_keys: BTreeMap<String, String> = BTreeMap::from([
        ("k".to_string(), "shortest".to_string()),
        (longest_key.clone(), "longest".to_string()),
    ]);
    let many: BTreeMap<String, String> = (0..200)
        .map(|index| (format!("key-{index:03}"), format!("value-{index:03}")))
        .collect();

    let rows = vec![
        CreateRow {
            case: "no tags member at all",
            flow: "untagged-flow".to_string(),
            sent: None,
            want: BTreeMap::new(),
        },
        CreateRow {
            case: "an empty tag map",
            flow: "empty-tagged-flow".to_string(),
            sent: Some(json!({})),
            want: BTreeMap::new(),
        },
        CreateRow {
            case: "one tag",
            flow: "one-tag-flow".to_string(),
            sent: Some(json!({ "team": "supply" })),
            want: expected(&[("team", "supply")]),
        },
        CreateRow {
            case: "several tags, one value empty and one carrying URI separators",
            flow: "many-tag-flow".to_string(),
            sent: Some(json!({
                "team": "supply",
                "tier": "",
                "cost:center/sub&unit": "17",
                "owner name": "supply chain",
            })),
            want: expected(&[
                ("team", "supply"),
                ("tier", ""),
                ("cost:center/sub&unit", "17"),
                ("owner name", "supply chain"),
            ]),
        },
        CreateRow {
            case: "keys at both published bounds of TagKey's length",
            flow: "bound-key-flow".to_string(),
            sent: Some(json!(bound_keys.clone())),
            want: bound_keys.clone(),
        },
        CreateRow {
            case: "the most tags one request admits",
            flow: "max-tag-flow".to_string(),
            sent: Some(json!(many.clone())),
            want: many.clone(),
        },
        CreateRow {
            case: "the shortest flow name the model admits",
            flow: "a".to_string(),
            sent: Some(json!({ "team": "supply" })),
            want: expected(&[("team", "supply")]),
        },
        CreateRow {
            case: "the longest flow name the model admits",
            flow: "f".repeat(256),
            sent: Some(json!({ "team": "supply" })),
            want: expected(&[("team", "supply")]),
        },
    ];

    for CreateRow {
        case,
        flow: name,
        sent,
        want,
    } in rows
    {
        emulator.given_flow(case, &instance_id, &name, sent).await;

        for (form, arn) in [
            ("the minted ARN", flow_arn(&instance_id, &name)),
            (
                "the account-less ARN form",
                account_less_flow_arn(&instance_id, &name),
            ),
        ] {
            let reported = emulator.tags_of(case, &arn).await;
            assert_eq!(
                reported, want,
                "case {case:?} ({form}): expected the tags the create persisted {want:?}, got \
                 {reported:?}"
            );
        }

        // The flow itself reports no tags: `DataIntegrationFlow` has no such member, which
        // is why the tagging operations above are where they are read.
        let (status, body) = emulator.get_flow(&instance_id, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetDataIntegrationFlow expected 200, got {status} with {body}"
        );
        assert!(
            body["flow"].get("tags").is_none(),
            "case {case:?}: the flow shape carries no tags member, got {body}"
        );
    }
}

/// RULE: a tag write merges into the tags the flow its ARN names already carries and a
/// removal takes off exactly the keys it names, each flow's tags independent of every other
/// resource's — so what a read reports is what the writes left on THAT record.
#[tokio::test]
async fn a_flows_tags_are_written_and_removed_through_the_tagging_operations() {
    let emulator = Emulator::new();
    let case = "flow tag writes";
    let instance_id = emulator.given_instance(case).await;
    let other_instance = emulator.given_instance("the other instance").await;
    emulator.given_namespace(case, &instance_id, "orders").await;
    emulator
        .given_dataset(case, &instance_id, "default", "shipments")
        .await;
    // Three flows: the one under test, a second flow of the same instance, and a flow of
    // ANOTHER instance holding the same name — each a record of its own.
    emulator
        .given_flow(case, &instance_id, "orders-flow", Some(json!({ "team": "supply" })))
        .await;
    emulator
        .given_flow(case, &instance_id, "returns-flow", None)
        .await;
    emulator
        .given_flow(case, &other_instance, "orders-flow", None)
        .await;

    let arn = flow_arn(&instance_id, "orders-flow");
    let neighbours = [
        ("the instance itself", instance_arn(&instance_id)),
        (
            "a data lake namespace",
            format!("{}/namespaces/orders", instance_arn(&instance_id)),
        ),
        (
            "a data lake dataset",
            format!(
                "{}/namespaces/default/datasets/shipments",
                instance_arn(&instance_id)
            ),
        ),
        (
            "another flow of the same instance",
            flow_arn(&instance_id, "returns-flow"),
        ),
        (
            "a flow of another instance with the same name",
            flow_arn(&other_instance, "orders-flow"),
        ),
    ];

    // A write ADDS the keys it carries, REPLACES the value of one the record already holds,
    // and leaves the rest alone.
    let (status, body) = emulator
        .tag(&arn, json!({ "tier": "dev", "team": "logistics" }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: TagResource expected 200, got {status} with {body}"
    );
    assert_eq!(
        emulator.tags_of(case, &arn).await,
        expected(&[("team", "logistics"), ("tier", "dev")]),
        "case {case:?}: a write must merge into the tags the create persisted"
    );

    // An empty write names no key to add or replace, so it changes nothing.
    let (status, body) = emulator.tag(&arn, json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: an empty TagResource expected 200, got {status} with {body}"
    );
    assert_eq!(
        emulator.tags_of(case, &arn).await,
        expected(&[("team", "logistics"), ("tier", "dev")]),
        "case {case:?}: an empty write must leave every stored tag alone"
    );

    // A removal takes off the keys it NAMES; a key the record does not carry takes nothing
    // off and is still a success.
    for (row, keys, want) in [
        (
            "one key of several",
            vec!["tier".to_string()],
            expected(&[("team", "logistics")]),
        ),
        (
            "a key the flow does not carry",
            vec!["never-written".to_string()],
            expected(&[("team", "logistics")]),
        ),
        (
            "every key that is left",
            vec!["team".to_string()],
            BTreeMap::new(),
        ),
    ] {
        let (status, body) = emulator.untag(&arn, &keys).await;
        assert_eq!(
            status, 200,
            "case {row:?}: UntagResource expected 200, got {status} with {body}"
        );
        let reported = emulator.tags_of(row, &arn).await;
        assert_eq!(
            reported, want,
            "case {row:?}: expected the tags the removal did not name {want:?}, got {reported:?}"
        );
    }

    // No write above reached any other resource: each holds exactly what its own create
    // persisted, which for all of these is nothing.
    for (neighbour, neighbour_arn) in &neighbours {
        let reported = emulator.tags_of(neighbour, neighbour_arn).await;
        assert!(
            reported.is_empty(),
            "case {neighbour:?}: a flow's tag write must not reach another resource, got \
             {reported:?}"
        );
    }

    // And a write to a neighbour stays there.
    let (status, body) = emulator
        .tag(
            &flow_arn(&instance_id, "returns-flow"),
            json!({ "only": "here" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case \"independence\": TagResource expected 200, got {status} with {body}"
    );
    assert!(
        emulator.tags_of("independence", &arn).await.is_empty(),
        "case \"independence\": another flow's tag must not appear on this one"
    );
}

/// One refused tag call: the ARN it addresses and the refusal every tagging operation must
/// answer it with.
struct RefusalRow {
    case: &'static str,
    arn: String,
    status: u16,
    code: &'static str,
    sentence: String,
}

/// RULE: a flow ARN is read exactly as the flow routes read their labels — the instance it
/// names is authorized first, so an ARN naming a resource inside an instance this account
/// does not hold is the authorization failure (403), and only then is the flow looked up, so
/// a flow ARN of an authorized instance that holds no such flow is a
/// `ResourceNotFoundException` (404) carrying the sentence this service answers a read of a
/// flow with. An ARN whose resource portion names no resource kind this service mints, or
/// one of another account, names no resource of this account either, so it is that same
/// authorization failure. Nothing is stored against any of
/// them.
#[tokio::test]
async fn an_arn_naming_no_stored_flow_is_refused() {
    let emulator = Emulator::new();
    let case = "flow tag not-found";
    let instance_id = emulator.given_instance(case).await;
    let absent_instance = "00000000-0000-4000-8000-000000000000";
    emulator
        .given_flow(case, &instance_id, "orders-flow", Some(json!({ "team": "supply" })))
        .await;

    // A flow a delete has removed is a flow the instance holds no record of, tags included.
    emulator
        .given_flow(case, &instance_id, "gone-flow", Some(json!({ "team": "supply" })))
        .await;
    emulator.delete_flow(case, &instance_id, "gone-flow").await;

    // Rows differ along WHICH part of the ARN names nothing: the flow name, the instance the
    // flow form names, the account, and a resource portion of no kind at all.
    let other_account_arn = format!(
        "arn:aws:scn:{REGION}:123456789012:instance/{instance_id}/data-integration-flows/\
         orders-flow"
    );
    let unminted_kind_arn = format!(
        "{}/data-integration-flows/orders-flow/executions",
        instance_arn(&instance_id)
    );
    let absent_instance_arn = flow_arn(absent_instance, "orders-flow");
    let rows = vec![
        RefusalRow {
            case: "a flow that was never created",
            arn: flow_arn(&instance_id, "never-created"),
            status: 404,
            code: "ResourceNotFoundException",
            sentence: flow_not_found_sentence("never-created", &instance_id),
        },
        RefusalRow {
            case: "a flow a delete removed",
            arn: flow_arn(&instance_id, "gone-flow"),
            status: 404,
            code: "ResourceNotFoundException",
            sentence: flow_not_found_sentence("gone-flow", &instance_id),
        },
        RefusalRow {
            case: "a flow of an instance no store holds",
            sentence: resource_authorization_failure(&absent_instance_arn),
            arn: absent_instance_arn,
            status: 403,
            code: "AccessDeniedException",
        },
        RefusalRow {
            case: "a flow ARN of another account",
            sentence: resource_authorization_failure(&other_account_arn),
            arn: other_account_arn,
            status: 403,
            code: "AccessDeniedException",
        },
        RefusalRow {
            case: "a resource portion of no kind this service mints",
            sentence: resource_authorization_failure(&unminted_kind_arn),
            arn: unminted_kind_arn,
            status: 403,
            code: "AccessDeniedException",
        },
    ];

    for RefusalRow {
        case: row,
        arn,
        status: want_status,
        code,
        sentence,
    } in rows
    {
        for (what, status, body) in [
            (
                "TagResource",
                emulator.tag(&arn, json!({ "team": "x" })).await,
            ),
            ("ListTagsForResource", emulator.list_tags(&arn).await),
            (
                "UntagResource",
                emulator.untag(&arn, &["team".to_string()]).await,
            ),
        ]
        .map(|(what, (status, body))| (what, status, body))
        {
            assert_eq!(
                (status, error_code(&body).as_str()),
                (want_status, code),
                "case {row:?}: {what} expected {want_status} {code}, got {status} with {body}"
            );
            assert_eq!(
                error_message(&body),
                sentence,
                "case {row:?}: {what} must carry this service's refusal sentence, got {body}"
            );
        }
    }

    // The live flow is untouched by every refused call above, and the removed flow's name is
    // free to be created again — with the tags the new create carries, not the old ones.
    assert_eq!(
        emulator.tags_of("the live flow", &flow_arn(&instance_id, "orders-flow")).await,
        expected(&[("team", "supply")]),
        "case \"the live flow\": a refused tag call must persist nothing"
    );
    emulator
        .given_flow(case, &instance_id, "gone-flow", None)
        .await;
    assert!(
        emulator
            .tags_of("a recreated flow", &flow_arn(&instance_id, "gone-flow"))
            .await
            .is_empty(),
        "case \"a recreated flow\": the tags of the removed flow must not come back"
    );
}
