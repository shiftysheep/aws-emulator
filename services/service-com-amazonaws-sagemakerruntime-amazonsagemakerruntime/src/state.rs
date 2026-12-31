// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-sagemakerruntime-amazonsagemakerruntime service.
//!
//! This service is SageMaker's inference DATA plane: the endpoints it invokes are owned
//! by the SageMaker control plane, so an endpoint is resolved in that service's store
//! (`service_com_amazonaws_sagemaker_sagemaker::state`) through the one shared engine,
//! never copied into a second map here. What this store holds is what the data plane
//! itself produces: the log of the invocations it served, which is the emulator's
//! counterpart of the per-endpoint invocation metrics the real service publishes, and the
//! queue of the asynchronous submissions it accepted.
//!
//! # One resolver for the three operations
//!
//! All three operations this service models (`InvokeEndpoint`, `InvokeEndpointAsync`,
//! `InvokeEndpointWithResponseStream`) answer the SAME question first — "does the account
//! host this endpoint, and does it serve traffic?" — so that question is asked in ONE
//! place, [`resolve_endpoint`], and each handler maps the answer onto its own modelled
//! errors.
//!
//! # Clock-owed transitions
//!
//! An endpoint's status is NOT advanced here: the `Creating -> InService` transition
//! belongs to the control-plane call that started it, and [`resolve_endpoint`] only
//! materialises what that clock already owed (the same write `DescribeEndpoint` makes).
//! The one transition this service's own calls owe is an accepted asynchronous
//! submission's outcome, due [`ASYNC_OUTCOME_DUE_AFTER`] the call that queued it — see
//! [`AsyncInvocation::take_due_delivery`] and [`async_inference`], which writes the object
//! that outcome owes before any read reports it.

/// Whether IAM lets the caller perform the invocation it asks for — the decision every
/// route takes before any of the state below is read. Held beside this store rather than
/// in it: the documents it is taken from belong to the IAM service, and nothing of it is
/// written here.
pub mod authorization;

/// WHICH of an endpoint's deployed models serves one real-time invocation, and WHAT it
/// answers — the step `InvokeEndpoint` and `InvokeEndpointWithResponseStream` share, so the
/// two cannot disagree about which model a request routes to or what it computed.
pub mod inference;

/// What becomes of an accepted ASYNCHRONOUS submission: the input it names resolved, the
/// model behind the endpoint applied to it, and the response (or failure) object written at
/// the location the submission's answer reported, once the clock makes its outcome due.
pub mod async_inference;

use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

/// The SageMaker CONTROL PLANE, whose store owns every endpoint this data plane invokes.
use ::service_com_amazonaws_sagemaker_sagemaker as sagemaker;

/// The message a handler refuses with when the service is mounted on an engine that
/// holds no store for it. Unreachable in the assembled emulator (the router mounts
/// every service on the one shared `InMemoryEngine`); stated once so no handler
/// invents its own wording — and never by building a private engine, which would drop
/// the request's writes.
pub const NO_STATE: &str = "SageMaker Runtime state is unavailable: this service is not \
                            mounted on the shared in-memory engine";

/// The message a handler refuses with when the SageMaker CONTROL PLANE's store is not
/// reachable on this engine, so the endpoint a request names can be neither resolved
/// nor refused as missing.
pub const NO_CONTROL_PLANE_STATE: &str =
    "SageMaker's endpoint store is unavailable: the SageMaker control plane is not \
     mounted on the shared in-memory engine";

/// How many invocations the log below keeps.
///
/// The log is bounded so a client invoking an endpoint in a loop cannot grow this
/// service's state without end; the oldest entry is dropped when a new one arrives at
/// the cap.
pub const MAX_RECORDED_INVOCATIONS: usize = 1024;

/// How many accepted asynchronous submissions the queue below keeps, bounded for the
/// same reason as [`MAX_RECORDED_INVOCATIONS`].
pub const MAX_QUEUED_ASYNC_INVOCATIONS: usize = 1024;

/// How long after `InvokeEndpointAsync` accepted a submission its outcome is due.
///
/// A CHOSEN span, not a published one: the real wait depends on the queue, the instance
/// count and the container. It is deliberately short, but never zero, so a caller that
/// reads the record straight back still observes [`AsyncInvocationStatus::InProgress`] —
/// the status the real service reports for a submission it has only queued.
pub const ASYNC_OUTCOME_DUE_AFTER: Duration = Duration::from_millis(500);

/// How an endpoint that hosts only the ASYNCHRONOUS invocation type refuses a real-time
/// invocation.
///
/// An endpoint whose configuration carries an `AsyncInferenceConfig` hosts that one
/// invocation type, so `InvokeEndpoint` and `InvokeEndpointWithResponseStream` are refused
/// against it with the modelled `ValidationError`: everything but the endpoint's own name is
/// fixed text.
#[must_use]
pub fn inference_type_not_supported(endpoint_name: &str) -> String {
    format!("Endpoint {endpoint_name} does not support this inference type.")
}

