// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `agentic_retrieve_stream` operation: its request
//! shape, and the event structures its `@streaming` output union carries.
//!
//! HAND-WRITTEN: the scaffold generator skips an operation whose output is a `@streaming`
//! event-stream union (it emits no framing for one), so `types/mod.rs` — which the
//! generator rewrites on every model update — declares no module for this operation. The
//! declaration therefore lives in the operation's OWN file, where no update can drop it
//! again, which is why the shapes this module reaches are named through
//! `crate::ops::types` rather than through its parent.
//!
//! Every shape the already-declared `AgenticRetrieve` reaches — `Message`,
//! `AnalysisConfiguration`, `RetrievedContext`, `Citation`, `Reference` — is reused from
//! `agentic_retrieve_types` rather than declared a second time; each structure and union is
//! declared exactly once across this service's `types/` modules.
#![allow(unused_imports)]

use crate::ops::types::*;

smithy_macros::smithy_model!("smithy-model/com-amazonaws-context-context.json");

/// The members of `AgenticRetrieveStreamOutput`, as the `:event-type` header of a response
/// frame spells them
/// (`smithy_query(query="shape", shape="AgenticRetrieveStreamOutput")`): the step the
/// retrieval reports progress under.
pub const TRACE_EVENT: &str = "traceEvent";

/// See [`TRACE_EVENT`]: the member a chunk of the generated answer travels under.
pub const RESPONSE_EVENT: &str = "responseEvent";

/// See [`TRACE_EVENT`]: the member the stream's final event — the answer and the ranked
/// retrieved context — travels under.
pub const RESULT_EVENT: &str = "result";

/// The members of `AgenticRetrieveStreamOutput` that are IN-BAND errors, which travel under
/// a `:exception-type` header rather than `:event-type`. Each reports a failure of a
/// retrieval that had already BEGUN; this operation computes the whole retrieval before it
/// writes a byte of the body, so every refusal it takes is decided before the stream opens
/// and is answered as this service's own modelled error — with the HTTP status that error
/// carries — rather than as an event on an open stream. Named here so a member a later model
/// adds has to be placed in one of the two groups rather than passing unnoticed.
pub const IN_BAND_ERROR_MEMBERS: &[&str] = &[
    "accessDeniedException",
    "resourceNotFoundException",
    "internalServerException",
];

/// The `AgenticRetrieveStep` the agent reports deciding WHAT to read under: "The agent is
/// planning which retrievals to run."
pub const PLANNING_STEP: &str = "Planning";

/// See [`PLANNING_STEP`]: "The agent is running a retrieval."
pub const RETRIEVAL_STEP: &str = "Retrieval";

/// The `AgenticRetrieveStepStatus` of a step that ran to completion: "The step finished
/// successfully." Every step this service reports has already completed by the time its
/// trace event is framed, because the whole retrieval runs before the body is written.
pub const STEP_SUCCEEDED: &str = "SUCCEEDED";

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveStreamRequest")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveStreamInput {
    pub agent_context_id: String,
    pub messages: Vec<Message>,
    pub session_id: Option<String>,
    pub analysis_configuration: Option<AnalysisConfiguration>,
    pub retrieval_configuration: Option<StreamRetrievalConfiguration>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#StreamRetrievalConfiguration")]
#[derive(Debug, Clone, Default)]
pub struct StreamRetrievalConfiguration {
    pub max_iterations: Option<i32>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveTraceEvent")]
#[derive(Debug, Clone)]
pub struct AgenticRetrieveTraceEvent {
    pub id: String,
    pub occurred_at: ::aws_smithy_types::DateTime,
    pub attributes: AgenticRetrieveTraceEventAttributes,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveTraceEventAttributes")]
#[derive(Debug, Clone)]
pub struct AgenticRetrieveTraceEventAttributes {
    pub step: String,
    pub status: String,
    pub message: String,
    pub actions: Option<Vec<AgenticRetrieveAction>>,
    pub warnings: Option<Vec<AgenticRetrieveWarning>>,
    pub failures: Option<Vec<AgenticRetrieveFailure>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveAction")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveAction {
    pub input_query: Option<String>,
    pub source_retrievers: Option<Vec<AgenticRetrieveSourceRetriever>>,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveSourceRetriever")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveSourceRetriever {
    pub identifier: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveWarning")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveWarning {
    pub message: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveFailure")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveFailure {
    pub message: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveResponseEvent")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveResponseEvent {
    pub text: String,
}

#[smithy_macros::smithy(shape = "com.amazonaws.context#AgenticRetrieveResultEvent")]
#[derive(Debug, Clone, Default)]
pub struct AgenticRetrieveResultEvent {
    pub retrieved_context: Vec<RetrievedContext>,
    pub answer: Option<String>,
    pub citations: Option<Vec<Citation>>,
}

/// The server fault this service declares for every operation. Declared here because this
/// is the first operation of the crate that answers one; it is also a member of
/// `AgenticRetrieveStreamOutput`, which is how a retrieval that had already begun reports
/// one ([`IN_BAND_ERROR_MEMBERS`]).
#[smithy_macros::smithy(shape = "com.amazonaws.context#InternalServerException")]
#[derive(Debug, Clone, Default)]
pub struct InternalServerException {
    pub message: String,
}
