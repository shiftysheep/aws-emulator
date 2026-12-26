// SPDX-License-Identifier: CC0-1.0

//! The `protocolType` an HTTP PASSTHROUGH gateway target declares: which values a create
//! takes, what a later read reports for one, and how a value outside the type is refused —
//! end to end over HTTP through [`MultiServiceRouter::dispatch`], so the `restJson1` wire
//! protocol, the boundary constraint validation and the handlers all run.
//!
//! THE RULE UNDER TEST, one level above the recorded call:
//!
//! > `CreateGatewayTarget` takes a passthrough configuration whose `protocolType` is any
//! > value of the enumerated type the model declares for it, answers `202` with the target
//! > in the transient status the clock owes a transition out of, and settles it into `READY`,
//! > from where every read of that target — the single-target read and the gateway's target
//! > listing alike — reports it; a `protocolType` OUTSIDE that value set is refused the
//! > modelled `ValidationException` (HTTP 400) whose clause names the member path through the
//! > request and enumerates the modelled set, and nothing is stored for it.
//!
//! The rows differ along what the rule generalises over: the value carried
//! (every value `PassthroughProtocolType` declares, not only the two the recorded run used,
//! and five kinds of value outside it — a protocol name of another type, a declared value in
//! the wrong case, one padded with whitespace, the empty string, and a value far longer than
//! any declared one), and the read the value is reported back through (the create's own
//! envelope, `GetGatewayTarget`, and `ListGatewayTargets`).
//!
//! Everything is written through this service's own control plane and every assertion is made
//! over the wire, so what is checked is what a client of that gateway sees.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-west-2";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The endpoint every passthrough row names, inside `PassthroughTargetConfiguration`'s
/// `endpoint` pattern (`^https://...`). No row reaches it: what is under test is the
/// control plane's reading of the configuration, not the forward.
const ENDPOINT: &str = "https://passthrough.example.com/probe";

/// Every value `PassthroughProtocolType` declares, in the order the model lists it
/// (`smithy_query(query="shape",shape="PassthroughProtocolType")`), which is the order the
/// refusal clause enumerates them in. `A2A` and `INFERENCE` are values the recorded run never
/// carried.
const PASSTHROUGH_PROTOCOL_TYPES: &[&str] = &["A2A", "CUSTOM", "INFERENCE", "MCP"];

/// The transient status the clock owes a freshly created target a transition out of.
const CREATING: &str = "CREATING";

/// The terminal status that transition is owed INTO.
const READY: &str = "READY";