/// Whether `facts` describes an endpoint that hosts only the ASYNCHRONOUS invocation type,
/// with the refusal a REAL-TIME route owes such a request — the one reading of that rule,
/// so the two real-time routes cannot disagree about which endpoints they serve.
///
/// An endpoint is configured for asynchronous inference exactly when its endpoint
/// configuration carries an `AsyncInferenceConfig` ([`EndpointFacts::async_output`]), which
/// is also what `InvokeEndpointAsync` requires of it — so the two invocation types partition
/// the endpoints of an account between them.
#[must_use]
pub fn async_only_endpoint_refusal(
    facts: &EndpointFacts,
    endpoint_name: &str,
) -> Option<(InvocationOutcome, String)> {
    facts.async_output.is_some().then(|| {
        (
            InvocationOutcome::InferenceTypeNotSupported,
            inference_type_not_supported(endpoint_name),
        )
    })
}

/// The `EndpointStatus` members with no deployment behind the endpoint, so an invocation
/// has nothing to route to.
///
/// Taken from the modelled enum (`ENDPOINT_STATUS_VALUES` in the SageMaker crate's
/// `ops/types/shared_types.rs`): `Creating` is still provisioning, `Deleting` is coming
/// down, and `Failed`, `OutOfService` and `UpdateRollbackFailed` have no serving
/// deployment at all. The enum's remaining members — `InService`, `Updating`,
/// `SystemUpdating` and `RollingBack` — all have the previous or new deployment up, and
/// the real service keeps serving inference in each of them.
pub const NON_SERVING_ENDPOINT_STATUSES: &[&str] = &[
    "Creating",
    "Deleting",
    "Failed",
    "OutOfService",
    "UpdateRollbackFailed",
];

/// What the service did with one `InvokeEndpoint` call.
///
/// Every variant but [`InvocationOutcome::NoInferenceContainer`] is a refusal of the
/// REQUEST, decided from the control plane's own record of the endpoint. The last one is
/// the honest answer to a request no inference was computed for: a model container is
/// customer-provided code in a container image, which a generated emulator cannot run,
/// so the operation's modelled `ModelError` says what stopped the invocation rather
/// than a synthesised prediction body claiming work that never ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvocationOutcome {
    /// No endpoint of that name exists in the account.
    EndpointNotFound,
    /// The endpoint exists but is not `InService`, so it serves no traffic yet.
    EndpointNotInService,
    /// `TargetVariant` named a production variant the endpoint does not host.
    VariantNotFound,
    /// `InferenceComponentName` named an inference component the endpoint does not host.
    InferenceComponentNotFound,
    /// `InferenceComponentName` named a component whose copies are not placed yet, so
    /// nothing of it is loaded to serve the payload.
    InferenceComponentNotReady,
    /// `EnableExplanations` was set on an endpoint carrying no explainer configuration.
    ExplanationsNotConfigured,
    /// `SessionId` named a stateful session that does not exist.
    SessionNotFound,
    /// The endpoint hosts no asynchronous-inference configuration, so there is no output
    /// path to queue a submission against.
    AsyncInferenceNotConfigured,
    /// The endpoint hosts the ASYNCHRONOUS invocation type alone (its configuration carries
    /// an `AsyncInferenceConfig`), so a real-time route serves nothing against it.
    InferenceTypeNotSupported,
    /// The submission carried neither an `InputLocation` nor an inline body, so there is
    /// no input to queue.
    NoInput,
    /// The submission carried BOTH an `InputLocation` and an inline body, which the model
    /// documents as mutually exclusive, so which one to queue is undecidable.
    InputAmbiguous,
    /// The request's `Filename` is not a value the member's modelled pattern admits, so it
    /// cannot name an object under the endpoint's configured output path. (The
    /// `S3OutputPathExtension` is always usable: its own pattern admits every segment it
    /// can carry, and the spliced key is never resolved here.)
    OutputLocationInvalid,
    /// The request's payload is past the maximum its member's modelled `@length` declares.
    /// Reached once the request's addressing resolved for a payload the service streams to
    /// the model container, and with the input-source choice for one that is a source.
    PayloadOverMaximum,
    /// Everything about the request resolved; the submission was queued.
    Queued,
    /// Everything about the request resolved and the model behind the endpoint computed the
    /// inference this call answered with.
    Served,
    /// Everything about the request resolved; NO INFERENCE was computed. Either nothing
    /// answered the invocation at all — there was no model artifact to compute from, or none
    /// this emulator can read — or the model container itself refused the request, which is
    /// the case the failure reports with the container's own status and sentence (the media
    /// type the payload was offered under is one that container does not accept). Both are
    /// one outcome here: the data plane served the call and no prediction came of it.
    NoInferenceContainer,
}

