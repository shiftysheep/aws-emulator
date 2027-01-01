// SPDX-License-Identifier: CC0-1.0

//! @op AgenticRetrieveStream
//!
//! Answers one natural-language question against an agent context and serves the work as a
//! `vnd.amazon.eventstream` body: a `traceEvent` per STEP the retrieval took — the planning
//! that decided what to read, then the read itself — the `responseEvent` chunks the answer
//! travels in, and, last, the one `result` event carrying that answer whole beside the
//! ranked context it was composed from. Those are the members
//! `AgenticRetrieveStreamOutput` declares for a retrieval that completes, and they travel
//! in the order the retrieval produced them, so a client reading the stream sees the
//! steps, then the text, then the result the stream ENDS on.
//!
//! ## What is real here
//!
//! * the context retrieved is the agent context's OWN graph: the entities its applied
//!   change sets wrote, whether a `CreateChangeSet` call proposed them or a connected data
//!   source's catalog sync published them
//!   ([`crate::state::agent_context_entities`]). An agent context this account does not
//!   hold is the modelled `ResourceNotFoundException` (HTTP 404), and one that is not yet
//!   "ready to use" is the modelled `ConflictException` (HTTP 409) — never an empty result,
//!   which would say the agent context holds nothing;
//! * the question is the text of the last turn the CONVERSATION carries from the user,
//!   which is what the retrieval is run for, and the earlier turns are the history it
//!   resolves against;
//! * the items are RANKED by how much of the question each entity carries — the workspace's
//!   one free-text search over a stored text — so an entity carrying every term of the
//!   question is reported ahead of one carrying half of them, and an entity carrying none
//!   of it is not retrieved at all;
//! * every passage of the answer is cited to the entity it was quoted from, by the same
//!   identity the item reports that entity under, so a client resolves a citation to the
//!   item it came from;
//! * the steps the trace reports are the steps the retrieval really took, and the planned
//!   action names the agent context the read went to by its ARN.
//!
//! NO LANGUAGE MODEL RUNS IN THIS EMULATOR: the answer is composed from the entities the
//! retrieval found and opens with the sentence that says so
//! ([`crate::state::NO_MODEL_NOTICE`]), so nothing a client reads back is text no stored
//! entity carries.
//!
//! ## What this operation accepts and does not act on
//!
//! * `analysisConfiguration.emitTrace` asks whether the retrieval's trace is STORED for
//!   post-call analysis, and `sessionId` is the key such stored traces are grouped under.
//!   No operation of this service reads a stored trace back — `PutTrace` is still a
//!   scaffold and the API publishes no read of one — so a trace written here would be state
//!   nothing could observe. Both members are therefore accepted and left to the operation
//!   that implements trace storage; nothing about the stream depends on either, and no
//!   success is reported for storing anything.
//! * `retrievalConfiguration.maxIterations` is "The maximum number of agent turns … The
//!   minimum is 2, because the agent needs at least one planning turn and one acting turn",
//!   defaulting to 30. This retrieval takes exactly those two turns — it plans one read and
//!   runs it — so the ceiling the request allowed is reported in the planning step's
//!   message rather than cutting anything short: every value the member's `@range(2..50)`
//!   admits allows both turns.
//! * the union's in-band error members ([`IN_BAND_ERROR_MEMBERS`]) report a failure of a
//!   retrieval that had already BEGUN. The whole retrieval is computed here before a byte of
//!   the body is written, so every refusal this operation takes is decided before the stream
//!   opens and answered as the modelled error — carrying the HTTP status that error declares
//!   — which is a truer answer than a 200 whose stream says the call failed.
//!
//! ## Why this operation is hand-authored
//!
//! The generated `ErasedOperation` shim of a `@streaming`-output operation declines the
//! request: its `serialize_as_event_stream<P>` needs a `Sized` protocol, which the
//! object-safe `run` cannot hand it. So the whole request-to-response step lives here,
//! driven through the shared seam in `service_common::event_stream`, and
//! [`crate::service::EmulatedService::override_operation`] routes the request to it by the
//! key this service's own protocol resolves for it.
//!
//! ---
//!
//! # Modeled contract for `AgenticRetrieveStream`
//!
//! For the FULL text of any one item, ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json")
//! ```
//!
//! Answers a natural-language question against an agent context and streams the work as it
//! happens. The response is an event stream that contains progress events while AWS Context
//! searches the agent context, the answer in chunks as it is generated, and a final result.
//! The final result contains the answer and the ranked retrieved context.
//!
//! ## Input
//!
//! * `agentContextId` (AgentContextIdentifier, len 1..180) **required** — the agent context
//!   to retrieve from, by its ID or ARN.
//! * `messages` (MessageList, len 1..100) **required** — the conversation, as an ordered
//!   list of turns.
//! * `sessionId` (SessionId, len 1..1024, pattern `^[a-zA-Z0-9][a-zA-Z0-9_-]*$`) — groups
//!   related calls for trace storage and analysis.
//! * `analysisConfiguration` (AnalysisConfiguration) — whether the trace is stored.
//! * `retrievalConfiguration` (StreamRetrievalConfiguration) — `maxIterations`
//!   `@range(2..50)`.
//!
//! ## Output
//!
//! * `stream` (AgenticRetrieveStreamOutput, `@httpPayload`, `@streaming`) **required** —
//!   the body; the response binds no modelled header.
//!
//! ## Errors
//!
//! * `ConflictException` (HTTP 409), `ResourceNotFoundException` (HTTP 404),
//!   `AccessDeniedException` (HTTP 403), `ValidationException` (HTTP 400),
//!   `ThrottlingException` (HTTP 429), `InternalServerException` (HTTP 500).

