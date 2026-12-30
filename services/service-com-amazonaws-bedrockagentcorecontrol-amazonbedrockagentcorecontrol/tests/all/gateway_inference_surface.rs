// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE surface a gateway's inference target publishes, and the addresses it is
//! answered at.
//!
//! RULE: a gateway whose `READY` targets include an inference target serves that target's
//! inference operations on its endpoint — the model listing reports the models the target
//! serves, and a completion is FORWARDED to the provider the target routes to (Amazon
//! Bedrock, answered by the emulator's own Bedrock runtime, whose answer is relayed as it
//! stands) as the gateway's role, so a forward that role is not allowed `bedrock:InvokeModel`
//! for is refused `AccessDeniedException` with nothing invoked. A target routed to a provider
//! this emulator does not serve reports that capability as absent on both legs.
//!
//! The surface answers at every address this emulator answers the gateway at, which is the
//! first dimension the rule generalises over: the base of the URL the gateway published, the
//! gateway's own endpoint host, and this emulator's own endpoint with the operation's path
//! alone — the address a client that composes that path onto the ORIGIN of the published URL
//! builds, where that origin carries no gateway. Which gateway an address names is addressing
//! alone: the gateway's own inbound authorizer decides the caller at every one of them, so an
//! anonymous request is refused before anything is listed or forwarded.
//!
//! Every answer here is computed from state three services hold on the one shared engine:
//! the gateway and its target are this service's own records, the role's permissions are the
//! emulator's own IAM documents, and the completion is the Bedrock runtime's own answer to
//! the conversational call the gateway forwards.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state as bedrock_catalog;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every call in this suite is signed for, and the Region the gateway's own
/// endpoint host carries.
const REGION: &str = "us-west-2";

/// The address this emulator is SERVED at for the rows below, which is the address it
/// publishes a gateway's endpoint at.
const SERVED_AT: &str = "https://127.0.0.1:9297";

/// The `connectorId` of the built-in connector that routes inference to Amazon Bedrock's
/// chat-completions schema.
const BEDROCK_CONNECTOR: &str = "bedrock-mantle";

/// The `connectorId` of the built-in connector that routes inference to Amazon Bedrock's OWN
/// RUNTIME: the model-invocation route, carrying the invoked model's own request envelope.
const BEDROCK_RUNTIME_CONNECTOR: &str = "bedrock-runtime";

/// The root a gateway publishes its inference surface under.
const INFERENCE_ROOT: &str = "/inference";

/// The owner the listing reports every model it lists under — the gateway serves the entry,
/// not the provider behind it.
const LISTED_OWNER: &str = "system";

/// The member an authorization denial of this surface states its sentence under, which is the
/// member an IAM authorizer's own denial carries it in.
const DENIAL_MESSAGE_MEMBER: &str = "Message";

/// The cap the invocation rows put on the answer's own tokens, which is what makes the
/// provider's token accounting and its terminal reason observable.
const MAX_TOKENS: i64 = 5;

/// The IAM action an inference call performs, which a gateway's role needs for the forward.
const INVOKE_MODEL: &str = "bedrock:InvokeModel";

/// The inline policy name the rows put a role's document under.
const POLICY_NAME: &str = "gateway-inference";

/// The terminal status the clock owes a freshly created gateway and target.
const READY: &str = "READY";