impl InvocationOutcome {
    /// A stable short name for the outcome, for logs and test assertions.
    pub fn label(self) -> &'static str {
        match self {
            Self::EndpointNotFound => "EndpointNotFound",
            Self::EndpointNotInService => "EndpointNotInService",
            Self::VariantNotFound => "VariantNotFound",
            Self::InferenceComponentNotFound => "InferenceComponentNotFound",
            Self::InferenceComponentNotReady => "InferenceComponentNotReady",
            Self::ExplanationsNotConfigured => "ExplanationsNotConfigured",
            Self::SessionNotFound => "SessionNotFound",
            Self::AsyncInferenceNotConfigured => "AsyncInferenceNotConfigured",
            Self::InferenceTypeNotSupported => "InferenceTypeNotSupported",
            Self::NoInput => "NoInput",
            Self::InputAmbiguous => "InputAmbiguous",
            Self::OutputLocationInvalid => "OutputLocationInvalid",
            Self::PayloadOverMaximum => "PayloadOverMaximum",
            Self::Queued => "Queued",
            Self::Served => "Served",
            Self::NoInferenceContainer => "NoInferenceContainer",
        }
    }
}

/// One invocation this service served, as the log below replays it.
///
/// The request BODY and `CustomAttributes` are `@sensitive` in the model, so neither is
/// stored: the record keeps the body's SIZE, which is what a metric would report, and
/// the non-sensitive routing members of the request.
#[derive(Debug, Clone)]
pub struct EndpointInvocation {
    pub endpoint_name: String,
    /// The production variant the request TARGETED, or `None` when it named none —
    /// without `TargetVariant` the real service distributes the request across the
    /// endpoint's variants by their weights, and no container served this one, so no
    /// variant is recorded for it.
    pub target_variant: Option<String>,
    /// `Body`'s length in bytes; the body itself is `@sensitive` and is not stored.
    pub request_bytes: usize,
    pub content_type: Option<String>,
    pub accept: Option<String>,
    pub inference_id: Option<String>,
    pub target_model: Option<String>,
    pub session_id: Option<String>,
    pub outcome: InvocationOutcome,
    pub at: SystemTime,
}

/// The lifecycle of an accepted asynchronous submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsyncInvocationStatus {
    /// Queued, and its outcome not yet due.
    InProgress,
    /// Its outcome was due, the model answered it, and the response object is in the
    /// submission's output location.
    Completed,
    /// Its outcome was due and nothing answered it — see [`AsyncInvocation::failure_reason`].
    Failed,
}

/// What the work ONE accepted submission was accepted for produced, held on the record until
/// the clock makes its outcome due and the object is written.
///
/// The submission is accepted (HTTP 202 answers the queueing, which this service really did)
/// and the inference runs against the model deployed behind the endpoint, exactly as a
/// real-time invocation of it does: what is held here is the object that has to BE at the
/// reported location before anything reports the submission finished.
#[derive(Debug, Clone)]
pub enum AsyncProduct {
    /// The model answered: these bytes are the response object, written at the submission's
    /// `OutputLocation`.
    Answered(Vec<u8>),
    /// Nothing answered the submission: this document is the failure object, written at its
    /// `FailureLocation` where the endpoint configures one, and `reason` is what the record
    /// reports once it is.
    Refused { document: Vec<u8>, reason: String },
}

/// What one due submission has to have WRITTEN before its outcome is reported — taken off the
/// record under this store's guard, so nothing of this service is held while the object store
/// is written ([`crate::state::async_inference`]).
#[derive(Debug, Clone)]
pub struct DueDelivery {
    /// WHICH record this object belongs to, which is what the settle applies the outcome to:
    /// the store's own identity of the submission ([`AsyncInvocation::sequence`]) and never the
    /// `InferenceId`, which the model declares no uniqueness rule for — two submissions may
    /// carry one id, and each of them owes an object of its own.
    pub sequence: u64,
    /// The id the response reported for the submission, for the log of a delivery that could
    /// not be made.
    pub inference_id: String,
    pub endpoint_name: String,
    /// Where the object goes: the submission's output location for an answer, its failure
    /// location for a failure, and `None` for a failure of a submission whose endpoint
    /// configures no failure path — there is then nowhere a failure object was promised.
    pub location: Option<String>,
    /// The bytes of the object.
    pub body: Vec<u8>,
    /// What the record reports once the object is written: `Completed` for an answer, and
    /// `Failed` carrying the reason for a failure.
    pub reason: Option<String>,
}

