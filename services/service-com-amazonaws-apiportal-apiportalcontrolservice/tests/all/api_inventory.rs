// SPDX-License-Identifier: CC0-1.0

//! `GetApiInventoryItem` over HTTP: the APIs DISCOVERY finds for the account, each read from
//! the front-door plane that serves it.
//!
//! The rules under test:
//!
//! 1. An `ApiInventoryItemDetail` is "the full details of an API found by discovery"
//!    (`smithy_query(query="doc", shape="ApiInventoryItemDetail")`) and a `DiscoverySource` is
//!    "the front-door service type whose resources discovery crawls to find APIs"
//!    (`smithy_query(query="shape", shape="DiscoverySource")`), so an item exists exactly
//!    while a front-door resource of the account serves that API and discovery is crawling
//!    the source that resource belongs to — and `GetApiInventoryItem` answers the item its
//!    five required members identify, or the modelled `ResourceNotFoundException` (404) when
//!    the account's inventory holds no such API.
//! 2. Each source is crawled on the plane that OWNS its resources: API Gateway's REST API
//!    stages (one API per method of each resource the stage serves, at the API's own
//!    `execute-api` host), Elastic Load Balancing's listeners (one API per HTTP listener, at
//!    the load balancer's published host and the listener's port) and CloudFront's
//!    distributions (one API per enabled distribution, at the domain name it publishes). So
//!    the answer changes when the owning plane's resources change, and a source the
//!    configuration does not name finds nothing.
//! 3. `excludedResources` are the resources "to leave out of discovery"
//!    (`smithy_query(query="doc", shape="PutDiscoveryConfigurationRequest",
//!    member="excludedResources")`), so a resource the configuration excludes contributes no
//!    item however many APIs it serves.
//!
//! Every table spans the class rather than one recorded request: the rows differ in the
//! front-door service that serves the API, in the method, the path depth and the stage of an
//! API Gateway route, in the listener port of a load balancer, and in which part of an
//! identity is wrong for a request that must find nothing.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_apiportal_apiportalcontrolservice::state::DISCOVERY_PROVISIONING_MILLIS;
use smithy_server_runtime::MultiServiceRouter;

use crate::product_harness::{encode, ACCOUNT_ID, REGION};

/// The `DiscoverySource` values, as the model spells them.
const API_GATEWAY: &str = "API_GATEWAY";
const ELB: &str = "ELB";
const CLOUDFRONT: &str = "CLOUDFRONT";

/// The `ResourceNotFoundException` sentence for an item the account's inventory does not
/// hold: fixed text naming the API the request asked about — the resource that would serve
/// it, and the request that API would answer.
fn item_not_found(identity: &Identity) -> String {
    format!(
        "API inventory item not found for resource {} with method {} and path {}.",
        identity.resource_arn, identity.method, identity.path
    )
}

/// The port an `execute-api` endpoint serves on: it speaks HTTPS and nothing else.
const HTTPS_PORT: i64 = 443;

/// CloudFront's API version, which its URI space is rooted at.
const CLOUDFRONT_API_VERSION: &str = "2020-05-31";

/// One emulator: the API Portal control plane beside the front-door planes discovery crawls
/// and the WAFv2 plane that owns a web ACL association, over ONE shared engine — the same
/// assembly the router serves with.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

fn emulator() -> Emulator {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here; routing, handlers and state are.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apiportal_apiportalcontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(Arc::clone(&engine)),
    );
    Emulator { router, engine }
}

/// What the emulator answered: the status and the parsed JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }
}

/// One `restJson1` call signed for `signing_name` in [`REGION`].
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&raw)
            )
        })
    };
    Answer { status, body }
}

/// One API Portal call.
async fn apiportal(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    json_call(router, "apiportal", method, uri, body).await
}

/// One API Gateway call that must answer `expected`, and the body it answered.
async fn apigateway(
    case: &str,
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let answer = json_call(router, "apigateway", method, uri, body).await;
    assert_eq!(
        answer.status, expected,
        "case {case:?}: expected {expected} from {method} {uri}, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

/// Percent-encode one `application/x-www-form-urlencoded` component: every byte that is not
/// alphanumeric is escaped, which is always a valid encoding.
fn form_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => out.push(char::from(*byte)),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

/// One Elastic Load Balancing v2 call (awsQuery), answered with XML. Both load balancer
/// models declare the `elasticloadbalancing` signing name, which the Classic front door
/// claims, so the v2 model is addressed by its own routing key.
async fn elbv2(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version=2015-12-01");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_component(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://elasticloadbalancingv2.{REGION}.amazonaws.com/"
        ))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/elasticloadbalancingv2/aws4_request, \
                 SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let xml = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {action}, got {status} with {xml}"
    );
    xml
}