/// How long a poll loop keeps looking for a clock-owed transition before giving up.
/// Generous on purpose: the loop waits for the CONDITION, and the span this service gives
/// the gateway family is far shorter than this on any host.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The emulator the rows run against: this service's control plane and gateway endpoint,
/// IAM and the Amazon Bedrock runtime beside it on the one shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answer off the wire.
struct Answer {
    status: u16,
    body: Value,
    text: String,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::default();
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_bedrockruntime_amazonbedrockfrontendservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        // A served emulator: the address below is the one it would publish to a client that
        // reached it directly, which is what makes rule 1 observable at all.
        router.set_url_base(EndpointUrl::parse(SERVED_AT).expect("a served endpoint"));
        Self { router }
    }

    /// A SigV4 credential scope for `signing_name`, which is what the router routes on.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=not-verified"
        )
    }

    /// One request through the router, addressed at `host` and signed for `signing_name`.
    async fn dispatch(
        &self,
        method: &str,
        host: &str,
        uri: &str,
        signing_name: &str,
        body: Option<&Value>,
    ) -> Answer {
        let payload = body
            .map(|value| value.to_string().into_bytes())
            .unwrap_or_default();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host)
            .header("authorization", Self::authorization(signing_name));
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let request = builder
            .body(Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body, text }
    }

    /// One request to a resource the gateway at `url` publishes, carrying NO credential at
    /// all — the request an anonymous caller makes at the same address.
    async fn unsigned_at_gateway(&self, url: &str, method: &str, path: &str) -> Answer {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("{}{path}", published_base(url)))
            .header("host", host_of(url))
            .header("content-type", "application/json")
            .body(Bytes::from_static(b"{}"))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body, text }
    }

    /// One AgentCore control-plane call, made the way a client that resolves AWS's own
    /// hostnames makes it: at this service's own endpoint host.
    async fn control(&self, method: &str, uri: &str, body: Option<&Value>) -> Answer {
        self.dispatch(
            method,
            &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
            uri,
            "bedrock-agentcore",
            body,
        )
        .await
    }

    /// One AWS IAM call over its `awsQuery` wire, which a served call answers 200.
    async fn iam(&self, what: &str, form: String) {
        let host = "iam.amazonaws.com";
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", Self::authorization("iam"))
            .body(Bytes::from(form.into_bytes()))
            .expect("a well-formed request");
        let answer = self.router.dispatch(request).await;
        assert_eq!(
            answer.status().as_u16(),
            200,
            "setup {what}: expected HTTP 200 from IAM, got {} with {:?}",
            answer.status(),
            String::from_utf8_lossy(answer.body())
        );
    }

    /// One request to a resource the gateway at `url` publishes, driven the way a client
    /// holding that URL drives it: the URL's own host, and the resource's path composed onto
    /// the base that URL carries — the address under its own origin that names the gateway.
    async fn at_gateway(
        &self,
        url: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Answer {
        let host = host_of(url);
        let base = published_base(url);
        self.dispatch(method, &host, &format!("{base}{path}"), "bedrock-agentcore", body)
            .await
    }

    /// Create the role `name`, trusted by this service's own principal, allowing the actions
    /// `actions` over every resource, and answer its ARN. An empty `actions` leaves the role
    /// with a document that allows nothing of Bedrock's.
    async fn given_role(&self, name: &str, actions: &[&str]) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "bedrock-agentcore.amazonaws.com"},
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        self.iam(
            &format!("CreateRole({name:?})"),
            format!(
                "Action=CreateRole&Version=2010-05-08&RoleName={}&Path=%2F\
                 &AssumeRolePolicyDocument={}",
                form_encoded(name),
                form_encoded(&trust)
            ),
        )
        .await;
        let document = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                // A document that allows nothing of Bedrock's still has to allow SOMETHING,
                // or it is no identity-based policy at all.
                "Action": if actions.is_empty() { vec!["bedrock:ListFoundationModels"] } else { actions.to_vec() },
                "Resource": "*",
            }],
        })
        .to_string();
        self.iam(
            &format!("PutRolePolicy({name:?})"),
            format!(
                "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName={}\
                 &PolicyDocument={}",
                form_encoded(name),
                form_encoded(POLICY_NAME),
                form_encoded(&document)
            ),
        )
        .await;
        format!("arn:aws:iam::{}:role/{name}", ::engine::emulator_account_id())
    }

    /// Create an `MCP` gateway whose role is `role_arn`, wait its clock-owed transition out,
    /// and answer `(gatewayId, gatewayUrl)`.
    async fn given_gateway(&self, name: &str, role_arn: &str) -> (String, String) {
        let answer = self
            .control(
                "POST",
                "/gateways/",
                Some(&json!({
                    "name": name,
                    "roleArn": role_arn,
                    "protocolType": "MCP",
                    "authorizerType": "AWS_IAM",
                })),
            )
            .await;
        assert_eq!(
            answer.status, 202,
            "setup CreateGateway({name:?}): expected HTTP 202, got {} with {}",
            answer.status, answer.text
        );
        let gateway_id = string_of("CreateGateway", &answer.body, "gatewayId");
        self.settled(&format!("/gateways/{gateway_id}/")).await;
        (
            gateway_id,
            string_of("CreateGateway", &answer.body, "gatewayUrl"),
        )
    }

    /// Create an inference target named `name` on `gateway_id`, routed through the built-in
    /// Bedrock connector, and wait its clock-owed transition out.
    async fn given_inference_target(&self, gateway_id: &str, name: &str) {
        self.given_connector_target(gateway_id, name, BEDROCK_CONNECTOR)
            .await;
    }

    /// Create an inference target named `name` on `gateway_id` routed through the built-in
    /// connector `connector_id`, and wait its clock-owed transition out.
    async fn given_connector_target(&self, gateway_id: &str, name: &str, connector_id: &str) {
        let answer = self
            .control(
                "POST",
                &format!("/gateways/{gateway_id}/targets/"),
                Some(&json!({
                    "name": name,
                    "targetConfiguration": {"inference": {"connector": {
                        "source": {"connectorId": connector_id},
                    }}},
                })),
            )
            .await;
        assert_eq!(
            answer.status, 202,
            "setup CreateGatewayTarget({name:?}): expected HTTP 202, got {} with {}",
            answer.status, answer.text
        );
        let target_id = string_of("CreateGatewayTarget", &answer.body, "targetId");
        self.settled(&format!("/gateways/{gateway_id}/targets/{target_id}/"))
            .await;
    }

    /// Read a resource again until it reports `READY`: the transition is the clock's, so the
    /// loop looks for the CONDITION rather than waiting a fixed time.
    async fn settled(&self, uri: &str) {
        let started = Instant::now();
        loop {
            let read = self.control("GET", uri, None).await;
            let status = read.body["status"].as_str().unwrap_or_default().to_string();
            if status == READY {
                return;
            }
            assert!(
                started.elapsed() <= POLL_DEADLINE,
                "setup {uri:?}: expected the clock-owed transition to {READY}, last read \
                 {status:?} ({})",
                read.text
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// Percent-encode `value` as a parameter of an `application/x-www-form-urlencoded` IAM query
/// body.
fn form_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The host a published URL carries.
fn host_of(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    rest.split('/').next().unwrap_or(rest).to_string()
}

/// The path a published URL carries, the root path for a URL that carries none.
fn path_of(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    match rest.find('/') {
        Some(start) => rest[start..].to_string(),
        None => "/".to_string(),
    }
}

/// The BASE of a published gateway URL: its path without the transport path of the gateway's
/// protocol, which is what the gateway's other resources are published under.
fn published_base(url: &str) -> String {
    let path = path_of(url);
    path.strip_suffix("/mcp").unwrap_or(&path).to_string()
}

/// A required string member of a response body.
fn string_of(what: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("{what}: expected a {member} in {body}"))
}

/// The error code an answer of this endpoint carries.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE, over the ADDRESSES: the inference surface answers at every address this emulator
/// answers the gateway at — the base of the URL it published, the gateway's own endpoint host,
/// and this emulator's own endpoint with the operation's path alone — and at no address that
/// names another gateway.
#[tokio::test]
async fn the_inference_surface_answers_at_every_address_the_gateway_is_answered_at() {
    let emulator = Emulator::new();
    let role = emulator.given_role("inferenceaddressed", &[INVOKE_MODEL]).await;
    let (gateway_id, url) = emulator.given_gateway("addressedgw", &role).await;
    emulator.given_inference_target(&gateway_id, "mantle").await;

    let published_base = published_base(&url);
    // (case, the host the client addresses, the path it addresses)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "the base of the URL the gateway published",
            host_of(&url),
            format!("{published_base}/v1/models"),
        ),
        (
            "the gateway's own endpoint host",
            format!("{gateway_id}.gateway.bedrock-agentcore.{REGION}.amazonaws.com"),
            "/v1/models".to_string(),
        ),
        (
            "the operation's path composed onto the origin of the published URL",
            host_of(&url),
            "/v1/models".to_string(),
        ),
    ];
    for (case, host, path) in rows {
        let listed = emulator
            .dispatch("GET", &host, &path, "bedrock-agentcore", None)
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} (GET {path} at {host}): the inference surface must answer, got {} \
             with {}",
            listed.status, listed.text
        );
        assert_eq!(
            listed.body["object"], json!("list"),
            "case {case:?}: expected the model listing, got {}",
            listed.text
        );
    }

    // The gateway's own endpoint host names the gateway, so another gateway's host publishes
    // nothing of this one's.
    let elsewhere = emulator
        .dispatch(
            "GET",
            &format!("other-0123456789.gateway.bedrock-agentcore.{REGION}.amazonaws.com"),
            "/v1/models",
            "bedrock-agentcore",
            None,
        )
        .await;
    assert_eq!(
        elsewhere.status, 404,
        "case \"another gateway's endpoint host\": no gateway of this account answers there, \
         got {} with {}",
        elsewhere.status, elsewhere.text
    );
}