/// One accepted `InvokeEndpointAsync` submission, as the queue below holds it.
///
/// `Body` and `CustomAttributes` are `@sensitive`, so an inline payload is kept only as
/// its SIZE and the custom attributes are not kept at all. The two locations are the
/// ones the response reported, stored so a later read answers the same strings.
#[derive(Debug, Clone)]
pub struct AsyncInvocation {
    /// This store's own identity of the record: one value of its monotonic submission sequence
    /// ([`ComAmazonawsSagemakerruntimeAmazonsagemakerruntimeState::next_submission_sequence`]),
    /// taken by the call that accepted the submission.
    ///
    /// The `InferenceId` is the CALLER's to choose and the model declares no uniqueness rule
    /// for it, so two records may carry one id — and each of them owes an object and an outcome
    /// of its own. This is what a delivery and its settle name the record by
    /// ([`DueDelivery::sequence`]), so one submission's outcome is never applied to another's
    /// record.
    pub sequence: u64,
    pub inference_id: String,
    pub endpoint_name: String,
    pub input_location: Option<String>,
    /// The inline `Body`'s length in bytes, when the submission carried one.
    pub inline_input_bytes: Option<usize>,
    pub content_type: Option<String>,
    pub accept: Option<String>,
    pub output_location: String,
    pub failure_location: Option<String>,
    pub request_ttl_seconds: Option<i32>,
    pub invocation_timeout_seconds: Option<i32>,
    pub status: AsyncInvocationStatus,
    /// Why the invocation failed, once its outcome is due.
    pub failure_reason: Option<String>,
    /// What the submission's work produced, until the clock delivers it to the location the
    /// response reported ([`Self::take_due_delivery`]). `None` once it has been taken, which
    /// is also what keeps the queue's footprint bounded by the objects still in flight rather
    /// than by every submission ever accepted.
    pub(crate) product: Option<AsyncProduct>,
    pub submitted_at: SystemTime,
    /// When the queued invocation's outcome falls due — [`ASYNC_OUTCOME_DUE_AFTER`]
    /// after [`Self::submitted_at`].
    pub outcome_due_at: SystemTime,
}

impl AsyncInvocation {
    /// The object this submission owes at `now`, taken off the record, or `None` when the
    /// clock owes nothing yet or another delivery already took it.
    ///
    /// Owed at [`Self::outcome_due_at`] whether or not anybody read the record, so a reader
    /// makes no difference to the result. The OUTCOME is not applied here: the object has to
    /// be written first, so the status moves in [`Self::settle_delivered`] and no read ever
    /// reports a submission finished whose object is not there.
    pub(crate) fn take_due_delivery(&mut self, now: SystemTime) -> Option<DueDelivery> {
        if self.status != AsyncInvocationStatus::InProgress || now < self.outcome_due_at {
            return None;
        }
        let (location, body, reason) = match self.product.take()? {
            AsyncProduct::Answered(body) => (Some(self.output_location.clone()), body, None),
            AsyncProduct::Refused { document, reason } => {
                (self.failure_location.clone(), document, Some(reason))
            }
        };
        Some(DueDelivery {
            sequence: self.sequence,
            inference_id: self.inference_id.clone(),
            endpoint_name: self.endpoint_name.clone(),
            location,
            body,
            reason,
        })
    }

    /// Report the outcome of the delivery [`Self::take_due_delivery`] handed out: the
    /// submission is `Completed` once its answer is in the output location, and `Failed`
    /// carrying the reason where nothing answered it or the object could not be written.
    pub(crate) fn settle_delivered(&mut self, reason: Option<String>) {
        self.status = match reason {
            Some(reason) => {
                self.failure_reason = Some(reason);
                AsyncInvocationStatus::Failed
            }
            None => AsyncInvocationStatus::Completed,
        };
    }
}

/// What the control plane records about the endpoint a request names, as a data-plane
/// handler reads it.
#[derive(Debug, Clone)]
pub struct EndpointFacts {
    pub arn: String,
    pub status: String,
    /// The names of the production variants the endpoint hosts, in the order the
    /// endpoint configuration listed them.
    pub production_variants: Vec<String>,
    /// Whether the endpoint carries an explainer configuration, which is what
    /// `EnableExplanations` overrides a parameter of.
    pub has_explainer_config: bool,
    /// The endpoint's asynchronous-inference output paths, when its endpoint
    /// configuration carries an `AsyncInferenceConfig`.
    pub async_output: Option<AsyncOutputPaths>,
    /// Whether this call materialised the `Creating` -> `InService` transition the clock
    /// already owed.
    pub settled: bool,
}

/// Where an endpoint's asynchronous inference results are written, as
/// `AsyncInferenceOutputConfig` configured them.
#[derive(Debug, Clone)]
pub struct AsyncOutputPaths {
    pub s3_output_path: Option<String>,
    pub s3_failure_path: Option<String>,
}

/// `SessionId`'s constant that asks for a stateful session to be created: "Create a
/// stateful session by specifying the value NEW_SESSION"
/// (`InvokeEndpointInput$SessionId`'s model doc). The member's own pattern
/// (`^(NEW_SESSION)$|^[a-zA-Z0-9](-*[a-zA-Z0-9])*$`) carries it as its first alternative,
/// so every other accepted value is a session ID. Only `InvokeEndpoint` models it:
/// `InvokeEndpointWithResponseStream$SessionId`'s pattern has no such alternative, which
/// is what [`NewSessionConstant`] says.
pub const NEW_SESSION: &str = "NEW_SESSION";

/// Whether the calling operation's `SessionId` member admits the [`NEW_SESSION`] constant.
///
/// A named choice rather than a bare flag, because the two call sites differ only in this:
/// `InvokeEndpointInput$SessionId`'s pattern carries `^(NEW_SESSION)$` as an alternative,
/// and `InvokeEndpointWithResponseStreamInput$SessionId`'s does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewSessionConstant {
    /// The member admits `NEW_SESSION`, so that value ASKS for a session rather than
    /// naming one.
    Admitted,
    /// The member does not model `NEW_SESSION`, so every accepted value names a session
    /// that must already exist.
    NotModelled,
}

