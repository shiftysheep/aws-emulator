// SPDX-License-Identifier: CC0-1.0

//! The tools a gateway advertises for an OPENAPI-SCHEMA target whose document is HELD AS AN
//! AMAZON S3 OBJECT rather than carried in the request.
//!
//! THE RULE under test, one level above either spelling: the api schema definition an MCP
//! OpenAPI-schema target is configured with is READ from wherever the configuration holds it
//! — carried inline, or stored as the object its `s3.uri` names — and the operations that
//! definition declares are the tools the gateway advertises, so one definition advertises the
//! same tools whichever way its location was spelled. An address the object store serves
//! nothing from declares no tool, because nothing was read from it.
//!
//! This suite mounts object storage beside the control plane on ONE engine, which is what the
//! assembled emulator does, and stages every document through object storage's OWN front
//! door, so the document a gateway projects from is object storage's object and not a fixture
//! this test handed the control plane. Every assertion goes through
//! [`MultiServiceRouter::dispatch`] on the URL `GetGateway` published, the path the emulator
//! serves production traffic on.
//!
//! Sources: `smithy_query(query="shape", shape="ApiSchemaConfiguration,S3Configuration")` for
//! the two spellings of a schema's location (`inlinePayload`, and `s3` carrying `uri` and
//! `bucketOwnerAccountId`), `smithy_query(query="doc", shape="McpTargetConfiguration",
//! member="openApiSchema")` for what the member is ("the OpenAPI schema for the Model Context
//! Protocol target. This schema defines the API structure of the target"), and
//! `smithy_query(query="shape", shape="TargetName")` for the target name's grammar
//! (`^([0-9a-zA-Z][-]?){1,100}$`).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::{
    state, EmulatedService,
};

use crate::gateway_mcp_endpoint::{mcp_message, split_url};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries (`engine::mock_account_id`), which is also the
/// bucket owner a configuration names.
const ACCOUNT: &str = "000000000000";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The MCP protocol revision the recorded client declares in `MCP-Protocol-Version`.
const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// The separator a gateway qualifies an aggregated tool name with.
const SEPARATOR: &str = "___";

/// The bucket every stored schema of this suite lives in.
const SCHEMA_BUCKET: &str = "agentcore-schemas";

/// This emulator: the control plane with object storage mounted beside it on one engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn assembled() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        Self { router, engine }
    }

    /// A SigV4 `Authorization` header for `signing_name` in [`REGION`].
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/aws4_request, \
             SignedHeaders=host, Signature=abc"
        )
    }

    /// One control-plane call.
    async fn control(&self, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", Self::authorization("bedrock-agentcore"))
            .header(
                "host",
                format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
            );
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, mcp_message(response.body()))
    }

    /// One path-style request to object storage's own front door: the bucket and the key stand
    /// in the URI and the body is the object's bytes.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> u16 {
        let request = http::Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", Self::authorization("s3"))
            .body(Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        self.router.dispatch(request).await.status().as_u16()
    }

    /// Create [`SCHEMA_BUCKET`], so an address naming it resolves to a bucket object storage
    /// holds.
    async fn put_bucket(&self) {
        let created = self
            .s3(
                "PUT",
                &format!("/{SCHEMA_BUCKET}"),
                format!(
                    "<CreateBucketConfiguration \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                     <LocationConstraint>{REGION}</LocationConstraint>\
                     </CreateBucketConfiguration>"
                )
                .as_bytes(),
            )
            .await;
        assert!(
            created == 200 || created == 409,
            "seeding s3://{SCHEMA_BUCKET}: expected 200 or 409 from CreateBucket, got {created}"
        );
    }

    /// Store `body` at `key` of [`SCHEMA_BUCKET`], creating the bucket first.
    async fn put_object(&self, key: &str, body: &[u8]) {
        self.put_bucket().await;
        let stored = self.s3("PUT", &format!("/{SCHEMA_BUCKET}/{key}"), body).await;
        assert_eq!(
            stored, 200,
            "seeding s3://{SCHEMA_BUCKET}/{key}: expected 200 from PutObject, got {stored}"
        );
    }

    /// Remove the object at `key`, so the address a target still names serves nothing.
    async fn delete_object(&self, key: &str) {
        let deleted = self.s3("DELETE", &format!("/{SCHEMA_BUCKET}/{key}"), &[]).await;
        assert_eq!(
            deleted, 204,
            "removing s3://{SCHEMA_BUCKET}/{key}: expected 204 from DeleteObject, got {deleted}"
        );
    }

    /// Make every clock-owed `CREATING` -> `READY` transition fall due, so the next request
    /// materialises `READY` without this suite waiting out the settle span on the wall clock.
    ///
    /// Writes only the due instant the emulator itself stores: the transition is still applied
    /// by the next request that reads the store, exactly as in production.
    fn settle_now(&self) {
        let store = self
            .engine
            .state::<state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState>(
            );
        let mut store = store.lock();
        let past = SystemTime::now() - Duration::from_millis(1);
        for gateway in store.gateways.values_mut() {
            gateway.settles_at = past;
            for target in gateway.targets.values_mut() {
                target.settles_at = past;
            }
        }
    }

    /// One signed JSON-RPC call to a gateway's published MCP endpoint, driven the way a client
    /// holding that URL drives it.
    async fn jsonrpc(&self, case: &str, url: &str, message: &Value) -> (u16, Value) {
        let (host, path) = split_url(case, url);
        let request = http::Request::builder()
            .method("POST")
            .uri(path)
            .header("host", host)
            .header("authorization", Self::authorization("bedrock-agentcore"))
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .header("mcp-protocol-version", MCP_PROTOCOL_VERSION)
            .body(Bytes::from(message.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, mcp_message(response.body()))
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Create an MCP gateway authorized by IAM, settle it, and hand back its `gatewayId`.
async fn create_gateway(emulator: &Emulator, case: &str, name: &str) -> String {
    let body = json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "authorizerType": "AWS_IAM",
        "protocolType": "MCP",
    });
    let (status, created) = emulator
        .control("POST", "/gateways/", Some(&body))
        .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    emulator.settle_now();
    text(&created, "gatewayId")
}

