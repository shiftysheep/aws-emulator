// SPDX-License-Identifier: CC0-1.0

//! The CORE NETWORK a core network endpoint attaches to, resolved against the service that owns
//! it.
//!
//! A Cloud WAN core network is Network Manager's resource: its control plane mints it and
//! answers every read of it. `CreateCoreNetworkEndpoint` takes that resource's ARN as an input,
//! so the reference is resolved where it is used — before the Global Resolver the endpoint hangs
//! off is looked up, because an endpoint connects the two and the Cloud WAN side is the one the
//! caller named by ARN.
//!
//! The rule: an ARN naming a core network the account holds is served, and one naming none is
//! refused with the modelled `ValidationException` (HTTP 400) stating the ARN the request
//! supplied — whatever else the request gets wrong, the Global Resolver id included.
//!
//! Both services are mounted on ONE shared engine, exactly as `router/src/lib.rs` mounts them,
//! so the core network this suite creates through Network Manager's own API is the record the
//! reference resolves against. Nothing here writes another service's store.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{Answer, REGION};

/// The Region Network Manager's own requests are signed in. Its control plane is global, and
/// this suite signs every call in one Region for both services.
const NETWORK_MANAGER: &str = "networkmanager";

/// Network Manager and this service over ONE shared engine, as `router/src/lib.rs` mounts them —
/// so the reference a core network endpoint carries resolves against the very store Network
/// Manager minted the core network in.
fn emulator_with_network_manager() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_networkmanager_networkmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_route53globalresolver_ec2dnsglobalresolvercustomerapi::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// One call through `router`, signed for `service` so the router hands it to that service.
async fn call(
    router: &MultiServiceRouter,
    service: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Answer {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    );
    let payload = body.map_or_else(Vec::new, |value| {
        serde_json::to_vec(&value).expect("a serializable request body")
    });
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("authorization", authorization)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = response.body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(bytes).unwrap_or(Value::Null)
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// A core network minted through Network Manager's own API, answered with its ARN.
async fn core_network_arn(router: &MultiServiceRouter) -> String {
    let network = call(
        router,
        NETWORK_MANAGER,
        "POST",
        "/global-networks",
        Some(json!({ "Description": "the account's own network" })),
    )
    .await;
    assert_eq!(
        network.status, 200,
        "setup: CreateGlobalNetwork expected 200, got {} with {}",
        network.status, network.body
    );
    let global_network_id = network
        .member("GlobalNetwork")
        .get("GlobalNetworkId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let core_network = call(
        router,
        NETWORK_MANAGER,
        "POST",
        "/core-networks",
        Some(json!({ "GlobalNetworkId": global_network_id })),
    )
    .await;
    assert_eq!(
        core_network.status, 200,
        "setup: CreateCoreNetwork expected 200, got {} with {}",
        core_network.status, core_network.body
    );
    let arn = core_network
        .member("CoreNetwork")
        .get("CoreNetworkArn")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        arn.starts_with("arn:"),
        "setup: expected the core network's ARN, got {}",
        core_network.body
    );
    arn
}

/// A Global Resolver this suite can attach an endpoint to, answered with its id.
async fn global_resolver_id(router: &MultiServiceRouter) -> String {
    let resolver = call(
        router,
        "route53globalresolver",
        "POST",
        "/global-resolver",
        Some(json!({ "name": "attached", "regions": [REGION] })),
    )
    .await;
    assert_eq!(
        resolver.status, 200,
        "setup: CreateGlobalResolver expected 200, got {} with {}",
        resolver.status, resolver.body
    );
    resolver
        .member("id")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One `ipAddresses` entry every case of this suite carries.
fn one_address() -> Value {
    json!([{ "ipv4Address": "10.0.0.53", "dnsLabel": "hub", "regionScope": "ALL" }])
}

#[tokio::test]
async fn a_core_network_reference_is_resolved_against_the_service_that_owns_it() {
    let router = emulator_with_network_manager();
    let held = core_network_arn(&router).await;
    let resolver = global_resolver_id(&router).await;

    // An ARN naming the core network the account holds is served: the endpoint is minted and
    // reports the reference it was created with.
    let created = call(
        &router,
        "route53globalresolver",
        "POST",
        "/core-network-endpoints",
        Some(json!({
            "coreNetworkArn": held,
            "globalResolverId": resolver,
            "ipAddresses": one_address()
        })),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected the endpoint to be minted, got {} with {}",
        "the core network the account holds", created.status, created.body
    );
    assert_eq!(
        created.text("coreNetworkArn"),
        held,
        "case {:?}: expected the reference the request named, got {}",
        "the core network the account holds", created.body
    );

    // Rows: ARNs naming no core network of this account — one of the same form Network Manager
    // mints with a suffix nothing holds, one in another account, one naming another resource of
    // the same vendor, and one of another vendor altogether. Each is refused with the ARN the
    // request supplied, and each is refused even though the Global Resolver id in the same
    // request names no resolver: the core network is resolved first.
    let unheld = [
        format!("{held}-not-held"),
        held.replace("000000000000", "111111111111"),
        "arn:aws:networkmanager::000000000000:global-network/global-network-0a1b2c3d4e5f6"
            .to_string(),
        format!("arn:aws:route53globalresolver:{REGION}:000000000000:global-resolver/gr-1"),
    ];
    for arn in unheld {
        for (case, resolver_id) in [
            ("with a resolver that exists", resolver.clone()),
            ("with a resolver that does not", "gr-not-here".to_string()),
        ] {
            let case = format!("{arn:.60} {case}");
            let refused = call(
                &router,
                "route53globalresolver",
                "POST",
                "/core-network-endpoints",
                Some(json!({
                    "coreNetworkArn": arn,
                    "globalResolverId": resolver_id,
                    "ipAddresses": one_address()
                })),
            )
            .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected 400, got {} with {}",
                refused.status, refused.body
            );
            assert!(
                refused.error_type.contains("ValidationException"),
                "case {case:?}: expected a ValidationException, got {:?} with {}",
                refused.error_type,
                refused.body
            );
            assert_eq!(
                refused.text("message"),
                format!("[GR-ERR11000] Core network not found for ARN: {arn}."),
                "case {case:?}: expected the core-network miss naming the ARN, got {}",
                refused.body
            );
        }
    }

    // And a core network the owner no longer holds stops resolving: the reference is read off
    // that service's live store on every call, not copied when the endpoint was created.
    let deleted = held
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a core network ARN names its id");
    let removed = call(
        &router,
        NETWORK_MANAGER,
        "DELETE",
        &format!("/core-networks/{deleted}"),
        None,
    )
    .await;
    assert_eq!(
        removed.status, 200,
        "case {:?}: DeleteCoreNetwork expected 200, got {} with {}",
        "the core network is deleted", removed.status, removed.body
    );
    let after = call(
        &router,
        "route53globalresolver",
        "POST",
        "/core-network-endpoints",
        Some(json!({
            "coreNetworkArn": held,
            "globalResolverId": resolver,
            "ipAddresses": one_address()
        })),
    )
    .await;
    assert_eq!(
        after.text("message"),
        format!("[GR-ERR11000] Core network not found for ARN: {held}."),
        "case {:?}: expected the deleted core network to stop resolving, got {}",
        "the core network after its delete", after.body
    );
}
