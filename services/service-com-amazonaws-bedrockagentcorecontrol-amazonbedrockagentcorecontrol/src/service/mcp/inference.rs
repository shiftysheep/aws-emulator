// SPDX-License-Identifier: CC0-1.0

//! The INFERENCE surface a gateway's inference targets publish on the gateway's own
//! endpoint, beside its MCP transport path: the model listing a client reads and the
//! completion request it posts.
//!
//! An inference target "routes requests to a large language model (LLM) provider, either
//! through a built-in connector or an explicitly configured provider"
//! (`smithy_query(query="shape",shape="InferenceTargetConfiguration")`), and a provider
//! target names "a list of per-operation configurations that map request paths to the models
//! supported for each operation" — so the REQUEST PATH is how such a target is addressed,
//! not a tool name on the gateway's JSON-RPC wire. That is why this surface is served beside
//! [`super`]'s rather than inside it: nothing a client sends here is a JSON-RPC message.
//!
//! # What is served
//!
//! * `GET /v1/models` — the models the gateway's `READY` inference targets serve, in the
//!   list envelope a client of this surface parses.
//! * `POST <operation path>` — one completion, forwarded to the provider the addressed
//!   target names. The path is the one the target's own configuration declares
//!   ([`InferenceOperationConfiguration::path`]), and [`DEFAULT_OPERATION_PATH`] for a
//!   target that declares none.
//!
//! # The provider a target routes to, and what this emulator answers for it
//!
//! Amazon Bedrock is the provider this emulator SERVES: it emulates Bedrock's own runtime,
//! and the body of this surface IS that runtime's own `InvokeModel` body for the providers
//! Bedrock serves on the chat-completions schema
//! (`service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice`'s
//! `state::openai_chat`), so the gateway forwards what it was handed and relays what that
//! runtime answered — nothing on this surface composes an envelope of its own. A target
//! naming any other provider — a connector this emulator carries no rules for, an endpoint of
//! some other vendor — is answered as the capability this emulator does not have, on BOTH
//! legs ([`unserved_provider`]), because nothing here could run that provider's model.
//!
//! # The call the gateway makes, and the authorization it is decided by
//!
//! The forward is made AS THE GATEWAY'S ROLE, over the in-process transport, exactly as
//! every other call a gateway makes on a target's behalf ([`super::role_signed_call`]): the
//! gateway was created with a `roleArn`, so what the forward may reach is what that role is
//! allowed. A role the account's own IAM records do not allow `bedrock:InvokeModel` over the
//! model the request names is refused `AccessDeniedException` and nothing is invoked — the
//! decision the called runtime takes for a session of that role, taken from the same IAM
//! documents and worded in the same sentence ([`super::super::authorization`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_types::date_time::Format;
use ::serde_json::{json, Map, Value};
use ::service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state as bedrock_catalog;
use ::service_common::iam_authorization as iam;
use ::smithy_server_runtime::OperationContext;

use crate::ops::types::{InferenceOperationConfiguration, InferenceTargetConfiguration};

/// The path the model listing of this surface is served at: the listing every client of an
/// OpenAI-shaped inference endpoint reads the served models from, and the path the recorded
/// gateway checks fetch them at.
pub(super) const MODELS_PATH: &str = "/v1/models";

/// The request path an inference target that declares no `operations` of its own serves: the
/// chat-completions path of the surface, which is the operation such a target routes.
///
/// A target that DECLARES operations serves exactly the paths it declares
/// (`InferenceOperationConfiguration$path`, "the request path for this operation (for
/// example, `/v1/messages` or `/v1/responses`)").
pub(super) const DEFAULT_OPERATION_PATH: &str = "/v1/chat/completions";

/// The `connectorId` values that name the BUILT-IN connector routing to Amazon Bedrock —
/// the provider this emulator serves — as the model itself gives it
/// (`smithy_query(query="shape",shape="InferenceConnectorSource")`: "the identifier for the
/// inference connector (for example, `bedrock-mantle`, `openai`, or `anthropic`)").
const BEDROCK_CONNECTOR_IDS: &[&str] = &["bedrock-mantle"];

/// The first label of the endpoint host Amazon Bedrock serves inference at, which is what a
/// PROVIDER target pointed at Bedrock names in its `endpoint`.
const BEDROCK_RUNTIME_ENDPOINT_PREFIX: &str = "bedrock-runtime";

/// The SigV4 signing name Amazon Bedrock's runtime is addressed under, which is the name the
/// forward is signed for (`smithy_query(query="service_info")` on that service's model).
const BEDROCK_SIGNING_NAME: &str = "bedrock";

