// SPDX-License-Identifier: CC0-1.0

//! @op InvokeEndpointWithResponseStream
//!
//! HAND-AUTHORED. The scaffold op-stub generator declined this operation (see
//! `src/ops/SKIPPED_STUBS.md`): its output binds a `@streaming` event-stream union
//! (`ResponseStream`), which the generator does not type and whose generated
//! `ErasedOperation::run` answers the framework's "modeled but not served" signal. So this
//! file carries TWO types, and the split is the whole reason it looks unusual:
//!
//! * [`InvokeEndpointWithResponseStream`] is the struct the GENERATED routing table holds.
//!   Its `ErasedOperation` impl is emitted by `#[smithy_service]`, declines, and is never
//!   reached — it exists so the model's route (`POST
//!   /endpoints/{EndpointName}/invocations-response-stream`) is in the service's route
//!   table and so the operation's modelled auth schemes are the ones the router verifies.
//! * [`ResponseStreamInvocation`] is the real implementation. It implements the shared
//!   `service_common::event_stream::EventStreamOperation` trait and `service.rs` holds one
//!   inside that module's `EventStreamRoute` adapter, returned from
//!   `Service::override_operation` — the documented seam for "serve a request the model's
//!   routing key cannot name correctly". Reading the request, checking it against the
//!   model, framing an event and rendering a modelled error are that module's helpers, not
//!   local copies.
//!
//! It decides the CALLER's authorization first — the identity-based IAM policies in force
//! on the principal the request signed as, for
//! `sagemaker:InvokeEndpointWithResponseStream` on the endpoint it addressed
//! ([`crate::state::authorization`]), refused 403 `AccessDeniedException` before the
//! endpoint is resolved — then resolves the endpoint through the one resolver all three
//! operations of this service
//! share ([`crate::state::resolve_endpoint`]) and applies the same rules `InvokeEndpoint`
//! does — the account must host the endpoint, a deployment must be behind it, a
//! `TargetVariant` must name a variant it hosts, a `SessionId` must name a stateful
//! session, and an `InferenceComponentName` must name a component the endpoint hosts — and
//! only then is the payload examined against the maximum the model declares
//! for it ([`crate::service::error_envelope`] states that order, and renders this route's
//! refusals in the same envelope the other two answer in). Every call is logged in
//! [`crate::state`] beside the real-time invocations.
//!
//! ## What the stream carries
//!
//! The INFERENCE the model deployed behind the endpoint computed for the payload, framed as
//! the `PayloadPart` events of a `ResponseStream`: the step that resolves which model serves
//! the request and applies it to the payload is the one `InvokeEndpoint` takes, shared in
//! [`crate::state::inference`], and this route differs from it only in HOW the answer is
//! delivered — an `application/vnd.amazon.eventstream` body whose frames carry those bytes,
//! rather than one buffered body. The output's header-bound members travel with it:
//! `ContentType` (`X-Amzn-SageMaker-Content-Type`) is the content type the serving container
//! rendered its answer in and `InvokedProductionVariant`
//! (`x-Amzn-Invoked-Production-Variant`) names the variant the request routed to.
//!
//! No `initial-response` frame opens the body: every non-stream member of this operation's
//! output is `@httpHeader`-bound (`smithy_query(query="operation",
//! operation="InvokeEndpointWithResponseStream")`), so there is no output shape for a client
//! to read out of a leading frame and the stream is the modelled events alone.
//!
//! ## What is answered when no inference was computed
//!
//! The modelled 424 `ModelError` — "Model (owned by the customer in the container) returned
//! 4xx or 5xx error code" — for an invocation the model did not serve: a variant whose model
//! names no artifact, an artifact that cannot be read or holds no model this emulator can
//! apply, a payload holding no record the model applies to, or a payload offered under a
//! media type the model's container does not accept, whose own status and sentence travel in
//! `OriginalStatusCode` / `OriginalMessage`. Nothing computed an answer in those cases, so
//! there is no `PayloadPart` to frame: framing an empty or invented one would claim an
//! inference that never ran. The two in-band event shapes stay declared below, as the model
//! declares them, for a failure that reaches a client once the stream has begun.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.

#[allow(unused_imports)]
use super::types::*;

