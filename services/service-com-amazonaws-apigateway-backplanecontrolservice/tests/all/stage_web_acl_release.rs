// SPDX-License-Identifier: CC0-1.0

//! What a web ACL's binding to a STAGE does when the stage is not there — before it is
//! created, and after it is deleted — end to end over the wire.
//!
//! Two rules, each asserted over a table that spans its class rather than one recorded
//! call:
//!
//! * `AssociateWebACL` puts a web ACL in front of a resource the service that owns it
//!   HOLDS, and an API Gateway stage ARN that names no stage of this account is refused in
//!   the class that stage's absence establishes: where this account HOLDS the REST API the
//!   stage is named under, API Gateway states that it has no such stage, so the refusal is
//!   the terminal `WAFNonexistentItemException`, "AWS WAF couldn't perform the operation
//!   because your resource doesn't exist."; where the api-id names no API either, nothing
//!   about the stage could be retrieved and the refusal stays the propagation-aware
//!   `WAFUnavailableEntityException`, "AWS WAF couldn't retrieve the resource that you
//!   requested. Retry your request.". Either way nothing is bound, the web ACL
//!   keeps the resources it already protects, and the SAME call is accepted once the stage
//!   exists.
//! * A web ACL protects a resource that exists, so deleting the stage releases the binding:
//!   `ListResourcesForWebACL` stops reporting the stage, WAF resolves no web ACL for its
//!   ARN, a sibling stage of the same api keeps its own binding, and the web ACL — blocked
//!   from deletion while something is in front of it — becomes deletable once the last
//!   stage it protected is gone.
//!
//! Every call goes through the real wire path, with API Gateway and WAFv2 mounted on ONE
//! shared engine behind the multi-service router, which is what lets a stage's delete reach
//! the binding the wafv2 control plane stored.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region both control planes are addressed in, and the one every stage ARN below
/// names: a stage's ARN carries the Region its api was created in.
const REGION: &str = "us-east-1";

/// The `Scope` an API Gateway stage's web ACL lives in: a stage is a REGIONAL resource.
const SCOPE: &str = "REGIONAL";

/// The sentence `WAFNonexistentItemException` carries, as recorded. Spelled out here rather
/// than imported, so this suite pins the text and not merely its reuse.
const NONEXISTENT_ITEM: &str =
    "AWS WAF couldn’t perform the operation because your resource doesn’t exist.";

/// The sentence `WAFUnavailableEntityException` carries, as recorded — the refusal the
/// ASSOCIATION answers for a target it could not retrieve. Spelled out for the same reason.
const UNAVAILABLE_ENTITY: &str =
    "AWS WAF couldn’t retrieve the resource that you requested. Retry your request.";

/// One emulator with API Gateway and WAFv2 mounted on a single shared engine.
struct Edge {
    router: MultiServiceRouter,
}

