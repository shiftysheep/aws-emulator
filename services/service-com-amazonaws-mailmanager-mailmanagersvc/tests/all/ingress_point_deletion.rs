// SPDX-License-Identifier: CC0-1.0

//! Deleting an ingress endpoint (`DeleteIngressPoint`), end to end over the wire.
//!
//! RULE: a deleted ingress endpoint is GONE — the read of its id is refused as the resource that
//! does not exist, the listing no longer carries it, deleting it again is refused the same way,
//! and the `ClientToken` the create carried names nothing any more, so a retry under that token
//! creates a new endpoint instead of answering with an id nothing resolves. An id this service
//! holds no endpoint under is refused rather than silently succeeding.
//!
//! Every assertion goes through the real request path — `MultiServiceRouter::dispatch` with
//! `awsJson1_0` bodies, `POST /` and `X-Amz-Target: MailManagerSvc.<Operation>` — so what it pins
//! is the emulator's HTTP behaviour, not an internal helper.
//!
//! The table spans the endpoint kinds the rule covers (every `IngressPointType`, with and without
//! an authentication configuration, on both networks) and the ids a delete can be handed.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_mailmanager_mailmanagersvc::{scaffolded, state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// The region this suite signs for; nothing here depends on which one it is.
const REGION: &str = "eu-west-1";