/// Create a target carrying `schema` as its `mcp.openApiSchema`, assert it was accepted, and
/// hand back its `targetId`.
async fn create_target(
    emulator: &Emulator,
    case: &str,
    gateway_id: &str,
    name: &str,
    schema: &Value,
) -> String {
    let body = json!({
        "name": name,
        "targetConfiguration": {"mcp": {"openApiSchema": schema}},
        "credentialProviderConfigurations": [{"credentialProviderType": "GATEWAY_IAM_ROLE"}],
    });
    let (status, created) = emulator
        .control(
            "POST",
            &format!("/gateways/{gateway_id}/targets/"),
            Some(&body),
        )
        .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected HTTP 202 from CreateGatewayTarget, got {status} ({created})"
    );
    text(&created, "targetId")
}

/// Assert `GetGatewayTarget` reports the target as `READY`, so a listing asserted after it
/// cannot be excused as a target still coming up.
async fn assert_target_ready(emulator: &Emulator, case: &str, gateway_id: &str, target_id: &str) {
    let (status, fetched) = emulator
        .control(
            "GET",
            &format!("/gateways/{gateway_id}/targets/{target_id}/"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetGatewayTarget, got {status} ({fetched})"
    );
    assert_eq!(
        text(&fetched, "status"),
        "READY",
        "case {case:?}: expected a READY target, got {fetched}"
    );
}

/// The `gatewayUrl` `GetGateway` reports for a `READY` gateway.
async fn published_url(emulator: &Emulator, case: &str, gateway_id: &str) -> String {
    let (status, fetched) = emulator
        .control("GET", &format!("/gateways/{gateway_id}/"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetGateway, got {status} ({fetched})"
    );
    assert_eq!(
        text(&fetched, "status"),
        "READY",
        "case {case:?}: expected a READY gateway, got {fetched}"
    );
    text(&fetched, "gatewayUrl")
}

/// The names the gateway at `url` advertises over `tools/list`, sorted.
async fn advertised_names(emulator: &Emulator, case: &str, url: &str) -> Vec<String> {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}});
    let (status, answer) = emulator.jsonrpc(case, url, &message).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the published endpoint to serve tools/list, got {status} \
         ({answer})"
    );
    let mut names: Vec<String> = answer
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .map(|tools| tools.iter().map(|tool| text(tool, "name")).collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// The property names one advertised tool declares in its `inputSchema`, sorted.
async fn advertised_properties(
    emulator: &Emulator,
    case: &str,
    url: &str,
    tool_name: &str,
) -> Vec<String> {
    let message = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}});
    let (_, answer) = emulator.jsonrpc(case, url, &message).await;
    let tools = answer
        .pointer("/result/tools")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let found = tools.iter().find(|tool| text(tool, "name") == tool_name);
    let Some(tool) = found else {
        panic!("case {case:?}: expected {tool_name:?} to be advertised, got {tools:?}");
    };
    let mut names: Vec<String> = tool
        .pointer("/inputSchema/properties")
        .and_then(Value::as_object)
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default();
    names.sort();
    names
}