/// The IAM action an inference call performs, which the gateway's role must be allowed for a
/// forward to be made: "this operation requires permission for the `bedrock:InvokeModel`
/// action" (`InvokeModel`'s own documentation).
const INVOKE_MODEL_ACTION: &str = "bedrock:InvokeModel";

/// The separator a provider prefix is joined to a model name by when a target's
/// `modelMapping` states none: `ProviderPrefix$separator` carries the default `"."`
/// (`smithy_query(query="shape",shape="ProviderPrefix")`).
const DEFAULT_PROVIDER_PREFIX_SEPARATOR: &str = ".";

/// `InferenceType` — the inference type a model is offered under when it is invoked by
/// naming the model itself, which is how the forward names it. A model offered only through
/// a cross-region inference profile is not invocable that way
/// (`smithy_query(query="shape",shape="InferenceType")`).
const ON_DEMAND_INFERENCE_TYPE: &str = "ON_DEMAND";

/// The method a completion is posted with; the listing is read with `GET`.
const POST: &str = "POST";

/// The method the model listing is read with.
const GET: &str = "GET";

/// One `READY` inference target of a gateway, as the surface serving it reads it: the
/// configuration itself, owned, so the store's guard is released before the forward is made.
#[derive(Debug)]
pub(super) struct InferenceTarget {
    /// The target's own name, which a refusal about the target names.
    pub(super) name: String,
    /// The configuration the target was created with, which names the provider it routes to,
    /// the operations it serves and the models each of them supports.
    configuration: InferenceTargetConfiguration,
}

impl InferenceTarget {
    /// Snapshot the target `name` carrying `configuration`.
    pub(super) fn of(name: &str, configuration: &InferenceTargetConfiguration) -> Self {
        Self {
            name: name.to_string(),
            configuration: configuration.clone(),
        }
    }

    /// The provider this target routes to.
    fn provider(&self) -> Provider {
        match &self.configuration {
            InferenceTargetConfiguration::Connector(connector) => {
                match BEDROCK_CONNECTOR_IDS.contains(&connector.source.connector_id.as_str()) {
                    true => Provider::Bedrock,
                    false => Provider::Unserved(connector.source.connector_id.clone()),
                }
            }
            InferenceTargetConfiguration::Provider(provider) => {
                match names_the_bedrock_runtime(&provider.endpoint) {
                    true => Provider::Bedrock,
                    false => Provider::Unserved(provider.endpoint.clone()),
                }
            }
        }
    }

    /// The per-operation configurations this target serves, which is what it declares and
    /// the one default operation for a target that declares none.
    fn operations(&self) -> Vec<InferenceOperationConfiguration> {
        let declared = match &self.configuration {
            InferenceTargetConfiguration::Provider(provider) => provider.operations.clone(),
            InferenceTargetConfiguration::Connector(_) => None,
        };
        match declared.filter(|operations| !operations.is_empty()) {
            Some(operations) => operations,
            None => vec![InferenceOperationConfiguration {
                path: DEFAULT_OPERATION_PATH.to_string(),
                provider_path: None,
                models: None,
            }],
        }
    }