impl Edge {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The tests exercise the services, not SigV4: the control-plane requests carry a
        // credential scope so the router can name the target service.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_wafv2_awswaf_20190729::EmulatedService::new(Arc::clone(&engine)),
        );
        Self { router }
    }

    /// One API Gateway control-plane call, answering its status and parsed body.
    async fn api_call(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        let payload = body.map(|value| value.to_string()).unwrap_or_default();
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", format!("apigateway.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/apigateway/aws4_request, \
                     SignedHeaders=host, Signature=0"
                ),
            )
            .header("content-type", "application/json")
            .body(Bytes::from(payload))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// An API Gateway control-plane call that must be accepted with `expected`.
    async fn api_ok(&self, method: &str, uri: &str, body: Option<Value>, expected: u16) -> Value {
        let (status, parsed) = self.api_call(method, uri, body).await;
        assert_eq!(
            status, expected,
            "case {method} {uri}: expected {expected}, got {status} with {parsed}"
        );
        parsed
    }

    /// One WAFv2 call, answering its status and parsed body.
    async fn waf_call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("https://wafv2.example.com/")
            .header("host", "wafv2.example.com")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AWSWAF_20190729.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLEWAFV2/20260101/{REGION}/wafv2/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=00"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("the test request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
        };
        (status, parsed)
    }

    /// A WAFv2 call that must succeed.
    async fn waf_ok(&self, operation: &str, body: Value) -> Value {
        let (status, parsed) = self.waf_call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {operation}: expected 200, got {status} with {parsed}"
        );
        parsed
    }

    /// A WAFv2 call that must be REFUSED, answering the `(code, message)` it was refused
    /// with.
    async fn waf_refused(&self, operation: &str, body: Value, case: &str) -> (String, String) {
        let (status, parsed) = self.waf_call(operation, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {operation} to be refused with 400, got {status} with \
             {parsed}"
        );
        let code = parsed["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the refusal names its type, got {parsed}"))
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string();
        let message = parsed["Message"]
            .as_str()
            .or_else(|| parsed["message"].as_str())
            .unwrap_or_default()
            .to_string();
        (code, message)
    }

    /// The resource ARNs the web ACL `web_acl_arn` is reported as being in front of, of the
    /// API Gateway kind.
    async fn protected(&self, web_acl_arn: &str) -> Vec<String> {
        let listed = self
            .waf_ok(
                "ListResourcesForWebACL",
                json!({ "WebACLArn": web_acl_arn, "ResourceType": "API_GATEWAY" }),
            )
            .await;
        listed["ResourceArns"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect()
    }
}

/// The ARN `AssociateWebACL` binds a web ACL to a REST API stage by:
/// `arn:aws:apigateway:{region}::/restapis/{api-id}/stages/{stage}`, the one form
/// `AssociateWebACLRequest$ResourceArn` documents for an API Gateway stage.
fn stage_arn(api: &str, stage: &str) -> String {
    format!("arn:aws:apigateway:{REGION}::/restapis/{api}/stages/{stage}")
}

/// A `VisibilityConfig`, which every web ACL and rule declares.
fn visibility(metric: &str) -> Value {
    json!({
        "SampledRequestsEnabled": true,
        "CloudWatchMetricsEnabled": true,
        "MetricName": metric,
    })
}

/// One web ACL this account holds: its ARN, its id and the lock token a write of it
/// presents.
struct WebAcl {
    arn: String,
    id: String,
    lock_token: String,
    name: String,
}

/// Create a web ACL that allows by default and runs no rules.
async fn create_web_acl(edge: &Edge, name: &str) -> WebAcl {
    let created = edge
        .waf_ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "Rules": [],
            }),
        )
        .await;
    WebAcl {
        arn: created["Summary"]["ARN"]
            .as_str()
            .expect("Summary.ARN")
            .to_string(),
        id: created["Summary"]["Id"]
            .as_str()
            .expect("Summary.Id")
            .to_string(),
        lock_token: created["Summary"]["LockToken"]
            .as_str()
            .expect("Summary.LockToken")
            .to_string(),
        name: name.to_string(),
    }
}

/// An api with one deployment, deployed into `stages`. Answers the api id and the
/// deployment id, so a case can create a further stage of the same deployment.
async fn deployed_api(edge: &Edge, name: &str, stages: &[&str]) -> (String, String) {
    let created = edge
        .api_ok("POST", "/restapis", Some(json!({ "name": name })), 201)
        .await;
    let api = created["id"].as_str().expect("the api id").to_string();
    // A deployment is of an api that has something to serve, so the api carries one
    // resource with a `MOCK`-integrated method before it is deployed.
    let root = created["rootResourceId"]
        .as_str()
        .expect("the root resource id")
        .to_string();
    let resource = edge
        .api_ok(
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": "orders" })),
            201,
        )
        .await;
    let resource = resource["id"].as_str().expect("the resource id").to_string();
    edge.api_ok(
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({ "authorizationType": "NONE" })),
        201,
    )
    .await;
    edge.api_ok(
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({ "type": "MOCK" })),
        201,
    )
    .await;
    let mut deployment = String::new();
    for (index, stage) in stages.iter().enumerate() {
        if index == 0 {
            let created = edge
                .api_ok(
                    "POST",
                    &format!("/restapis/{api}/deployments"),
                    Some(json!({ "stageName": stage })),
                    201,
                )
                .await;
            deployment = created["id"]
                .as_str()
                .expect("the deployment id")
                .to_string();
        } else {
            edge.api_ok(
                "POST",
                &format!("/restapis/{api}/stages"),
                Some(json!({ "stageName": stage, "deploymentId": deployment })),
                201,
            )
            .await;
        }
    }
    (api, deployment)
}