/// RULE: the inference surface a gateway's inference target publishes — the models it
/// serves, and a completion forwarded to the provider it routes to.
///
/// The models are asserted against the LISTING the gateway itself published, so the row is
/// driven with a model this emulator really serves rather than one written out here, and the
/// completion is the Bedrock runtime's own answer to the conversational call the gateway
/// forwarded.
#[tokio::test]
async fn an_inference_target_serves_the_models_it_routes_and_forwards_a_completion() {
    let emulator = Emulator::new();
    let role = emulator.given_role("inferenceallowed", &[INVOKE_MODEL]).await;
    let (gateway_id, url) = emulator.given_gateway("inferencegw", &role).await;
    emulator.given_inference_target(&gateway_id, "mantle").await;

    let case = "the model listing of a gateway with an inference target";
    let listed = emulator.at_gateway(&url, "GET", "/v1/models", None).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: GET /v1/models must be served, got {} with {}",
        listed.status, listed.text
    );
    assert_eq!(
        listed.body["object"], json!("list"),
        "case {case:?}: expected the list envelope, got {}",
        listed.text
    );
    let data = listed.body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a data list, got {}", listed.text));
    assert!(
        !data.is_empty(),
        "case {case:?}: the connector routes to a provider that serves models, so the listing \
         is not empty ({})",
        listed.text
    );
    for entry in data {
        assert_eq!(
            entry["object"], json!("model"),
            "case {case:?}: every entry of the listing is a model, got {entry}"
        );
        assert_eq!(
            (
                entry["id"].as_str().and_then(|id| id.split_once('/')).map(|(target, _)| target),
                entry["owned_by"].as_str(),
            ),
            (Some("mantle"), Some(LISTED_OWNER)),
            "case {case:?}: every entry names the model qualified by the target serving it and \
             is owned by {LISTED_OWNER:?}, got {entry}"
        );
    }

    // (case, the model id the completion names, the status it is answered)
    let served = string_of("the listing", &data[0], "id");
    // The id the provider itself publishes, which the gateway resolved the listed id to and
    // forwards under.
    let resolved = served
        .split_once('/')
        .map_or(served.clone(), |(_target, model)| model.to_string());
    let stripped = resolved
        .split_once('.')
        .map_or(resolved.clone(), |(_prefix, name)| name.to_string());
    let rows: Vec<(&str, String, u16)> = vec![
        ("a model the target serves", served.clone(), 200),
        (
            "the last model the target serves",
            string_of("the listing", &data[data.len() - 1], "id"),
            200,
        ),
        (
            "a model no provider publishes",
            "nobody.model-v1:0".to_string(),
            400,
        ),
        (
            "the model named without its provider prefix, which this target does not strip",
            stripped,
            400,
        ),
    ];
    for (case, model, expected) in rows {
        let answer = emulator
            .at_gateway(
                &url,
                "POST",
                "/v1/chat/completions",
                Some(&json!({
                    "model": model,
                    "messages": [{"role": "user", "content": "what do you serve?"}],
                })),
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?} ({model}): expected HTTP {expected}, got {} with {}",
            answer.status, answer.text
        );
        if expected != 200 {
            assert_eq!(
                error_code(&answer.body),
                "ValidationException",
                "case {case:?} ({model}): expected the request to be refused as a validation \
                 failure, got {}",
                answer.text
            );
            continue;
        }
        assert_eq!(
            answer.body["object"], json!("chat.completion"),
            "case {case:?} ({model}): expected a completion envelope, got {}",
            answer.text
        );
        assert_eq!(
            answer.body["model"].as_str(),
            Some(model.rsplit('/').next().unwrap_or(&model)),
            "case {case:?} ({model}): the completion names the model that answered, which is \
             the id the provider itself publishes, got {}",
            answer.text
        );
        let choice = &answer.body["choices"][0];
        assert_eq!(
            choice["message"]["role"], json!("assistant"),
            "case {case:?} ({model}): the one choice is the assistant's turn, got {}",
            answer.text
        );
        assert!(
            choice["message"]["content"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "case {case:?} ({model}): the assistant's turn carries the text the provider \
             answered, got {}",
            answer.text
        );
        assert_eq!(
            choice["finish_reason"], json!("stop"),
            "case {case:?} ({model}): a turn the provider completed stops on its own, got {}",
            answer.text
        );
        assert!(
            answer.body["usage"]["total_tokens"]
                .as_i64()
                .is_some_and(|total| total > 0),
            "case {case:?} ({model}): the completion carries the provider's own token \
             accounting, got {}",
            answer.text
        );
        assert!(
            answer.body["id"]
                .as_str()
                .is_some_and(|id| id.starts_with("chatcmpl-")),
            "case {case:?} ({model}): the completion carries an id of its own, got {}",
            answer.text
        );
    }
}