#[allow(unused_imports)]
use super::types::*;

// This operation's OWN type module. `types/mod.rs` is rendered from the model by the
// scaffold generator, which skips this operation entirely (its output is a `@streaming`
// union it emits no framing for) and so declares no module for it — and rewrites that file
// on every model update. The declaration therefore lives HERE, in the one file that uses
// those shapes, where no update can drop it again.
#[path = "types/agentic_retrieve_stream_types.rs"]
mod stream_wire;
// RE-EXPORTED, not merely imported: the union member names this operation frames by, and
// the step names its trace reports, are this service's own statement of what the stream
// carries, and the crate's tests read that statement rather than a second copy of it.
pub use stream_wire::*;

use aws_smithy_runtime_api::http::{Request, Response};
use service_common::event_stream::{
    error_response, event_stream_only_response, frame_empty_initial_response, frame_event,
    read_request, EventStreamOperation, RequestRefusal,
};
use smithy_server_runtime::{BoxFuture, OperationContext, ServerHttpProtocol, Service};

smithy_macros::smithy_model!("smithy-model/com-amazonaws-context-context.json");

/// The operation's MODELED errors; `#[operation_error]` accepts only variants the model
/// declares for it, and the two this service declares for EVERY operation — the common
/// errors `smithy_query(query="service_info")` reports — are named here because the
/// operation shape itself binds only the two resource errors.
///
/// Each variant is one this operation really answers: a request the service cannot read at
/// all is the 400, an agent context whose current state refuses the retrieval the 409, one
/// this account does not hold the 404, and a store the service was mounted without the 500.
/// The model's remaining two are left out because nothing here produces them: this
/// operation performs no access check of its own, and nothing in this emulator throttles.
///
/// No `Scaffolded` wrapper: this operation is implemented, so the 501 channel has nothing
/// to carry.
#[smithy_macros::operation_error(
    "com.amazonaws.context#AgenticRetrieveStream",
    extra_errors = ["InternalServerException", "ValidationException"]
)]
#[derive(Debug)]
pub enum AgenticRetrieveStreamError {
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ValidationException(ValidationException),
}

/// The operation name, which is the key this service's own protocol resolves for a request
/// addressing it (`POST /service/Context/operation/AgenticRetrieveStream`) and so the key
/// `crate::service` routes it by. Declared here because this operation has no generated
/// `impl Operation` to carry a `NAME`.
pub const AGENTIC_RETRIEVE_STREAM: &str = "AgenticRetrieveStream";

/// What this operation answers when the service is mounted on an engine that holds no store
/// for it: the modelled 500, which is the server fault it is.
const STORE_UNAVAILABLE: &str = "The agent context store is unavailable.";

/// The `maxIterations` a request that names none allows: "If you omit it, AWS Context uses
/// 30" (`StreamRetrievalConfiguration.maxIterations`).
const DEFAULT_MAX_ITERATIONS: i32 = 30;