/// A stage ARN that names no stage of this account is refused by the ASSOCIATION in the
/// class its absence establishes, nothing is bound, and the same call is
/// accepted once the stage has been created.
///
/// The rows span the ways a stage ARN can name no stage — a stage name no create minted, a
/// name one character from a real one, a stage that existed and was deleted, and an api id
/// nothing minted — against the control that differs from them by that fact alone: the live
/// sibling stage, which binds. The first three name the API this account HOLDS, whose owner
/// states that it has no such stage, so they are the terminal class; the last names no API
/// at all, so nothing about its stage could be retrieved and it is the retry-me class.
#[tokio::test]
async fn associating_a_stage_that_does_not_exist_is_refused_in_the_class_its_absence_earns() {
    let edge = Edge::new();
    let web_acl = create_web_acl(&edge, "stage-existence-acl").await;
    let (api, deployment) = deployed_api(&edge, "stage-existence", &["prod"]).await;

    // The live stage binds, and it is the resource the web ACL keeps through every refusal
    // below.
    edge.waf_ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl.arn, "ResourceArn": stage_arn(&api, "prod") }),
    )
    .await;

    // A stage that existed and was deleted: its ARN is well formed and names a resource
    // this account does not hold any more.
    edge.api_ok(
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": "gone", "deploymentId": deployment })),
        201,
    )
    .await;
    edge.api_ok("DELETE", &format!("/restapis/{api}/stages/gone"), None, 202)
        .await;

    // `(case, the ARN, the refusal class its absence earns, that class's own sentence)`.
    let absent: Vec<(&str, String, &str, &str)> = vec![
        (
            "a stage name no create minted",
            stage_arn(&api, "staging"),
            "WAFNonexistentItemException",
            NONEXISTENT_ITEM,
        ),
        (
            "a stage name one character from a real one",
            stage_arn(&api, "prodx"),
            "WAFNonexistentItemException",
            NONEXISTENT_ITEM,
        ),
        (
            "a stage that was deleted",
            stage_arn(&api, "gone"),
            "WAFNonexistentItemException",
            NONEXISTENT_ITEM,
        ),
        (
            "an api id nothing minted",
            stage_arn("zzzzzzzzzz", "prod"),
            "WAFUnavailableEntityException",
            UNAVAILABLE_ENTITY,
        ),
    ];
    for (case, resource_arn, expected_code, expected_message) in &absent {
        let (code, message) = edge
            .waf_refused(
                "AssociateWebACL",
                json!({ "WebACLArn": &web_acl.arn, "ResourceArn": resource_arn }),
                case,
            )
            .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (*expected_code, *expected_message),
            "case {case:?}: the association of a stage that does not exist must be refused \
             in the class that absence establishes"
        );
        let protected = edge.protected(&web_acl.arn).await;
        assert_eq!(
            protected,
            vec![stage_arn(&api, "prod")],
            "case {case:?}: the refusal must bind nothing and keep the live sibling, got \
             {protected:?}"
        );
    }

    // The SAME call, once the stage exists.
    edge.api_ok(
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": "staging", "deploymentId": deployment })),
        201,
    )
    .await;
    edge.waf_ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &web_acl.arn, "ResourceArn": stage_arn(&api, "staging") }),
    )
    .await;
    let protected = edge.protected(&web_acl.arn).await;
    assert!(
        protected.contains(&stage_arn(&api, "staging")),
        "the association of the created stage must be reported, got {protected:?}"
    );
}