/// One CloudFront call (restXml), signed the way CloudFront's own global endpoint is.
async fn cloudfront(
    case: &str,
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&str>,
    expected: u16,
) -> String {
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "cloudfront.amazonaws.com")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/cloudfront/aws4_request, \
             SignedHeaders=host, Signature=deadbeef",
        );
    if body.is_some() {
        request = request.header("content-type", "application/xml");
    }
    let request = request
        .body(bytes::Bytes::from(body.unwrap_or_default().to_string()))
        .expect("a well-formed restXml request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let xml = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, expected,
        "case {case:?}: expected {expected} from {method} {uri}, got {status} with {xml}"
    );
    xml
}

/// The first `<tag>` text of an XML body.
fn element(case: &str, xml: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    xml.split_once(open.as_str())
        .and_then(|(_, rest)| rest.split_once(close.as_str()))
        .map(|(value, _)| value.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: expected a <{tag}> in {xml}"))
}

/// The five members that identify one API inventory item.
#[derive(Debug, Clone)]
struct Identity {
    method: String,
    host: String,
    port: i64,
    path: String,
    resource_arn: String,
}

impl Identity {
    fn new(method: &str, host: &str, port: i64, path: &str, resource_arn: &str) -> Self {
        Self {
            method: method.to_string(),
            host: host.to_string(),
            port,
            path: path.to_string(),
            resource_arn: resource_arn.to_string(),
        }
    }

    /// `GetApiInventoryItem`'s URI: every member is bound as an `@httpQuery` parameter
    /// (`smithy_query(query="operation", operation="GetApiInventoryItem")`).
    fn uri(&self) -> String {
        format!(
            "/api-inventory/item?host={}&method={}&port={}&path={}&resourceArn={}",
            encode(&self.host),
            encode(&self.method),
            self.port,
            encode(&self.path),
            encode(&self.resource_arn),
        )
    }
}

/// `GetApiInventoryItem` for `identity`.
async fn get_item(router: &MultiServiceRouter, identity: &Identity) -> Answer {
    apiportal(router, "GET", &identity.uri(), None).await
}

/// Assert the inventory holds `identity` and answer the item it reported, checking every
/// member the item must carry about the API and about the account it belongs to.
async fn assert_found(
    router: &MultiServiceRouter,
    case: &str,
    identity: &Identity,
    source: &str,
    visibility: &str,
) -> Value {
    let answer = get_item(router, identity).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let item = answer.body["item"].clone();
    let text = |member: &str| item[member].as_str().unwrap_or_default().to_string();
    assert_eq!(
        (
            text("method"),
            text("host"),
            item["port"].as_i64().unwrap_or_default(),
            text("path"),
            text("resourceArn"),
        ),
        (
            identity.method.clone(),
            identity.host.clone(),
            identity.port,
            identity.path.clone(),
            identity.resource_arn.clone(),
        ),
        "case {case:?}: the item must report the API it was asked for, got {item:?}"
    );
    assert_eq!(
        (
            text("accountId"),
            text("region"),
            text("discoverySource"),
            text("visibility"),
            text("classification"),
        ),
        (
            ACCOUNT_ID.to_string(),
            REGION.to_string(),
            source.to_string(),
            visibility.to_string(),
            // Nothing has promoted a discovered API into a Managed API, and `managedBy` is
            // documented absent while an item is SHADOW.
            "SHADOW".to_string(),
        ),
        "case {case:?}: unexpected provenance on {item:?}"
    );
    assert_eq!(
        text("wafStatus"),
        "DISABLED",
        "case {case:?}: no web ACL is attached to this front door, got {item:?}"
    );
    assert!(
        item["managedBy"].is_null() && item["managedApiId"].is_null(),
        "case {case:?}: a SHADOW item names no Managed API, got {item:?}"
    );
    item
}

/// Assert the inventory holds no such API, with the modelled refusal.
async fn assert_absent(router: &MultiServiceRouter, case: &str, identity: &Identity) {
    let answer = get_item(router, identity).await;
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected 404, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {:?}",
        answer.body
    );
    let expected = item_not_found(identity);
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        answer.message()
    );
}

/// The account's discovery configuration ARN, the `id` a run call names.
fn configuration_arn() -> String {
    format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:discoveryconfiguration")
}