    /// The models this target serves for `operation`, in `modelId` order: the models the
    /// PROVIDER serves on this surface, narrowed to the ones the operation's own `models`
    /// entries admit where it declares any.
    ///
    /// Empty for a provider this emulator serves no catalog of — nothing is known about
    /// which models such a provider answers for, and inventing a listing for it would
    /// publish models nothing serves ([`model_listing`] answers that case as the
    /// capability it is).
    fn served_models(
        &self,
        operation: &InferenceOperationConfiguration,
    ) -> Vec<&'static bedrock_catalog::FoundationModel> {
        if self.provider() != Provider::Bedrock {
            return Vec::new();
        }
        let admitted = operation.models.as_deref().unwrap_or(&[]);
        bedrock_catalog::FOUNDATION_MODELS
            .iter()
            // The models Amazon Bedrock serves on its own OpenAI-shaped chat-completions
            // schema, which is the schema this surface forwards in ([`invoke_request`]): a
            // model Bedrock answers that body for is one this gateway can forward, and a
            // model it does not is not.
            .filter(|model| bedrock_catalog::model_open_ai_chat_completions_supported(model))
            // And one invocable by NAMING the model, which is how the forward names it: a
            // model offered only through a cross-region inference profile is reached by
            // naming that profile instead.
            .filter(|model| {
                model
                    .inference_types_supported
                    .contains(&ON_DEMAND_INFERENCE_TYPE)
            })
            .filter(|model| {
                admitted.is_empty()
                    || admitted
                        .iter()
                        .any(|entry| matches_model_pattern(&entry.model, model.model_id))
            })
            .collect()
    }

    /// The model the gateway FORWARDS for the id `requested` names on `operation`, or `None`
    /// when the target serves no such model.
    ///
    /// Two spellings resolve: the model's own id, and — where the target's `modelMapping`
    /// turns prefix stripping on — the id with its provider prefix left off, which the
    /// gateway "restores … before forwarding to the provider"
    /// (`smithy_query(query="shape",shape="ProviderPrefix")`).
    fn resolved_model(
        &self,
        operation: &InferenceOperationConfiguration,
        requested: &str,
    ) -> Option<&'static bedrock_catalog::FoundationModel> {
        let served = self.served_models(operation);
        if let Some(model) = served.iter().find(|model| model.model_id == requested) {
            return Some(model);
        }
        let separator = self.stripped_prefix_separator()?;
        served
            .iter()
            .copied()
            .find(|model| model.model_id.split_once(&separator).map(|(_, name)| name) == Some(requested))
    }

    /// The separator a provider prefix is joined by, for a target whose `modelMapping` lets a
    /// client omit that prefix, and `None` for one that does not.
    fn stripped_prefix_separator(&self) -> Option<String> {
        let InferenceTargetConfiguration::Provider(provider) = &self.configuration else {
            return None;
        };
        let prefix = provider.model_mapping.as_ref()?.provider_prefix.as_ref()?;
        if !prefix.strip {
            return None;
        }
        Some(match prefix.separator.is_empty() {
            true => DEFAULT_PROVIDER_PREFIX_SEPARATOR.to_string(),
            false => prefix.separator.clone(),
        })
    }
}

/// The provider a target routes to, as far as what this emulator can answer for it goes.
#[derive(Debug, PartialEq, Eq)]
enum Provider {
    /// Amazon Bedrock, whose runtime this emulator serves.
    Bedrock,
    /// A provider this emulator does not serve, named by the connector id or the endpoint the
    /// target configured.
    Unserved(String),
}

/// Whether `endpoint` names Amazon Bedrock's own runtime endpoint: an address under the host
/// Bedrock serves inference at, which is the endpoint a provider target pointed at Bedrock
/// carries.
fn names_the_bedrock_runtime(endpoint: &str) -> bool {
    let authority = endpoint
        .split_once("://")
        .map_or(endpoint, |(_scheme, rest)| rest);
    let authority = authority.split('/').next().unwrap_or(authority);
    let host = ::service_common::data_plane_addressing::host_only(authority);
    ::service_common::data_plane_addressing::addresses_an_aws_endpoint(host)
        && host
            .split('.')
            .next()
            .is_some_and(|label| label.eq_ignore_ascii_case(BEDROCK_RUNTIME_ENDPOINT_PREFIX))
}

/// Whether the model id `model_id` is one the entry `pattern` admits: "the model ID or glob
/// pattern that identifies the model (for example, `anthropic.claude-opus-*` or
/// `openai.gpt-oss-*`)" (`smithy_query(query="shape",shape="ModelEntry")`).
///
/// The glob is read through the tree's one reading of a wildcard pattern
/// ([`iam::wildcard_match`]), case-sensitively, because a `modelId` is published in one case
/// and a pattern in another names no model of the catalog.
fn matches_model_pattern(pattern: &str, model_id: &str) -> bool {
    iam::wildcard_match(pattern, model_id, true)
}

/// Which resource of this surface a request addresses, once the gateway's own address has
/// been read off its path.
#[derive(Debug)]
pub(super) enum Addressed {
    /// The model listing.
    Models,
    /// One completion on the operation `operation` of the target at `target` in the
    /// gateway's own snapshot.
    Operation {
        target: usize,
        operation: InferenceOperationConfiguration,
    },
}

/// The resource of this surface the path `at_endpoint` addresses on a gateway holding
/// `targets`, or `None` for a path this surface publishes nothing at.
///
/// A gateway with NO `READY` inference target publishes no inference surface at all, so
/// every path answers `None` for it and the endpoint's own not-found stands.
pub(super) fn addressed(targets: &[InferenceTarget], at_endpoint: &str) -> Option<Addressed> {
    if targets.is_empty() {
        return None;
    }
    let path = trimmed(at_endpoint);
    if path == MODELS_PATH {
        return Some(Addressed::Models);
    }
    targets.iter().enumerate().find_map(|(index, target)| {
        target
            .operations()
            .into_iter()
            .find(|operation| operation.path == path)
            .map(|operation| Addressed::Operation {
                target: index,
                operation,
            })
    })
}

