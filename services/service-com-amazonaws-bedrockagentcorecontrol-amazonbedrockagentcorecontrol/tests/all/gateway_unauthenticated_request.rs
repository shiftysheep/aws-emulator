// SPDX-License-Identifier: CC0-1.0

//! What a gateway's own data plane answers a caller that presents NO credential, on an
//! emulator that VERIFIES signatures the way a served one does
//! (`set_request_authentication(true)`, the `--auth on` path the router is run with).
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > A gateway created with an IAM flavour of `authorizerType` admits the AUTHENTICATED
//! > caller, so a request to an address that gateway's data plane publishes carrying no SigV4
//! > presentation at all is UNAUTHENTICATED: it is refused HTTP 401 — not the 403 an
//! > authorization layer answers a caller it did know — and the refusal is worded in the
//! > envelope the ADDRESS speaks. On the transport path of the gateway's MCP protocol that is a
//! > JSON-RPC 2.0 error object under the id the request itself carried, carrying the
//! > authentication error code and sentence; on an address of the endpoint that speaks no
//! > JSON-RPC it stays the service's modelled error envelope. A request presenting a credential
//! > the emulator verifies is admitted and reaches the surface behind it.
//!
//! WHY THAT IS A RULE ABOUT THIS SEAM AND NOT ABOUT THE SURFACE: the emulator verifies every
//! signature centrally and a service checks none itself, so on a verifying emulator a request
//! presenting nothing never reaches the gateway's own authorizer — the authentication layer
//! answers first, in the modelled envelope of the service's control plane. 401 is what a client
//! acts on by acquiring or re-signing a credential; 403 is what it acts on by asking for
//! permission, so the two cannot be swapped. And an MCP client parses nothing but JSON-RPC off
//! the transport path it posted to: without the id it cannot correlate the refusal with its
//! call, and without the error code it cannot tell an authentication failure from a tool one.
//!
//! The rows differ along what the rule generalises over: the IAM flavour of the gateway's
//! authorizer (`AWS_IAM` and `AUTHENTICATE_ONLY`, the two that authenticate the caller),
//! WHICH of the two addresses this emulator publishes a gateway at the request was made to —
//! the gateway's own endpoint host, and this emulator's own endpoint with the gateway named in
//! its path — each read out of the `gatewayUrl` the service itself published rather than built
//! here, and the form of the JSON-RPC id the refused call carried (a number, a string, and a
//! body carrying none), which is the one variable part of the answer. Beside them stand the
//! negative controls: the modelled CONTROL plane of the same service, whose unauthenticated
//! refusal is the authentication layer's own and stays as it was, and an address of the same
//! gateway endpoint that serves no JSON-RPC, which keeps the modelled envelope.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

use crate::gateway_mcp_endpoint::{mcp_message, split_url};

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// A role ARN inside `RoleArn`'s pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The control plane's own endpoint host, where the gateways are created.
const CONTROL_HOST: &str = "bedrock-agentcore-control.us-west-2.amazonaws.com";

/// The signing name both planes of this service are reached under.
const SIGNING_NAME: &str = "bedrock-agentcore";

/// The address a SERVED emulator publishes in the URLs it hands out, for the rows driving the
/// address this emulator answers a gateway at itself.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// How long a poll loop keeps looking for the clock-owed `CREATING` -> `READY` transition, and
/// how long it pauses between two looks. Generous: the loop waits for the CONDITION, so it
/// finishes as soon as the transition is due, whatever the host's speed.
const READY_DEADLINE: Duration = Duration::from_secs(60);
/// See [`READY_DEADLINE`].
const READY_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The status a gateway's own authorizer refuses an unauthenticated caller with, whichever
/// address it was reached at.
const UNAUTHENTICATED_STATUS: u16 = 401;

/// The JSON-RPC error code and sentence that refusal carries on the gateway's MCP transport
/// path: the sentence names nothing of the request — nothing about which half of a credential
/// was missing or wrong reaches such a caller.
const UNAUTHENTICATED_JSONRPC_CODE: i64 = -32001;
/// See [`UNAUTHENTICATED_JSONRPC_CODE`].
const UNAUTHENTICATED_JSONRPC_MESSAGE: &str = "Authentication error - Invalid credentials";