/// One row of the stored-document table: the case, the object key the document is stored at,
/// the document AS WRITTEN (the bytes staged in object storage, which is also the inline
/// payload the twin target carries), and the `operationId`s it declares.
struct StoredRow {
    case: &'static str,
    key: &'static str,
    /// Whether the configuration names the bucket's owner beside the URI, which the member
    /// carries optionally.
    names_bucket_owner: bool,
    document: String,
    operation_ids: &'static [&'static str],
}

/// An OpenAPI 3.0.3 document declaring one `GET` operation per entry of `operations`, each at
/// its own path.
fn document(operations: &[(&str, &str)]) -> String {
    let mut paths = serde_json::Map::new();
    for (path, operation_id) in operations {
        paths.insert(
            (*path).to_string(),
            json!({"get": {"operationId": operation_id}}),
        );
    }
    json!({
        "openapi": "3.0.3",
        "info": {"title": "catalog", "version": "1.0.0"},
        "paths": Value::Object(paths),
    })
    .to_string()
}

/// The documents one gateway's targets hold, each staged in object storage.
///
/// The rows differ along what the rule generalises over: how many operations one document
/// declares, the spelling the stored document is written in (JSON, and the YAML of which JSON
/// is a subset), where under the bucket the object stands (a nested key and a key at the
/// bucket root), whether the configuration names the bucket's owner, and an operation
/// declaring parameters rather than none. The second row is the recorded case's own shape.
fn stored_table() -> Vec<StoredRow> {
    vec![
        StoredRow {
            case: "a document declaring one operation",
            key: "schemas/one.json",
            names_bucket_owner: false,
            document: document(&[("/items", "listItems")]),
            operation_ids: &["listItems"],
        },
        StoredRow {
            case: "a document declaring two operations under two paths",
            key: "schemas/catalog.json",
            names_bucket_owner: true,
            document: document(&[("/items", "listItems"), ("/items/{itemId}", "getItem")]),
            operation_ids: &["getItem", "listItems"],
        },
        StoredRow {
            case: "an object at the bucket root",
            key: "root.json",
            names_bucket_owner: false,
            document: document(&[("/ping", "ping")]),
            operation_ids: &["ping"],
        },
        StoredRow {
            case: "the YAML spelling of a document",
            key: "schemas/catalog.yaml",
            names_bucket_owner: false,
            document: "\
openapi: 3.0.3
info:
  title: catalog
  version: '1.0.0'
paths:
  /items:
    get:
      operationId: listItems
      parameters:
        - name: limit
          in: query
          schema:
            type: integer
"
            .to_string(),
            operation_ids: &["listItems"],
        },
    ]
}

/// The `s3` spelling of a schema's location: the object's `s3://` URI, and the bucket's owner
/// where the row names one.
fn stored_schema(key: &str, names_bucket_owner: bool) -> Value {
    let mut s3 = json!({"uri": format!("s3://{SCHEMA_BUCKET}/{key}")});
    if names_bucket_owner {
        s3["bucketOwnerAccountId"] = json!(ACCOUNT);
    }
    json!({"s3": s3})
}