/// How many agent TURNS this retrieval takes: the planning turn that decides what to read
/// and the acting turn that reads it, which `maxIterations` names as the two every request
/// allows ("The minimum is 2, because the agent needs at least one planning turn and one
/// acting turn").
const TURNS_TAKEN: i32 = 2;

/// The `AgenticRetrieveStream` operation.
///
/// Owns the shared engine (the constructor seam). Held by `crate::service` behind an
/// `EventStreamRoute`, because the generated routing table cannot serve a
/// `@streaming`-output operation.
pub struct AgenticRetrieveStream<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> AgenticRetrieveStream<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any request
    /// runs. Called by the generated `EmulatedService::new(engine)` constructor and by
    /// `crate::service`, which holds the copy that serves the stream.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// What one retrieval found, once the stores have answered.
struct Retrieval {
    /// The ARN of the agent context the read went to, which the planned action names it by.
    agent_context_arn: String,
    /// The question the conversation asked, which the read ran for.
    question: String,
    /// The turn ceiling the request allowed, which the planning step reports.
    allowed_turns: i32,
    /// The entities the read found, most relevant first.
    found: Vec<crate::state::RetrievedEntity>,
}

impl<Eng: Send + Sync + 'static> AgenticRetrieveStream<Eng> {
    /// The whole request once it has been read: refuse what cannot be answered, run the
    /// retrieval, and frame what it found.
    fn respond(
        &self,
        protocol: &dyn ServerHttpProtocol,
        input: &AgenticRetrieveStreamInput,
        ctx: &OperationContext<'_>,
    ) -> Result<Response, AgenticRetrieveStreamError> {
        let retrieval = self.retrieve(input, ctx)?;
        let answer = crate::state::compose_answer(&retrieval.found);
        let now = ::std::time::SystemTime::now();

        let mut frames = Vec::new();
        // The frame an event-stream RESPONSE opens with, before any modelled event: a client
        // reads the OUTPUT SHAPE out of it, and treats a body whose first frame is of any
        // other type as unparseable, so a stream that omits it delivers none of the events
        // behind it. `AgenticRetrieveStreamResponse` declares no member beside the stream
        // itself, so the frame carries the empty document.
        frames.extend_from_slice(&frame_empty_initial_response(protocol).map_err(|error| {
            internal(format!(
                "the initial-response event could not be framed: {error}"
            ))
        })?);
        // The STEPS the agent took, each as the stream's own trace member and in the order
        // it took them: the planning that decided what to read, naming the query it composed
        // and the agent context it planned to read, and then the read it ran.
        self.frame(
            protocol,
            &mut frames,
            TRACE_EVENT,
            &planning_step(&retrieval, now),
            &AgenticRetrieveTraceEvent::SCHEMA,
        )?;
        self.frame(
            protocol,
            &mut frames,
            TRACE_EVENT,
            &retrieval_step(&retrieval, now),
            &AgenticRetrieveTraceEvent::SCHEMA,
        )?;
        // The answer travels BEFORE the result that reports it whole, so a client reads the
        // text as the retrieval produces it and the result event is the LAST event of the
        // stream: the concatenation of the response events IS the answer the result carries.
        for chunk in &answer.chunks {
            self.frame(
                protocol,
                &mut frames,
                RESPONSE_EVENT,
                &AgenticRetrieveResponseEvent {
                    text: chunk.clone(),
                },
                &AgenticRetrieveResponseEvent::SCHEMA,
            )?;
        }
        let citations = crate::state::answer_citations(&answer, &retrieval.found);
        self.frame(
            protocol,
            &mut frames,
            RESULT_EVENT,
            &AgenticRetrieveResultEvent {
                retrieved_context: retrieval
                    .found
                    .iter()
                    .map(|entity| entity.context.clone())
                    .collect(),
                answer: Some(answer.text.clone()),
                // "Maps spans of answer to the supporting entities, when an answer was
                // generated": an answer that quotes no entity supports no span, so there is
                // nothing to map.
                citations: (!citations.is_empty()).then_some(citations),
            },
            &AgenticRetrieveResultEvent::SCHEMA,
        )?;
        // `AgenticRetrieveStreamResponse` binds no header: the stream IS the response.
        Ok(event_stream_only_response(frames))
    }

    /// The retrieval this request asks for, run against the stores: the agent context it
    /// addresses, the question it asks, and the entities the read found.
    fn retrieve(
        &self,
        input: &AgenticRetrieveStreamInput,
        ctx: &OperationContext<'_>,
    ) -> Result<Retrieval, AgenticRetrieveStreamError> {
        // The question comes from the request alone, so a conversation that asks nothing is
        // refused whatever the stores hold.
        let Some(question) = crate::state::asked_question(&input.messages) else {
            return Err(AgenticRetrieveStreamError::ValidationException(
                crate::state::field_validation(
                    "messages",
                    "Invalid value for `messages`: the conversation carries no user turn, so \
                     it asks no question. Send the question as a user message.",
                ),
            ));
        };
        let question = question.to_string();

        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(|| internal(STORE_UNAVAILABLE))?;
        let region = crate::state::request_region(ctx);
        let now = ::std::time::SystemTime::now();

        // The items a connected source's sync wrote are materialised first, so the
        // retrieval reads the graph the clock already owes rather than one missing the last
        // sync. Only the agent context this request addresses is settled
        // ([`crate::state::settle_catalog_ingestions`]).
        crate::state::settle_catalog_ingestions(
            &*self.engine,
            &state,
            &input.agent_context_id,
            now,
        );

        let mut store = state.lock();
        // Every change set the clock owes an application to is applied first — the ones a
        // task wrote included — so the graph the read walks is the one the agent context
        // holds at this instant whether or not anybody called.
        store.settle_tasks(now);
        store.settle_change_sets(now);

        let Some(agent_context) = store.settled_agent_context(&input.agent_context_id, now) else {
            return Err(AgenticRetrieveStreamError::ResourceNotFoundException(
                crate::state::agent_context_not_found(&region, &input.agent_context_id),
            ));
        };
        // `AgentContextStatus.ACTIVE` is "The agent context is ready to use", so an agent
        // context standing in any other status cannot answer a retrieval: that is a request
        // the addressed resource's current state refuses, which is what the modelled
        // `ConflictException` reports.
        if agent_context.status != crate::state::STATUS_ACTIVE {
            let (id, status) = (agent_context.id.clone(), agent_context.status.clone());
            return Err(AgenticRetrieveStreamError::ConflictException(
                crate::state::conflict(
                    crate::state::RESOURCE_TYPE_AGENT_CONTEXT,
                    &id,
                    format!(
                        "Agent context {id} is {status}. An agent context must be ACTIVE \
                         before it can answer a retrieval."
                    ),
                ),
            ));
        }
        let agent_context_arn = agent_context.arn.clone();
        let agent_context_id = agent_context.id.clone();

        Ok(Retrieval {
            found: store.agentic_retrieval(
                &agent_context_id,
                &question,
                crate::state::MAX_RETRIEVED_CONTEXT,
            ),
            agent_context_arn,
            question,
            allowed_turns: input
                .retrieval_configuration
                .as_ref()
                .and_then(|configuration| configuration.max_iterations)
                .unwrap_or(DEFAULT_MAX_ITERATIONS),
        })
    }

    /// Append one `AgenticRetrieveStreamOutput` event to the stream.
    fn frame(
        &self,
        protocol: &dyn ServerHttpProtocol,
        frames: &mut Vec<u8>,
        event_type: &str,
        event: &dyn ::aws_smithy_schema::serde::SerializableStruct,
        schema: &::aws_smithy_schema::Schema,
    ) -> Result<(), AgenticRetrieveStreamError> {
        let frame = frame_event(protocol, event_type, false, event, schema).map_err(|error| {
            internal(format!(
                "the {event_type} event could not be framed: {error}"
            ))
        })?;
        frames.extend_from_slice(&frame);
        Ok(())
    }
}

