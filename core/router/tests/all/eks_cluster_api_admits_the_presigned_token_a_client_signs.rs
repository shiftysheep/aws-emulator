// SPDX-License-Identifier: CC0-1.0

//! The token a kubeconfig's credential plugin presigns, presented at a cluster's published
//! Kubernetes API on a router that VERIFIES request signatures — the configuration the
//! emulator serves traffic in.
//!
//! RULE: the bearer token a client of an Amazon EKS cluster presents IS a presigned
//! `sts:GetCallerIdentity` request, so the API server decides WHO the request speaks for by
//! having the service that owns that credential's secret verify the request as sent, with
//! the cluster's own name bound into it. A token presigned by a credential this emulator
//! issued, for the cluster it is presented at and inside the window it states, therefore
//! speaks for that principal and is served as the Kubernetes identity the cluster maps it to
//! — while a token whose signature does not cover what was sent speaks for nobody and is
//! refused `401 Unauthorized` carrying the Kubernetes `Status` object of that class.
//!
//! Three services have to agree for that to hold, which is why this suite lives here rather
//! than in the EKS crate: EKS publishes the endpoint and the authority, STS holds the
//! credential whose secret the signature is recomputed with, and the router's own
//! authenticator is what recomputes it. The EKS crate's own suites
//! (`tests/all/kubernetes_api.rs` and the suites built on it) dial a router with
//! verification OFF, where the token service is not asked at all and a token is served on
//! what it NAMES; here the whole flow is signed the way an SDK signs it, so the verified
//! half of that decision is the half under test.
//!
//! The rows differ along what the rule generalises over: whether the token's signature is
//! the one the credential's secret produces over the request as sent (it is; it is not,
//! the signature having been written over), and — for the served row — which path of the
//! API server the token is presented at.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use aws_credential_types::Credentials;
use aws_emulator_router::{build_router, InMemoryEngine};
use aws_sigv4::http_request::{
    sign, SignableBody, SignableRequest, SignatureLocation, SigningSettings,
};
use aws_sigv4::sign::v4::SigningParams;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_wire::{base64url, role_arn};
use crate::query_wire::elements;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call here is signed for and addressed in.
const REGION: &str = "us-west-2";

/// How long the suite waits for the clock-owed move to `ACTIVE`, far above the span the
/// emulator owes it, so a loaded host only makes this slower.
const PROVISIONING_DEADLINE: Duration = Duration::from_secs(60);

/// How long it waits between two reads of a clock-owed move.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The window the presigned request a token carries states, which is the window
/// `aws eks get-token` states for one.
const TOKEN_WINDOW: Duration = Duration::from_secs(60);

/// How long one request to the published endpoint is given before the client gives up —
/// generous, so a loaded host only makes a case slower, and nothing here times anything.
const REQUEST_DEADLINE: Duration = Duration::from_secs(60);

/// The header a cluster's authenticator binds the cluster's name into the presigned
/// request with, and which a credential plugin signs into the token it builds.
const CLUSTER_ID_HEADER: &str = "x-k8s-aws-id";

/// The credential every call below signs with: the pair this process publishes once request
/// authentication is on.
fn published() -> &'static (String, String) {
    static PUBLISHED: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
    PUBLISHED.get_or_init(|| {
        let minted = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning request authentication on publishes this process's keys");
        (
            minted.access_key_id.clone(),
            minted.secret_access_key.clone(),
        )
    })
}

/// The identity the signer below signs as: this process's published credential.
fn identity() -> aws_credential_types::Credentials {
    let (key_id, secret) = published();
    Credentials::new(key_id, secret, None, None, "test")
}

/// `request`, signed for `signing_name` in [`REGION`] the way an SDK signs one.
fn header_signed(
    mut request: http::Request<Vec<u8>>,
    signing_name: &str,
) -> http::Request<bytes::Bytes> {
    let identity = identity().into();
    let params = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name(signing_name)
        .time(SystemTime::now())
        .settings(SigningSettings::default())
        .build()
        .expect("the signing parameters are complete")
        .into();
    let (method, uri) = (request.method().to_string(), request.uri().to_string());
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().expect("a text header").to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        &method,
        &uri,
        headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(request.body()),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request signs")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);
    let (parts, payload) = request.into_parts();
    http::Request::from_parts(parts, bytes::Bytes::from(payload))
}

/// One SIGNED request at the service `signing_name` claims: the status and the body text.
fn call(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    method: &str,
    uri: &str,
    content_type: &str,
    body: String,
) -> (u16, String) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("content-type", content_type)
        .body(body.into_bytes())
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(header_signed(request, signing_name)));
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One signed EKS request (restJson1): the status and the parsed document.
fn eks(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|json| json.to_string()).unwrap_or_default();
    let (status, text) = call(
        router,
        runtime,
        "eks",
        method,
        path,
        "application/json",
        payload,
    );
    let parsed = serde_json::from_str(&text).unwrap_or(Value::Null);
    (status, parsed)
}