/// Deleting the stage releases the web ACL in front of it: the web ACL stops listing it, a
/// sibling stage keeps its own binding, WAF resolves no web ACL for the gone stage's ARN,
/// and the web ACL becomes deletable once the last stage it protected has gone.
///
/// The rows span the two ways a stage stops existing — the stage itself is deleted, and the
/// api carrying it is — because the binding is released by the stage's going, whichever
/// call removes it.
#[tokio::test]
async fn deleting_a_stage_releases_the_web_acl_in_front_of_it() {
    /// What one row removes, and which stages are gone with it.
    struct Case {
        case: &'static str,
        /// Whether the whole api is deleted rather than the one stage.
        delete_the_api: bool,
        /// The stages the web ACL must still protect afterwards.
        left: &'static [&'static str],
    }

    let cases = [
        Case {
            case: "the stage is deleted",
            delete_the_api: false,
            left: &["canary"],
        },
        Case {
            case: "the api carrying the stage is deleted",
            delete_the_api: true,
            left: &[],
        },
    ];

    for (row, case) in cases.iter().enumerate() {
        let edge = Edge::new();
        let web_acl = create_web_acl(&edge, &format!("released-acl-{row}")).await;
        let (api, _) = deployed_api(
            &edge,
            &format!("released-api-{row}"),
            &["prod", "canary"],
        )
        .await;
        for stage in ["prod", "canary"] {
            edge.waf_ok(
                "AssociateWebACL",
                json!({ "WebACLArn": &web_acl.arn, "ResourceArn": stage_arn(&api, stage) }),
            )
            .await;
        }

        // While something is in front of it, the web ACL cannot be deleted.
        let (code, _) = edge
            .waf_refused(
                "DeleteWebACL",
                json!({
                    "Name": &web_acl.name,
                    "Scope": SCOPE,
                    "Id": &web_acl.id,
                    "LockToken": &web_acl.lock_token,
                }),
                case.case,
            )
            .await;
        assert_eq!(
            code, "WAFAssociatedItemException",
            "case {:?}: a web ACL in front of a stage must not be deletable",
            case.case
        );

        if case.delete_the_api {
            edge.api_ok("DELETE", &format!("/restapis/{api}"), None, 202)
                .await;
        } else {
            edge.api_ok("DELETE", &format!("/restapis/{api}/stages/prod"), None, 202)
                .await;
        }

        let expected: Vec<String> = case
            .left
            .iter()
            .map(|stage| stage_arn(&api, stage))
            .collect();
        let protected = edge.protected(&web_acl.arn).await;
        assert_eq!(
            protected, expected,
            "case {:?}: expected the web ACL to protect {expected:?}, got {protected:?}",
            case.case
        );

        // WAF resolves no web ACL for the gone stage's ARN: the binding is not there to
        // report, which is the refusal every read of an absent binding carries.
        let (code, message) = edge
            .waf_refused(
                "GetWebACLForResource",
                json!({ "ResourceArn": stage_arn(&api, "prod") }),
                case.case,
            )
            .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            ("WAFNonexistentItemException", NONEXISTENT_ITEM),
            "case {:?}: the gone stage must carry no binding to report",
            case.case
        );

        // Once the last stage the web ACL protected has gone, the web ACL is deletable —
        // and reading it back afterwards reports that it does not exist.
        for stage in case.left {
            edge.api_ok(
                "DELETE",
                &format!("/restapis/{api}/stages/{stage}"),
                None,
                202,
            )
            .await;
        }
        let protected = edge.protected(&web_acl.arn).await;
        assert!(
            protected.is_empty(),
            "case {:?}: expected the web ACL to protect nothing, got {protected:?}",
            case.case
        );
        edge.waf_ok(
            "DeleteWebACL",
            json!({
                "Name": &web_acl.name,
                "Scope": SCOPE,
                "Id": &web_acl.id,
                "LockToken": &web_acl.lock_token,
            }),
        )
        .await;
        let (code, _) = edge
            .waf_refused(
                "GetWebACL",
                json!({ "Name": &web_acl.name, "Scope": SCOPE, "Id": &web_acl.id }),
                case.case,
            )
            .await;
        assert_eq!(
            code, "WAFNonexistentItemException",
            "case {:?}: the deleted web ACL must report that it does not exist",
            case.case
        );
    }
}