/// Whether the request's `TargetVariant` names a production variant the endpoint hosts,
/// answering the refusal a handler should render when it does not.
///
/// `TargetVariant` "[s]pecif[ies] the production variant to send the inference request
/// to", so it has to name one of the variants the endpoint hosts. The rule is asked HERE,
/// beside [`resolve_endpoint`], because `InvokeEndpoint` and
/// `InvokeEndpointWithResponseStream` both bind the member and must not drift apart in
/// what they accept or in what they say about it.
pub fn check_target_variant(
    facts: &EndpointFacts,
    endpoint_name: &str,
    target_variant: Option<&str>,
) -> Option<(InvocationOutcome, String)> {
    let target = target_variant?;
    if facts
        .production_variants
        .iter()
        .any(|hosted| hosted == target)
    {
        return None;
    }
    Some((
        InvocationOutcome::VariantNotFound,
        format!(
            "Variant {target} not found for endpoint {endpoint_name}. The endpoint hosts: {}.",
            facts.production_variants.join(", ")
        ),
    ))
}

/// Whether the request's `SessionId` names a live stateful session, answering the refusal
/// a handler should render when it does not.
///
/// A stateful session is created BY THE MODEL: "When you create a session with a stateful
/// model, the model must create the session ID and set the expiration time"
/// (`InvokeEndpointInput$SessionId`'s model doc). So a session exists only once a container
/// has answered a [`NEW_SESSION`] request, and no container runs here: every id names a
/// session that does not exist. `new_session` says whether the calling operation's member
/// models the constant at all — where it does, that value asks for a session rather than
/// naming one, so it falls through to the inference step.
pub fn check_session_id(
    endpoint_name: &str,
    session_id: Option<&str>,
    new_session: NewSessionConstant,
) -> Option<(InvocationOutcome, String)> {
    let session_id = session_id?;
    if new_session == NewSessionConstant::Admitted && session_id == NEW_SESSION {
        return None;
    }
    Some((
        InvocationOutcome::SessionNotFound,
        format!("Session {session_id} not found for endpoint {endpoint_name}."),
    ))
}

/// The answer to "does the account host this endpoint?".
#[derive(Debug)]
pub enum EndpointLookup {
    /// The SageMaker control plane is not mounted on this engine, so the question cannot
    /// be answered either way.
    NoControlPlane,
    /// No endpoint record of that name: the account hosts no such endpoint.
    NotFound,
    /// The endpoint, as the control plane records it.
    Found(EndpointFacts),
}

/// Resolve `endpoint_name` in the SageMaker CONTROL PLANE's own endpoint store.
///
/// The endpoint is the control plane's resource, so it is read there and nowhere else:
/// this service keeps no second copy that could drift from `CreateEndpoint`'s. The one
/// write this makes is the `Creating` -> `InService` transition the clock already owed,
/// which was due at the stored instant whether or not anybody invoked the endpoint — the
/// same transition `DescribeEndpoint` materialises — and [`EndpointFacts::settled`]
/// reports it so the caller can record the state change.
pub fn resolve_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    endpoint_name: &str,
    now: SystemTime,
) -> EndpointLookup {
    let Some(control_plane) = sagemaker::state::service_state(engine) else {
        return EndpointLookup::NoControlPlane;
    };
    let mut store = control_plane.lock();
    let Some(endpoint) = store.endpoints.get_mut(endpoint_name) else {
        return EndpointLookup::NotFound;
    };
    let settled = endpoint.settle_status(now);
    EndpointLookup::Found(EndpointFacts {
        arn: endpoint.arn.clone(),
        status: endpoint.status.clone(),
        production_variants: endpoint
            .production_variants
            .iter()
            .map(|variant| variant.variant_name.clone())
            .collect(),
        has_explainer_config: endpoint.explainer_config.is_some(),
        async_output: endpoint
            .async_inference_config
            .as_ref()
            .map(|config| AsyncOutputPaths {
                s3_output_path: config.output_config.s3_output_path.clone(),
                s3_failure_path: config.output_config.s3_failure_path.clone(),
            }),
        settled,
    })
}

/// The variants `endpoint_name` serves, each with the model deployed behind it and that
/// model's artifact, read out of the SageMaker CONTROL PLANE's own stores.
///
/// The endpoint, its configuration and the models behind it are all the control plane's
/// resources, so the reading of them lives there
/// (`sagemaker::state::endpoint_serving_variants`) and this is only the lock around it: this
/// service keeps no second copy of any of them.
pub fn serving_variants<Eng: Send + Sync + 'static>(
    engine: &Eng,
    endpoint_name: &str,
) -> Vec<sagemaker::state::ServingVariant> {
    let Some(control_plane) = sagemaker::state::service_state(engine) else {
        return Vec::new();
    };
    let store = control_plane.lock();
    sagemaker::state::endpoint_serving_variants(&store, endpoint_name)
}