/// The account's own default subnets, read from EC2 under a verified signature rather than
/// invented — a cluster is created in subnets that service resolves.
fn default_subnets(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> Vec<String> {
    let (status, text) = call(
        router,
        runtime,
        "ec2",
        "POST",
        "/",
        "application/x-www-form-urlencoded",
        "Action=DescribeSubnets&Version=2016-11-15&Filter.1.Name=default-for-az\
         &Filter.1.Value.1=true"
            .to_string(),
    );
    assert_eq!(status, 200, "setup: DescribeSubnets must succeed, got {text}");
    let available = elements(&text, "subnetId");
    assert!(
        available.len() >= 2,
        "setup: the account must have default subnets, got {available:?}"
    );
    vec![available[0].clone(), available[1].clone()]
}

/// The presigned `sts:GetCallerIdentity` request a credential plugin builds a token out of,
/// with `cluster` signed into it as the header a cluster's authenticator sends it under.
fn presigned_caller_identity(cluster: &str) -> String {
    let identity = identity().into();
    let mut settings = SigningSettings::default();
    // A token is a URL, so its authorization travels in the query rather than in a header.
    settings.signature_location = SignatureLocation::QueryParams;
    settings.expires_in = Some(TOKEN_WINDOW);
    let params = SigningParams::builder()
        .identity(&identity)
        .region(REGION)
        .name("sts")
        .time(SystemTime::now())
        .settings(settings)
        .build()
        .expect("the signing parameters are complete")
        .into();
    let host = format!("sts.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://{host}/?Action=GetCallerIdentity&Version=2011-06-15"
        ))
        .header("host", &host)
        .header(CLUSTER_ID_HEADER, cluster)
        .body(Vec::<u8>::new())
        .expect("a well-formed request");
    let (method, uri) = (request.method().to_string(), request.uri().to_string());
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().expect("a text header").to_string(),
            )
        })
        .collect();
    let signable = SignableRequest::new(
        &method,
        &uri,
        headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
        SignableBody::Bytes(&[]),
    )
    .expect("the request is signable");
    let (instructions, _) = sign(signable, &params)
        .expect("the request presigns")
        .into_parts();
    instructions.apply_to_request_http1x(&mut request);
    request.uri().to_string()
}

/// `url` as the `Authorization` header a client presents it in.
fn bearer(url: &str) -> String {
    format!("Bearer k8s-aws-v1.{}", base64url(url))
}

/// The same presigned request with its SIGNATURE written over: a token of the right FORM
/// whose signature is not the one the credential's secret produces over what was sent.
fn with_another_signature(url: &str) -> String {
    let marker = "X-Amz-Signature=";
    let (head, signature) = url
        .split_once(marker)
        .unwrap_or_else(|| panic!("a presigned URL carries its signature, got {url:?}"));
    let (signature, tail) = match signature.split_once('&') {
        Some((signature, tail)) => (signature, format!("&{tail}")),
        None => (signature, String::new()),
    };
    // The same length, so what differs is the signature itself rather than its shape.
    let overwritten: String = signature.chars().map(|_| '0').collect();
    format!("{head}{marker}{overwritten}{tail}")
}

/// What a client reads out of `DescribeCluster` to dial the cluster: the published address
/// and the authority published beside it.
struct Kubeconfig {
    origin: String,
    certificate_authority_pem: String,
}

