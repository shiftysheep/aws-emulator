// SPDX-License-Identifier: CC0-1.0

//! How this gateway DENIES a call addressed to an instance the calling account does not own,
//! driven over the wire (restJson1, signing name `scn`) through the same `MultiServiceRouter`
//! the emulator's front door uses — so every assertion is about what a real client observes.
//!
//! RULE under test: the denial of an instance this account does not hold is
//! `AccessDeniedException`
//! (HTTP 403) worded by the API that SERVES the route and naming the member that route
//! addresses its resource by —
//!
//! * the data-lake routes (`/api/datalake/…`) state the data lake's own fixed sentence, which
//!   interpolates nothing from the request or from state;
//! * the data-integration routes state the sentence naming the `instanceId` the request
//!   carried and the account it was served for;
//! * the ARN-addressed tagging routes state the same sentence about the `resourceArn`, echoed
//!   exactly as the request's path spelled it — and because the ARN is the whole address of
//!   such a call, they state it for an ARN naming the instance itself and for one naming no
//!   resource of this account at all, rather than reporting whether the resource exists.
//!
//! and the two APIs differ in WHEN they ask it: the data lake holds every modelled constraint
//! of the request first, its resource NAME labels included, so a malformed name is answered
//! about that member even for an instance that does not exist, while a data-integration route
//! denies the instance before it judges its name label.
//!
//! The rows span what the rule generalises over: which API serves the route, which HTTP
//! method and which resource kind it addresses, which of the two ARN forms the modelled
//! `AscResourceArn` admits carries the address, and which well-formed `instanceId` names no
//! instance.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these cases sign for.
const REGION: &str = "us-east-1";

/// The canonical account id this emulator serves (`engine::emulator_account_id`).
const ACCOUNT: &str = "000000000000";

/// The IAM action namespace, SigV4 signing name and ARN namespace of this service
/// (`smithy_query(query="service_info", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
const ARN_SERVICE: &str = "scn";

/// The sentence the DATA LAKE API states for this denial. Written out here rather than read
/// from the crate: the wording is the requirement, so a drift in the constant the handlers
/// answer from fails this suite instead of travelling with it. The whole sentence is fixed.
const DATA_LAKE_DENIAL: &str = "Access denied, instance not belong to account";

/// The sentence the DATA-INTEGRATION API states for it: fixed but for the `instanceId` the
/// request carried and the account it was served for.
fn instance_denial(instance_id: &str) -> String {
    format!(
        "Authorization Failed (Public). The instanceId {instance_id} does not exist, or does not \
         belong to the account {ACCOUNT}"
    )
}

/// The sentence the ARN-addressed TAGGING routes state for it: fixed but for the
/// `resourceArn` the request's path carried and the account it was served for.
fn resource_denial(resource_arn: &str) -> String {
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

    /// Send one request and return its HTTP status, its `x-amzn-errortype` header and its
    /// JSON body.
    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, String, Value) {
        let payload = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        // A SigV4 `Authorization` header whose credential scope names this service, which is
        // how the router picks the service that claims the request.
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{ARN_SERVICE}/aws4_request, \
             SignedHeaders=host, Signature=00"
        );
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{ARN_SERVICE}.{REGION}.amazonaws.com{path}"))
            .header("host", format!("{ARN_SERVICE}.{REGION}.amazonaws.com"))
            .header("authorization", credential)
            .header("content-type", "application/json")
            .body(payload)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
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
        (status, error_type, parsed)
    }

    /// A live instance of this account, created through `CreateInstance`.
    async fn given_instance(&self, name: &str) -> String {
        let (status, _, body) = self
            .send("POST", "/api/instance", Some(json!({ "instanceName": name })))
            .await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body.get("instance")
            .and_then(|instance| instance.get("instanceId"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }
}

/// The error code of a refusal envelope (restJson1 renders it in `__type`).
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: refusal carries no `__type`: {body}"))
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The `message` of a refusal envelope.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: refusal carries no message: {body}"))
        .to_string()
}

