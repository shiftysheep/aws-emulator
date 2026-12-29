// SPDX-License-Identifier: CC0-1.0

//! What a client that DIALS a published URI reaches: this gallery's registry API, on a real
//! socket.
//!
//! The sibling suites read the published authority off the response and judge its shape in
//! process. This one goes the last step a customer takes: it resolves the authority, opens a TCP
//! connection to it and performs the OCI Distribution v2 handshake a `docker pull` performs —
//! which is the whole reason `Registry$registryUri` and `Repository$repositoryUri` exist ("The
//! URI for the repository. You can use this URI for container image `push` and `pull`
//! operations", `smithy_query(query="shape", shape="Registry,Repository")`).
//!
//! The rule under test: the authority a published URI leads with is an address this emulator
//! ANSWERS THE REGISTRY API ON, so a client that reads nothing but that value
//!
//! 1. reaches `GET /v2/` there and is answered `401` with the
//!    `Www-Authenticate: Bearer realm=…,service=…` challenge that says where to fetch a
//!    credential;
//! 2. fetches a token from the realm that challenge names — anonymously, which is what makes a
//!    public repository publicly pullable — and is answered `200` with it;
//! 3. presents that token and reads the manifest the control plane stored, the tags the
//!    repository carries and the blob the manifest references, each answering exactly what the
//!    control plane says this registry holds.
//!
//! The rows span what the rule generalises over: the spelling this emulator is served under
//! (the loopback interface's own literal and the zone RFC 6761 reserves for it), the form of the
//! repository name (a flat name and a namespaced one, whose own `/` a reader must not mistake
//! for the registry's), and the reference a pull asks for (a tag and a digest). Every request
//! below is made over a raw HTTP/1.1 exchange on the port the published authority names, so a
//! published address that nothing answers on fails here.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::API_REGION;
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use super::served_authority::{assert_served_authority_shape, published_authority, string_at};
use crate::logo_asset_wire_probe::head_and_body;
use crate::repository_image_lifecycle::registry_alias;

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "SpencerFrontendService";

/// The repository names the rows push an image into: a flat name and a namespaced one.
const REPOSITORY_NAMES: [&str; 2] = ["nginx", "project-a/nginx-web-app"];

/// The tag every pushed manifest carries.
const IMAGE_TAG: &str = "latest";

/// One emulator served on a socket of its own, and what it publishes.
struct Served {
    case: &'static str,
    /// The `host:port` the emulator's own API is served at, under the spelling the row states.
    endpoint: String,
    /// The engine it keeps its registry in, so the published address can be read back.
    engine: Arc<engine::InMemoryEngine>,
    /// The router every control-plane call of the row is made through.
    router: MultiServiceRouter,
}

/// Stand up one emulator carrying only this service, serve it on a port the operating system
/// hands out, and report the address it is served at under the spelling `host`.
///
/// The emulator is told where it is served exactly as the boot path tells it
/// (`EmulatorService::serving_at`, "called once the data port is bound and before it serves, with
/// the URL clients reach it at"), so what it publishes is read from the same place a booted
/// emulator reads it.
async fn served_at(case: &'static str, host: &str) -> Served {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what these cases are about; the credential scope below still
    // routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));

    let (endpoint, served) = emulator_server::serve_on_ephemeral_port(router.clone()).await;
    let port: u16 = endpoint
        .rsplit(':')
        .next()
        .and_then(|port| port.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a served port, got {endpoint:?}"));
    let endpoint = format!("{host}:{port}");
    emulator_server::EmulatorService::serving_at(&served, &format!("https://{endpoint}"));
    Served {
        case,
        endpoint,
        engine,
        router,
    }
}

/// One `awsJson1_1` control-plane call that must answer `200`, made through the router itself.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECRPUBLIC/20260101/{API_REGION}\
                 /ecr-public/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = match payload.is_empty() {
        true => json!({}),
        false => serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) })),
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Where the authority a published URI leads with really leads, read the way a client reads it:
/// every address a resolver answers the name with has to be an interface this machine answers
/// on, and the port it carries is the port a client then connects to.
///
/// A name nothing resolves fails here — which is what a registry name composed in this process
/// is — and so does a host AWS serves, which resolves away from this machine.
///
/// `pub(super)` so the sibling suite that dials the authority every publishing SITE announces
/// (`super::announced_authority_is_served`) resolves it by this one reading.
pub(super) fn resolved(case: &str, authority: &str) -> u16 {
    let resolved: Vec<SocketAddr> = authority
        .to_socket_addrs()
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {authority:?} to resolve, it does not: {error}")
        })
        .collect();
    assert!(
        !resolved.is_empty(),
        "case {case:?}: expected {authority:?} to resolve to an address, it resolved to none"
    );
    for address in &resolved {
        assert!(
            address.ip().is_loopback(),
            "case {case:?}: expected {authority:?} to name an interface this emulator answers \
             on, it resolved to {address:?}"
        );
    }
    resolved
        .first()
        .map(SocketAddr::port)
        .unwrap_or_else(|| panic!("case {case:?}: expected a port in {authority:?}"))
}