/// This operation's modelled 500 `InternalServerException`, for a fault of the server rather
/// than of the request.
fn internal(message: impl Into<String>) -> AgenticRetrieveStreamError {
    AgenticRetrieveStreamError::InternalServerException(InternalServerException {
        message: message.into(),
    })
}

/// This operation's modelled 400 for a request body this service's codec could not read at
/// all.
///
/// `ValidationException.reason` is `@required`, and `cannotParse` is the value
/// `ValidationExceptionReason` carries for exactly this
/// (`smithy_query(query="shape", shape="ValidationExceptionReason")`); no field is named,
/// because a body that did not parse names no member.
fn cannot_parse(message: String) -> AgenticRetrieveStreamError {
    AgenticRetrieveStreamError::ValidationException(ValidationException {
        message,
        reason: VALIDATION_REASON_CANNOT_PARSE.to_string(),
        field_list: None,
    })
}

/// `ValidationExceptionReason`'s value for a request this service could not read:
/// "cannotParse" (`crate::ops::types::VALIDATION_EXCEPTION_REASON_VALUES`).
const VALIDATION_REASON_CANNOT_PARSE: &str = "cannotParse";

/// The PLANNING step: the one read the agent planned, naming the query it composed and the
/// agent context that read goes to.
///
/// `AgenticRetrieveTraceEventAttributes.actions` is "The retrievals the agent planned.
/// Present on Planning events only", so the planned read is reported here and nowhere else.
fn planning_step(
    retrieval: &Retrieval,
    now: ::std::time::SystemTime,
) -> AgenticRetrieveTraceEvent {
    AgenticRetrieveTraceEvent {
        id: crate::state::mint_trace_event_id(),
        occurred_at: crate::state::timestamp(now),
        attributes: AgenticRetrieveTraceEventAttributes {
            step: PLANNING_STEP.to_string(),
            status: STEP_SUCCEEDED.to_string(),
            message: format!(
                "Planned one retrieval over the agent context for the last user turn of the \
                 conversation; no model reformulated the question, so the planned query is \
                 that turn. The plan takes {TURNS_TAKEN} of the {} turns this request \
                 allows.",
                retrieval.allowed_turns
            ),
            actions: Some(vec![AgenticRetrieveAction {
                input_query: Some(retrieval.question.clone()),
                source_retrievers: Some(vec![AgenticRetrieveSourceRetriever {
                    identifier: retrieval.agent_context_arn.clone(),
                }]),
            }]),
            warnings: None,
            failures: None,
        },
    }
}