/// `path` as this surface reads it: its trailing separators are not part of the resource it
/// addresses, and a path that is nothing but separators addresses the root.
fn trimmed(path: &str) -> &str {
    match path.trim_end_matches('/') {
        "" => "/",
        trimmed => trimmed,
    }
}

/// The gateway a request addressed at THIS EMULATOR's own endpoint with an inference
/// operation's path ALONE names, or `None` for a path that names no such operation.
///
/// This is ADDRESSING and nothing else: it says which gateway an address names, never
/// whether the caller may use it. What the caller presents is decided by that gateway's own
/// inbound authorizer, after this reading and before anything is served ([`serve`]).
///
/// AWS publishes a gateway at an endpoint of its own, so a client composes the path of a
/// resource that gateway serves onto the ORIGIN of the `gatewayUrl` it holds. Where that URL
/// names the gateway in its path ([`crate::state::published_gateway_url`]), the origin carries
/// no gateway and the address such a client builds is this emulator's endpoint with the
/// inference operation's path alone — the same composition a PASSTHROUGH target's path goes
/// through ([`super::gateway_publishing_target_path`]), and read the same way: the gateway it
/// names is the one that publishes that operation, and a path TWO gateways publish names
/// neither, so the address addresses nothing.
pub(super) fn gateway_publishing_inference_path<Eng: Send + Sync + 'static>(
    engine: &Eng,
    path: &str,
) -> Option<String> {
    let path = trimmed(path);
    // Nothing is read for a path that no inference surface serves at all, so an ordinary
    // request to this emulator's own endpoint costs no store read.
    if path != MODELS_PATH && !path.starts_with(OPERATION_PATH_PREFIX) {
        return None;
    }
    let store = crate::state::service_state(engine)?;
    let store = store.lock();
    let now = ::std::time::SystemTime::now();
    let mut publishing = store.gateways.values().filter(|gateway| {
        gateway.status_at(now) == crate::state::STATUS_READY
            && gateway.targets.values().any(|target| {
                target.status_at(now) == crate::state::STATUS_READY
                    && match &target.target_configuration {
                        crate::ops::types::TargetConfiguration::Inference(routed) => {
                            let target = InferenceTarget::of(&target.name, routed);
                            path == MODELS_PATH
                                || target
                                    .operations()
                                    .iter()
                                    .any(|operation| operation.path == path)
                        }
                        _ => false,
                    }
            })
    });
    let named = publishing.next()?.gateway_id.clone();
    // A path two gateways publish names neither: the address carries nothing that could tell
    // them apart.
    publishing.next().is_none().then_some(named)
}

/// What every path of this surface begins with, which is the one thing a path can be rejected
/// by without reading the store: `InferenceOperationConfiguration$path`'s own examples are
/// all under it (`/v1/messages`, `/v1/responses`), as are the model listing and the
/// chat-completions path this surface serves.
const OPERATION_PATH_PREFIX: &str = "/v1/";

/// Serve one request to this surface.
///
/// The gateway's own INBOUND AUTHORIZER decides the request first, exactly as it decides one
/// to the gateway's MCP endpoint ([`super::ServingGateway::refuse_unauthorized`]): a request
/// that presents no credential an `AWS_IAM` or `AUTHENTICATE_ONLY` gateway admits is refused
/// here and nothing is listed, resolved or forwarded for it. The check is made again at this
/// entry — `super::GatewayMcpSurface::serve` applies it before dispatching — so no path into
/// this surface can serve a caller the gateway would not admit, and WHICH gateway an address
/// names ([`gateway_publishing_inference_path`]) never stands in for WHO is calling. The
/// emulator's own front door has verified the signature over a presented credential before
/// any of this is reached; the surface declares the SigV4 scheme for that
/// (`super::GatewayMcpSurface::auth_schemes`).
pub(super) async fn serve<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    req: &RtRequest,
    gateway: &super::ServingGateway,
    addressed: &Addressed,
) -> RtResponse {
    if let Some(refusal) = gateway.refuse_unauthorized(req) {
        return refusal;
    }
    match addressed {
        Addressed::Models => match req.method() == GET {
            true => model_listing(gateway),
            false => method_not_allowed(GET),
        },
        Addressed::Operation { target, operation } => {
            if req.method() != POST {
                return method_not_allowed(POST);
            }
            let Some(target) = gateway.inference_targets.get(*target) else {
                // Unreachable: the index was read off this same snapshot.
                return super::aws_error(404, super::RESOURCE_NOT_FOUND, super::NO_SUCH_PATH);
            };
            complete(engine, ctx, gateway, target, operation, req).await
        }
    }
}