/// One raw HTTP/1.1 request made AT the published address — the loopback interface its authority
/// resolved to, on the port that authority names, with that authority stated as the request's own
/// host — and the status, the fields and the body the socket answered with.
///
/// `connection: close` so the read terminates on EOF rather than on a parse of the framing,
/// which is not what this suite is about.
///
/// `pub(super)` so the sibling suite that dials the authority every publishing SITE announces
/// (`super::announced_authority_is_served`) makes its requests the same way rather than keeping a
/// second copy of this exchange.
pub(super) fn dial(case: &str, authority: &str, port: u16, method: &str, path: &str, fields: &[(&str, &str)]) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap_or_else(|error| {
        panic!("case {case:?}: expected to reach the published address {authority:?}: {error}")
    });
    let mut head = format!("{method} {path} HTTP/1.1\r\nhost: {authority}\r\n");
    for (name, value) in fields {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("connection: close\r\n\r\n");
    stream
        .write_all(head.as_bytes())
        .unwrap_or_else(|error| panic!("case {case:?}: expected to send {method} {path}: {error}"));
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .unwrap_or_else(|error| panic!("case {case:?}: expected an answer: {error}"));
    // The head and the body as the socket delivered them, by the one reading of that framing
    // this test target has (`crate::logo_asset_wire_probe::head_and_body`).
    let (head, body) = head_and_body(&answer, case);
    let status: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or_else(|| panic!("case {case:?}: expected a status line, got {head:?}"));
    (status, head, body)
}

/// The value of the field `name` in a response head, lower-cased comparison as HTTP field names
/// are, or `None` when the answer carried none.
///
/// `pub(super)` for the reason [`dial`] is.
pub(super) fn field(head: &str, name: &str) -> Option<String> {
    head.lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(field, _value)| field.trim().eq_ignore_ascii_case(name))
        .map(|(_field, value)| value.trim().to_string())
}

/// The `realm` and the `service` a `Www-Authenticate: Bearer` challenge names.
///
/// `pub(super)` for the reason [`dial`] is.
pub(super) fn challenge(case: &str, head: &str) -> (String, String) {
    let challenge = field(head, "www-authenticate")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Www-Authenticate field, got {head:?}"));
    assert!(
        head.contains("Www-Authenticate:"),
        "case {case:?}: expected the canonical field spelling on the wire, got {head:?}"
    );
    let (scheme, parameters) = challenge
        .split_once(' ')
        .unwrap_or_else(|| panic!("case {case:?}: expected a challenge scheme, got {challenge:?}"));
    assert!(
        scheme.eq_ignore_ascii_case("bearer"),
        "case {case:?}: expected the Bearer scheme a public registry challenges with, got \
         {challenge:?}"
    );
    let parameter = |name: &str| {
        parameters
            .split(',')
            .filter_map(|entry| entry.split_once('='))
            .find(|(key, _value)| key.trim().eq_ignore_ascii_case(name))
            .map(|(_key, value)| value.trim().trim_matches('"').to_string())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {name:?} in the challenge, got {challenge:?}")
            })
    };
    (parameter("realm"), parameter("service"))
}

/// The path of a URL, for a realm a challenge names on the very address it was answered at.
///
/// `pub(super)` for the reason [`dial`] is.
pub(super) fn path_of(case: &str, url: &str, authority: &str) -> String {
    let after_scheme = url
        .split_once("://")
        .map(|(_scheme, rest)| rest)
        .unwrap_or_else(|| panic!("case {case:?}: expected a realm URL, got {url:?}"));
    let (named, path) = after_scheme
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a path in the realm {url:?}"));
    assert_eq!(
        named, authority,
        "case {case:?}: expected the realm on the address the challenge was answered at, got \
         {url:?}"
    );
    format!("/{path}")
}

