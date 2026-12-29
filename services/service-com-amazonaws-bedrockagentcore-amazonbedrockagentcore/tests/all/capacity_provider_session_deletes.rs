// SPDX-License-Identifier: CC0-1.0

//! What `DeleteCapacityProviderSession` answers for a session the capacity provider is NOT
//! running, driven over this service's own wire.
//!
//! THE RULE: a delete of a capacity provider session reports the resource its PATH ADDRESSED —
//! the session — so every `DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId}`
//! that resolves no live session is refused the modelled `ResourceNotFoundException` (HTTP 404)
//! with the sentence AWS words for a missing session: `CapacityProviderSession not found: ` and
//! the session id the request carried, verbatim. The provider the session was nested under is
//! never what this refusal names, so a delete naming a capacity provider this account does not
//! hold is answered about the session too — a provider that is not there runs no session either.
//!
//! The rows span what the rule generalises over: the FORM of the session id the request carries
//! (the shortest the shape admits, a hyphenated one, one carrying underscores, and the longest
//! the shape admits) and WHICH step of the path does not resolve (a provider this account holds
//! that is running no such session, and a provider this account does not hold at all). A session
//! id a caller chose is echoed into the sentence exactly as sent, which is why each row asserts
//! on its own id rather than on one recorded value.
//!
//! The LIVE half of the lifecycle — the managed Amazon EC2 instance a session runs on, and its
//! termination when the session is deleted — needs that service's store beside both AgentCore
//! planes and is driven over the whole assembled emulator
//! (`core/router/tests/all/agentcore_capacity_provider_session_managed_instance.rs`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every call signs for.
const REGION: &str = "us-east-1";

/// The operator role a capacity provider is managed as, inside `RoleArn`'s own pattern.
const OPERATOR_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentCoreCapacityProviderOperator";

/// The `OperatingSystem` and the instance type the provider of this suite launches with.
const OPERATING_SYSTEM: &str = "LINUX_X86_64";
const INSTANCE_TYPE: &str = "m5.large";

/// A subnet and a security group of the right FORM: which network the provider names is not the
/// subject here, the refusals below being decided before any instance is placed.
const SUBNET_ID: &str = "subnet-0123456789abcdef0";
const SECURITY_GROUP_ID: &str = "sg-0123456789abcdef0";

/// Both AgentCore planes over one shared engine, exactly as the router mounts them: a capacity
/// provider is created through the CONTROL plane and its sessions are deleted through the data
/// plane.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One request to `host`, answered as `(status, document)`.
async fn send(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    path: &str,
    body: Vec<u8>,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// `PUT /capacity-providers` on the CONTROL plane, and the id it minted.
async fn create_capacity_provider(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/capacity-providers",
        json!({
            "name": name,
            "permissionsConfiguration": {
                "capacityProviderOperatorRoleArn": OPERATOR_ROLE_ARN,
            },
            "computeConfiguration": {
                "ec2Configuration": {
                    "launchTemplateSource": {
                        "launchParameters": {
                            "operatingSystem": OPERATING_SYSTEM,
                            "instanceRequirements": {"allowedInstanceTypes": [INSTANCE_TYPE]},
                        }
                    },
                    "vpcConfiguration": {
                        "subnets": [SUBNET_ID],
                        "securityGroups": [SECURITY_GROUP_ID],
                    },
                }
            },
        })
        .to_string()
        .into_bytes(),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateCapacityProvider({name:?}) must be accepted, got {status} with {created}"
    );
    created["capacityProviderId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateCapacityProvider answered no id: {created}"))
        .to_string()
}

/// `DELETE /capacity-providers/{capacityProviderId}/sessions/{sessionId}` on the DATA plane.
async fn delete_session(
    router: &MultiServiceRouter,
    capacity_provider_id: &str,
    session_id: &str,
) -> (u16, Value) {
    send(
        router,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        "DELETE",
        &format!(
            "/capacity-providers/{}/sessions/{}",
            label(capacity_provider_id),
            label(session_id)
        ),
        Vec::new(),
    )
    .await
}

/// The error code a refusal carries, read off the `__type` its restJson1 document names the
/// shape in.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// A delete that resolves no live session is refused about the SESSION the path addressed,
/// naming the id the request carried — whether the provider holds no such session or the account
/// holds no such provider.
#[tokio::test]
async fn deleting_a_session_the_provider_never_started_is_refused_naming_it() {
    let router = emulator();
    let capacity_provider_id = create_capacity_provider(&router, "sessionRefusalProvider").await;
    // A `capacityProviderId` of the right form (`CapacityProviderId` is
    // `^[a-zA-Z][a-zA-Z0-9_]{0,47}-[a-zA-Z0-9]{10}$`, len 12..59) that was never created, so the
    // path's first step resolves nothing.
    let unheld_provider = "neverCreated-0a1b2c3d4e";

    // (case, the `capacityProviderId` the path carries, the `sessionId` the path carries) — every
    // form of session id the shape admits, against both a provider this account holds and one it
    // does not, so no row is the specification.
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "the shortest id the shape admits",
            capacity_provider_id.as_str(),
            "a".to_string(),
        ),
        (
            "a hyphenated id a caller chose",
            capacity_provider_id.as_str(),
            "sim2real-never-0123456789abcdef".to_string(),
        ),
        (
            "an id carrying underscores",
            capacity_provider_id.as_str(),
            "session_never_started_0001".to_string(),
        ),
        (
            "the longest id the shape admits",
            capacity_provider_id.as_str(),
            "s".repeat(100),
        ),
        (
            "a provider this account does not hold",
            unheld_provider,
            "any-session-0001".to_string(),
        ),
        (
            "a provider this account does not hold, shortest session id",
            unheld_provider,
            "a".to_string(),
        ),
        (
            "a provider this account does not hold, longest session id",
            unheld_provider,
            "s".repeat(100),
        ),
    ];
    for (case, provider_id, session_id) in rows {
        let (status, refused) = delete_session(&router, provider_id, &session_id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected HTTP 404 for a path that resolves no live session, got \
             {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled not-found error, got {refused}"
        );
        assert_eq!(
            refused["message"].as_str().unwrap_or_default(),
            format!("CapacityProviderSession not found: {session_id}"),
            "case {case:?}: expected the sentence to name the session the request carried, got \
             {refused}"
        );
        assert!(
            !refused["message"]
                .as_str()
                .unwrap_or_default()
                .contains(provider_id),
            "case {case:?}: expected the refusal not to name the capacity provider, got {refused}"
        );
    }
}
