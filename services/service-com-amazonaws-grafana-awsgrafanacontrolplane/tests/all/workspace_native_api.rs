// SPDX-License-Identifier: CC0-1.0

//! The address a workspace's Grafana console and HTTP API are announced at, across EVERY
//! projection of the workspace that carries it — and that the announced address is one this
//! emulator answers that workspace's Grafana HTTP API on.
//!
//! The rule under test: `WorkspaceDescription$endpoint` and `WorkspaceSummary$endpoint`
//! carry the workspace's own DNS NAME — the workspace id, the fixed `grafana-workspace`
//! label, the region the request was served in, and the DNS suffix an endpoint of this
//! provider sits beneath — as a bare host with no scheme, no port and no path. Every
//! operation that reports a workspace reports that one value for it, two workspaces of one
//! emulator are announced at two different names because the name carries the id, the value
//! does not depend on which address the control-plane request itself arrived at, and a client
//! that splices a Grafana route onto the value (`https://<endpoint>/api/org`, the splice the
//! member's own documentation invites) reaches the Grafana HTTP API of the workspace the
//! name states. The name is one this emulator RESOLVES as well as answers: mounting the service
//! records it as the publisher of its workspaces' endpoint names
//! (`crate::state::register_published_names`), so a resolver of this emulator answers the
//! announced name with the address that API is served at.
//!
//! The rows differ along the address the control-plane call reached this emulator at
//! (loopback by address on two ports, loopback by name, an IPv6 literal, a routable private
//! address, a host naming the real service's own endpoint, and no `Host` at all) — none of
//! which the announced name depends on — along the projection the endpoint was read from
//! (`CreateWorkspace`, `DescribeWorkspace`, `UpdateWorkspace`, the `ListWorkspaces` summary
//! and `DeleteWorkspace`), along the workspace, of which there are two per row, and along the
//! region the create was signed for, which the announced name's region label is read from.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_grafana_awsgrafanacontrolplane::state::LIFECYCLE_TRANSITION;
use service_com_amazonaws_grafana_awsgrafanacontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// How long a case waits for a status the clock owes a workspace before giving up. Far
/// above the transition span, so a loaded host still reaches it; nothing asserts on how
/// long it actually took.
const STATUS_DEADLINE: Duration = LIFECYCLE_TRANSITION.saturating_mul(20);

/// How often such a wait looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// What a call answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

fn emulator() -> MultiServiceRouter {
    mounted().0
}

/// The same emulator, with the shared engine it was mounted on — which is where the register of
/// published resource names lives, so a case can ask what the announced endpoint RESOLVES to.
fn mounted() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A SigV4 credential scope naming this service in `region`: it is what routes a
/// control-plane request here, and the region the workspace's ARNs belong to.
fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/grafana/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// The endpoint the workspace `id` is announced at in `region`, spelled out here
/// independently of the crate's own constants: its own DNS name, and nothing else.
fn expected_endpoint(id: &str, region: &str) -> String {
    format!("{id}.grafana-workspace.{region}.amazonaws.com")
}

/// The `Host` header and the request path a client builds to reach `route` under the
/// announced `endpoint` — the splice `https://<endpoint><route>` performed on the parts an
/// HTTP request carries them in.
fn addressed(endpoint: &str, route: &str) -> (String, String) {
    match endpoint.split_once('/') {
        Some((host, path)) => (host.to_string(), format!("/{path}{route}")),
        None if route.is_empty() => (endpoint.to_string(), "/".to_string()),
        None => (endpoint.to_string(), route.to_string()),
    }
}

/// One request through the router, with an explicit `Host` (omitted when empty) and an
/// optional `Authorization` header.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    host: &str,
    authorization: Option<&str>,
    body: Option<Value>,
) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder().method(method).uri(uri);
    if !host.is_empty() {
        builder = builder.header("host", host);
    }
    if let Some(authorization) = authorization {
        builder = builder.header("authorization", authorization);
    }
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Answer { status, body }
}