/// The class the same refusal carries on an address of the endpoint that speaks no JSON-RPC: it
/// travels both in the header a `restJson1` client resolves an error from and in the body's own
/// `__type`.
const UNAUTHENTICATED_CODE: &str = "UnauthorizedException";
/// See [`UNAUTHENTICATED_CODE`].
const UNAUTHENTICATED_MESSAGE: &str = "Unauthorized";

/// One answer off the wire.
struct Answer {
    status: u16,
    /// The wire error class, as the header a `restJson1` client resolves an error from carries
    /// it; empty where the answer names none.
    code: String,
    body: Value,
    text: String,
}

/// The emulator the rows run against: this service alone, which owns both the gateways and the
/// endpoint they publish.
struct Emulator {
    router: MultiServiceRouter,
    /// The credential every signed request carries once this emulator verifies signatures, as
    /// `(access key id, secret)`; `None` while it verifies none.
    vended: Option<(String, String)>,
}

impl Emulator {
    /// A fresh emulator. `served_at` is the address it publishes its own URLs at, for the rows
    /// that drive the address it answers a gateway at itself; `None` leaves it publishing the
    /// gateway's own endpoint host.
    fn new(served_at: Option<&str>) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // `default()` registers no authenticator yet: the SETUP writes the gateway through the
        // control plane, and what this suite is about is the data plane afterwards.
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(engine));
        if let Some(served_at) = served_at {
            router.set_url_base(EndpointUrl::parse(served_at).expect("a served endpoint"));
        }
        Self {
            router,
            vended: None,
        }
    }

    /// Turn this emulator's own request authentication ON, as a served emulator runs: a request
    /// whose signature does not verify — or that carries none at all — never reaches a handler.
    fn verifying_signatures(&mut self) {
        self.router.set_request_authentication(true);
        let vended = self
            .router
            .vended_credentials()
            .into_iter()
            .find_map(|credential| match credential {
                ::emulator_server::VendedCredentials::AwsAccessKey {
                    access_key_id,
                    secret_access_key,
                } => Some((access_key_id, secret_access_key)),
                _ => None,
            })
            .expect("an emulator that verifies signatures vends a credential");
        self.vended = Some(vended);
    }

    /// One request through the router. `signed` says whether it presents a SigV4 credential at
    /// all: a signed request carries a real signature over the credential this emulator vends
    /// (a mere credential scope while it verifies none), and an unsigned one carries no
    /// `Authorization` header whatsoever — which is the caller this suite is about.
    async fn dispatch(
        &self,
        method: &str,
        host: &str,
        uri: &str,
        body: Option<&Value>,
        signed: bool,
    ) -> Answer {
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host)
            .header("accept", "application/json, text/event-stream");
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let request = match (&self.vended, signed) {
            (_, false) => builder
                .body(Bytes::from(payload))
                .expect("a well-formed request"),
            (None, true) => builder
                .header(
                    "authorization",
                    format!(
                        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/\
                         {SIGNING_NAME}/aws4_request, SignedHeaders=host, Signature=not-verified"
                    ),
                )
                .body(Bytes::from(payload))
                .expect("a well-formed request"),
            (Some((access_key_id, secret)), true) => {
                let mut signing: http::Request<Vec<u8>> =
                    builder.body(payload).expect("a well-formed request");
                ::service_common::in_process_sigv4::sign_in_process_request_as(
                    &mut signing,
                    SIGNING_NAME,
                    REGION,
                    access_key_id,
                    secret,
                )
                .await
                .expect("the request signs");
                let (parts, body) = signing.into_parts();
                http::Request::from_parts(parts, Bytes::from(body))
            }
        };
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let text = String::from_utf8_lossy(response.body()).to_string();
        Answer {
            status,
            code,
            body: mcp_message(response.body()),
            text,
        }
    }

    /// Create one gateway and answer `(gatewayId, gatewayUrl)` once the clock-owed transition
    /// has made it `READY`, which is when it serves its endpoint at all.
    async fn ready_gateway(&self, case: &str, name: &str, authorizer_type: &str) -> (String, String) {
        let created = self
            .dispatch(
                "POST",
                CONTROL_HOST,
                "/gateways/",
                Some(&json!({
                    "name": name,
                    "roleArn": ROLE_ARN,
                    "protocolType": "MCP",
                    "authorizerType": authorizer_type,
                })),
                true,
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup {case:?}: CreateGateway must be accepted, got {} with {}",
            created.status, created.text
        );
        let gateway_id = created.body["gatewayId"]
            .as_str()
            .expect("setup: the create reports a gatewayId")
            .to_string();
        let url = created.body["gatewayUrl"]
            .as_str()
            .expect("setup: the create publishes a gatewayUrl")
            .to_string();
        let deadline = Instant::now() + READY_DEADLINE;
        loop {
            let read = self
                .dispatch("GET", CONTROL_HOST, &format!("/gateways/{gateway_id}/"), None, true)
                .await;
            if read.body["status"].as_str() == Some("READY") {
                return (gateway_id, url);
            }
            assert!(
                Instant::now() < deadline,
                "setup {case:?}: the gateway must reach READY, last read {} with {}",
                read.status,
                read.text
            );
            tokio::time::sleep(READY_POLL_INTERVAL).await;
        }
    }
}