/// Configure discovery over `sources`, leaving `excluded` out of it, and start it; then wait
/// until every source reports `RUNNING`, which is when discovery is crawling.
async fn crawl(emulator: &Emulator, sources: &[&str], excluded: &[&str]) {
    let mut request = json!({ "discoverySources": sources });
    if !excluded.is_empty() {
        request["excludedResources"] = json!(excluded);
    }
    let written = apiportal(
        &emulator.router,
        "PUT",
        "/discovery-configuration",
        Some(request),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "setup: PutDiscoveryConfiguration expected 200, got {} with {:?}",
        written.status, written.body
    );
    start_discovery(emulator).await;
    wait_until_running(emulator, sources.len()).await;
}

/// `StartDiscovery` for the account's configuration.
async fn start_discovery(emulator: &Emulator) {
    let started = apiportal(
        &emulator.router,
        "POST",
        &format!("/discovery/start?id={}", encode(&configuration_arn())),
        None,
    )
    .await;
    assert_eq!(
        started.status, 200,
        "setup: StartDiscovery expected 200, got {} with {:?}",
        started.status, started.body
    );
}

/// `StopDiscovery` for the account's configuration.
async fn stop_discovery(emulator: &Emulator) {
    let halted = apiportal(
        &emulator.router,
        "POST",
        &format!("/discovery/stop?id={}", encode(&configuration_arn())),
        None,
    )
    .await;
    assert_eq!(
        halted.status, 200,
        "setup: StopDiscovery expected 200, got {} with {:?}",
        halted.status, halted.body
    );
}