/// The answer a request made with a method this resource is not addressed by gets, naming the
/// method it is.
fn method_not_allowed(allowed: &str) -> RtResponse {
    let mut answer = super::aws_error(
        405,
        super::RESOURCE_NOT_FOUND,
        &format!("This inference endpoint is addressed with {allowed}"),
    );
    answer
        .headers_mut()
        .insert("allow", allowed.to_string());
    answer
}

/// The model listing: every model the gateway's `READY` inference targets serve, once each
/// and in `modelId` order.
///
/// A gateway whose inference targets ALL route to a provider this emulator does not serve is
/// answered as that capability is answered everywhere on this surface — the refusal
/// [`unserved_provider`] states, naming the provider — rather than with an empty catalogue: a
/// listing that reports no model is a statement that the gateway serves none, which for such a
/// target is not true of the gateway AWS runs. A gateway that also holds a served target is
/// listed: those rows are the models that target really routes.
fn model_listing(gateway: &super::ServingGateway) -> RtResponse {
    let mut served: Vec<&'static bedrock_catalog::FoundationModel> = Vec::new();
    let mut unserved: Option<(&str, String)> = None;
    let mut routes_a_served_provider = false;
    for target in &gateway.inference_targets {
        if let Provider::Unserved(named) = target.provider() {
            unserved.get_or_insert((target.name.as_str(), named));
            continue;
        }
        routes_a_served_provider = true;
        for operation in target.operations() {
            for model in target.served_models(&operation) {
                if !served.iter().any(|held| held.model_id == model.model_id) {
                    served.push(model);
                }
            }
        }
    }
    if let (false, Some((target, named))) = (routes_a_served_provider, unserved) {
        return unserved_provider(target, &named);
    }
    served.sort_by_key(|model| model.model_id);
    let data: Vec<Value> = served.into_iter().map(listed_model).collect();
    super::json_response(
        super::ANSWERED_STATUS,
        &json!({"object": "list", "data": data}),
    )
}

/// How this surface answers for an inference target routed to a provider this emulator does
/// not serve: nothing here could run that provider's model, so the capability is reported as
/// absent rather than reported as an empty or composed answer. The sentence names the
/// provider the target configured and the target that configured it, and nothing else of the
/// request.
fn unserved_provider(target: &str, named: &str) -> RtResponse {
    super::aws_error(
        501,
        super::NOT_IMPLEMENTED,
        &format!(
            "the inference provider {} target {} routes to is not served by this emulator",
            super::bounded(named),
            super::bounded(target),
        ),
    )
}

/// One model as the listing reports it: the id a completion names it by, the kind of thing
/// the entry is, the instant the model became available and the provider that publishes it —
/// each read off the published catalog row rather than composed here.
fn listed_model(model: &bedrock_catalog::FoundationModel) -> Value {
    let mut entry = Map::new();
    entry.insert("id".to_string(), json!(model.model_id));
    entry.insert("object".to_string(), json!("model"));
    // "Launch time when the model first becomes available"
    // (`FoundationModelLifecycle$startOfLifeTime`), as the seconds this surface reports an
    // instant in. A row whose instant cannot be read reports none rather than an invented
    // one.
    if let Ok(launched) =
        ::aws_smithy_types::DateTime::from_str(model.start_of_life_time, Format::DateTime)
    {
        entry.insert("created".to_string(), json!(launched.secs()));
    }
    entry.insert("owned_by".to_string(), json!(model.provider_name));
    Value::Object(entry)
}