/// One control-plane call in `region`, reaching the emulator at `host`.
async fn call(
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> Answer {
    send(router, method, uri, host, Some(&signed_for(region)), body).await
}

/// A call to the workspace's own Grafana HTTP API at the address the control plane announced
/// for it: the `route` spliced onto `endpoint`, with no SigV4 credential — a Grafana client
/// has none — and only the bearer `authorization` given.
async fn native(
    router: &MultiServiceRouter,
    endpoint: &str,
    route: &str,
    authorization: Option<&str>,
) -> Answer {
    let (host, path) = addressed(endpoint, route);
    send(router, "GET", &path, &host, authorization, None).await
}

/// Create one workspace named `name` in `region`: its id, and the endpoint the create
/// announced.
async fn create_workspace(
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    name: &str,
) -> (String, String) {
    let created = call(
        router,
        region,
        host,
        "POST",
        "/workspaces",
        Some(json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": "SERVICE_MANAGED",
            "authenticationProviders": ["SAML"],
            "workspaceName": name,
            "workspaceRoleArn": "arn:aws:iam::000000000000:role/grafana-workspace",
        })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {name:?}: the workspace must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.body["workspace"]["id"]
        .as_str()
        .expect("CreateWorkspace answers an id")
        .to_string();
    let endpoint = created.body["workspace"]["endpoint"]
        .as_str()
        .expect("CreateWorkspace answers an endpoint")
        .to_string();
    (id, endpoint)
}

/// Look again until the workspace `id` is ACTIVE — the status the clock owes a new
/// workspace — or the deadline passes. Nothing waits for a fixed time and nothing asserts
/// on elapsed time.
async fn await_active(
    router: &MultiServiceRouter,
    region: &str,
    host: &str,
    id: &str,
) -> Answer {
    let deadline = Instant::now() + STATUS_DEADLINE;
    loop {
        let described = call(
            router,
            region,
            host,
            "GET",
            &format!("/workspaces/{id}"),
            None,
        )
        .await;
        if described.body["workspace"]["status"] == json!("ACTIVE") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "workspace {id} never reached ACTIVE, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The addresses a client reaches this emulator's CONTROL PLANE at. The announced endpoint
/// is a fact about the workspace and the region, so none of them may change it: the rows are
/// here to show exactly that, and they span loopback by address and by name, an IPv6
/// literal, a routable private address, a name of an operator's own, the real service's own
/// endpoint host, and a request carrying no `Host` at all.
fn client_addresses() -> [(&'static str, &'static str); 8] {
    [
        ("loopback by address, the default port", "127.0.0.1:9297"),
        ("loopback by address, another port", "127.0.0.1:34567"),
        ("loopback by name", "localhost:9297"),
        ("an IPv6 loopback literal", "[::1]:9297"),
        ("a routable private address", "10.1.2.3:8443"),
        ("a name of an operator's own", "emu.internal.example:8443"),
        (
            "the real service's own endpoint host",
            "grafana.us-west-2.amazonaws.com",
        ),
        ("no Host header at all", ""),
    ]
}

#[tokio::test]
async fn every_projection_reports_the_one_endpoint_the_workspace_is_announced_at() {
    // The regions the creates are signed for: the announced name carries the region as its
    // third label, so consecutive rows are read in different ones.
    let regions = ["eu-west-1", "us-west-2", "ap-southeast-3"];
    for (index, (case, host)) in client_addresses().into_iter().enumerate() {
        let region = regions[index % regions.len()];
        let router = emulator();

        // Two workspaces, so a projection reporting the other record's address cannot
        // pass: the name carries the workspace's own id, so the two differ.
        let (first_id, first_created_endpoint) =
            create_workspace(&router, region, host, "monitoring").await;
        let (second_id, second_created_endpoint) =
            create_workspace(&router, region, host, "reporting").await;
        assert_ne!(
            first_created_endpoint, second_created_endpoint,
            "case {case:?} in {region:?}: each workspace is announced at a name carrying its \
             own id, got {first_created_endpoint:?} for both"
        );

        for (which, id, created_endpoint) in [
            ("the first workspace", &first_id, &first_created_endpoint),
            ("the second workspace", &second_id, &second_created_endpoint),
        ] {
            let want = expected_endpoint(id, region);
            assert_eq!(
                created_endpoint, &want,
                "case {case:?}/{which:?} in {region:?}: CreateWorkspace must announce the \
                 workspace's own DNS name, expected {want:?}, got {created_endpoint:?}"
            );
            // The first three labels are what a client parses the workspace id and the
            // region back out of.
            let labels: Vec<&str> = created_endpoint.split('.').collect();
            assert_eq!(
                &labels[..3],
                &[id.as_str(), "grafana-workspace", region],
                "case {case:?}/{which:?} in {region:?}: the first three labels must name the \
                 workspace, the fixed label and the region, got {created_endpoint:?}"
            );
            // No scheme and no port, exactly as the value the real service announces carries
            // none, so the splice a client performs on it stays a well-formed URL.
            assert!(
                !created_endpoint.contains("://")
                    && !created_endpoint.contains(':')
                    && !created_endpoint.contains('/'),
                "case {case:?}/{which:?} in {region:?}: an announced endpoint carries no \
                 scheme, port or path, got {created_endpoint:?}"
            );

            // An update is accepted only once the workspace is up, so wait for the status
            // the clock owes it rather than for a span of time.
            let described = await_active(&router, region, host, id).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}/{which:?} in {region:?}: DescribeWorkspace must answer 200, \
                 got {} with {:?}",
                described.status, described.body
            );

            // And the announced name is one this emulator answers that workspace's Grafana
            // HTTP API on: a request to it carrying no credential is refused by the Grafana
            // API for want of one rather than by the router for naming nothing it serves.
            let unauthenticated = native(&router, created_endpoint, "/api/org", None).await;
            assert_eq!(
                unauthenticated.status, 401,
                "case {case:?}/{which:?} in {region:?}: the announced endpoint must serve the \
                 workspace's Grafana API, got {} with {:?}",
                unauthenticated.status, unauthenticated.body
            );

            let updated = call(
                &router,
                region,
                host,
                "PUT",
                &format!("/workspaces/{id}"),
                Some(json!({"workspaceDescription": format!("{which} updated")})),
            )
            .await;
            assert_eq!(
                updated.status, 202,
                "case {case:?}/{which:?} in {region:?}: UpdateWorkspace must answer 202, got \
                 {} with {:?}",
                updated.status, updated.body
            );

            let listed = call(&router, region, host, "GET", "/workspaces", None).await;
            assert_eq!(
                listed.status, 200,
                "case {case:?}/{which:?} in {region:?}: ListWorkspaces must answer 200, got \
                 {} with {:?}",
                listed.status, listed.body
            );
            let summary = listed.body["workspaces"]
                .as_array()
                .and_then(|workspaces| {
                    workspaces
                        .iter()
                        .find(|workspace| workspace["id"] == json!(id))
                        .cloned()
                })
                .unwrap_or(Value::Null);

            // The accepted update is still in flight, which a delete is refused for
            // (`ConflictException`), so the record settles first — as a client deleting
            // after an update has to.
            await_active(&router, region, host, id).await;
            let deleted = call(
                &router,
                region,
                host,
                "DELETE",
                &format!("/workspaces/{id}"),
                None,
            )
            .await;
            assert_eq!(
                deleted.status, 202,
                "case {case:?}/{which:?} in {region:?}: DeleteWorkspace must answer 202, got \
                 {} with {:?}",
                deleted.status, deleted.body
            );

            // One name, reported by every projection that carries it.
            for (projection, reported) in [
                ("DescribeWorkspace", &described.body["workspace"]["endpoint"]),
                ("UpdateWorkspace", &updated.body["workspace"]["endpoint"]),
                ("the ListWorkspaces summary", &summary["endpoint"]),
                ("DeleteWorkspace", &deleted.body["workspace"]["endpoint"]),
            ] {
                assert_eq!(
                    *reported,
                    json!(want),
                    "case {case:?}/{which:?} in {region:?} read from {projection}: expected \
                     the endpoint {want:?}, got {reported:?}"
                );
            }
        }
    }
}

/// The announced endpoint is a name something in this emulator RESOLVES: the service records
/// itself as the publisher of its workspaces' endpoint names when it is mounted, so a resolver
/// of this emulator answers the very name the control plane handed out with the address the
/// Grafana HTTP API behind it is served at.
///
/// The rows differ along what the rule generalises over: a workspace the account holds, a
/// well-formed id it does not, a name of the zone that names no workspace at all, and a
/// workspace whose accepted deletion has fallen due — after which its own name no longer
/// resolves.
#[tokio::test]
async fn the_announced_endpoint_is_a_name_this_emulator_resolves() {
    use ::service_common::published_resource_names::{
        PublishedNameAnswer, PublishedResourceNameRegister,
    };

    let (router, engine) = mounted();
    let region = "eu-west-1";
    let host = "127.0.0.1:9297";
    let register =
        PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");

    let (id, endpoint) = create_workspace(&router, region, host, "resolvable").await;
    assert_eq!(
        endpoint,
        expected_endpoint(&id, region),
        "the create must announce the workspace's own DNS name, got {endpoint:?}"
    );

    // The published name resolves to the interface this emulator is bound on, which is where
    // the workspace's Grafana HTTP API is served.
    let resolved = register.addresses_of(&endpoint);
    assert_eq!(
        resolved,
        vec![::emulator_server::DEFAULT_BIND_ADDRESS],
        "case \"the announced endpoint\": expected the address this emulator is bound on, got \
         {resolved:?}"
    );

    // A well-formed workspace id the account does not hold is a name the zone establishes does
    // NOT exist, rather than one nothing could answer for.
    let unminted = expected_endpoint("g-ffffffffff", region);
    assert!(
        matches!(
            register.answer(&unminted),
            Some(PublishedNameAnswer::Nonexistent(_))
        ),
        "case \"an id the account does not hold\": expected the name to be established absent, \
         got {:?}",
        register.answer(&unminted)
    );

    // A name of no workspace at all is one this service says nothing about, so the resolver
    // that asked goes on with its own reading of it.
    for outside in [
        format!("grafana-workspace.{region}.amazonaws.com"),
        format!("grafana.{region}.amazonaws.com"),
    ] {
        assert_eq!(
            register.answer(&outside),
            None,
            "case {outside:?}: expected a name this service says nothing about"
        );
    }

    // And once the removal the clock owes the workspace has fallen due, its own name stops
    // resolving: the register is answered out of the live store, never out of a copy.
    await_active(&router, region, host, &id).await;
    let deleted = call(
        &router,
        region,
        host,
        "DELETE",
        &format!("/workspaces/{id}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 202,
        "the delete must be accepted, got {} with {:?}",
        deleted.status, deleted.body
    );
    let deadline = Instant::now() + STATUS_DEADLINE;
    loop {
        if register.addresses_of(&endpoint).is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"a released workspace\": its name must stop resolving, still answered {:?}",
            register.answer(&endpoint)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The announced endpoint serves the workspace's Grafana HTTP API end to end: a credential
/// the control plane minted for a workspace, presented at that workspace's announced name, is
/// answered from that workspace's own record — and since the name carries the workspace, a
/// credential of ANOTHER workspace presented there authenticates nothing.
///
/// This is the flow a client that reads `endpoint` performs, and the rows differ along the
/// address the client reached the control plane at and along which of the two workspaces'
/// credentials is presented where.
#[tokio::test]
async fn a_client_following_the_announced_endpoint_reaches_the_workspaces_grafana_api() {
    for (case, host) in client_addresses() {
        let router = emulator();
        let region = "us-west-2";
        let (id, endpoint) = create_workspace(&router, region, host, "observability").await;
        let (other_id, other_endpoint) = create_workspace(&router, region, host, "reporting").await;
        assert_eq!(
            endpoint,
            expected_endpoint(&id, region),
            "case {case:?}: the create must announce the workspace's own DNS name, got \
             {endpoint:?}"
        );
        assert_ne!(
            other_endpoint, endpoint,
            "case {case:?}: each workspace is announced at its own name, got {endpoint:?} \
             for both"
        );
        await_active(&router, region, host, &id).await;
        await_active(&router, region, host, &other_id).await;

        // (which, the workspace, its announced name, its organization, the OTHER name)
        let rows = [
            (
                "the first workspace",
                &id,
                &endpoint,
                "observability",
                &other_endpoint,
            ),
            (
                "the second workspace",
                &other_id,
                &other_endpoint,
                "reporting",
                &endpoint,
            ),
        ];
        for (which, workspace_id, own_endpoint, organization, foreign_endpoint) in rows {
            let key = call(
                &router,
                region,
                host,
                "POST",
                &format!("/workspaces/{workspace_id}/apikeys"),
                Some(
                    json!({"keyName": "dashboards", "keyRole": "ADMIN", "secondsToLive": 3_600}),
                ),
            )
            .await;
            assert_eq!(
                key.status, 200,
                "case {case:?}/{which}: CreateWorkspaceApiKey must mint the key, got {} with \
                 {:?}",
                key.status, key.body
            );
            let secret = key.body["key"].as_str().unwrap_or_default().to_string();
            let bearer = format!("Bearer {secret}");

            let org = native(&router, own_endpoint, "/api/org", Some(&bearer)).await;
            assert_eq!(
                org.status, 200,
                "case {case:?}/{which}: the minted key must authenticate at the announced \
                 endpoint {own_endpoint:?}, got {} with {:?}",
                org.status, org.body
            );
            assert_eq!(
                org.body["id"],
                json!(1),
                "case {case:?}/{which}: the organization must report its id, got {:?}",
                org.body
            );
            assert_eq!(
                org.body["name"],
                json!(organization),
                "case {case:?}/{which}: the announced name must reach the organization \
                 {organization:?}, read off the workspace record, got {:?}",
                org.body
            );

            // The name says WHICH workspace is addressed, so a credential of one workspace
            // authenticates nothing at another's name.
            let foreign = native(&router, foreign_endpoint, "/api/org", Some(&bearer)).await;
            assert_eq!(
                foreign.status, 401,
                "case {case:?}/{which}: a credential of one workspace must not authenticate \
                 at {foreign_endpoint:?}, got {} with {:?}",
                foreign.status, foreign.body
            );
        }
    }
}