/// Poll `ListDiscoveryStatuses` until all `expected` sources report `RUNNING`.
///
/// The transition out of the non-terminal `PROVISIONING` state is one the clock owes, so the
/// condition is waited for rather than a span slept: the deadline is far above the
/// emulator's own provisioning span, so a loaded machine is not a failure.
async fn wait_until_running(emulator: &Emulator, expected: usize) {
    let span = u64::try_from(DISCOVERY_PROVISIONING_MILLIS).unwrap_or(3_000);
    let deadline = Instant::now() + Duration::from_millis(span * 20);
    loop {
        let answer = apiportal(&emulator.router, "GET", "/discovery/statuses", None).await;
        assert_eq!(
            answer.status, 200,
            "setup: ListDiscoveryStatuses expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let statuses: Vec<String> = answer.body["items"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|item| item["status"].as_str().unwrap_or_default().to_string())
            .collect();
        if statuses.len() == expected && statuses.iter().all(|status| status == "RUNNING") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: discovery must reach RUNNING on its own, and the listing still reports \
             {statuses:?}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// A REST API carrying one method on its root resource and one on a child resource, deployed
/// to `stage`; answers `(apiId, deploymentId)`.
async fn rest_api(router: &MultiServiceRouter, name: &str, stage: &str) -> (String, String) {
    let created = apigateway(
        "the rest api",
        router,
        "POST",
        "/restapis",
        Some(json!({ "name": name })),
        201,
    )
    .await;
    let api = created["id"]
        .as_str()
        .expect("a minted REST API id")
        .to_string();
    let root = created["rootResourceId"]
        .as_str()
        .expect("a minted root resource id")
        .to_string();

    // A deployment is the snapshot of the API's methods a stage serves, and what a stage
    // serves a matched request with is the method's integration, so each method carries one.
    for (resource, verb) in [(root.clone(), "GET"), (root.clone(), "POST")] {
        put_method(router, &api, &resource, verb).await;
    }
    let child = apigateway(
        "the child resource",
        router,
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": "pets" })),
        201,
    )
    .await;
    let child = child["id"]
        .as_str()
        .expect("a minted resource id")
        .to_string();
    put_method(router, &api, &child, "DELETE").await;

    let deployment = apigateway(
        "the deployment",
        router,
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": stage })),
        201,
    )
    .await;
    let deployment_id = deployment["id"]
        .as_str()
        .expect("a minted deployment id")
        .to_string();
    (api, deployment_id)
}

/// Put one method, with the MOCK integration that needs no backend, on one resource.
async fn put_method(router: &MultiServiceRouter, api: &str, resource: &str, verb: &str) {
    let uri = format!("/restapis/{api}/resources/{resource}/methods/{verb}");
    apigateway(
        verb,
        router,
        "PUT",
        &uri,
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    apigateway(
        verb,
        router,
        "PUT",
        &format!("{uri}/integration"),
        Some(json!({ "type": "MOCK" })),
        201,
    )
    .await;
}

/// The ARN of one stage of one REST API, the resource that serves the APIs under it.
fn stage_arn(api: &str, stage: &str) -> String {
    format!("arn:aws:apigateway:{REGION}::/restapis/{api}/stages/{stage}")
}

/// The API's own default `execute-api` endpoint host, which is what a client invokes it at.
fn execute_api_host(api: &str) -> String {
    format!("{api}.execute-api.{REGION}.amazonaws.com")
}

/// Every API one deployed stage of the REST API built by [`rest_api`] serves: one per method
/// of each resource, at the stage's own path space.
fn stage_routes(api: &str, stage: &str) -> Vec<(String, Identity)> {
    let host = execute_api_host(api);
    let arn = stage_arn(api, stage);
    [
        ("the root resource's GET", "GET", format!("/{stage}")),
        ("the root resource's POST", "POST", format!("/{stage}")),
        ("a child resource's DELETE", "DELETE", format!("/{stage}/pets")),
    ]
    .into_iter()
    .map(|(case, method, path)| {
        (
            format!("{case} on {stage}"),
            Identity::new(method, &host, HTTPS_PORT, &path, &arn),
        )
    })
    .collect()
}

/// Every API a deployed REST API stage serves is one inventory item while discovery crawls
/// API Gateway — and none of them is one before the crawl starts or after it stops, which is
/// what makes the answer a report of the account's state rather than a constant.
#[tokio::test]
async fn every_route_a_rest_api_stage_serves_is_discovered_while_its_source_is_crawled() {
    let emulator = emulator();
    let (api, deployment) = rest_api(&emulator.router, "inventory-api", "prod").await;
    // A second stage of the same API: the stage is the resource that serves the API, so each
    // one has its own path space and its own ARN.
    apigateway(
        "the second stage",
        &emulator.router,
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": "beta", "deploymentId": deployment })),
        201,
    )
    .await;

    let routes: Vec<(String, Identity)> = stage_routes(&api, "prod")
        .into_iter()
        .chain(stage_routes(&api, "beta"))
        .collect();

    // Before any discovery configuration there is no crawl, so discovery has found nothing.
    for (case, identity) in &routes {
        assert_absent(&emulator.router, &format!("{case}, before any crawl"), identity).await;
    }

    crawl(&emulator, &[API_GATEWAY], &[]).await;
    for (case, identity) in &routes {
        assert_found(
            &emulator.router,
            case,
            identity,
            API_GATEWAY,
            // The API is reached at the API's own public endpoint: nothing made it private.
            "PUBLIC",
        )
        .await;
    }

    // An identity no resource of the account serves, wrong in exactly one member at a time.
    let (_, served) = routes.first().cloned().expect("a served route");
    let unserved: Vec<(&str, Identity)> = vec![
        (
            "a method the resource does not carry",
            Identity {
                method: "PUT".to_string(),
                ..served.clone()
            },
        ),
        (
            "a path the stage does not serve",
            Identity {
                path: "/prod/orders".to_string(),
                ..served.clone()
            },
        ),
        (
            "a port the front door does not listen on",
            Identity {
                port: 8080,
                ..served.clone()
            },
        ),
        (
            "a host no API of the account is reached at",
            Identity {
                host: execute_api_host("zzzzzzzzzz"),
                ..served.clone()
            },
        ),
        (
            "a stage the API does not have",
            Identity {
                resource_arn: stage_arn(&api, "canary"),
                ..served.clone()
            },
        ),
    ];
    for (case, identity) in &unserved {
        assert_absent(&emulator.router, case, identity).await;
    }

    // A stop halts the crawl, so discovery finds none of the same APIs again.
    stop_discovery(&emulator).await;
    for (case, identity) in &routes {
        assert_absent(&emulator.router, &format!("{case}, after the stop"), identity).await;
    }
}

/// A resource the configuration leaves out of discovery contributes no item, while the other
/// resources of the same source are discovered as before.
#[tokio::test]
async fn a_resource_the_configuration_excludes_is_not_discovered() {
    let emulator = emulator();
    let (api, deployment) = rest_api(&emulator.router, "excluded-api", "prod").await;
    apigateway(
        "the second stage",
        &emulator.router,
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": "beta", "deploymentId": deployment })),
        201,
    )
    .await;

    crawl(&emulator, &[API_GATEWAY], &[&stage_arn(&api, "prod")]).await;

    for (case, identity) in stage_routes(&api, "prod") {
        assert_absent(
            &emulator.router,
            &format!("{case}, excluded from discovery"),
            &identity,
        )
        .await;
    }
    for (case, identity) in stage_routes(&api, "beta") {
        assert_found(
            &emulator.router,
            &format!("{case}, not excluded"),
            &identity,
            API_GATEWAY,
            "PUBLIC",
        )
        .await;
    }
}

/// Each HTTP listener of a load balancer is one discovered API, at the host the load balancer
/// publishes and the listener's own port — and only while the configuration names the `ELB`
/// source, so a crawl of another source finds none of them.
#[tokio::test]
async fn each_http_listener_of_a_load_balancer_is_discovered_for_the_elb_source() {
    let emulator = emulator();
    let created = elbv2(
        "the load balancer",
        &emulator.router,
        "CreateLoadBalancer",
        &[
            ("Name", "inventory-lb".to_string()),
            // The smallest placement an Application Load Balancer accepts; no EC2 is mounted
            // here, so nothing is established about the subnets themselves.
            ("Subnets.member.1", "subnet-aaaa0001".to_string()),
            ("Subnets.member.2", "subnet-aaaa0002".to_string()),
        ],
    )
    .await;
    let load_balancer_arn = element("the load balancer", &created, "LoadBalancerArn");
    for port in ["80", "8080"] {
        elbv2(
            "the listener",
            &emulator.router,
            "CreateListener",
            &[
                ("LoadBalancerArn", load_balancer_arn.clone()),
                ("Protocol", "HTTP".to_string()),
                ("Port", port.to_string()),
                ("DefaultActions.member.1.Type", "fixed-response".to_string()),
                (
                    "DefaultActions.member.1.FixedResponseConfig.StatusCode",
                    "200".to_string(),
                ),
            ],
        )
        .await;
    }

    // The NAME the load balancer publishes to be reached by, read from the plane that owns
    // the record: that name is what a client resolves, and what the discovered API's host
    // must be.
    let published_host = {
        let state = service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::service_state(
            &*emulator.engine,
        )
        .expect("the load balancer plane's store");
        let store = state.lock();
        store
            .load_balancers
            .get(&load_balancer_arn)
            .expect("the load balancer the create minted")
            .published_host
            .clone()
    };
    let listeners: Vec<(String, Identity)> = [80_i64, 8080]
        .into_iter()
        .map(|port| {
            (
                format!("the listener on {port}"),
                Identity::new("ANY", &published_host, port, "/", &load_balancer_arn),
            )
        })
        .collect();

    // A crawl of another source finds no API of this one.
    crawl(&emulator, &[API_GATEWAY], &[]).await;
    for (case, identity) in &listeners {
        assert_absent(
            &emulator.router,
            &format!("{case}, with only API_GATEWAY crawled"),
            identity,
        )
        .await;
    }

    crawl(&emulator, &[ELB], &[]).await;
    for (case, identity) in &listeners {
        assert_found(
            &emulator.router,
            case,
            identity,
            ELB,
            // The load balancer was created without a scheme, so it is the documented
            // default — internet-facing — which is reachable from the public internet.
            "PUBLIC",
        )
        .await;
    }
    // A port no listener answers on is no API of this load balancer.
    assert_absent(
        &emulator.router,
        "a port the load balancer has no listener on",
        &Identity::new("ANY", &published_host, 443, "/", &load_balancer_arn),
    )
    .await;
}

/// An enabled CloudFront distribution is one discovered API, at the domain name it publishes
/// for viewers.
#[tokio::test]
async fn an_enabled_distribution_is_discovered_for_the_cloudfront_source() {
    let emulator = emulator();
    // A configuration over one origin this emulator really serves, which is all a create
    // needs to be accepted.
    let config = format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{CLOUDFRONT_API_VERSION}/\">\
         <CallerReference>inventory-distribution</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>cloudfront.amazonaws.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL>\
         </DefaultCacheBehavior>\
         <Comment>inventory-distribution</Comment>\
         <Enabled>true</Enabled>\
         </DistributionConfig>"
    );
    let created = cloudfront(
        "the distribution",
        &emulator.router,
        "POST",
        &format!("/{CLOUDFRONT_API_VERSION}/distribution"),
        Some(&config),
        201,
    )
    .await;
    let arn = element("the distribution", &created, "ARN");
    let domain_name = element("the distribution", &created, "DomainName");
    // A front door publishes ONE value for a viewer to reach it by, a bare `host[:port]`,
    // while an inventory item reports the host and the port apart.
    let (host, port) = match domain_name.rsplit_once(':') {
        Some((host, port)) => (host.to_string(), port.parse::<i64>().unwrap_or(HTTPS_PORT)),
        None => (domain_name.clone(), HTTPS_PORT),
    };
    let identity = Identity::new("ANY", &host, port, "/", &arn);

    assert_absent(
        &emulator.router,
        "the distribution before any crawl",
        &identity,
    )
    .await;

    crawl(&emulator, &[CLOUDFRONT], &[]).await;
    assert_found(
        &emulator.router,
        "the distribution",
        &identity,
        CLOUDFRONT,
        // A distribution's edge answers viewers on the public internet.
        "PUBLIC",
    )
    .await;
}