/// An ARN as ONE URI path segment: `{resourceArn}` is a non-greedy `@httpLabel`, so the
/// `:` and `/` of an ARN travel as `%3A` and `%2F` and the whole ARN stays one segment.
fn encoded(arn: &str) -> String {
    arn.replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// A dataset body the model admits, so a create reaches its handler rather than stopping at
/// the boundary walk for a reason this suite is not about.
fn dataset_body() -> Value {
    json!({
        "schema": {
            "name": "shipmentlines",
            "fields": [{ "name": "id", "type": "STRING", "isRequired": true }],
        }
    })
}

/// A flow body the model admits, for the same reason.
fn flow_body() -> Value {
    json!({
        "sources": [{
            "sourceType": "S3",
            "sourceName": "source_one",
            "s3Source": { "bucketName": "scn-bucket", "prefix": "orders" },
        }],
        "transformation": { "transformationType": "NONE" },
        "target": {
            "targetType": "DATASET",
            "datasetTarget": {
                "datasetIdentifier": "arn:aws:scn:us-east-1:000000000000:instance/\
                                      00000000-0000-4000-8000-000000000000/namespaces/default/\
                                      datasets/shipment_lines",
            },
        },
    })
}

/// Every route of the DATA LAKE API that addresses a resource of one instance, each with a
/// method and a body the model admits: both resource kinds, both listings, and the four HTTP
/// methods the family uses.
fn data_lake_routes(instance_id: &str) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let namespaces = format!("/api/datalake/instance/{instance_id}/namespaces");
    let namespace = format!("{namespaces}/orders");
    let datasets = format!("{namespace}/datasets");
    let dataset = format!("{datasets}/shipment_lines");
    vec![
        ("ListDataLakeNamespaces", "GET", namespaces, None),
        (
            "CreateDataLakeNamespace",
            "PUT",
            namespace.clone(),
            Some(json!({ "description": "orders" })),
        ),
        ("GetDataLakeNamespace", "GET", namespace.clone(), None),
        (
            "UpdateDataLakeNamespace",
            "PATCH",
            namespace.clone(),
            Some(json!({ "description": "orders" })),
        ),
        ("DeleteDataLakeNamespace", "DELETE", namespace, None),
        ("ListDataLakeDatasets", "GET", datasets, None),
        (
            "CreateDataLakeDataset",
            "PUT",
            dataset.clone(),
            Some(dataset_body()),
        ),
        ("GetDataLakeDataset", "GET", dataset.clone(), None),
        (
            "UpdateDataLakeDataset",
            "PATCH",
            dataset.clone(),
            Some(json!({ "description": "lines" })),
        ),
        ("DeleteDataLakeDataset", "DELETE", dataset, None),
    ]
}

/// Routes of the DATA-INTEGRATION API addressed to one instance, spanning its resource kinds:
/// a flow, a flow's runs, the events of an instance, and an instance's flow listing.
fn data_integration_routes(
    instance_id: &str,
) -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    let flows = format!("/api/data-integration/instance/{instance_id}/data-integration-flows");
    let flow = format!("{flows}/orders-flow");
    let executions = format!(
        "/api-data/data-integration/instance/{instance_id}/data-integration-flows/orders-flow\
         /executions"
    );
    let events = format!(
        "/api-data/data-integration/instance/{instance_id}/data-integration-events"
    );
    vec![
        ("ListDataIntegrationFlows", "GET", flows, None),
        (
            "CreateDataIntegrationFlow",
            "PUT",
            flow.clone(),
            Some(flow_body()),
        ),
        ("GetDataIntegrationFlow", "GET", flow, None),
        ("ListDataIntegrationFlowExecutions", "GET", executions, None),
        ("ListDataIntegrationEvents", "GET", events, None),
    ]
}