/// RULE, the authorization half: the forward is made as the gateway's role, so a role the
/// account's IAM documents do not allow `bedrock:InvokeModel` is refused
/// `AccessDeniedException` and nothing is invoked — while the same request on a gateway whose
/// role is allowed the action is served.
///
/// The rows differ in what the gateway's role may do, which is the one thing the rule
/// generalises over.
#[tokio::test]
async fn a_forward_is_refused_unless_the_gateways_role_may_invoke_the_model() {
    // (case, the actions the gateway's role allows, the status the forward is answered)
    let rows: [(&str, &[&str], u16); 4] = [
        ("a role allowed the action", &[INVOKE_MODEL], 200),
        ("a role allowed every Bedrock action", &["bedrock:*"], 200),
        ("a role allowed no Bedrock inference at all", &[], 403),
        (
            "a role allowed another inference action only",
            &["bedrock:InvokeModelWithResponseStream"],
            403,
        ),
    ];
    for (index, (case, actions, expected)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let role = emulator
            .given_role(&format!("inferencerole{index}"), actions)
            .await;
        let (gateway_id, url) = emulator
            .given_gateway(&format!("inferenceauthgw{index}"), &role)
            .await;
        emulator.given_inference_target(&gateway_id, "mantle").await;

        let listed = emulator.at_gateway(&url, "GET", "/v1/models", None).await;
        let model = string_of("the listing", &listed.body["data"][0], "id");
        let answer = emulator
            .at_gateway(
                &url,
                "POST",
                "/v1/chat/completions",
                Some(&json!({
                    "model": model,
                    "messages": [{"role": "user", "content": "what do you serve?"}],
                })),
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: expected HTTP {expected} from the forward, got {} with {}",
            answer.status, answer.text
        );
        if expected == 403 {
            assert_eq!(
                error_code(&answer.body),
                "AccessDeniedException",
                "case {case:?}: expected the access refusal, got {}",
                answer.text
            );
            assert!(
                answer.body[DENIAL_MESSAGE_MEMBER]
                    .as_str()
                    .is_some_and(|message| message.contains(INVOKE_MODEL)),
                "case {case:?}: the refusal names the action the role was not allowed, got {}",
                answer.text
            );
        }
    }
}