/// The answer to "does this endpoint host the inference component the request named?".
#[derive(Debug)]
pub enum ComponentLookup {
    /// The SageMaker control plane is not mounted on this engine, so the question cannot
    /// be answered either way.
    NoControlPlane,
    /// The endpoint hosts no inference component of that name. `hosted` names the
    /// components it does host, read out of the control plane's own store.
    NotHosted { hosted: Vec<String> },
    /// The endpoint hosts the component, but lists no production variant for the invocation
    /// to be attributed to — a state the modelled `ProductionVariantList` (`@length 1..10`)
    /// leaves unreachable, and one this service answers as the fault of this process it
    /// would be rather than as anything about the request.
    NoHostingVariant,
    /// The component, as the control plane records its deployment.
    Found(sagemaker::state::ComponentDeployment),
}

/// The message a handler refuses with when the endpoint hosts the component the request
/// named but lists no production variant to attribute the invocation to — see
/// [`ComponentLookup::NoHostingVariant`].
pub const NO_HOSTING_VARIANT: &str =
    "The endpoint hosting this inference component lists no production variant to attribute \
     the invocation to";

/// Resolve the inference component `component_name` as the endpoint `endpoint_name` hosts
/// it, in the SageMaker CONTROL PLANE's own store.
///
/// An inference component is the control plane's resource, so it is read there and nowhere
/// else (`sagemaker::state::endpoint_component_deployment`) and this is only the lock
/// around it. The one write that read makes is the `Creating` -> `InService` transition the
/// clock already owed the component, which was due at the stored instant whether or not
/// anybody invoked it.
pub fn resolve_inference_component<Eng: Send + Sync + 'static>(
    engine: &Eng,
    endpoint_name: &str,
    component_name: &str,
    now: SystemTime,
) -> ComponentLookup {
    let Some(control_plane) = sagemaker::state::service_state(engine) else {
        return ComponentLookup::NoControlPlane;
    };
    let mut store = control_plane.lock();
    match sagemaker::state::endpoint_component_deployment(
        &mut store,
        endpoint_name,
        component_name,
        now,
    ) {
        sagemaker::state::ComponentDeploymentLookup::Found(deployment) => {
            ComponentLookup::Found(deployment)
        }
        sagemaker::state::ComponentDeploymentLookup::NoHostingVariant => {
            ComponentLookup::NoHostingVariant
        }
        sagemaker::state::ComponentDeploymentLookup::NotHosted => ComponentLookup::NotHosted {
            hosted: sagemaker::state::endpoint_component_names(&store, endpoint_name),
        },
    }
}

/// How a request naming an inference component the endpoint does not host is refused,
/// naming the component the request asked for and the components the endpoint really hosts.
#[must_use]
pub fn component_not_found(
    endpoint_name: &str,
    component_name: &str,
    hosted: &[String],
) -> String {
    if hosted.is_empty() {
        return format!(
            "Inference component {component_name} not found for endpoint {endpoint_name}. \
             The endpoint hosts no inference component."
        );
    }
    format!(
        "Inference component {component_name} not found for endpoint {endpoint_name}. The \
         endpoint hosts: {}.",
        hosted.join(", ")
    )
}

/// What the endpoint `endpoint_name`'s deployment asks to be CAPTURED of an invocation the
/// variant `variant_name` served, read out of the SageMaker CONTROL PLANE's own stores.
///
/// The endpoint, its configuration and the model behind the variant are all the control
/// plane's resources, so the reading of them lives there
/// (`sagemaker::state::endpoint_capture_settings`) and this is only the lock around it. The
/// settings are taken out owned, because the capture write that follows them is an Amazon S3
/// call and no store guard is held across it.
pub fn endpoint_capture<Eng: Send + Sync + 'static>(
    engine: &Eng,
    endpoint_name: &str,
    variant_name: &str,
) -> Option<sagemaker::state::CaptureSettings> {
    let control_plane = sagemaker::state::service_state(engine)?;
    let store = control_plane.lock();
    sagemaker::state::endpoint_capture_settings(&store, endpoint_name, variant_name)
}

/// Per-service state for com-amazonaws-sagemakerruntime-amazonsagemakerruntime. A handler reaches it through [`service_state`].
///
/// It holds no endpoint: an endpoint is the control plane's resource and is resolved
/// there (see [`resolve_endpoint`]). What is here is what this data plane itself
/// produced — the invocations it answered and the asynchronous submissions it queued.
#[derive(Debug, Default)]
pub struct ComAmazonawsSagemakerruntimeAmazonsagemakerruntimeState {
    /// Every invocation this service served, oldest first, capped at
    /// [`MAX_RECORDED_INVOCATIONS`].
    invocations: VecDeque<EndpointInvocation>,
    /// Every asynchronous submission this service accepted, oldest first, capped at
    /// [`MAX_QUEUED_ASYNC_INVOCATIONS`].
    async_invocations: VecDeque<AsyncInvocation>,
    /// How many asynchronous submissions this store has ever accepted.
    ///
    /// MONOTONIC, unlike the queue's length, which falls back as the cap evicts: it is
    /// what a generated `InferenceId` is mixed from (see
    /// [`Self::next_submission_sequence`]), so two submissions cannot share one even
    /// after eviction.
    async_submissions: u64,
    /// How many of the queue's LEADING submissions have nothing further owed.
    ///
    /// The queue is oldest-first and every submission's outcome falls due the same span
    /// after it was accepted, so the ones whose object has been taken for delivery are
    /// always a prefix: this is where [`Self::take_due_async_deliveries`] starts, which is
    /// what keeps the common case (a request arriving with nothing newly due) O(1) rather
    /// than a walk of the whole queue under the lock. It is decremented with every eviction,
    /// so it keeps naming the same submission.
    settled_prefix: usize,
    /// The claim of the SINGLE delivery pump this store runs ([`DeliveryPump`]), so however
    /// many submissions are accepted at most one task is ever waiting on this store's clock.
    delivery_pump: DeliveryPump,
}