/// One emulator holding one MailManager service on one shared engine.
struct Harness {
    router: MultiServiceRouter,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The signature itself is not under test here, and the fixed test credential below is not
        // this process's signing key.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and return `(http status, parsed body)`.
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("MailManagerSvc.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261021/{REGION}/ses/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid HTTP request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            json!({})
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation that must be SERVED, and answer its body.
    async fn served(&self, case: &str, operation: &str, body: Value) -> Value {
        let (status, out) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} {out:?}"
        );
        out
    }

    /// The `RuleSetId` and `TrafficPolicyId` an ingress endpoint is created against.
    async fn attachments(&self, case: &str) -> (String, String) {
        let rule_set = self
            .served(
                case,
                "CreateRuleSet",
                json!({ "RuleSetName": format!("rules-{case}"), "Rules": [] }),
            )
            .await;
        let traffic_policy = self
            .served(
                case,
                "CreateTrafficPolicy",
                json!({
                    "TrafficPolicyName": format!("policy-{case}"),
                    "PolicyStatements": [],
                    "DefaultAction": "ALLOW",
                }),
            )
            .await;
        (
            rule_set["RuleSetId"].as_str().unwrap_or_default().to_string(),
            traffic_policy["TrafficPolicyId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        )
    }
}

/// The wire error code of a failure body: the `__type` member, without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .split('#')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// The sentence a failure body carries in the member this service's model declares it in.
fn modelled_message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// The `IngressPointId` of every endpoint the listing reports.
async fn listed(harness: &Harness, case: &str) -> Vec<String> {
    let out = harness.served(case, "ListIngressPoints", json!({})).await;
    out["IngressPoints"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| row["IngressPointId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: see the module docs — a deleted endpoint is gone from every read of it.
#[tokio::test]
async fn a_deleted_ingress_endpoint_resolves_nowhere() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments("delete").await;

    // Rows: every `IngressPointType`, with the authentication configuration each one takes, on
    // both `NetworkConfiguration` variants — the kinds differ in what the create provisions, and
    // the rule holds for each.
    let rows: Vec<(&str, Value)> = vec![
        (
            "an OPEN endpoint on the default network",
            json!({ "IngressPointName": "delete-open", "Type": "OPEN" }),
        ),
        (
            "an AUTH endpoint behind an SMTP password",
            json!({
                "IngressPointName": "delete-auth",
                "Type": "AUTH",
                "IngressPointConfiguration": { "SmtpPassword": "Str0ng!Passw0rd-42" },
                "TlsPolicy": "REQUIRED",
            }),
        ),
        (
            "an AUTH endpoint on a private network, behind a secret",
            json!({
                "IngressPointName": "delete-auth-private",
                "Type": "AUTH",
                "IngressPointConfiguration": {
                    "SecretArn": format!(
                        "arn:aws:secretsmanager:{REGION}:{}:secret:mail-manager-ARnDoM",
                        engine::EMULATOR_ACCOUNT_ID
                    ),
                },
                "NetworkConfiguration": {
                    "PrivateNetworkConfiguration": { "VpcEndpointId": "vpce-0123456789abcdef0" },
                },
            }),
        ),
        (
            "an MTLS endpoint with a trust store",
            json!({
                "IngressPointName": "delete-mtls",
                "Type": "MTLS",
                "IngressPointConfiguration": {
                    "TlsAuthConfiguration": {
                        "TrustStore": {
                            "CAContent":
                                "-----BEGIN CERTIFICATE-----\nTEST\n-----END CERTIFICATE-----\n",
                        },
                    },
                },
            }),
        ),
    ];

    for (case, mut body) in rows {
        body["RuleSetId"] = json!(rule_set_id);
        body["TrafficPolicyId"] = json!(traffic_policy_id);
        let created = harness.served(case, "CreateIngressPoint", body).await;
        let ingress_point_id = created["IngressPointId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no IngressPointId in {created:?}"))
            .to_string();

        // It is there to begin with: the read resolves it and the listing carries it.
        harness
            .served(
                case,
                "GetIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        assert!(
            listed(&harness, case).await.contains(&ingress_point_id),
            "case {case:?}: the created endpoint {ingress_point_id:?} must be listed"
        );

        let (status, out) = harness
            .call(
                "DeleteIngressPoint",
                json!({ "IngressPointId": ingress_point_id }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteIngressPoint to answer 200, got {status} {out:?}"
        );

        // And gone afterwards, from the read, from the listing and from a second delete.
        for operation in ["GetIngressPoint", "DeleteIngressPoint"] {
            let (status, out) = harness
                .call(operation, json!({ "IngressPointId": ingress_point_id }))
                .await;
            assert_eq!(
                status,
                scaffolded::RESOURCE_NOT_FOUND_STATUS,
                "case {case:?}: expected {operation} to refuse the deleted endpoint, got {status} \
                 {out:?}"
            );
            assert_eq!(
                error_code(&out),
                "ResourceNotFoundException",
                "case {case:?}: unexpected error code from {operation}, got {out:?}"
            );
            assert_eq!(
                modelled_message(&out),
                state::ingress_point_not_found_message(&ingress_point_id),
                "case {case:?}: unexpected refusal sentence from {operation}, got {out:?}"
            );
        }
        assert!(
            !listed(&harness, case).await.contains(&ingress_point_id),
            "case {case:?}: the deleted endpoint {ingress_point_id:?} must not be listed"
        );
    }
}

/// RULE: an id this service holds no endpoint under is refused, whatever its shape.
#[tokio::test]
async fn deleting_an_endpoint_that_is_not_there_is_refused() {
    let harness = Harness::new();

    // Rows spanning `IngressPointId`'s modelled 1..100 length: the shortest value, an id of the
    // form this service mints, one carrying the characters an id is written with, and the longest
    // the member admits.
    let rows = [
        "x".to_string(),
        "inp-00000000000000000000000000000000".to_string(),
        "Not-An-Endpoint_9".to_string(),
        "z".repeat(100),
    ];
    for candidate in rows {
        let (status, out) = harness
            .call("DeleteIngressPoint", json!({ "IngressPointId": candidate }))
            .await;
        assert_eq!(
            status,
            scaffolded::RESOURCE_NOT_FOUND_STATUS,
            "case {candidate:?}: expected the delete to be refused, got {status} {out:?}"
        );
        assert_eq!(
            modelled_message(&out),
            state::ingress_point_not_found_message(&candidate),
            "case {candidate:?}: unexpected refusal sentence, got {out:?}"
        );
    }
}

/// RULE: the `ClientToken` of a create whose endpoint has been deleted names nothing, so a retry
/// under that token creates a NEW endpoint rather than answering with an id nothing resolves.
#[tokio::test]
async fn the_client_token_of_a_deleted_create_names_nothing() {
    let harness = Harness::new();
    let (rule_set_id, traffic_policy_id) = harness.attachments("token").await;
    let create = json!({
        "ClientToken": "a-token-of-this-create",
        "IngressPointName": "token-endpoint",
        "Type": "OPEN",
        "RuleSetId": rule_set_id,
        "TrafficPolicyId": traffic_policy_id,
    });

    let first = harness
        .served("first create", "CreateIngressPoint", create.clone())
        .await["IngressPointId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // Before the delete the token is a RETRY of that create, answered with the endpoint it made.
    let retried = harness
        .served("retry before the delete", "CreateIngressPoint", create.clone())
        .await["IngressPointId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        retried, first,
        "a retry under the same token must answer the endpoint the first call created"
    );

    harness
        .served(
            "the delete",
            "DeleteIngressPoint",
            json!({ "IngressPointId": first }),
        )
        .await;

    let after = harness
        .served("retry after the delete", "CreateIngressPoint", create)
        .await["IngressPointId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_ne!(
        after, first,
        "once the endpoint is deleted its token names nothing, so the create must mint a new id"
    );
    harness
        .served(
            "the endpoint of the retry",
            "GetIngressPoint",
            json!({ "IngressPointId": after }),
        )
        .await;
}