/// RULE: the operations an api schema definition declares are advertised whichever spelling of
/// the definition's location the target carries — so a target naming the object the document is
/// stored as advertises exactly what a target carrying the same document inline advertises.
#[tokio::test]
async fn a_stored_openapi_document_declares_the_tools_an_inline_one_declares() {
    let emulator = Emulator::assembled();
    let case = "stored openapi documents advertise their operations";
    let gateway_id = create_gateway(&emulator, case, "catalog-gw").await;

    let table = stored_table();
    let mut expected: Vec<String> = Vec::new();
    for (index, row) in table.iter().enumerate() {
        emulator.put_object(row.key, row.document.as_bytes()).await;
        // One target per spelling of the SAME definition's location, side by side on one
        // gateway: the stored object, and the identical document carried in the request.
        let stored_name = format!("stored{index}");
        let inline_name = format!("inline{index}");
        let stored_id = create_target(
            &emulator,
            row.case,
            &gateway_id,
            &stored_name,
            &stored_schema(row.key, row.names_bucket_owner),
        )
        .await;
        create_target(
            &emulator,
            row.case,
            &gateway_id,
            &inline_name,
            &json!({"inlinePayload": row.document}),
        )
        .await;
        emulator.settle_now();
        assert_target_ready(&emulator, row.case, &gateway_id, &stored_id).await;
        for operation_id in row.operation_ids {
            expected.push(format!("{stored_name}{SEPARATOR}{operation_id}"));
            expected.push(format!("{inline_name}{SEPARATOR}{operation_id}"));
        }
    }
    expected.sort();

    let url = published_url(&emulator, case, &gateway_id).await;
    let advertised = advertised_names(&emulator, case, &url).await;
    assert_eq!(
        advertised, expected,
        "case {case:?}: expected {expected:?}, got {advertised:?}"
    );

    // And the tool projected from a stored document advertises that operation's own schema,
    // not a bare name: the YAML row's operation declares one query parameter.
    let properties =
        advertised_properties(&emulator, case, &url, &format!("stored3{SEPARATOR}listItems")).await;
    assert_eq!(
        properties,
        vec!["limit".to_string()],
        "case {case:?}: expected the stored operation's own parameter, got {properties:?}"
    );
}

/// RULE: the projection is a READ of the object AT THIS INSTANT — a target whose address the
/// object store no longer serves anything from advertises no tool, because nothing was read
/// from it, while the gateway's other targets go on advertising theirs.
#[tokio::test]
async fn a_stored_document_the_object_store_serves_nothing_from_declares_no_tool() {
    let emulator = Emulator::assembled();
    let case = "a stored schema object that was removed";
    let gateway_id = create_gateway(&emulator, case, "catalog-gw2").await;
    let removed_key = "schemas/removed.json";
    let held_key = "schemas/held.json";
    emulator
        .put_object(removed_key, document(&[("/items", "listItems")]).as_bytes())
        .await;
    emulator
        .put_object(held_key, document(&[("/ping", "ping")]).as_bytes())
        .await;
    let removed_id = create_target(
        &emulator,
        case,
        &gateway_id,
        "removed",
        &stored_schema(removed_key, false),
    )
    .await;
    create_target(
        &emulator,
        case,
        &gateway_id,
        "held",
        &stored_schema(held_key, false),
    )
    .await;
    emulator.settle_now();
    assert_target_ready(&emulator, case, &gateway_id, &removed_id).await;
    let url = published_url(&emulator, case, &gateway_id).await;

    // While both objects are held, both targets advertise their operation.
    let advertised = advertised_names(&emulator, case, &url).await;
    assert_eq!(
        advertised,
        vec![
            format!("held{SEPARATOR}ping"),
            format!("removed{SEPARATOR}listItems"),
        ],
        "case {case:?}: expected both stored documents to be advertised, got {advertised:?}"
    );

    emulator.delete_object(removed_key).await;
    let advertised = advertised_names(&emulator, case, &url).await;
    assert_eq!(
        advertised,
        vec![format!("held{SEPARATOR}ping")],
        "case {case:?}: expected only the held document's operation, got {advertised:?}"
    );
}

/// RULE: a tool the gateway advertises is a tool it RESOLVES — a `tools/call` naming an
/// operation projected from a STORED document is never answered as a tool the gateway does not
/// serve.
#[tokio::test]
async fn a_call_of_a_tool_projected_from_a_stored_document_names_a_tool_the_gateway_serves() {
    let emulator = Emulator::assembled();
    let case = "a call of a tool projected from a stored document";
    let gateway_id = create_gateway(&emulator, case, "catalog-gw3").await;
    let key = "schemas/called.json";
    emulator
        .put_object(key, document(&[("/items", "listItems")]).as_bytes())
        .await;
    create_target(
        &emulator,
        case,
        &gateway_id,
        "catalog",
        &stored_schema(key, false),
    )
    .await;
    emulator.settle_now();
    let url = published_url(&emulator, case, &gateway_id).await;

    let called = json!({
        "jsonrpc": "2.0",
        "id": 9,
        "method": "tools/call",
        "params": {"name": format!("catalog{SEPARATOR}listItems"), "arguments": {}},
    });
    let (status, answer) = emulator.jsonrpc(case, &url, &called).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the call to be answered, got {status} ({answer})"
    );
    let error = answer
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !error.contains("Unknown tool"),
        "case {case:?}: expected an advertised tool to be resolved, got {answer}"
    );
}