/// The claim of the one delivery pump a store runs, held ON the store so the claim and the
/// store it drives cannot come apart.
///
/// A submission's object falls due a fixed span after the call that accepted it and is owed at
/// that instant whether or not anybody calls again, so something has to wait for the clock.
/// What waits is ONE task per store rather than one per submission: it takes this claim, waits
/// for the earliest instant the store owes an object at, writes what is then due and stands down
/// once the store owes nothing ([`crate::state::async_inference::drive_async_deliveries`]).
#[derive(Debug, Default)]
pub struct DeliveryPump {
    /// Whether a pump holds the claim right now.
    running: bool,
    /// Which claim it is, so a pump releases its OWN and never a later pump's.
    generation: u64,
    /// The claim holder's task, kept so the pump is ABORTABLE and so a pump it replaces is
    /// aborted rather than merely forgotten.
    task: Option<::tokio::task::JoinHandle<()>>,
}

impl ComAmazonawsSagemakerruntimeAmazonsagemakerruntimeState {
    /// The earliest instant this store owes a submission's object at, or `None` when it owes
    /// none: a record whose object has already been taken for delivery, and one whose outcome
    /// has been reported, owe nothing further.
    pub fn next_delivery_due_at(&self) -> Option<SystemTime> {
        self.async_invocations
            .iter()
            .filter(|invocation| {
                invocation.status == AsyncInvocationStatus::InProgress
                    && invocation.product.is_some()
            })
            .map(|invocation| invocation.outcome_due_at)
            .min()
    }

    /// The instant the pump holding `generation` waits for next, releasing that claim and
    /// answering `None` once the store owes nothing.
    ///
    /// Reading the next due instant and standing down happen in ONE critical section, so a
    /// submission accepted between the two cannot be left to the next caller: a submission that
    /// observes the claim still held is one whose due instant this pump has not read yet.
    pub(crate) fn next_delivery_due_or_release_pump(
        &mut self,
        generation: u64,
    ) -> Option<SystemTime> {
        match self.next_delivery_due_at() {
            Some(due) => Some(due),
            None => {
                self.release_delivery_pump(generation);
                None
            }
        }
    }

    /// Claim the single delivery pump of this store: the claim's GENERATION when the caller may
    /// start one, `None` when one is already running.
    pub(crate) fn claim_delivery_pump(&mut self) -> Option<u64> {
        if self.delivery_pump.running {
            return None;
        }
        self.delivery_pump.running = true;
        self.delivery_pump.generation = self.delivery_pump.generation.wrapping_add(1);
        Some(self.delivery_pump.generation)
    }

    /// Release the claim `generation` took — and ONLY that one, so a pump that ended on its
    /// wake-up cap cannot clear a claim a pump started since is holding.
    pub(crate) fn release_delivery_pump(&mut self, generation: u64) {
        if self.delivery_pump.generation == generation {
            self.delivery_pump.running = false;
        }
    }

    /// Keep the task of the pump that took the claim `generation`, aborting the earlier pump's
    /// task it replaces.
    ///
    /// A task handle exists only once the task is spawned, so it cannot be stored in the
    /// critical section its claim was taken in and may arrive after a LATER pump took the
    /// claim. Such a handle belongs to a pump that has already stood down, so it is aborted and
    /// nothing installed: replacing unconditionally would abort the pump now driving this store,
    /// and an aborted pump releases nothing — its claim would be held for good, leaving every
    /// object the clock owes to whoever calls next.
    pub(crate) fn set_delivery_pump(
        &mut self,
        generation: u64,
        task: ::tokio::task::JoinHandle<()>,
    ) {
        if !self.delivery_pump.running || self.delivery_pump.generation != generation {
            task.abort();
            return;
        }
        if let Some(previous) = self.delivery_pump.task.replace(task) {
            previous.abort();
        }
    }

    /// Append `invocation` to the log, dropping the oldest entry at the cap.
    pub fn record_invocation(&mut self, invocation: EndpointInvocation) {
        while self.invocations.len() >= MAX_RECORDED_INVOCATIONS {
            self.invocations.pop_front();
        }
        self.invocations.push_back(invocation);
    }