/// The SageMaker CONTROL PLANE, whose store owns every endpoint this data plane invokes.
use ::service_com_amazonaws_sagemaker_sagemaker as sagemaker;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::event_stream::{self, EventStreamOperation};
use smithy_server_runtime::{BoxFuture, OperationContext, Service};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-sagemakerruntime-amazonsagemakerruntime.json");

/// This operation's MODELED errors, declared here because the generator emitted no module
/// for the declined operation. The `#[operation_error]` macro accepts only variants the
/// model declares, and it is what gives each one its wire shape name and HTTP status, so
/// the shared renderer answers them exactly as it answers a generated operation's.
#[smithy_macros::operation_error(
    "com.amazonaws.sagemakerruntime#InvokeEndpointWithResponseStream"
)]
#[derive(Debug)]
pub enum InvokeEndpointWithResponseStreamErrorModeled {
    InternalFailure(InternalFailure),
    InternalStreamFailure(InternalStreamFailure),
    ModelError(ModelError),
    ModelStreamError(ModelStreamError),
    ServiceUnavailable(ServiceUnavailable),
    ValidationError(ValidationError),
}

/// The `ResponseStream` union member one part of the model's answer travels as, which the
/// frame carries in its `:event-type` header (`smithy_query(query="shape",
/// shape="ResponseStream")`).
const PAYLOAD_PART_EVENT: &str = "PayloadPart";

/// This operation's name, as the authorization gate's action, the control plane's record of
/// a state change this route settled, this service's own log and the response serializer all
/// name it.
const OPERATION: &str = "InvokeEndpointWithResponseStream";

/// The request this operation reads, declared here because the generator emitted no types
/// module entry for the declined operation. Deserialization and constraint validation then
/// run through the framework's own codec, exactly as a generated operation's do.
#[smithy_macros::smithy(shape = "com.amazonaws.sagemakerruntime#InvokeEndpointWithResponseStreamInput")]
#[derive(Debug, Clone, Default)]
pub struct InvokeEndpointWithResponseStreamInput {
    pub endpoint_name: String,
    pub body: Vec<u8>,
    pub content_type: Option<String>,
    pub accept: Option<String>,
    pub custom_attributes: Option<String>,
    pub target_variant: Option<String>,
    pub target_container_hostname: Option<String>,
    pub inference_id: Option<String>,
    pub inference_component_name: Option<String>,
    pub session_id: Option<String>,
    pub prefix_aware_id: Option<String>,
}

/// The `@httpHeader`-bound half of this operation's output, declared here for the same
/// reason as the input: `Body` is the `@streaming` `ResponseStream` payload and is framed
/// separately, and every other output member is bound to a response header, which the shared
/// seam serializes from this shape through the service's own protocol — so each header's
/// name and the rendering of its value are the model's.
#[smithy_macros::smithy(
    shape = "com.amazonaws.sagemakerruntime#InvokeEndpointWithResponseStreamOutput",
    unsupported = ["Body"]
)]
#[derive(Debug, Clone, Default)]
pub struct InvokeEndpointWithResponseStreamHeaders {
    pub content_type: Option<String>,
    pub invoked_production_variant: Option<String>,
    pub custom_attributes: Option<String>,
}

/// The `ResponseStream` union's `ModelStreamError` event, declared here because the
/// generator emitted no types-module entry for the declined operation. It is also one of
/// this operation's modelled ERRORS, which is the form an error raised BEFORE the stream
/// starts is answered in.
#[smithy_macros::smithy(shape = "com.amazonaws.sagemakerruntime#ModelStreamError")]
#[derive(Debug, Clone, Default)]
pub struct ModelStreamError {
    pub message: Option<String>,
    pub error_code: Option<String>,
}

/// The `ResponseStream` union's `InternalStreamFailure` event, declared here for the same
/// reason as [`ModelStreamError`].
#[smithy_macros::smithy(shape = "com.amazonaws.sagemakerruntime#InternalStreamFailure")]
#[derive(Debug, Clone, Default)]
pub struct InternalStreamFailure {
    pub message: Option<String>,
}