/// Serve one completion: resolve the model the request names against the target, decide the
/// gateway's role may invoke it, forward it to the provider and relay what answered.
async fn complete<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    gateway: &super::ServingGateway,
    target: &InferenceTarget,
    operation: &InferenceOperationConfiguration,
    req: &RtRequest,
) -> RtResponse {
    let provider = target.provider();
    if let Provider::Unserved(named) = &provider {
        return unserved_provider(&target.name, named);
    }
    let body = req.body().bytes().unwrap_or_default();
    let Ok(Value::Object(request)) = ::serde_json::from_slice::<Value>(body) else {
        return invalid_request("the request body is not a JSON object");
    };
    // A streamed completion is a transport this surface does not serve: answering a single
    // document to a client that asked for a stream would hand it something it cannot read.
    if request.get("stream").and_then(Value::as_bool) == Some(true) {
        return super::aws_error(
            501,
            super::NOT_IMPLEMENTED,
            "a streamed completion is not served by this emulator",
        );
    }
    let Some(requested) = request.get("model").and_then(Value::as_str) else {
        return invalid_request("the request names no model");
    };
    let Some(model) = target.resolved_model(operation, requested) else {
        return invalid_request(&format!(
            "the model {} is not one target {} serves",
            super::bounded(requested),
            super::bounded(&target.name),
        ));
    };
    let model_arn = bedrock_catalog::foundation_model_arn(&gateway.region, model.model_id);
    // The forward is made as a session of the gateway's role, so the decision is the one the
    // called runtime takes for that session: a role the account's IAM records do not allow
    // the action over this model is refused here and nothing is invoked.
    let session = ::service_common::iam_role::assumed_role_session_arn(
        &gateway.role_arn,
        super::role_signed_call::ROLE_SESSION_NAME,
    );
    if let Some(withheld) = super::super::authorization::role_withheld(
        engine,
        &gateway.role_arn,
        INVOKE_MODEL_ACTION,
        &model_arn,
    ) {
        return super::aws_error(
            403,
            crate::state::ACCESS_DENIED_SHAPE,
            &iam::not_authorized_by_identity_policy(
                &session,
                INVOKE_MODEL_ACTION,
                &model_arn,
                &withheld,
            ),
        );
    }
    let forwarded = match invoke_request(ctx.endpoint().as_str(), model.model_id, request) {
        Ok(forwarded) => forwarded,
        Err(detail) => return invalid_request(&detail),
    };
    let answer = super::role_signed_call::send(
        engine,
        ctx,
        BEDROCK_SIGNING_NAME,
        &gateway.region,
        &gateway.role_arn,
        forwarded,
        super::role_signed_call::CALL_TIMEOUT,
    )
    .await;
    relayed(answer)
}

/// The modelled refusal of a completion request this surface cannot read, which is a
/// statement about the request rather than about the provider.
fn invalid_request(detail: &str) -> RtResponse {
    super::aws_error(
        400,
        crate::service::validation::VALIDATION_EXCEPTION,
        &format!("This completion request cannot be forwarded: {detail}"),
    )
}

/// The request the gateway forwards for one completion: the provider's own inference call,
/// addressed at this emulator's own endpoint so it is carried over the in-process transport
/// and no address is reached over the network.
///
/// The BODY is the caller's own, because Amazon Bedrock's `InvokeModel` body IS the
/// provider's own format and the providers it serves on the chat-completions schema publish
/// exactly the body this surface was posted
/// (`service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice`'s
/// `state::openai_chat`, whose `BODY_PARAMETER_NAMES` is that request's own field list) — so
/// the gateway forwards what it was given rather than composing a second envelope over it,
/// and the answer is the provider's own.
///
/// The one member it rewrites is `model`: the gateway resolved the id the request named
/// against the target, which is where a provider prefix a client omitted is restored
/// ([`InferenceTarget::resolved_model`]), and the provider is called by the id it publishes.
fn invoke_request(
    endpoint: &str,
    model_id: &str,
    request: Map<String, Value>,
) -> Result<::http::Request<Vec<u8>>, String> {
    let mut body = request;
    body.insert("model".to_string(), json!(model_id));
    let uri = format!(
        "{}/model/{}/invoke",
        endpoint.trim_end_matches('/'),
        super::rest_api_stage::encoded(model_id, super::rest_api_stage::PATH_VALUE),
    );
    ::http::Request::builder()
        .method(POST)
        .uri(uri)
        .header(::http::header::CONTENT_TYPE, super::JSON_CONTENT_TYPE)
        .body(Value::Object(body).to_string().into_bytes())
        .map_err(|error| format!("the forward is not a request ({error})"))
}