/// The `restJson1` error code (`__type`) of an endpoint-level refusal.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One row of the table below: one unsigned call to one gateway endpoint.
struct Row {
    case: &'static str,
    /// The IAM flavour the gateway's `authorizerType` names.
    authorizer_type: &'static str,
    /// The address this emulator publishes its URLs at, for the rows driving the address it
    /// answers a gateway at itself; `None` leaves it publishing the gateway's own endpoint host.
    served_at: Option<&'static str>,
    /// The JSON-RPC id the refused call carries, or `None` for a body carrying none.
    sent_id: Option<Value>,
    /// The id the refusal must be answered under.
    answered_id: Value,
}

/// RULE: on an emulator that verifies signatures, a request carrying no SigV4 presentation to
/// the MCP transport path a gateway's data plane publishes is refused 401 with the JSON-RPC
/// authentication error under the id the request carried — whichever IAM flavour the gateway's
/// `authorizerType` names, whichever of the published addresses it was made to and whatever
/// form that id took — while a signed request on the same address is admitted and served.
#[tokio::test]
async fn an_unsigned_call_to_a_gateway_endpoint_is_unauthenticated() {
    let rows: [Row; 5] = [
        Row {
            case: "an AWS_IAM gateway at its own published endpoint host",
            authorizer_type: "AWS_IAM",
            served_at: None,
            sent_id: Some(json!(1)),
            answered_id: json!(1),
        },
        Row {
            case: "an AUTHENTICATE_ONLY gateway at its own published endpoint host",
            authorizer_type: "AUTHENTICATE_ONLY",
            served_at: None,
            sent_id: Some(json!(3)),
            answered_id: json!(3),
        },
        Row {
            case: "an AWS_IAM gateway at this emulator's own published address",
            authorizer_type: "AWS_IAM",
            served_at: Some(SERVED_AT),
            // A JSON-RPC id may be a string just as well as a number, and the answer echoes
            // whichever the caller sent.
            sent_id: Some(json!("call-7")),
            answered_id: json!("call-7"),
        },
        Row {
            case: "an AUTHENTICATE_ONLY gateway at this emulator's own published address",
            authorizer_type: "AUTHENTICATE_ONLY",
            served_at: Some(SERVED_AT),
            sent_id: Some(json!(42)),
            answered_id: json!(42),
        },
        Row {
            case: "a refused call whose body carries no id at all",
            authorizer_type: "AWS_IAM",
            served_at: None,
            sent_id: None,
            // "If there was an error in detecting the id in the Request object […] it MUST be
            // Null" (JSON-RPC 2.0 §5).
            answered_id: Value::Null,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            authorizer_type,
            served_at,
            sent_id,
            answered_id,
        } = row;
        let mut emulator = Emulator::new(served_at);
        let (_, url) = emulator
            .ready_gateway(case, &format!("unauthgw{index}"), authorizer_type)
            .await;
        // Everything above is setup; from here the emulator verifies every signature, which is
        // the only state in which the authentication layer answers before the gateway does.
        emulator.verifying_signatures();
        let (host, path) = split_url(case, &url);
        let mut message = json!({"jsonrpc": "2.0", "method": "tools/call", "params": {}});
        if let Some(sent_id) = &sent_id {
            message["id"] = sent_id.clone();
        }

        let refused = emulator
            .dispatch("POST", &host, &path, Some(&message), false)
            .await;
        assert_eq!(
            (
                refused.status,
                refused.body["jsonrpc"].clone(),
                refused.body["id"].clone(),
                refused.body["error"]["code"].clone(),
                refused.body["error"]["message"].clone(),
            ),
            (
                UNAUTHENTICATED_STATUS,
                json!("2.0"),
                answered_id.clone(),
                json!(UNAUTHENTICATED_JSONRPC_CODE),
                json!(UNAUTHENTICATED_JSONRPC_MESSAGE),
            ),
            "case {case:?}: an unsigned call must be refused {UNAUTHENTICATED_STATUS} with the \
             JSON-RPC authentication error under id {answered_id}, got {} with {}",
            refused.status,
            refused.text
        );
        // The refusal an MCP client reads carries nothing of the control plane's envelope: a
        // client that branched on `__type` would find no error class to act on.
        assert_eq!(
            (error_code(&refused.body), refused.body.get("message")),
            (String::new(), None),
            "case {case:?}: the MCP endpoint's refusal carries no AWS error envelope, got {}",
            refused.text
        );

        // The positive control on the same address: a request presenting a credential this
        // emulator verifies is admitted and reaches the surface behind the address.
        let served = emulator
            .dispatch(
                "POST",
                &host,
                &path,
                Some(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {}})),
                true,
            )
            .await;
        assert_eq!(
            (served.status, served.body["id"].as_u64()),
            (200, Some(1)),
            "case {case:?}: a signed call on the same address must be served, got {} with {}",
            served.status,
            served.text
        );
    }
}