/// The RETRIEVAL step: the read the plan called for, which is what the items of the result
/// event came from.
fn retrieval_step(
    retrieval: &Retrieval,
    now: ::std::time::SystemTime,
) -> AgenticRetrieveTraceEvent {
    AgenticRetrieveTraceEvent {
        id: crate::state::mint_trace_event_id(),
        occurred_at: crate::state::timestamp(now),
        attributes: AgenticRetrieveTraceEventAttributes {
            step: RETRIEVAL_STEP.to_string(),
            status: STEP_SUCCEEDED.to_string(),
            message: format!(
                "Read the agent context's graph with the planned query and ranked what it \
                 carries of the question, most relevant first: {} entities answer it.",
                retrieval.found.len()
            ),
            // The planned read is reported on the Planning event, which is the only event
            // the model carries `actions` on.
            actions: None,
            warnings: None,
            failures: None,
        },
    }
}

/// Serving this operation is hand-authored because the generated `ErasedOperation` shim of a
/// `@streaming`-output operation declines the request.
///
/// The request half is the model's own: the framework's deserializer and constraint walk
/// over THIS operation's input, refused in this service's own wording
/// (`Service::override_refusal`), so a `maxIterations` outside the modelled range is refused
/// exactly as one from a non-streaming operation of the same service.
impl<Eng: Send + Sync + 'static> EventStreamOperation for AgenticRetrieveStream<Eng> {
    fn serve<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r Request,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, Response> {
        Box::pin(async move {
            let protocol = svc.definition().protocol();
            let input = match read_request::<AgenticRetrieveStreamInput>(
                protocol,
                req,
                &AgenticRetrieveStreamInput::SCHEMA,
            ) {
                Ok(input) => input,
                // Worded by this service's OWN refusal seam and rendered through the same
                // envelope every generated operation's refusal is rendered through
                // (`crate::service`), so a constraint broken here reads exactly as the same
                // constraint broken on any other operation of this service.
                Err(RequestRefusal::Invalid(violations)) => {
                    let chosen = svc.override_refusal(
                        &::smithy_server_runtime::Refusal::Invalid(violations.clone()),
                    );
                    return svc.definition().refusal_response(
                        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
                        chosen,
                        req,
                    );
                }
                // A body the protocol's codec could not parse has no violation form, so the
                // reader's own sentence is what the modelled 400 carries, under the reason
                // `ValidationExceptionReason` has for exactly that: `cannotParse`.
                Err(RequestRefusal::Unreadable(message)) => {
                    return error_response(protocol, &cannot_parse(message))
                }
            };
            match self.respond(protocol, &input, ctx) {
                Ok(response) => response,
                Err(error) => error_response(protocol, &error),
            }
        })
    }
}