/// RULE, the inbound half: the gateway's own authorizer decides every request on this
/// surface before anything is listed or forwarded, so a caller that presents no credential at
/// all is refused as unauthenticated and nothing is invoked for it.
///
/// The rows are the two legs and the two addresses a caller reaches them at, which is what
/// the rule generalises over: no path into the surface serves a caller the gateway would not
/// admit.
#[tokio::test]
async fn an_unauthenticated_caller_is_refused_before_anything_is_served() {
    let emulator = Emulator::new();
    let role = emulator.given_role("inferenceunsigned", &[INVOKE_MODEL]).await;
    let (gateway_id, url) = emulator.given_gateway("unsignedgw", &role).await;
    emulator.given_inference_target(&gateway_id, "mantle").await;

    // (case, method, path)
    let rows: [(&str, &str, &str); 2] = [
        ("the model listing", "GET", "/v1/models"),
        ("a completion", "POST", "/v1/chat/completions"),
    ];
    for (case, method, path) in rows {
        let answer = emulator.unsigned_at_gateway(&url, method, path).await;
        assert_eq!(
            answer.status, 401,
            "case {case:?}: an AWS_IAM gateway refuses a request carrying no credential, got \
             {} with {}",
            answer.status, answer.text
        );
        assert_eq!(
            error_code(&answer.body),
            "UnauthorizedException",
            "case {case:?}: expected the unauthenticated envelope, got {}",
            answer.text
        );
    }

    // And the same request WITH a credential is served, so the refusal above is the
    // authorizer's decision and not the address failing to resolve.
    let listed = emulator.at_gateway(&url, "GET", "/v1/models", None).await;
    assert_eq!(
        listed.status, 200,
        "case \"the same listing, signed\": expected it to be served, got {} with {}",
        listed.status, listed.text
    );
}