    /// Every logged invocation, oldest first.
    pub fn invocations(&self) -> impl ExactSizeIterator<Item = &EndpointInvocation> {
        self.invocations.iter()
    }

    /// The logged invocations of one endpoint, oldest first.
    pub fn invocations_of<'log>(
        &'log self,
        endpoint_name: &'log str,
    ) -> impl Iterator<Item = &'log EndpointInvocation> {
        self.invocations
            .iter()
            .filter(move |invocation| invocation.endpoint_name == endpoint_name)
    }

    /// The most recently logged invocation.
    pub fn last_invocation(&self) -> Option<&EndpointInvocation> {
        self.invocations.back()
    }

    /// Queue an accepted asynchronous submission, dropping the oldest at the cap.
    ///
    /// Every submission's outcome falls due the same span after it was accepted, so
    /// pushing at the back keeps [`AsyncInvocation::outcome_due_at`] rising with position —
    /// the ordering [`Self::take_due_async_deliveries`] stops its walk on. A future outcome
    /// driven by a per-request value (a `RequestTTLSeconds` expiry, say) would break that,
    /// and would have to be settled by a walk of the whole queue.
    pub fn queue_async_invocation(&mut self, invocation: AsyncInvocation) {
        while self.async_invocations.len() >= MAX_QUEUED_ASYNC_INVOCATIONS {
            self.async_invocations.pop_front();
            // The evicted submission was part of the settled prefix unless the prefix was
            // already empty, so the index keeps naming the same record.
            self.settled_prefix = self.settled_prefix.saturating_sub(1);
        }
        self.async_invocations.push_back(invocation);
    }

    /// Take the next submission sequence number: MONOTONIC, unlike the queue's length,
    /// which falls back as the cap evicts.
    ///
    /// Taken and advanced in ONE locked call, so two submissions in the same instant
    /// cannot mix the same value into a generated `InferenceId`.
    pub fn next_submission_sequence(&mut self) -> u64 {
        self.async_submissions = self.async_submissions.saturating_add(1);
        self.async_submissions
    }

    /// Every queued asynchronous submission, oldest first.
    pub fn async_invocations(&self) -> impl ExactSizeIterator<Item = &AsyncInvocation> {
        self.async_invocations.iter()
    }

    /// The most recent submission made under `inference_id`.
    ///
    /// The id is the caller's to choose and the real service does not make it unique, so
    /// two submissions may carry one id; the latest is the one a reader asked for.
    pub fn async_invocation(&self, inference_id: &str) -> Option<&AsyncInvocation> {
        self.async_invocations
            .iter()
            .rev()
            .find(|invocation| invocation.inference_id == inference_id)
    }

    /// Take the objects the clock has already made due, off every queued submission that
    /// owes one.
    ///
    /// The queue is oldest-first and every submission's outcome falls due the SAME span
    /// after it was accepted ([`ASYNC_OUTCOME_DUE_AFTER`]), so `outcome_due_at` rises with
    /// insertion order and the submissions already handed out are a PREFIX of the queue. The
    /// walk therefore starts past that prefix ([`Self::settled_prefix`]) and stops at the
    /// first record whose outcome is not yet due — so a request that owes nothing touches no
    /// record at all, instead of scanning the whole queue under the lock.
    ///
    /// Each object is taken OFF its record, so two deliveries racing each other write one
    /// object once; the caller reports what became of it through
    /// [`Self::settle_async_delivery`], which is what moves the record out of `InProgress`.
    pub fn take_due_async_deliveries(&mut self, now: SystemTime) -> Vec<DueDelivery> {
        let start = self.settled_prefix.min(self.async_invocations.len());
        let mut taken = start;
        let mut due = Vec::new();
        for invocation in self.async_invocations.range_mut(start..) {
            if invocation.status == AsyncInvocationStatus::InProgress
                && now < invocation.outcome_due_at
            {
                break;
            }
            if let Some(delivery) = invocation.take_due_delivery(now) {
                due.push(delivery);
            }
            taken += 1;
        }
        self.settled_prefix = taken;
        due
    }

    /// Report what became of the delivery of the object the record `sequence` names: `Ok` once
    /// it is in the location the response reported (or there was none to write it to), and
    /// `Err` with what stopped it.
    ///
    /// The record is named by the store's own identity of it ([`AsyncInvocation::sequence`])
    /// rather than by the `InferenceId`, which the model does not make unique: two submissions
    /// may carry one id, and each owes its own object and its own outcome.
    ///
    /// A submission whose answer is written reads `Completed`; one that nothing answered, or
    /// whose object could not be written, reads `Failed` carrying that reason — never a
    /// `Completed` claiming an output object no read of the object store would serve.
    pub fn settle_async_delivery(&mut self, sequence: u64, failure: Option<String>) {
        if let Some(invocation) = self
            .async_invocations
            .iter_mut()
            .find(|invocation| invocation.sequence == sequence)
        {
            invocation.settle_delivered(failure);
        }
    }
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSagemakerruntimeAmazonsagemakerruntimeState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSagemakerruntimeAmazonsagemakerruntimeState>)
}
