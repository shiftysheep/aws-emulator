// SPDX-License-Identifier: CC0-1.0

//! The METHOD REQUEST an integration is performed for: what the call declares and accepts,
//! what its mapping templates render against, and which media type selects the integration
//! request template.
//!
//! One reading of a call, built by both sides of this plane — the `execute-api` data plane
//! off the wire and the TestInvoke* operations out of the members a caller simulates a
//! request with — so a call that reached a socket and one that never did are read the same
//! way.
//!
//! Moved out of the parent module verbatim: the parent resolves and serves a call, and this
//! is the one place that reads what the call itself carries.

use super::*;

/// What an integration reads off the METHOD REQUEST it serves: the media type the request
/// declares, the media type its integration request is mapped under
/// ([`Self::template_media_type`]), and the media type the caller accepts, which selects the
/// integration RESPONSE template.
///
/// Both callers of [`perform_integration`] build one — the data plane off the wire
/// ([`Self::of_request`]), a TestInvoke* operation out of the members a caller simulates a
/// request with ([`Self::of_test_invocation`]) — so an invocation that reached a socket and
/// one that never did read the same records the same way.
#[derive(Debug)]
pub struct MethodRequest {
    /// The media type the request declares, as a `requestTemplates` key is compared.
    pub(super) media_type: String,
    /// Whether this call is one of the TestInvoke* operations' SIMULATED invocations rather
    /// than a call that arrived at a deployed stage, which is what decides the media type its
    /// integration request is mapped under ([`Self::template_media_type`]).
    pub(super) test_invocation: bool,
    /// The first media type of the request's `Accept`, or `None` when it accepts anything.
    pub(super) accepted: Option<String>,
    /// What a MAPPING TEMPLATE this call selects is rendered against: the method request's
    /// own payload, parameters and context, and the stage's variables
    /// ([`mapping_template`]).
    pub(super) inputs: TemplateInputs,
    /// What a PROXY integration's event carries about the call beyond what a template reads
    /// off it ([`lambda_proxy::ProxyInputs`]).
    pub(super) proxy: lambda_proxy::ProxyInputs,
    /// The X-Ray trace context this request propagates onto EVERY call this stage makes on
    /// its behalf, and what the stage records about it ([`trace_context`]). Decided ONCE per
    /// request, here, so an authorizer's function and the integration's belong to one trace.
    pub(super) trace: trace_context::Propagated,
    /// The PRINCIPAL this request was authenticated as, where its method authenticated one at
    /// all ([`execute_api_authorization::signing_caller`]) — which is the identity an
    /// integration whose `credentials` pass the caller through makes its backend call as
    /// ([`passed_through_caller`]).
    ///
    /// `None` for every request no principal was authenticated for: a method whose
    /// `authorizationType` is not `AWS_IAM`, and an invocation a TestInvoke* operation
    /// simulates.
    pub(super) caller: Option<Box<execute_api_authorization::SigningCaller>>,
}

impl MethodRequest {
    /// The principal this call speaks for, where one was authenticated; see
    /// [`MethodRequest::caller`].
    pub(super) fn signing_caller(&self) -> Option<&execute_api_authorization::SigningCaller> {
        self.caller.as_deref()
    }

    /// What a MAPPING TEMPLATE of this call is rendered against, and what a gateway response
    /// this call is refused through is rendered against too ([`refusal_rendering`]): one
    /// reading of the call, so a template and a refusal name it the same way.
    pub fn inputs(&self) -> &TemplateInputs {
        &self.inputs
    }

    /// What a request off the wire declares and accepts, what its templates render
    /// against, and what a proxy integration's event names it by.
    ///
    /// `carried` is this REQUEST's trace context: decided here on the first pass of the
    /// resolution and reused on the second, because a request whose `CUSTOM` authorizer has to
    /// be asked is planned twice and both passes belong to one trace ([`trace_context`]).
    pub(super) fn of_request(
        req: &RtRequest,
        inputs: TemplateInputs,
        proxy: lambda_proxy::ProxyInputs,
        carried: &mut Option<trace_context::Propagated>,
    ) -> Self {
        let trace = carried
            .get_or_insert_with(|| trace_context::propagated(&proxy, SystemTime::now()))
            .clone();
        Self {
            media_type: declared_media_type(req.headers().get("content-type")),
            test_invocation: false,
            accepted: first_media_type(req.headers().get("accept")),
            inputs,
            trace,
            proxy,
            caller: None,
        }
    }

    /// This call AS the principal its method authenticated, which is what an integration
    /// passing the caller's identity through makes its backend call as.
    ///
    /// Set by the data plane once it has resolved who the request speaks for; a call no
    /// principal was authenticated for keeps none ([`MethodRequest::caller`]).
    pub(super) fn signed_by(
        mut self,
        caller: Option<execute_api_authorization::SigningCaller>,
    ) -> Self {
        self.caller = caller.map(Box::new);
        self
    }

    /// What a request ASSEMBLED FROM MEMBERS declares and accepts, from the two header values
    /// supplied rather than read off the wire, and what its templates render against.
    ///
    /// A call one of the TestInvoke* operations SIMULATES is assembled this way too, and is
    /// built through [`Self::of_test_invocation`]: a simulated call maps its integration
    /// request under the JSON media type, which this constructor does not record.
    pub fn simulated(
        content_type: Option<&str>,
        accept: Option<&str>,
        inputs: TemplateInputs,
        proxy: lambda_proxy::ProxyInputs,
    ) -> Self {
        Self {
            media_type: declared_media_type(content_type),
            test_invocation: false,
            accepted: first_media_type(accept),
            inputs,
            trace: trace_context::propagated(&proxy, SystemTime::now()),
            proxy,
            caller: None,
        }
    }

    /// The same, for the call a TestInvoke* operation SIMULATES out of the members its caller
    /// described the invocation with: it declares and accepts what those members say, and its
    /// integration request is mapped under the JSON media type
    /// ([`Self::template_media_type`]).
    pub fn of_test_invocation(
        content_type: Option<&str>,
        accept: Option<&str>,
        inputs: TemplateInputs,
        proxy: lambda_proxy::ProxyInputs,
    ) -> Self {
        Self {
            test_invocation: true,
            ..Self::simulated(content_type, accept, inputs, proxy)
        }
    }

    /// The media type this request declares; named in the sentence a refusal of an
    /// unmapped content type carries, and the content type the method's `requestModels` map
    /// is resolved for ([`declared_request_model`]).
    pub fn media_type(&self) -> &str {
        &self.media_type
    }

    /// The media type the integration REQUEST template of this call is selected by
    /// ([`request_mapping`]).
    ///
    /// A call that arrived at a deployed stage selects by the media type it declares, which
    /// is what `requestTemplates` keys a mapping by. A SIMULATED invocation selects by the
    /// JSON media type whatever `Content-Type` it declares: simulating an invocation applies
    /// the integration's `application/json` mapping, so the mapping a developer is shown is
    /// the same one for every simulated call of the method rather than one its own test
    /// request's content type chose.
    pub fn template_media_type(&self) -> &str {
        if self.test_invocation {
            JSON_CONTENT_TYPE
        } else {
            &self.media_type
        }
    }

    /// The PAYLOAD this call carries, or `None` when it carries none a reader can see —
    /// what the method's request validator validates against the model's schema
    /// ([`PendingBodyCheck::refusal`]).
    pub fn payload(&self) -> Option<&[u8]> {
        self.inputs.payload.as_deref()
    }
}