/// `DescribeCluster` until the cluster reports `ACTIVE` with its API server address
/// published, read back the way a client builds a kubeconfig from it.
fn provisioned_kubeconfig(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    cluster: &str,
) -> Kubeconfig {
    let deadline = Instant::now() + PROVISIONING_DEADLINE;
    loop {
        let (status, body) = eks(router, runtime, "GET", &format!("/clusters/{cluster}"), None);
        assert_eq!(
            status, 200,
            "setup: DescribeCluster {cluster} expected 200, got {body}"
        );
        let reported = &body["cluster"];
        if reported["status"] == json!("ACTIVE") && reported["endpoint"].is_string() {
            let endpoint = reported["endpoint"]
                .as_str()
                .expect("the published endpoint")
                .to_string();
            let data = reported["certificateAuthority"]["data"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("setup: {cluster} publishes no certificate authority: {body}")
                });
            let decoded = aws_smithy_types::base64::decode(data)
                .unwrap_or_else(|error| panic!("setup: the published CA must be Base64: {error}"));
            return Kubeconfig {
                origin: endpoint,
                certificate_authority_pem: String::from_utf8(decoded)
                    .unwrap_or_else(|error| panic!("setup: the published CA must be text: {error}")),
            };
        }
        assert!(
            Instant::now() < deadline,
            "setup: the clock owes {cluster} ACTIVE with a published endpoint, got {body}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// A Kubernetes client trusting NOTHING but the material the cluster published, which is
/// what a kubeconfig's `certificate-authority-data` builds.
///
/// Every certificate the material carries is installed: certificate-authority data is a
/// BUNDLE, and a client built from a kubeconfig trusts all of it.
fn kubernetes_client(config: &Kubeconfig) -> reqwest::blocking::Client {
    let authorities =
        reqwest::Certificate::from_pem_bundle(config.certificate_authority_pem.as_bytes())
            .unwrap_or_else(|error| {
                panic!("setup: the published material must load as trust anchors: {error}")
            });
    let mut builder = reqwest::blocking::Client::builder().timeout(REQUEST_DEADLINE);
    for authority in authorities {
        builder = builder.add_root_certificate(authority);
    }
    builder
        .build()
        .unwrap_or_else(|error| panic!("setup: the Kubernetes client must build: {error}"))
}

/// One request to the cluster's published Kubernetes API, presenting `authorization`.
fn api(
    client: &reqwest::blocking::Client,
    config: &Kubeconfig,
    case: &str,
    path: &str,
    authorization: &str,
) -> (u16, Value) {
    let answered = client
        .get(format!("{}{path}", config.origin))
        .header("authorization", authorization)
        .send()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the published endpoint must answer {path}: {error}")
        });
    let status = answered.status().as_u16();
    let text = answered.text().unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// RULE: a token presigned by a credential this emulator issued, for the cluster it is
/// presented at, speaks for that principal at the cluster's API server; one whose signature
/// does not cover what was sent speaks for nobody and is refused `401 Unauthorized`.
#[test]
fn the_cluster_api_admits_the_token_its_credential_really_signed() {
    crate::sized_thread::on_a_sized_thread("eks-presigned-token", BOOT_STACK_SIZE, || {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            // The configuration the emulator serves traffic in: every request below, and
            // every in-process call the services make for them, is verified.
            router.set_request_authentication(true);
            // The cluster's Kubernetes API answers on a listener of the emulator's own, so
            // the runtime carries the IO driver that socket is opened on — and a worker
            // thread beside the one this suite's blocking client runs on.
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_stack_size(BOOT_STACK_SIZE)
                .enable_all()
                .build()
                .expect("a runtime with the IO driver");

            let subnets = default_subnets(&router, &runtime);
            let cluster = "presigned-token-host";
            let (status, created) = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(json!({
                    "name": cluster,
                    "roleArn": role_arn("eksClusterRole"),
                    "resourcesVpcConfig": { "subnetIds": subnets },
                    // The creator is mapped to a Kubernetes identity, which is how a client
                    // that has just created a cluster reaches it.
                    "accessConfig": {
                        "authenticationMode": "API_AND_CONFIG_MAP",
                        "bootstrapClusterCreatorAdminPermissions": true,
                    },
                })),
            );
            assert_eq!(
                status, 200,
                "setup: the cluster must be created, got {created}"
            );
            let config = provisioned_kubeconfig(&router, &runtime, cluster);
            let client = kubernetes_client(&config);

            // The token a credential plugin builds for this cluster, and the same token with
            // its signature written over.
            let signed_url = presigned_caller_identity(cluster);
            let overwritten = with_another_signature(&signed_url);
            assert_ne!(
                signed_url, overwritten,
                "setup: the row that must be refused presents another signature"
            );

            // The paths the SERVED token is presented at: the server's own version document
            // and a cluster-scoped collection, so what is asserted is the API server
            // answering rather than one document.
            for path in ["/version", "/api/v1/nodes"] {
                let case = format!("the published credential's own token at {path}");
                let (status, body) = api(&client, &config, &case, path, &bearer(&signed_url));
                assert_eq!(
                    status, 200,
                    "case {case:?}: a token the credential's secret really signed speaks for \
                     the cluster creator, got {status} {body}"
                );
            }

            // And the token whose signature covers nothing that was sent: refused, as the
            // request of a caller this server cannot authenticate.
            let case = "a signature the credential's secret did not produce";
            let (status, body) = api(&client, &config, case, "/version", &bearer(&overwritten));
            assert_eq!(
                (status, body["reason"].clone(), body["code"].clone()),
                (401, json!("Unauthorized"), json!(401)),
                "case {case:?}: expected the Status object of an unauthenticated caller, got \
                 {status} {body}"
            );
    });
}