/// RULE, the other side: a gateway with NO inference target publishes no inference surface,
/// so the paths of that surface address nothing on its endpoint.
#[tokio::test]
async fn a_gateway_with_no_inference_target_publishes_no_inference_surface() {
    let emulator = Emulator::new();
    let role = emulator.given_role("inferencenone", &[INVOKE_MODEL]).await;
    let (_gateway_id, url) = emulator.given_gateway("noinferencegw", &role).await;

    // (case, method, path)
    let rows: [(&str, &str, &str); 2] = [
        ("the model listing", "GET", "/v1/models"),
        ("a completion", "POST", "/v1/chat/completions"),
    ];
    for (case, method, path) in rows {
        let body = json!({"model": "any.model-v1:0", "messages": []});
        let answer = emulator
            .at_gateway(&url, method, path, (method == "POST").then_some(&body))
            .await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: a gateway with no inference target publishes nothing at {path}, \
             got {} with {}",
            answer.status, answer.text
        );
        assert_eq!(
            error_code(&answer.body),
            "ResourceNotFoundException",
            "case {case:?}: expected the not-found envelope, got {}",
            answer.text
        );
    }
}

/// RULE, the unserved side: a gateway whose inference target routes to a provider this
/// emulator does not serve reports that capability as ABSENT on both legs of the surface —
/// nothing here could run that provider's model, so neither an empty catalogue nor a composed
/// completion is answered for it.
///
/// The rows are the two legs, so the listing and the completion cannot answer a configuration
/// differently.
#[tokio::test]
async fn an_unserved_provider_is_reported_as_the_capability_it_is() {
    let emulator = Emulator::new();
    let role = emulator.given_role("inferenceunserved", &[INVOKE_MODEL]).await;
    let (gateway_id, url) = emulator.given_gateway("unservedgw", &role).await;
    // A connector id the model itself gives as an example of another provider's
    // (`smithy_query(query="shape",shape="InferenceConnectorSource")`), which this emulator
    // serves no model of.
    emulator
        .given_connector_target(&gateway_id, "vendor", "openai")
        .await;

    // (case, method, path)
    let rows: [(&str, &str, &str); 2] = [
        ("the model listing", "GET", "/v1/models"),
        ("a completion", "POST", "/v1/chat/completions"),
    ];
    for (case, method, path) in rows {
        let body = json!({
            "model": "openai.gpt-oss-20b-1:0",
            "messages": [{"role": "user", "content": "hi"}],
        });
        let answer = emulator
            .at_gateway(&url, method, path, (method == "POST").then_some(&body))
            .await;
        assert_eq!(
            answer.status, 501,
            "case {case:?}: expected the unserved-provider answer at {path}, got {} with {}",
            answer.status, answer.text
        );
        assert!(
            answer.body["message"]
                .as_str()
                .is_some_and(|message| message.contains("openai") && message.contains("vendor")),
            "case {case:?}: the answer names the provider the target routes to and the target \
             that configured it, got {}",
            answer.text
        );
    }
}