/// RULE (the other side of the same seam, by address): an address of the SAME gateway endpoint
/// that serves no JSON-RPC exchange — a path on its host that publishes nothing — words the
/// refusal in the service's own modelled envelope, because that is the only envelope a caller
/// there can read.
#[tokio::test]
async fn an_unsigned_call_to_an_address_that_speaks_no_json_rpc_keeps_the_modelled_envelope() {
    let mut emulator = Emulator::new(None);
    let (_, url) = emulator
        .ready_gateway("a non-JSON-RPC address", "envelopegw", "AWS_IAM")
        .await;
    emulator.verifying_signatures();
    let (host, path) = split_url("a non-JSON-RPC address", &url);
    // The gateway's own host, on a path its MCP transport does not publish.
    let other = format!("{}/not-the-transport-path", path.trim_end_matches("/mcp"));

    let refused = emulator.dispatch("GET", &host, &other, None, false).await;
    assert_eq!(
        (
            refused.status,
            refused.code.as_str(),
            error_code(&refused.body),
            refused.body["message"].as_str().unwrap_or_default(),
        ),
        (
            UNAUTHENTICATED_STATUS,
            UNAUTHENTICATED_CODE,
            UNAUTHENTICATED_CODE.to_string(),
            UNAUTHENTICATED_MESSAGE,
        ),
        "case \"a gateway address that speaks no JSON-RPC\": expected the modelled envelope \
         ({UNAUTHENTICATED_STATUS}, {UNAUTHENTICATED_CODE}, {UNAUTHENTICATED_MESSAGE:?}), got {} \
         with {}",
        refused.status,
        refused.text
    );
}

/// RULE (the other side of the same seam): the modelled CONTROL plane is not a surface that
/// words its own unauthenticated refusal, so a request to it presenting no credential keeps
/// the authentication layer's own verdict — the status and class that layer states, never the
/// gateway authorizer's 401.
#[tokio::test]
async fn an_unsigned_control_plane_call_keeps_the_authentication_layers_refusal() {
    let mut emulator = Emulator::new(None);
    let (gateway_id, _) = emulator
        .ready_gateway("the control plane's own refusal", "controlgw", "AWS_IAM")
        .await;
    emulator.verifying_signatures();

    let refused = emulator
        .dispatch(
            "GET",
            CONTROL_HOST,
            &format!("/gateways/{gateway_id}/"),
            None,
            false,
        )
        .await;
    let names_the_gateways_refusal =
        refused.code == UNAUTHENTICATED_CODE || error_code(&refused.body) == UNAUTHENTICATED_CODE;
    assert_eq!(
        (refused.status, names_the_gateways_refusal),
        (403, false),
        "case \"an unsigned control-plane read\": expected the authentication layer's own \
         refusal (403, not {UNAUTHENTICATED_CODE}), got {} with {}",
        refused.status,
        refused.text
    );
}