/// The generated routing-table entry for `InvokeEndpointWithResponseStream`.
///
/// Carries the engine so the generated `{Op}::new(engine.clone())` construction compiles;
/// its generated `run` declines (the generator does not serve a `@streaming` output), and
/// `service.rs` routes the request to [`ResponseStreamInvocation`] before the table is
/// consulted.
pub struct InvokeEndpointWithResponseStream<Eng> {
    #[allow(dead_code)]
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> InvokeEndpointWithResponseStream<Eng> {
    /// Construct the operation from the shared engine, as the generated
    /// `ServiceDefinition::new` does for every operation.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// The hand-authored `InvokeEndpointWithResponseStream` implementation.
pub struct ResponseStreamInvocation<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> ResponseStreamInvocation<Eng> {
    /// Construct from the shared engine — the same constructor seam every operation uses.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> ResponseStreamInvocation<Eng> {
    /// Whether `req` is the request this operation serves: the model's method and URI
    /// shape for `InvokeEndpointWithResponseStream`
    /// (`POST /endpoints/{EndpointName}/invocations-response-stream`). Matched on the
    /// whole path, segment by segment — not on a suffix — so a path the model does not
    /// publish is left to the framework's own routing failure. Read by `service.rs`'s
    /// `override_operation`.
    pub fn claims(req: &RtRequest) -> bool {
        if !req.method().eq_ignore_ascii_case("POST") {
            return false;
        }
        // `override_operation` sees the URI as a string that may be absolute, which is the
        // form an AWS SDK sends; `service_common::uri_path` is the ONE reader of that in
        // this workspace, and `nth_path_segment` compares segments as written (an empty
        // one is `Some("")`, so it cannot disappear).
        let path = ::service_common::uri_path(req.uri());
        let segment = |index: usize| ::service_common::nth_path_segment(path, index);
        segment(0) == Some("endpoints")
            && segment(1).is_some_and(|name| !name.is_empty())
            && segment(2) == Some("invocations-response-stream")
            && segment(3).is_none()
    }

    /// Resolve and answer. Reading the request into the modelled input shape and checking
    /// it against the model is the shared event-stream path
    /// (`service_common::event_stream::deserialize_request`), so a hand-authored operation
    /// reads a request exactly as a generated one does.
    async fn serve(
        &self,
        svc: &dyn Service,
        req: &RtRequest,
        ctx: &OperationContext<'_>,
    ) -> RtResponse {
        let protocol = svc.definition().protocol();

        let input: InvokeEndpointWithResponseStreamInput =
            match crate::service::error_envelope::read_addressed_request(
                protocol,
                req,
                INVOKE_ENDPOINT_WITH_RESPONSE_STREAM_INPUT_SCHEMA,
            ) {
                Ok(input) => input,
                // A request the model refuses is answered with the modelled client error
                // carrying the refusal sentence the shared reader produced. A payload
                // outside its modelled bound is NOT refused here: this service resolves
                // the endpoint a request addressed before it examines the payload, which
                // is checked below.
                Err(message) => return self.validation(svc, message),
            };

        // AWS evaluates the caller's authorization at the front door, before the endpoint
        // the request addresses is resolved — the same decision the other two routes take,
        // under this route's own action name (`crate::state::authorization`). A refused
        // call is answered 403 `AccessDeniedException` and leaves no invocation record.
        if let Some(denial) = crate::state::authorization::refusal(
            &*self.engine,
            ctx,
            OPERATION,
            &input.endpoint_name,
        ) {
            return self.refusal(
                svc,
                &crate::scaffolded::Scaffolded::<
                    InvokeEndpointWithResponseStreamErrorModeled,
                >::access_denied(denial),
            );
        }

        let Some(log) = crate::state::service_state(&*self.engine) else {
            return self.internal_failure(svc, crate::state::NO_STATE.to_string());
        };
        let now = ::std::time::SystemTime::now();
        // Everything the clock already owes this service's own store is materialised
        // before this request extends it, as the other two routes do.
        crate::state::async_inference::settle_due_async_invocations(
            &*self.engine,
            ctx.callback(),
            &sagemaker::state::request_region(ctx),
            now,
        )
        .await;
        // "Endpoints are scoped to an individual account" (`InvokeEndpoint`'s model doc),
        // and this emulator serves the one account every emulated resource belongs to.
        let account = ::engine::EMULATOR_ACCOUNT_ID;

        // This call, as the data-plane log replays it once its outcome is known — the same
        // record `InvokeEndpoint` writes, so a streamed invocation is observable in state
        // the same way. The `@sensitive` body and custom attributes are not stored; only
        // the body's SIZE is.
        let record = |outcome: crate::state::InvocationOutcome| {
            let invocation = crate::state::EndpointInvocation {
                endpoint_name: input.endpoint_name.clone(),
                target_variant: input.target_variant.clone(),
                request_bytes: input.body.len(),
                content_type: input.content_type.clone(),
                accept: input.accept.clone(),
                inference_id: input.inference_id.clone(),
                // This operation's input binds no `TargetModel`.
                target_model: None,
                session_id: input.session_id.clone(),
                outcome,
                at: now,
            };
            ::tracing::info!(
                operation = OPERATION,
                endpoint = %invocation.endpoint_name,
                target_variant = invocation.target_variant.as_deref().unwrap_or_default(),
                request_bytes = invocation.request_bytes,
                outcome = outcome.label(),
                access_key_id = %::emulator_server::extract_akid(&ctx.parts().headers),
                "sagemaker runtime streamed endpoint invocation"
            );
            log.lock().record_invocation(invocation);
        };

        // The endpoint is the control plane's resource, resolved through the one resolver
        // all three operations of this service share, so none of them can disagree about
        // which endpoints exist or serve traffic.
        let facts = match crate::state::resolve_endpoint(&*self.engine, &input.endpoint_name, now) {
            crate::state::EndpointLookup::NoControlPlane => {
                return self
                    .internal_failure(svc, crate::state::NO_CONTROL_PLANE_STATE.to_string())
            }
            crate::state::EndpointLookup::NotFound => {
                // The one refusal the three routes state identically, discriminator and
                // all (`crate::scaffolded::Scaffolded::no_such_endpoint`).
                record(crate::state::InvocationOutcome::EndpointNotFound);
                return self.refusal(
                    svc,
                    &crate::scaffolded::Scaffolded::<
                        InvokeEndpointWithResponseStreamErrorModeled,
                    >::no_such_endpoint(&input.endpoint_name),
                );
            }
            crate::state::EndpointLookup::Found(facts) => facts,
        };
        if facts.settled {
            // The transition is a state change of the control plane's resource, so it
            // leaves the same record there as the call that created the endpoint.
            sagemaker::state::record_state_change(OPERATION, &facts.arn, ctx);
        }
        // The same serving rule the other two operations apply, stated once in
        // `crate::state::NON_SERVING_ENDPOINT_STATUSES`. This operation models no
        // not-ready error, so an endpoint with no deployment behind it is a 400.
        if crate::state::NON_SERVING_ENDPOINT_STATUSES.contains(&facts.status.as_str()) {
            record(crate::state::InvocationOutcome::EndpointNotInService);
            return self.validation(
                svc,
                format!(
                    "Endpoint {} of account {account} is not in service: its status is {}.",
                    input.endpoint_name, facts.status
                ),
            );
        }
        // An endpoint configured for ASYNCHRONOUS inference hosts that one invocation type, so
        // this real-time route serves nothing against it either — the rule both real-time
        // routes apply, stated once in `crate::state::async_only_endpoint_refusal`.
        if let Some((outcome, message)) =
            crate::state::async_only_endpoint_refusal(&facts, &input.endpoint_name)
        {
            record(outcome);
            return self.validation(svc, message);
        }
        // `TargetVariant` has to name one of the variants this endpoint hosts, and a
        // `SessionId` has to name a live stateful session — both asked once, beside
        // `resolve_endpoint`, so this route and `InvokeEndpoint` cannot drift. This
        // operation's `SessionId` models no `NEW_SESSION` constant at all, which is what
        // `NotModelled` says.
        if let Some((outcome, message)) = crate::state::check_target_variant(
            &facts,
            &input.endpoint_name,
            input.target_variant.as_deref(),
        ) {
            record(outcome);
            return self.validation(svc, message);
        }
        if let Some((outcome, message)) = crate::state::check_session_id(
            &input.endpoint_name,
            input.session_id.as_deref(),
            crate::state::NewSessionConstant::NotModelled,
        ) {
            record(outcome);
            return self.validation(svc, message);
        }
        // Which deployed model the request routes to — the model the inference component it
        // named deploys, or the one behind the variant it selected — is the question
        // `InvokeEndpoint` asks too, so it is asked once (`crate::state::inference::route`)
        // and each route maps the answer onto its own modelled errors. It is asked HERE,
        // with the rest of the request's addressing and before the payload is looked at.
        let serving = match crate::state::inference::route(
            &*self.engine,
            ctx,
            OPERATION,
            &crate::state::inference::Addressed {
                endpoint_name: &input.endpoint_name,
                inference_component_name: input.inference_component_name.as_deref(),
                target_variant: input.target_variant.as_deref(),
            },
            now,
        ) {
            crate::state::inference::Routed::Variant(serving) => serving,
            crate::state::inference::Routed::ComponentNotHosted(message) => {
                record(crate::state::InvocationOutcome::InferenceComponentNotFound);
                return self.validation(svc, message);
            }
            // A component whose copies are not placed yet is a condition waiting and trying
            // again helps, and this operation models no `ModelNotReadyException` (429) for it
            // — its retryable modelled refusal is `ServiceUnavailable` (503), which is what
            // such a request is answered with.
            crate::state::inference::Routed::ComponentNotReady(message) => {
                record(crate::state::InvocationOutcome::InferenceComponentNotReady);
                return self.service_unavailable(svc, message);
            }
            crate::state::inference::Routed::Fault(reason) => {
                return self.internal_failure(svc, reason.to_string())
            }
        };

        // The payload is examined HERE, after everything the request's addressing
        // resolved — the same order the other two routes answer in, stated once in
        // `crate::service::error_envelope::payload_over_maximum`.
        if let Some(message) = crate::service::error_envelope::payload_over_maximum(
            INVOKE_ENDPOINT_WITH_RESPONSE_STREAM_INPUT_SCHEMA,
            input.body.len(),
        ) {
            record(crate::state::InvocationOutcome::PayloadOverMaximum);
            return self.validation(svc, message);
        }

        // Everything the control plane owns resolved; what is left is the inference itself,
        // which is the step `InvokeEndpoint` takes (`crate::state::inference::serve`): the
        // model deployed behind the variant is read out of this emulator's own Amazon S3 and
        // the answer is COMPUTED from it and the caller's own payload. What this route does
        // differently is only how that answer is DELIVERED — as the `PayloadPart` events of
        // the modelled `ResponseStream` below.
        let region = sagemaker::state::request_region(ctx);
        let served = crate::state::inference::serve(
            &*self.engine,
            ctx,
            &region,
            &input.endpoint_name,
            serving.as_ref(),
            &crate::state::inference::Payload {
                body: &input.body,
                content_type: input.content_type.as_deref(),
                accept: input.accept.as_deref(),
                inference_id: input.inference_id.as_deref(),
            },
            now,
        )
        .await;
        let answered = match served {
            Ok(answered) => answered,
            Err(crate::state::inference::NoInference::Fault(reason)) => {
                return self.internal_failure(svc, reason.to_string())
            }
            // NOTHING computed an answer, so there is no `PayloadPart` to frame: the answer
            // is the modelled pre-stream `ModelError`, carrying what the model reported for
            // the invocation it did not serve — and, where the CONTAINER itself refused the
            // request, its own status and sentence unwrapped beside the service's wording of
            // it (`sagemaker::state::model_failure`).
            Err(crate::state::inference::NoInference::Refused(refusal)) => {
                record(crate::state::InvocationOutcome::NoInferenceContainer);
                let reported = sagemaker::state::model_failure(
                    &refusal,
                    &input.endpoint_name,
                    &region,
                    account,
                );
                return self.model_error(svc, reported);
            }
        };
        record(crate::state::InvocationOutcome::Served);
        self.response_stream(svc, &answered)
    }

    /// The served inference as this operation's output: HTTP 200 whose body is the
    /// `application/vnd.amazon.eventstream` framing of the model's answer and whose
    /// header-bound output members the shared seam serializes from the output shape.
    ///
    /// One `PayloadPart` frame carries the bytes the model answered, under the content type
    /// it rendered them in — `PayloadPart$Bytes` is the event's `@eventPayload`, so those
    /// bytes ARE the frame's payload rather than a member serialized into it.
    fn response_stream(
        &self,
        svc: &dyn Service,
        answered: &crate::state::inference::Answered,
    ) -> RtResponse {
        let protocol = svc.definition().protocol();
        let framed = event_stream::frame_payload_event(
            PAYLOAD_PART_EVENT,
            &answered.answer.content_type,
            answered.answer.body.clone(),
        )
        .and_then(|frames| {
            event_stream::event_stream_response(
                protocol,
                OPERATION,
                &InvokeEndpointWithResponseStreamHeaders {
                    // "The MIME type of the inference returned from the model container"
                    // (`ContentType`): the one the serving container rendered its answer in.
                    content_type: Some(answered.answer.content_type.clone()),
                    // "Identifies the production variant that was invoked"
                    // (`InvokedProductionVariant`): the one this call routed to.
                    invoked_production_variant: Some(answered.variant_name.clone()),
                    // A model SETS `CustomAttributes` on the way back ("the model must set
                    // the custom attribute to be included"); the model here is a deployed
                    // artifact rather than a container that could set one, so none is
                    // claimed.
                    custom_attributes: None,
                },
                &InvokeEndpointWithResponseStreamHeaders::SCHEMA,
                frames,
            )
        });
        match framed {
            Ok(response) => response,
            // Unreachable for an answer this emulator computed, and a handler must not
            // panic: a body that could not be framed is reported as the modelled stream
            // failure rather than as a half-written stream.
            Err(error) => self.render(
                svc,
                InvokeEndpointWithResponseStreamErrorModeled::InternalStreamFailure(
                    InternalStreamFailure {
                        message: Some(format!(
                            "The response stream of endpoint {} could not be framed: {error}",
                            answered.variant_name
                        )),
                    },
                ),
            ),
        }
    }

    /// The modelled `ValidationError` (HTTP 400), in this service's envelope.
    fn validation(&self, svc: &dyn Service, message: String) -> RtResponse {
        self.render(
            svc,
            InvokeEndpointWithResponseStreamErrorModeled::ValidationError(ValidationError {
                message: Some(message),
            }),
        )
    }

    /// The modelled `ServiceUnavailable` (HTTP 503) — "the service is unavailable. Try your
    /// call again." — for a condition trying again helps.
    fn service_unavailable(&self, svc: &dyn Service, message: String) -> RtResponse {
        self.render(
            svc,
            InvokeEndpointWithResponseStreamErrorModeled::ServiceUnavailable(ServiceUnavailable {
                message: Some(message),
            }),
        )
    }

    /// The modelled `ModelError` (HTTP 424), for an invocation the model did not serve,
    /// carrying what it reported: the service's own sentence, and the CONTAINER's own status
    /// and sentence unwrapped where a container answered at all.
    fn model_error(
        &self,
        svc: &dyn Service,
        reported: sagemaker::state::ModelFailure,
    ) -> RtResponse {
        self.render(
            svc,
            InvokeEndpointWithResponseStreamErrorModeled::ModelError(ModelError {
                message: Some(reported.message),
                original_status_code: reported.original_status_code,
                original_message: reported.original_message,
                // No container log stream is opened for an endpoint here, so there is none to
                // name.
                log_stream_arn: None,
            }),
        )
    }

    /// The modelled `InternalFailure` (HTTP 500).
    fn internal_failure(&self, svc: &dyn Service, message: String) -> RtResponse {
        self.render(
            svc,
            InvokeEndpointWithResponseStreamErrorModeled::InternalFailure(InternalFailure {
                message: Some(message),
            }),
        )
    }

    /// Render one of this operation's modelled errors in the service's own envelope, with
    /// the status the model gives it — through the shared event-stream helper, so a
    /// hand-authored operation answers exactly as a generated one does.
    fn render(
        &self,
        svc: &dyn Service,
        error: InvokeEndpointWithResponseStreamErrorModeled,
    ) -> RtResponse {
        self.refusal(svc, &crate::scaffolded::Scaffolded::Modeled(error))
    }

    /// Render anything on this operation's error channel, then name the error shape the
    /// way this service names it (`crate::service::error_envelope`), so this route's
    /// refusals read exactly as the other two routes' do.
    fn refusal(
        &self,
        svc: &dyn Service,
        error: &crate::scaffolded::Scaffolded<InvokeEndpointWithResponseStreamErrorModeled>,
    ) -> RtResponse {
        crate::service::error_envelope::with_error_type_locator(event_stream::error_response(
            svc.definition().protocol(),
            error,
        ))
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> EventStreamOperation
    for ResponseStreamInvocation<Eng>
{
    fn serve<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        ::std::boxed::Box::pin(async move {
            ResponseStreamInvocation::serve(self, svc, req, ctx).await
        })
    }
}