/// RULE: every route of the DATA LAKE API answers an `instanceId` naming no instance of this
/// account with 403 `AccessDeniedException` carrying that API's own fixed sentence, while
/// every route of the DATA-INTEGRATION API answers the same condition with the sentence
/// naming the `instanceId` and the account — so a client can tell the two APIs' denials
/// apart, and the data lake's discloses neither the id it was asked about nor the account.
#[tokio::test]
async fn each_api_words_the_instance_denial_its_own_way() {
    let emulator = Emulator::new();

    // Two values of the modelled `UUID` shape that name no instance of this account, so the
    // answer is about the instance rather than about the form of the id.
    for unknown in [
        "00000000-0000-4000-8000-000000000000",
        "ffffffff-ffff-4fff-bfff-ffffffffffff",
    ] {
        for (operation, method, path, request) in data_lake_routes(unknown) {
            let case = format!("{operation} at {unknown}");
            let (status, error_type, body) = emulator.send(method, &path, request).await;
            assert_eq!(
                (status, error_code(&case, &body).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
            );
            assert!(
                error_type.contains("AccessDeniedException"),
                "case {case:?}: expected an x-amzn-errortype naming AccessDeniedException, got \
                 {error_type:?}"
            );
            let message = error_message(&case, &body);
            assert_eq!(
                message, DATA_LAKE_DENIAL,
                "case {case:?}: expected the data lake's own denial sentence, got {message:?}"
            );
            // The sentence interpolates nothing: neither the instance it was asked about nor
            // the account it was served for is in it.
            assert!(
                !message.contains(unknown) && !message.contains(ACCOUNT),
                "case {case:?}: the data lake's denial must carry no value of the request, got \
                 {message:?}"
            );
        }

        for (operation, method, path, request) in data_integration_routes(unknown) {
            let case = format!("{operation} at {unknown}");
            let (status, _, body) = emulator.send(method, &path, request).await;
            assert_eq!(
                (status, error_code(&case, &body).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} with {body}"
            );
            let message = error_message(&case, &body);
            assert_eq!(
                message,
                instance_denial(unknown),
                "case {case:?}: expected the data-integration denial sentence, got {message:?}"
            );
        }
    }
}

/// RULE: the data lake holds the MODELLED constraints of a request first, its resource NAME
/// labels included, so a `namespace` or `name` label outside the shape it targets is 400
/// `ValidationException` naming that member — even when the `instanceId` beside it names no
/// instance of this account — while the data-integration API denies the instance first and
/// never mentions its flow name.
///
/// Rows cross the label at fault with the constraint class it breaks: the `namespace` label
/// of the dataset listing and of a single dataset, the `name` label of a namespace, and the
/// expression and the published length bound of `DataLakeNamespaceName` (`@length 1..50`,
/// `@pattern ^[a-z0-9_]+$`, from
/// `smithy_query(query="shape", shape="DataLakeNamespaceName", model_path="services/service-com-amazonaws-supplychain-galaxypublicapigateway/smithy-model/com-amazonaws-supplychain-galaxypublicapigateway.json")`).
#[tokio::test]
async fn the_data_lake_judges_a_malformed_name_label_before_it_denies_the_instance() {
    let emulator = Emulator::new();
    let unknown = "00000000-0000-4000-8000-000000000000";
    // The published expression of `DataLakeNamespaceName`, as a refusal quotes it: the
    // model's text without the whole-value anchors it writes around it.
    let namespace_pattern = "[a-z0-9_]+";
    let over_the_bound = "z".repeat(51);

    let rows: Vec<(&str, &str, String, &str, String)> = vec![
        (
            "a dataset listing whose namespace carries uppercase",
            "GET",
            format!("/api/datalake/instance/{unknown}/namespaces/Orders/datasets"),
            "namespace",
            format!(
                "1 validation error detected: Value at 'namespace' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {namespace_pattern}"
            ),
        ),
        (
            "a dataset listing whose namespace carries a hyphen",
            "GET",
            format!("/api/datalake/instance/{unknown}/namespaces/orders-2026/datasets"),
            "namespace",
            format!(
                "1 validation error detected: Value at 'namespace' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {namespace_pattern}"
            ),
        ),
        (
            "a dataset listing whose namespace is one character past the published maximum",
            "GET",
            format!("/api/datalake/instance/{unknown}/namespaces/{over_the_bound}/datasets"),
            "namespace",
            "1 validation error detected: Value at 'namespace' failed to satisfy constraint: \
             Member must have length less than or equal to 50"
                .to_string(),
        ),
        (
            "a dataset read whose namespace carries uppercase",
            "GET",
            format!("/api/datalake/instance/{unknown}/namespaces/Orders/datasets/lines"),
            "namespace",
            format!(
                "1 validation error detected: Value at 'namespace' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {namespace_pattern}"
            ),
        ),
        (
            "a namespace read whose name carries uppercase",
            "GET",
            format!("/api/datalake/instance/{unknown}/namespaces/Orders"),
            "name",
            format!(
                "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {namespace_pattern}"
            ),
        ),
        (
            "a namespace delete whose name carries a dot",
            "DELETE",
            format!("/api/datalake/instance/{unknown}/namespaces/orders.lake"),
            "name",
            format!(
                "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: {namespace_pattern}"
            ),
        ),
    ];

    for (case, method, path, member, expected) in rows {
        let (status, error_type, body) = emulator.send(method, &path, None).await;
        assert_eq!(
            (status, error_code(case, &body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {body}"
        );
        assert!(
            error_type.contains("ValidationException"),
            "case {case:?}: expected an x-amzn-errortype naming ValidationException, got \
             {error_type:?}"
        );
        let message = error_message(case, &body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause naming {member:?}, got {message:?}"
        );
        assert!(
            !message.contains(DATA_LAKE_DENIAL),
            "case {case:?}: a request refused about its own value must not carry the denial, \
             got {message:?}"
        );
    }

    // The control, on the API that orders the two the other way round: a flow name outside
    // its own expression beside the same unknown instance is the denial, and the name is not
    // mentioned.
    let case = "a flow run listing whose flow name carries an underscore";
    let path = format!(
        "/api-data/data-integration/instance/{unknown}/data-integration-flows/orders_flow\
         /executions"
    );
    let (status, _, body) = emulator.send("GET", &path, None).await;
    let message = error_message(case, &body);
    assert_eq!(
        (status, error_code(case, &body).as_str(), message.as_str()),
        (403, "AccessDeniedException", instance_denial(unknown).as_str()),
        "case {case:?}: expected the data-integration denial, got {status} with {body}"
    );
}

/// RULE: the ARN-addressed tagging routes report the AUTHORIZATION outcome about the
/// `resourceArn`: an ARN naming no resource of an instance this account holds is 403
/// `AccessDeniedException` carrying that ARN exactly as the path spelled it — for the read
/// and for both writes — and never a not-found, so none of them confirms whether the
/// resource exists. Existence is reported only inside an instance this account holds.
///
/// Rows span what the rule generalises over: which resource kind the ARN names (the instance
/// itself, a namespace, a dataset, a flow), which of the two forms the modelled
/// `AscResourceArn` admits carries it, an ARN of another account, and a resource portion of
/// no kind this service mints.
#[tokio::test]
async fn a_tagging_call_naming_no_resource_of_this_account_is_denied_about_the_arn() {
    let emulator = Emulator::new();
    let live = emulator.given_instance("tag-denial").await;
    let absent = "00000000-0000-4000-8000-000000000000";
    let instance_arn = |id: &str| format!("arn:aws:{ARN_SERVICE}:{REGION}:{ACCOUNT}:instance/{id}");

    let rows: Vec<(&str, String)> = vec![
        ("the absent instance itself", instance_arn(absent)),
        (
            "a namespace of the absent instance",
            format!("{}/namespaces/orders", instance_arn(absent)),
        ),
        (
            "a dataset of the absent instance",
            format!(
                "{}/namespaces/default/datasets/shipment_lines",
                instance_arn(absent)
            ),
        ),
        (
            "a flow of the absent instance",
            format!(
                "{}/data-integration-flows/orders-flow",
                instance_arn(absent)
            ),
        ),
        (
            "the absent instance in the account-less ARN form",
            format!("arn:aws:{ARN_SERVICE}/{absent}"),
        ),
        (
            "a namespace of the absent instance in the account-less ARN form",
            format!("arn:aws:{ARN_SERVICE}/{absent}/namespaces/orders"),
        ),
        (
            "a live instance of ANOTHER account",
            format!("arn:aws:{ARN_SERVICE}:{REGION}:123456789012:instance/{live}"),
        ),
        (
            "a resource portion of no kind this service mints",
            format!("{}/warehouses/one", instance_arn(&live)),
        ),
    ];

    for (case, arn) in rows {
        let expected = resource_denial(&arn);
        for (what, method, body) in [
            (
                "TagResource",
                "POST",
                Some(json!({ "tags": { "team": "sim2real" } })),
            ),
            ("ListTagsForResource", "GET", None),
            ("UntagResource", "DELETE", None),
        ] {
            let case = format!("{what} at {case}");
            let path = match what {
                "UntagResource" => format!("/api/tags/{}?tagKeys=team", encoded(&arn)),
                _ => format!("/api/tags/{}", encoded(&arn)),
            };
            let (status, error_type, response) = emulator.send(method, &path, body).await;
            assert_eq!(
                (status, error_code(&case, &response).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} with {response}"
            );
            assert!(
                error_type.contains("AccessDeniedException"),
                "case {case:?}: expected an x-amzn-errortype naming AccessDeniedException, got \
                 {error_type:?}"
            );
            let message = error_message(&case, &response);
            assert_eq!(
                message, expected,
                "case {case:?}: expected the denial naming the resourceArn, got {message:?}"
            );
        }
    }

    // The other side of the rule: inside an instance this account HOLDS, the tagging routes
    // do report whether the resource exists — a namespace the data lake does not hold is that
    // namespace's own not-found, not the denial.
    let absent_namespace = format!("{}/namespaces/never_created", instance_arn(&live));
    let case = "a namespace the live instance does not hold";
    let (status, _, body) = emulator
        .send("GET", &format!("/api/tags/{}", encoded(&absent_namespace)), None)
        .await;
    assert_eq!(
        (
            status,
            error_code(case, &body).as_str(),
            error_message(case, &body).as_str()
        ),
        (
            404,
            "ResourceNotFoundException",
            "Namespace never_created not exist"
        ),
        "case {case:?}: expected the namespace's own not-found, got {status} with {body}"
    );
}