/// A model the published Amazon Bedrock catalogue
/// (`service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice`'s `FOUNDATION_MODELS`)
/// offers ON DEMAND and answers a written turn for, in the Nova line: such a model is invoked
/// by naming it, and the envelope its invocation answers is the Converse-shaped one the rows
/// below assert. Read off the catalogue rather than written out here, so the row is driven with
/// a model this emulator really serves.
fn invocable_model() -> &'static str {
    bedrock_catalog::FOUNDATION_MODELS
        .iter()
        .find(|model| {
            model.model_family == "Nova"
                && model.inference_types_supported.contains(&"ON_DEMAND")
                && bedrock_catalog::model_is_conversational(model)
        })
        .map(|model| model.model_id)
        .expect("the catalogue offers a conversational Nova model on demand")
}

/// RULE, the INVOCATION route: a gateway whose `READY` inference target routes the provider's
/// own runtime publishes that runtime's model-invocation route under the gateway's inference
/// root — the listing reports every model that runtime invokes, each qualified by the target
/// serving it and owned by the gateway, and a `POST` of the invoked model's own request
/// envelope is forwarded to the provider as the gateway's role, with the provider's own answer
/// relayed.
///
/// The rows span what the rule generalises over: how the caller spelled the model id (the
/// provider's own id and the qualified id the listing publishes), which root it addressed the
/// route under, and an id no model of the provider carries.
#[tokio::test]
async fn an_inference_target_on_the_runtime_connector_invokes_the_model_the_route_names() {
    let emulator = Emulator::new();
    let role = emulator.given_role("inferenceinvoker", &[INVOKE_MODEL]).await;
    let (gateway_id, url) = emulator.given_gateway("invokegw", &role).await;
    emulator
        .given_connector_target(&gateway_id, "runtime", BEDROCK_RUNTIME_CONNECTOR)
        .await;

    let case = "the model listing of a gateway routing the provider's runtime";
    let listed = emulator
        .at_gateway(&url, "GET", &format!("{INFERENCE_ROOT}/v1/models"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: GET {INFERENCE_ROOT}/v1/models must be served, got {} with {}",
        listed.status, listed.text
    );
    let data = listed.body["data"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a data list, got {}", listed.text))
        .clone();
    let model = invocable_model();
    let qualified = format!("runtime/{model}");
    assert!(
        data.iter().any(|entry| {
            (entry["id"].as_str(), entry["owned_by"].as_str())
                == (Some(qualified.as_str()), Some(LISTED_OWNER))
        }),
        "case {case:?}: the runtime the target routes invokes {model}, so the listing carries \
         {qualified:?} owned by {LISTED_OWNER:?}, got {}",
        listed.text
    );
    for entry in &data {
        assert_eq!(
            (
                entry["object"].as_str(),
                entry["id"].as_str().and_then(|id| id.split_once('/')).map(|(target, _)| target),
                entry["owned_by"].as_str(),
            ),
            (Some("model"), Some("runtime"), Some(LISTED_OWNER)),
            "case {case:?}: every entry is a model qualified by the target serving it and owned \
             by {LISTED_OWNER:?}, got {entry}"
        );
    }

    // (case, the id the route names, the root it is addressed under, the status it is answered)
    let rows: Vec<(&str, String, &str, u16)> = vec![
        (
            "the provider's own model id under the inference root",
            model.to_string(),
            INFERENCE_ROOT,
            200,
        ),
        (
            "the qualified id the listing publishes, under the gateway's own origin",
            qualified.clone(),
            "",
            200,
        ),
        (
            "an id no model of the provider carries",
            "nobody.model-v1:0".to_string(),
            INFERENCE_ROOT,
            400,
        ),
    ];
    for (case, named, root, expected) in rows {
        let answer = emulator
            .at_gateway(
                &url,
                "POST",
                &format!("{root}/model/{}/invoke", encoded(&named)),
                Some(&json!({
                    "messages": [{"role": "user", "content": [{"text": "what do you serve?"}]}],
                    "inferenceConfig": {"maxTokens": MAX_TOKENS},
                })),
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?} ({named}): expected HTTP {expected}, got {} with {}",
            answer.status, answer.text
        );
        if expected != 200 {
            assert_eq!(
                error_code(&answer.body),
                "ValidationException",
                "case {case:?} ({named}): expected the request to be refused as a validation \
                 failure, got {}",
                answer.text
            );
            continue;
        }
        assert_eq!(
            answer.body["output"]["message"]["role"], json!("assistant"),
            "case {case:?} ({named}): the invocation answers the assistant's own turn, got {}",
            answer.text
        );
        assert!(
            answer.body["output"]["message"]["content"][0]["text"]
                .as_str()
                .is_some_and(|text| !text.is_empty()),
            "case {case:?} ({named}): that turn carries the text the provider generated, got {}",
            answer.text
        );
        assert_eq!(
            (
                answer.body["stopReason"].as_str(),
                answer.body["usage"]["outputTokens"].as_i64(),
            ),
            (Some("max_tokens"), Some(MAX_TOKENS)),
            "case {case:?} ({named}): a turn the token cap halted reports that reason and the \
             cap it spent, got {}",
            answer.text
        );
    }

    // The gateway's own authorizer decides this route as it decides every other: an anonymous
    // caller is refused before anything is invoked.
    let unsigned = emulator
        .unsigned_at_gateway(
            &url,
            "POST",
            &format!("{INFERENCE_ROOT}/model/{}/invoke", encoded(model)),
        )
        .await;
    assert_eq!(
        (unsigned.status, error_code(&unsigned.body).as_str()),
        (401, "UnauthorizedException"),
        "case \"an anonymous invocation\": an AWS_IAM gateway refuses a request carrying no \
         credential, got {} with {}",
        unsigned.status,
        unsigned.text
    );
}

/// RULE, the authorization half of the invocation route: the invocation is made as the
/// gateway's role, so a role the account's IAM documents do not allow `bedrock:InvokeModel` is
/// refused `AccessDeniedException` and nothing is invoked.
///
/// The rows differ in what the gateway's role may do, which is the one thing the rule
/// generalises over.
#[tokio::test]
async fn an_invocation_is_refused_unless_the_gateways_role_may_invoke_the_model() {
    // (case, the actions the gateway's role allows, the status the invocation is answered)
    let rows: [(&str, &[&str], u16); 3] = [
        ("a role allowed the action", &[INVOKE_MODEL], 200),
        ("a role allowed no Bedrock inference at all", &[], 403),
        (
            "a role allowed another inference action only",
            &["bedrock:InvokeModelWithResponseStream"],
            403,
        ),
    ];
    let model = invocable_model();
    for (index, (case, actions, expected)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let role = emulator
            .given_role(&format!("invokerole{index}"), actions)
            .await;
        let (gateway_id, url) = emulator
            .given_gateway(&format!("invokeauthgw{index}"), &role)
            .await;
        emulator
            .given_connector_target(&gateway_id, "runtime", BEDROCK_RUNTIME_CONNECTOR)
            .await;

        let answer = emulator
            .at_gateway(
                &url,
                "POST",
                &format!("{INFERENCE_ROOT}/model/{}/invoke", encoded(model)),
                Some(&json!({
                    "messages": [{"role": "user", "content": [{"text": "hello"}]}],
                    "inferenceConfig": {"maxTokens": MAX_TOKENS},
                })),
            )
            .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: expected HTTP {expected} from the invocation, got {} with {}",
            answer.status, answer.text
        );
        if expected == 403 {
            assert_eq!(
                error_code(&answer.body),
                "AccessDeniedException",
                "case {case:?}: expected the access refusal, got {}",
                answer.text
            );
            assert!(
                answer.body[DENIAL_MESSAGE_MEMBER]
                    .as_str()
                    .is_some_and(|message| message.contains(INVOKE_MODEL)),
                "case {case:?}: the refusal names the action the role was not allowed, got {}",
                answer.text
            );
        }
    }
}

/// `value` as one path segment carries it: a model id carries a separator of the path's own
/// (`amazon.nova-lite-v1:0`'s colon, and the separator a qualified id joins by), so a client
/// sends it percent-encoded.
fn encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC)
        .to_string()
}