/// How long a poll loop keeps looking for a clock-owed transition before giving up.
/// Generous on purpose: the loop waits for the CONDITION, and the span this service gives the
/// gateway family is far shorter than this, on any host.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// One answer off the wire: the HTTP status and the parsed body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The error code `restJson1` puts in the body's `__type`.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    /// A string member of the body, empty when it carries none.
    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator the rows run against: this service's control plane on one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// One control-plane request. The credential scope names `bedrock-agentcore`, which is
    /// what the router routes on.
    async fn control(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=abc"
        );
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", authorization)
            .header("host", format!("bedrock-agentcore-control.{REGION}.amazonaws.com"));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let request = request.body(payload).expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: if response.body().is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            },
        }
    }

    /// Create a gateway and hand back its `gatewayId`, waited out to `READY` — a gateway
    /// takes a target only from the terminal status it settles into.
    async fn given_gateway(&self, name: &str) -> String {
        let created = self
            .control(
                "POST",
                "/gateways/",
                Some(&json!({
                    "name": name,
                    "roleArn": ROLE_ARN,
                    "authorizerType": "AWS_IAM",
                })),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "setup CreateGateway {name:?}: expected HTTP 202, got {} ({})",
            created.status, created.body
        );
        let gateway_id = created.text("gatewayId");
        self.settled("the gateway", &format!("/gateways/{gateway_id}/"))
            .await;
        gateway_id
    }

    /// Read a resource again until it reports `READY`, and answer that read: the transition
    /// is the clock's, so the loop looks for the CONDITION rather than waiting a fixed time.
    async fn settled(&self, what: &str, uri: &str) -> Answer {
        let started = Instant::now();
        loop {
            let read = self.control("GET", uri, None).await;
            if read.status == 200 && read.text("status") == READY {
                return read;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "{what} {uri:?}: expected the clock-owed transition to {READY}, last read \
                 {} ({})",
                read.status,
                read.body
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// A `CreateGatewayTarget` body for a passthrough target named `name` declaring
/// `protocol_type`.
///
/// `credentialProviderConfigurations` is optional on the request and `@required` on every
/// response, so the rows name the gateway's own IAM role for the service and Region the
/// target's endpoint is reached in — the configuration the recorded run used.
fn create_body(name: &str, protocol_type: &str) -> Value {
    json!({
        "name": name,
        "targetConfiguration": {"http": {"passthrough": {
            "endpoint": ENDPOINT,
            "protocolType": protocol_type,
        }}},
        "credentialProviderConfigurations": [{
            "credentialProviderType": "GATEWAY_IAM_ROLE",
            "credentialProvider": {"iamCredentialProvider": {
                "service": "execute-api",
                "region": REGION,
            }},
        }],
    })
}

/// The `protocolType` a body reports for its passthrough target, or `None` when the body
/// carries no such member.
fn reported_protocol_type(body: &Value) -> Option<&str> {
    body.pointer("/targetConfiguration/http/passthrough/protocolType")
        .and_then(Value::as_str)
}

/// The one clause this endpoint refuses an out-of-set `protocolType` with. The fixed text is
/// the framework's; the variable parts are the value the request carried, the member path
/// through that request, and the value set the MODEL declares.
fn enum_refusal(value: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at \
         'targetConfiguration.http.passthrough.protocolType' failed to satisfy constraint: \
         Member must satisfy enum value set: [{}]",
        PASSTHROUGH_PROTOCOL_TYPES.join(", ")
    )
}

/// RULE: every value the enumerated type declares is taken, settles out of the transient
/// status into `READY`, and is reported back unchanged by the create's envelope, the
/// single-target read and the target listing.
#[tokio::test]
async fn a_passthrough_target_settles_and_reports_every_declared_protocol_type() {
    let emulator = Emulator::new();
    let gateway_id = emulator.given_gateway("passthroughprotocolgateway").await;

    let mut created_names: BTreeSet<String> = BTreeSet::new();
    for protocol_type in PASSTHROUGH_PROTOCOL_TYPES {
        let case = *protocol_type;
        let name = format!("passthrough{}", protocol_type.to_lowercase());
        let created = emulator
            .control(
                "POST",
                &format!("/gateways/{gateway_id}/targets/"),
                Some(&create_body(&name, protocol_type)),
            )
            .await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202 from CreateGatewayTarget, got {} ({})",
            created.status, created.body
        );
        // The span out of the transient status is never zero, so the caller acting straight
        // after the create still sees it.
        assert_eq!(
            created.text("status"),
            CREATING,
            "case {case:?}: expected the create to answer the transient {CREATING}, got {}",
            created.body
        );
        assert_eq!(
            reported_protocol_type(&created.body),
            Some(*protocol_type),
            "case {case:?}: expected the create's envelope to carry the protocolType it was \
             given, got {}",
            created.body
        );

        let target_id = created.text("targetId");
        let read = emulator
            .settled(
                &format!("case {case:?}: the target"),
                &format!("/gateways/{gateway_id}/targets/{target_id}/"),
            )
            .await;
        assert_eq!(
            reported_protocol_type(&read.body),
            Some(*protocol_type),
            "case {case:?}: expected the settled read to report the protocolType it was \
             created with, got {}",
            read.body
        );
        assert_eq!(
            read.text("name"),
            name,
            "case {case:?}: expected the read to report the name it was created with, got {}",
            read.body
        );
        created_names.insert(name);
    }

    // Every target the gateway was given, and nothing else: the listing is read off the same
    // records the single-target reads are.
    let listed = emulator
        .control("GET", &format!("/gateways/{gateway_id}/targets/"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "the target listing must answer, got {} ({})",
        listed.status, listed.body
    );
    let listed_names: BTreeSet<String> = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        listed_names, created_names,
        "the listing names exactly the targets created, got {}",
        listed.body
    );
    for item in listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
        assert_eq!(
            item.get("status").and_then(Value::as_str),
            Some(READY),
            "case {name:?}: expected the listing to report the settled {READY}, got {item}"
        );
    }
}

/// RULE: a `protocolType` outside the declared value set is refused the modelled
/// `ValidationException`, whose clause names the member path through the request and
/// enumerates the modelled set — and nothing is stored for the refused call.
#[tokio::test]
async fn a_protocol_type_outside_the_value_set_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let gateway_id = emulator.given_gateway("passthroughrefusalgateway").await;

    // (case, the value the request carries) — every kind of value outside the declared set.
    let rows: Vec<(&str, String)> = vec![
        ("a protocol name of another type", "GRPC".to_string()),
        ("a declared value in the wrong case", "mcp".to_string()),
        ("a declared value padded with whitespace", " MCP ".to_string()),
        ("the empty string", String::new()),
        ("a value far longer than any declared one", "M".repeat(300)),
    ];
    for (case, value) in rows {
        let refused = emulator
            .control(
                "POST",
                &format!("/gateways/{gateway_id}/targets/"),
                Some(&create_body("refusedtarget", &value)),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code().as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {} {} ({})",
            refused.status,
            refused.error_code(),
            refused.body
        );
        assert_eq!(
            refused.text("message"),
            enum_refusal(&value),
            "case {case:?}: expected the clause naming the member and the modelled set, got {}",
            refused.text("message")
        );
    }

    // Nothing was stored: the gateway still holds no target at all.
    let listed = emulator
        .control("GET", &format!("/gateways/{gateway_id}/targets/"), None)
        .await;
    assert_eq!(
        (
            listed.status,
            listed
                .body
                .get("items")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default()
        ),
        (200, 0),
        "a refused create stores nothing, got {} ({})",
        listed.status,
        listed.body
    );
}