/// What the caller reads once the provider has answered: the answer AS THE PROVIDER GAVE IT —
/// its status, its media type and its body — because the gateway forwards a request in the
/// provider's own format and what comes back is already the document a client of this surface
/// parses. An answer the provider refused is relayed the same way: that answer, the
/// authorization it refused the gateway's role among it, is what the caller has to act on.
fn relayed(answer: super::role_signed_call::Answer) -> RtResponse {
    match answer {
        super::role_signed_call::Answer::Unreached(detail) => super::aws_error(
            502,
            super::DEPENDENCY_FAILED,
            &format!(
                "the inference provider answered nothing ({})",
                super::bounded(&detail)
            ),
        ),
        super::role_signed_call::Answer::Answered {
            status,
            content_type,
            body,
        } => {
            let mut relayed = RtResponse::new(
                super::answered_status(status),
                ::aws_smithy_types::body::SdkBody::from(body),
            );
            relayed.headers_mut().insert(
                "content-type",
                content_type.unwrap_or_else(|| super::JSON_CONTENT_TYPE.to_string()),
            );
            relayed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connector target naming `connector_id`.
    fn connector(connector_id: &str) -> InferenceTargetConfiguration {
        InferenceTargetConfiguration::Connector(
            crate::ops::types::InferenceConnectorTargetConfiguration {
                source: crate::ops::types::InferenceConnectorSource {
                    connector_id: connector_id.to_string(),
                },
            },
        )
    }

    /// A provider target at `endpoint` serving `operations`.
    fn provider(
        endpoint: &str,
        operations: Vec<InferenceOperationConfiguration>,
    ) -> InferenceTargetConfiguration {
        InferenceTargetConfiguration::Provider(
            crate::ops::types::InferenceProviderTargetConfiguration {
                endpoint: endpoint.to_string(),
                model_mapping: None,
                operations: Some(operations),
            },
        )
    }

    /// RULE: a target is addressed at the request paths its own configuration declares, and a
    /// target that declares none at the chat-completions path of the surface; the listing is
    /// at its own path for either; every other path addresses nothing here.
    #[test]
    fn a_target_is_addressed_at_the_paths_its_configuration_declares() {
        let targets = vec![
            InferenceTarget::of("connected", &connector("bedrock-mantle")),
            InferenceTarget::of(
                "configured",
                &provider(
                    "https://bedrock-runtime.us-west-2.amazonaws.com",
                    vec![InferenceOperationConfiguration {
                        path: "/v1/messages".to_string(),
                        provider_path: None,
                        models: None,
                    }],
                ),
            ),
        ];
        // (case, path, what it addresses: None, "models", or the operation path)
        let rows: [(&str, &str, Option<&str>); 7] = [
            ("the model listing", MODELS_PATH, Some("models")),
            (
                "the listing with a trailing separator",
                "/v1/models/",
                Some("models"),
            ),
            (
                "the default operation path of a connector target",
                DEFAULT_OPERATION_PATH,
                Some(DEFAULT_OPERATION_PATH),
            ),
            (
                "a path a provider target declares",
                "/v1/messages",
                Some("/v1/messages"),
            ),
            ("a path no target declares", "/v1/responses", None),
            ("the gateway's own transport path", "/mcp", None),
            ("a sub-resource of the listing", "/v1/models/one", None),
        ];
        for (case, path, expected) in rows {
            let addressed = addressed(&targets, path);
            let reached = match &addressed {
                None => None,
                Some(Addressed::Models) => Some("models".to_string()),
                Some(Addressed::Operation { operation, .. }) => Some(operation.path.clone()),
            };
            assert_eq!(
                reached.as_deref(),
                expected,
                "case {case:?}: expected {expected:?} at {path}, got {addressed:?}"
            );
        }
        assert!(
            addressed(&[], MODELS_PATH).is_none(),
            "case \"a gateway with no inference target\": it publishes no inference surface, so \
             the listing addresses nothing"
        );
    }

    /// RULE: the provider a target routes to is Amazon Bedrock for the built-in connector
    /// that names it and for a provider target at Bedrock's own runtime endpoint, and is a
    /// provider this emulator does not serve for every other configuration.
    #[test]
    fn the_provider_a_target_routes_to_is_read_off_its_configuration() {
        // (case, the configuration, whether it routes to Bedrock)
        let rows: Vec<(&str, InferenceTargetConfiguration, bool)> = vec![
            ("the built-in Bedrock connector", connector("bedrock-mantle"), true),
            ("another vendor's connector", connector("openai"), false),
            (
                "a provider target at Bedrock's runtime endpoint",
                provider("https://bedrock-runtime.us-west-2.amazonaws.com", Vec::new()),
                true,
            ),
            (
                "a provider target at Bedrock's runtime endpoint with a path",
                provider("https://bedrock-runtime.eu-central-1.amazonaws.com/openai/v1", Vec::new()),
                true,
            ),
            (
                "a provider target at another vendor's endpoint",
                provider("https://api.example.com/v1", Vec::new()),
                false,
            ),
            (
                "a provider target at a host whose first label merely resembles Bedrock's",
                provider("https://bedrock-runtime.example.com", Vec::new()),
                false,
            ),
        ];
        for (case, configuration, bedrock) in rows {
            let target = InferenceTarget::of("probe", &configuration);
            let reached = target.provider();
            assert_eq!(
                reached == Provider::Bedrock,
                bedrock,
                "case {case:?}: expected routing to Bedrock to be {bedrock}, got {reached:?}"
            );
        }
    }

    /// RULE: the models a target serves are the ones its provider serves on this surface,
    /// narrowed to the entries the operation admits — a glob admitting every model of a line
    /// and a literal id admitting one.
    #[test]
    fn the_models_a_target_serves_are_the_ones_its_entries_admit() {
        let every = InferenceTarget::of("every", &connector("bedrock-mantle"));
        let all_models = every.served_models(&every.operations()[0]);
        assert!(
            !all_models.is_empty(),
            "case \"a target that admits every model\": Bedrock serves models on this surface, \
             so the listing is not empty"
        );
        // A model the catalog publishes on this surface, read off the catalog itself rather
        // than written out here, and the line it belongs to.
        let one = all_models[0].model_id;
        let line = one.split_once('.').map_or(one, |(provider, _)| provider);

        let line_glob = format!("{line}.*");
        // (case, the entries the operation admits, whether `one` is served)
        let rows: Vec<(&str, Vec<&str>, bool)> = vec![
            ("the model's own id", vec![one], true),
            ("a glob over its provider's models", vec![line_glob.as_str()], true),
            ("another provider's models", vec!["nobody.*"], false),
            ("a literal id no model carries", vec!["nobody.model-v1:0"], false),
            ("one entry of several", vec!["nobody.*", one], true),
        ];
        for (case, admitted, served) in rows {
            let operation = InferenceOperationConfiguration {
                path: DEFAULT_OPERATION_PATH.to_string(),
                provider_path: None,
                models: Some(
                    admitted
                        .iter()
                        .map(|model| crate::ops::types::ModelEntry {
                            model: (*model).to_string(),
                        })
                        .collect(),
                ),
            };
            let target = InferenceTarget::of(
                "narrowed",
                &provider("https://bedrock-runtime.us-west-2.amazonaws.com", vec![operation.clone()]),
            );
            let reached = target
                .served_models(&operation)
                .iter()
                .any(|model| model.model_id == one);
            assert_eq!(
                reached, served,
                "case {case:?}: expected {one} served to be {served} under {admitted:?}, got \
                 {reached}"
            );
        }
    }

    /// RULE: the body the gateway forwards is the caller's own, with the model member
    /// REWRITTEN to the id the gateway resolved — the provider is called by the id it
    /// publishes, which is how a prefix the client omitted is restored.
    #[test]
    fn the_forwarded_body_is_the_callers_own_under_the_resolved_model_id() {
        // (case, the body the caller posted)
        let rows: Vec<(&str, Value)> = vec![
            (
                "a completion naming the model without its prefix",
                json!({"model": "claude", "messages": [{"role": "user", "content": "hi"}]}),
            ),
            (
                "a completion carrying the sampling knobs of the schema",
                json!({
                    "model": "claude",
                    "messages": [{"role": "user", "content": "hi"}],
                    "max_tokens": 64,
                    "temperature": 0.2,
                    "stop": ["END"],
                }),
            ),
        ];
        for (case, body) in rows {
            let members = body.as_object().expect("the row is an object").clone();
            let forwarded = invoke_request("https://127.0.0.1:9297", "vendor.model-v1:0", members)
                .unwrap_or_else(|detail| panic!("case {case:?}: expected a request, got {detail}"));
            assert_eq!(
                forwarded.uri().path(),
                "/model/vendor.model-v1:0/invoke",
                "case {case:?}: the forward names the resolved model in the provider's own \
                 route, got {:?}",
                forwarded.uri()
            );
            let sent: Value = ::serde_json::from_slice(forwarded.body())
                .unwrap_or_else(|error| panic!("case {case:?}: the forward is JSON ({error})"));
            assert_eq!(
                sent["model"], json!("vendor.model-v1:0"),
                "case {case:?}: the forwarded body names the resolved model, got {sent}"
            );
            for (member, value) in body.as_object().expect("the row is an object") {
                if member == "model" {
                    continue;
                }
                assert_eq!(
                    &sent[member], value,
                    "case {case:?}: the caller's own {member} travels to the provider, got {sent}"
                );
            }
        }
    }
}