#[tokio::test(flavor = "multi_thread")]
async fn the_published_authority_answers_the_registry_api_a_pull_speaks() {
    let rows: [(&'static str, &str); 2] = [
        ("served on the loopback interface's own literal", "127.0.0.1"),
        (
            "served under the zone RFC 6761 reserves for that interface",
            "localhost",
        ),
    ];
    let alias = registry_alias();

    for (case, host) in rows {
        let served = served_at(case, host).await;
        let case = served.case;
        let router = &served.router;

        // One image, pushed through the control plane exactly as a client pushes one: the layer
        // the manifest references is uploaded and completed, then the manifest is put.
        let layer = b"a layer of this image".to_vec();
        let layer_digest = format!("sha256:{:x}", <sha2::Sha256 as sha2::Digest>::digest(&layer));
        for name in REPOSITORY_NAMES {
            ok(router, case, "CreateRepository", json!({"repositoryName": name})).await;
            let opened = ok(
                router,
                case,
                "InitiateLayerUpload",
                json!({"repositoryName": name}),
            )
            .await;
            let upload_id = string_at(case, &opened, &["uploadId"]);
            ok(
                router,
                case,
                "UploadLayerPart",
                json!({
                    "repositoryName": name,
                    "uploadId": upload_id,
                    "partFirstByte": 0,
                    "partLastByte": layer.len() - 1,
                    "layerPartBlob": aws_smithy_types::base64::encode(&layer[..]),
                }),
            )
            .await;
            ok(
                router,
                case,
                "CompleteLayerUpload",
                json!({
                    "repositoryName": name,
                    "uploadId": upload_id,
                    "layerDigests": [layer_digest],
                }),
            )
            .await;
            let manifest = json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
                "config": {"digest": layer_digest, "size": layer.len()},
                "layers": [{"digest": layer_digest, "size": layer.len()}],
            })
            .to_string();
            ok(
                router,
                case,
                "PutImage",
                json!({
                    "repositoryName": name,
                    "imageManifest": manifest,
                    "imageTag": IMAGE_TAG,
                }),
            )
            .await;
        }

        // What the registry publishes for ITSELF, read at the socket it is served on: the only
        // thing a client has to go on is this value.
        let registries = ok(router, case, "DescribeRegistries", json!({})).await;
        let published = published_authority(&served.engine, case);
        let registry_uri = string_at(case, &registries, &["registries", "0", "registryUri"]);
        assert_served_authority_shape(case, &registry_uri, &published, &alias);
        assert!(
            !registry_uri.contains(&served.endpoint),
            "case {case:?}: expected the registry's own address rather than the emulator's \
             endpoint {:?}, got {registry_uri:?}",
            served.endpoint
        );

        // The reachability leg: the name the value leads with answers with addresses of this
        // machine, and the port it carries is what a client connects to.
        let authority = registry_uri
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let port = resolved(case, &authority);

        // 1. The version check: a client that presents no credential is told where to get one.
        let (status, head, _body) = dial(case, &authority, port, "GET", "/v2/", &[]);
        assert_eq!(
            status, 401,
            "case {case:?}: expected the version check to challenge an unauthenticated client, \
             got {status} with {head:?}"
        );
        let (realm, service) = challenge(case, &head);
        assert_eq!(
            service,
            service_common::data_plane_addressing::host_only(&authority),
            "case {case:?}: expected the challenge to name this gallery's own host, got \
             {service:?}"
        );

        // 2. The token exchange, made anonymously — which is what makes a public repository
        //    publicly pullable.
        let realm_path = path_of(case, &realm, &authority);
        let (status, head, body) = dial(case, &authority, port, "GET", &realm_path, &[]);
        assert_eq!(
            status, 200,
            "case {case:?}: expected the realm to answer a token, got {status} with {head:?}"
        );
        let answered: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected a token document ({error}), got {:?}",
                String::from_utf8_lossy(&body)
            )
        });
        let token = string_at(case, &answered, &["token"]);
        let bearer = format!("Bearer {token}");
        let authorized: [(&str, &str); 1] = [("authorization", bearer.as_str())];

        // The version check answers the token holder.
        let (status, head, _body) = dial(case, &authority, port, "GET", "/v2/", &authorized);
        assert_eq!(
            status, 200,
            "case {case:?}: expected the version check to answer a token holder, got {status} \
             with {head:?}"
        );

        for name in REPOSITORY_NAMES {
            let row = format!("{case}, repository {name}");
            // The repository's own URI is the registry's URI followed by its name, which is the
            // path a client asks the registry API for.
            let described = ok(
                router,
                &row,
                "DescribeRepositories",
                json!({"repositoryNames": [name]}),
            )
            .await;
            let repository_uri = string_at(&row, &described, &["repositories", "0", "repositoryUri"]);
            assert_eq!(
                repository_uri,
                format!("{registry_uri}/{name}"),
                "case {row:?}: expected the registry URI followed by the repository name"
            );
            let images = ok(
                router,
                &row,
                "DescribeImages",
                json!({"repositoryName": name}),
            )
            .await;
            let digest = string_at(&row, &images, &["imageDetails", "0", "imageDigest"]);

            // 3. The pull itself: the manifest by tag and by digest, the tags the repository
            //    carries, and the blob the manifest references — each read at the published
            //    address, each answering what the control plane says this registry holds.
            let repository_path = repository_uri
                .split_once('/')
                .map(|(_authority, path)| path.to_string())
                .unwrap_or_else(|| panic!("case {row:?}: {repository_uri:?} names no path"));
            for reference in [IMAGE_TAG.to_string(), digest.clone()] {
                let path = format!("/v2/{repository_path}/manifests/{reference}");
                let (status, head, body) =
                    dial(&row, &authority, port, "GET", &path, &authorized);
                assert_eq!(
                    status, 200,
                    "case {row:?}: expected the manifest at {path:?}, got {status} with {head:?}"
                );
                assert_eq!(
                    field(&head, "docker-content-digest").as_deref(),
                    Some(digest.as_str()),
                    "case {row:?}: expected the stored digest beside the manifest, got {head:?}"
                );
                // The field NAME on the wire is the canonical spelling its specification states,
                // because a registry client reads field names as RECEIVED.
                assert!(
                    head.contains("Docker-Content-Digest:"),
                    "case {row:?}: expected the canonical field spelling on the wire, got {head:?}"
                );
                let manifest: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
                    panic!(
                        "case {row:?}: expected the manifest document ({error}), got {:?}",
                        String::from_utf8_lossy(&body)
                    )
                });
                assert_eq!(
                    manifest["layers"][0]["digest"].as_str(),
                    Some(layer_digest.as_str()),
                    "case {row:?}: expected the manifest the push stored, got {manifest}"
                );

                // A `HEAD` of the same reference reports on it without the bytes.
                let (status, head, body) =
                    dial(&row, &authority, port, "HEAD", &path, &authorized);
                assert_eq!(
                    status, 200,
                    "case {row:?}: expected a manifest check at {path:?}, got {status}"
                );
                assert!(
                    body.is_empty(),
                    "case {row:?}: expected no body on a manifest check, got {} bytes",
                    body.len()
                );
                assert_eq!(
                    field(&head, "docker-content-digest").as_deref(),
                    Some(digest.as_str()),
                    "case {row:?}: expected the stored digest on a manifest check, got {head:?}"
                );
            }

            let (status, _head, body) = dial(
                &row,
                &authority,
                port,
                "GET",
                &format!("/v2/{repository_path}/tags/list"),
                &authorized,
            );
            assert_eq!(status, 200, "case {row:?}: expected the tag listing");
            let listing: Value = serde_json::from_slice(&body).unwrap_or_else(|error| {
                panic!("case {row:?}: expected a tag listing ({error})")
            });
            assert_eq!(
                listing["name"].as_str(),
                Some(repository_path.as_str()),
                "case {row:?}: expected the listing to name the repository, got {listing}"
            );
            assert_eq!(
                listing["tags"], json!([IMAGE_TAG]),
                "case {row:?}: expected the tags the control plane reports, got {listing}"
            );

            let (status, _head, served_blob) = dial(
                &row,
                &authority,
                port,
                "GET",
                &format!("/v2/{repository_path}/blobs/{layer_digest}"),
                &authorized,
            );
            assert_eq!(status, 200, "case {row:?}: expected the blob the manifest references");
            assert_eq!(
                served_blob, layer,
                "case {row:?}: expected the very bytes the layer upload carried"
            );

            // A repository this registry does not hold answers nothing, whatever the path spells.
            let (status, _head, _body) = dial(
                &row,
                &authority,
                port,
                "GET",
                &format!("/v2/{alias}/no-such-repository/manifests/{IMAGE_TAG}"),
                &authorized,
            );
            assert_eq!(
                status, 404,
                "case {row:?}: expected a repository this registry does not hold to answer 404"
            );
        }
    }
}
