// SPDX-License-Identifier: CC0-1.0

//! What `AgenticRetrieveStream` serves, and what it refuses.
//!
//! The rule, from the operation's own doc: it "Answers a natural-language question against
//! an agent context and streams the work as it happens. The response is an event stream
//! that contains progress events while AWS Context searches the agent context, the answer in
//! chunks as it is generated, and a final result. The final result contains the answer and
//! the ranked retrieved context."
//!
//! So a well-formed call is HTTP 200 whose body is `vnd.amazon.eventstream` frames, each
//! naming a member of `AgenticRetrieveStreamOutput`; the stream ends on exactly one `result`
//! event; the `text` of its response events concatenates into the `answer` the result
//! carries; and the result's `retrievedContext` is the entities of the agent context's own
//! graph that answer the question, most relevant first, each a NODE, an EDGE or a DOCUMENT.
//! Those entities are what the agent context's applied change sets wrote, which is why every
//! case here writes them through `CreateChangeSet` and reads them back through the stream.
//!
//! The rows differ along what the rule generalises over: which KIND of entity answers (a
//! node, an edge), how MANY of the question's terms an entity carries (which is what ranks
//! one above another), how many entities answer (none, one, several), and — for the
//! refusals — which class of request the service cannot answer.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use aws_smithy_eventstream::frame::read_message_from;
use aws_smithy_schema::codec::Codec;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use aws_smithy_types::event_stream::HeaderValue;

use service_com_amazonaws_context_context as context;

use context::ops::agentic_retrieve_stream::{
    AgenticRetrieveResponseEvent, AgenticRetrieveResultEvent, AgenticRetrieveStreamInput,
    AgenticRetrieveTraceEvent, StreamRetrievalConfiguration, AGENTIC_RETRIEVE_STREAM_INPUT_SCHEMA,
    PLANNING_STEP, RESPONSE_EVENT, RESULT_EVENT, RETRIEVAL_STEP, STEP_SUCCEEDED, TRACE_EVENT,
};
use context::ops::types::{
    AnyValue, ChangeSetOperation, CreateAgentContextInput, CreateAgentContextOutput,
    CreateChangeSetInput, CreateChangeSetOutput, DeleteOperation, EdgeIdentifier, Entity, Message,
    PutOperation, UpdateOperation, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CHANGE_SET_INPUT_SCHEMA,
};

use crate::context_wire::{expected_agent_context_arn, mapping, Wire};

/// The content type an event-stream body travels under, in both directions.
const EVENT_STREAM: &str = "application/vnd.amazon.eventstream";

/// The `:event-type` of the frame an event-stream response OPENS with: a client reads the
/// output shape out of it before any modelled event, and treats a body whose first frame is
/// of any other type as unparseable
/// (`service_common::event_stream::INITIAL_RESPONSE_EVENT`).
const INITIAL_RESPONSE: &str = "initial-response";

/// `RetrievedContextEntityType`'s whole membership: "NODE - The result is a node", "EDGE -
/// The result is an edge", "DOCUMENT - The result is a document"
/// (`smithy_query(query="shape", shape="RetrievedContextEntityType")`). Every item of a
/// retrieval names one of these.
const ENTITY_TYPES: [&str; 3] = ["NODE", "EDGE", "DOCUMENT"];

/// `MessageRole`'s two values (`smithy_query(query="shape", shape="MessageRole")`).
const USER: &str = "USER";

/// See [`USER`].
const ASSISTANT: &str = "ASSISTANT";

/// A `nodeType` for the entities these cases write. `PutOperation.properties`: "A node
/// requires `nodeType`."
const CONCEPT: &str = "AWS::CONTEXT::CONCEPT";

/// How long a case waits for a status the clock owes before it gives up. Generous: what it
/// waits for is a transition the store records as a due instant, and nothing here asserts on
/// how long that took.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits between two looks at a status it is waiting for.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// An `AgentContextIdentifier` satisfying the member's pattern that names no agent context
/// of this account.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";

/// A property map, written as the pairs an item carries.
fn properties(pairs: &[(&str, &str)]) -> HashMap<String, AnyValue> {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), AnyValue::stringValue(value.to_string())))
        .collect()
}

/// A `put` of a NODE: "A node needs no `entity`", and it "requires `nodeType`".
fn put_node(name: &str, extra: &[(&str, &str)]) -> ChangeSetOperation {
    let mut pairs = vec![("nodeType", CONCEPT), ("nodeName", name)];
    pairs.extend_from_slice(extra);
    ChangeSetOperation::Put(PutOperation {
        entity: None,
        properties: properties(&pairs),
    })
}

/// A `put` of an EDGE: "Names the edge to write in `entity.edgeId`", with its type in
/// `properties.edgeType`.
fn put_edge(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        })),
        properties: properties(&[("edgeType", edge_type)]),
    })
}

/// One `AgenticRetrieveStream` request asking `question` of `agent_context_id`.
fn ask(agent_context_id: &str, question: &str) -> AgenticRetrieveStreamInput {
    AgenticRetrieveStreamInput {
        agent_context_id: agent_context_id.to_string(),
        messages: vec![Message {
            role: USER.to_string(),
            content: question.to_string(),
        }],
        ..Default::default()
    }
}

/// An agent context this account holds, polled until it reads ACTIVE — the status
/// `AgentContextStatus` calls "ready to use", which is what a retrieval needs.
async fn given_active_agent_context(wire: &Wire, case: &str) -> String {
    let id = given_agent_context(wire, case).await;
    let started = Instant::now();
    while started.elapsed() < DEADLINE {
        if wire.get_agent_context(case, &id).await.status == "ACTIVE" {
            return id;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    panic!("case {case:?}: the agent context never reached ACTIVE");
}

/// An agent context this account holds, as the create left it.
async fn given_agent_context(wire: &Wire, case: &str) -> String {
    let connection = wire.create_connection(case, "retrieval-source").await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some("retrieval-context".to_string()),
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            200,
        )
        .await;
    created.id
}

/// Write `operations` into the agent context, which must be served and applied: a change set
/// no curation policy holds is PUBLISHED, which is "AWS Context applied the change set".
async fn write(wire: &Wire, case: &str, agent_context_id: &str, operations: Vec<ChangeSetOperation>) {
    let created: CreateChangeSetOutput = wire
        .served(
            case,
            "CreateChangeSet",
            CREATE_CHANGE_SET_INPUT_SCHEMA,
            &CreateChangeSetInput {
                agent_context_id: agent_context_id.to_string(),
                operations,
                ..Default::default()
            },
            200,
        )
        .await;
    assert_eq!(
        created.status, "PUBLISHED",
        "case {case:?}: the write must be applied for its entities to be in the graph, got {:?}",
        created.status
    );
}

/// One decoded response frame: the member of `AgenticRetrieveStreamOutput` it names, and its
/// payload bytes.
struct Frame {
    event_type: String,
    payload: Vec<u8>,
}

/// Decode an event-stream response body, asserting the frame headers an SDK decoder
/// requires of every data event.
fn decode_frames(case: &str, body: &[u8]) -> Vec<Frame> {
    let mut buffer = ::bytes::Bytes::copy_from_slice(body);
    let mut frames = Vec::new();
    while !buffer.is_empty() {
        let message = read_message_from(&mut buffer).unwrap_or_else(|error| {
            panic!("case {case:?}: the body must decode as event-stream frames: {error}")
        });
        let header = |name: &str| {
            message
                .headers()
                .iter()
                .find(|header| header.name().as_str() == name)
                .map(|header| match header.value() {
                    HeaderValue::String(value) => value.as_str().to_string(),
                    other => format!("{other:?}"),
                })
        };
        assert_eq!(
            header(":message-type").as_deref(),
            Some("event"),
            "case {case:?}: a response frame of a completed retrieval must be an event, got {:?}",
            header(":message-type")
        );
        let event_type = header(":event-type")
            .unwrap_or_else(|| panic!("case {case:?}: a response frame named no :event-type"));
        frames.push(Frame {
            event_type,
            payload: message.payload().to_vec(),
        });
    }
    frames
}

/// One frame's payload as the shape its member targets.
fn decoded<T: DeserializableStruct>(case: &str, frame: &Frame) -> T {
    let codec = CborCodec::default();
    let mut deserializer = codec.create_deserializer(&frame.payload);
    T::deserialize(&mut deserializer).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the {} payload must decode as its modelled shape: {error}",
            frame.event_type
        )
    })
}

/// The whole answer a stream carried, and what it carried it as: the frames in order, the
/// result event, and the response chunks concatenated.
struct Answered {
    frames: Vec<Frame>,
    result: AgenticRetrieveResultEvent,
    chunks: String,
    traces: Vec<AgenticRetrieveTraceEvent>,
}

/// Ask `input` and require that the stream is SERVED: a 200 whose body is event-stream
/// frames, every one naming a member of the output union, ending on exactly one `result`.
///
/// Every assertion here is of the rule the operation's doc states, so no case restates it.
async fn answered(wire: &Wire, case: &str, input: &AgenticRetrieveStreamInput) -> Answered {
    let (status, content_type, body) = wire
        .streamed(
            "AgenticRetrieveStream",
            AGENTIC_RETRIEVE_STREAM_INPUT_SCHEMA,
            input,
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a well-formed retrieval must be served, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        content_type, EVENT_STREAM,
        "case {case:?}: the answer must be an event stream, got {content_type:?}"
    );

    let mut frames = decode_frames(case, &body);
    // The stream OPENS with the frame a client reads the output shape out of, which is not a
    // member of the union; every frame behind it is.
    assert_eq!(
        frames.first().map(|frame| frame.event_type.as_str()),
        Some(INITIAL_RESPONSE),
        "case {case:?}: an event-stream response must open with the initial-response frame, \
         got {:?}",
        frames
            .iter()
            .map(|frame| frame.event_type.clone())
            .collect::<Vec<_>>()
    );
    frames.remove(0);
    let kinds: Vec<&str> = frames
        .iter()
        .map(|frame| frame.event_type.as_str())
        .collect();
    for kind in &kinds {
        assert!(
            [TRACE_EVENT, RESPONSE_EVENT, RESULT_EVENT].contains(kind),
            "case {case:?}: every event of a completed retrieval is a member of the output \
             union, got {kind:?} among {kinds:?}"
        );
    }
    assert_eq!(
        kinds.iter().filter(|kind| **kind == RESULT_EVENT).count(),
        1,
        "case {case:?}: the stream must carry exactly one result event, got {kinds:?}"
    );
    assert_eq!(
        kinds.last().copied(),
        Some(RESULT_EVENT),
        "case {case:?}: the result event must END the stream, got {kinds:?}"
    );

    let result: AgenticRetrieveResultEvent = decoded(
        case,
        frames
            .last()
            .expect("the stream carries at least the result event"),
    );
    let chunks: String = frames
        .iter()
        .filter(|frame| frame.event_type == RESPONSE_EVENT)
        .map(|frame| decoded::<AgenticRetrieveResponseEvent>(case, frame).text)
        .collect();
    assert_eq!(
        result.answer.as_deref(),
        Some(chunks.as_str()),
        "case {case:?}: the result's answer must be the response chunks concatenated, got {:?} \
         against {chunks:?}",
        result.answer
    );
    for item in &result.retrieved_context {
        assert!(
            ENTITY_TYPES.contains(&item.entity_type.as_str()),
            "case {case:?}: every retrieved item names a modelled entity type, got {:?}",
            item.entity_type
        );
    }
    let traces = frames
        .iter()
        .filter(|frame| frame.event_type == TRACE_EVENT)
        .map(|frame| decoded::<AgenticRetrieveTraceEvent>(case, frame))
        .collect();
    Answered {
        frames,
        result,
        chunks,
        traces,
    }
}

/// RULE: a retrieval reports the entities of the agent context's own graph that carry the
/// question's terms, most relevant first, and the stream ends on the one result carrying the
/// answer composed from them.
#[tokio::test]
async fn a_retrieval_reports_the_entities_of_the_graph_that_answer_the_question() {
    /// One agent context's graph, one question, and what the retrieval must report.
    struct Row {
        case: &'static str,
        /// The items written into the agent context before the question is asked.
        operations: Vec<ChangeSetOperation>,
        question: &'static str,
        /// The `summary` of each item the retrieval must report, in rank order.
        ranked: Vec<&'static str>,
        /// The `entityType` of each of those items, in the same order.
        kinds: Vec<&'static str>,
    }

    let rows = [
        Row {
            case: "one node the question names",
            operations: vec![put_node("Truck Axle", &[])],
            question: "What is the Truck Axle?",
            ranked: vec!["Truck Axle"],
            kinds: vec!["NODE"],
        },
        Row {
            case: "two nodes, the one carrying more of the question ranked first",
            operations: vec![put_node("Truck Axle", &[]), put_node("Truck", &[])],
            question: "What is the Truck Axle?",
            ranked: vec!["Truck Axle", "Truck"],
            kinds: vec!["NODE", "NODE"],
        },
        Row {
            case: "an edge the question names by its type",
            operations: vec![
                put_node("Truck Axle", &[]),
                put_edge("truck", "axle", "HAS_PART"),
            ],
            question: "Which HAS_PART relationships are recorded?",
            ranked: vec!["HAS_PART edge from truck to axle"],
            kinds: vec!["EDGE"],
        },
        Row {
            case: "a question no entity of the graph carries",
            operations: vec![put_node("Truck Axle", &[])],
            question: "Who manages payroll approvals?",
            ranked: vec![],
            kinds: vec![],
        },
    ];

    for row in rows {
        let case = row.case;
        let wire = Wire::new();
        let agent_context = given_active_agent_context(&wire, case).await;
        write(&wire, case, &agent_context, row.operations).await;

        let answered = answered(&wire, case, &ask(&agent_context, row.question)).await;

        let summaries: Vec<String> = answered
            .result
            .retrieved_context
            .iter()
            .map(|item| item.summary.clone().unwrap_or_default())
            .collect();
        assert_eq!(
            summaries, row.ranked,
            "case {case:?}: expected the entities that answer the question in rank order, got \
             {summaries:?}"
        );
        let kinds: Vec<String> = answered
            .result
            .retrieved_context
            .iter()
            .map(|item| item.entity_type.clone())
            .collect();
        assert_eq!(
            kinds, row.kinds,
            "case {case:?}: expected the entity kinds of those items, got {kinds:?}"
        );

        // Every retrieved entity's own text is quoted into the answer, and nothing else is:
        // the answer carries what the retrieval found, not text no entity supports.
        for item in &answered.result.retrieved_context {
            let text = item
                .content
                .as_ref()
                .and_then(|content| content.text.clone())
                .unwrap_or_default();
            assert!(
                !text.is_empty() && answered.chunks.contains(&text),
                "case {case:?}: the answer must quote the retrieved text {text:?}, got {:?}",
                answered.chunks
            );
        }
        // "Maps spans of answer to the supporting entities, when an answer was generated":
        // one citation per quoted entity, each span indexing the answer it cites into.
        let citations = answered.result.citations.clone().unwrap_or_default();
        assert_eq!(
            citations.len(),
            answered.result.retrieved_context.len(),
            "case {case:?}: expected one citation per retrieved entity, got {citations:?}"
        );
        let answer: Vec<char> = answered.chunks.chars().collect();
        for (position, citation) in citations.iter().enumerate() {
            let (start, end) = (citation.start_index as usize, citation.end_index as usize);
            assert!(
                start < end && end <= answer.len(),
                "case {case:?}: citation {position} must index the answer, got {start}..{end} \
                 of {}",
                answer.len()
            );
            let cited: String = answer[start..end].iter().collect();
            let item = &answered.result.retrieved_context[position];
            let text = item
                .content
                .as_ref()
                .and_then(|content| content.text.clone())
                .unwrap_or_default();
            assert_eq!(
                cited, text,
                "case {case:?}: citation {position} must span the entity it references"
            );
            assert_eq!(
                citation.references.len(),
                1,
                "case {case:?}: citation {position} references the one entity it was quoted \
                 from, got {:?}",
                citation.references
            );
            assert_eq!(
                citation.references[0].node_id, item.node_id,
                "case {case:?}: citation {position} must reference the retrieved entity by its \
                 own identity"
            );
        }
    }
}

/// RULE: the stream reports the steps the retrieval took — the planning that decided what to
/// read, naming the agent context it planned to read by its ARN, and then the read itself —
/// each as its own trace event, before the answer.
#[tokio::test]
async fn the_trace_reports_the_planning_and_the_read_before_the_answer() {
    let case = "the steps one retrieval took";
    let wire = Wire::new();
    let agent_context = given_active_agent_context(&wire, case).await;
    write(&wire, case, &agent_context, vec![put_node("Truck Axle", &[])]).await;

    let question = "What is the Truck Axle?";
    let answered = answered(&wire, case, &ask(&agent_context, question)).await;

    let steps: Vec<String> = answered
        .traces
        .iter()
        .map(|trace| trace.attributes.step.clone())
        .collect();
    assert_eq!(
        steps,
        vec![PLANNING_STEP.to_string(), RETRIEVAL_STEP.to_string()],
        "case {case:?}: expected the planning step then the read, got {steps:?}"
    );
    // Every trace event precedes every answer chunk: a client reads the progress of a
    // retrieval before the text it produced.
    let first_answer = answered
        .frames
        .iter()
        .position(|frame| frame.event_type != TRACE_EVENT)
        .unwrap_or_default();
    let last_trace = answered
        .frames
        .iter()
        .rposition(|frame| frame.event_type == TRACE_EVENT)
        .unwrap_or_default();
    assert!(
        last_trace < first_answer,
        "case {case:?}: every trace event must travel before the answer, got {:?}",
        answered
            .frames
            .iter()
            .map(|frame| frame.event_type.clone())
            .collect::<Vec<_>>()
    );

    let ids: Vec<&str> = answered
        .traces
        .iter()
        .map(|trace| trace.id.as_str())
        .collect();
    assert!(
        ids.iter().all(|id| !id.is_empty()) && ids[0] != ids[1],
        "case {case:?}: each progress event carries its own id, got {ids:?}"
    );
    for trace in &answered.traces {
        assert_eq!(
            trace.attributes.status, STEP_SUCCEEDED,
            "case {case:?}: a step this retrieval completed reports SUCCEEDED, got {:?}",
            trace.attributes.status
        );
        assert!(
            !trace.attributes.message.is_empty(),
            "case {case:?}: every step carries its own description"
        );
    }

    // "actions: The retrievals the agent planned. Present on Planning events only."
    let planned = answered.traces[0]
        .attributes
        .actions
        .clone()
        .unwrap_or_default();
    assert_eq!(
        planned.len(),
        1,
        "case {case:?}: the plan is one read of the agent context, got {planned:?}"
    );
    assert_eq!(
        planned[0].input_query.as_deref(),
        Some(question),
        "case {case:?}: the planned query is the question the conversation asked, got {:?}",
        planned[0].input_query
    );
    let sources: Vec<String> = planned[0]
        .source_retrievers
        .clone()
        .unwrap_or_default()
        .into_iter()
        .map(|source| source.identifier)
        .collect();
    assert_eq!(
        sources,
        vec![expected_agent_context_arn(&agent_context)],
        "case {case:?}: the planned read names the agent context it reads by its ARN, got \
         {sources:?}"
    );
    assert!(
        answered.traces[1].attributes.actions.is_none(),
        "case {case:?}: only a Planning event carries the retrievals the agent planned, got {:?}",
        answered.traces[1].attributes.actions
    );
}

/// RULE: the entities a retrieval reports are what the applied writes LEFT in the graph — a
/// node written twice is one entity, an update merges into the one that is there, and a
/// delete takes it out — and the id each entity is reported under is the id those writes
/// address it by, not the per-item placeholder a read of a change set reports.
#[tokio::test]
async fn the_retrieval_reports_what_the_applied_writes_left_in_the_graph() {
    let case = "the graph one sequence of writes leaves";
    let wire = Wire::new();
    let agent_context = given_active_agent_context(&wire, case).await;
    let question = "What is the Truck Axle?";

    write(&wire, case, &agent_context, vec![put_node("Truck Axle", &[])]).await;
    let first = answered(&wire, case, &ask(&agent_context, question)).await;
    assert_eq!(
        first.result.retrieved_context.len(),
        1,
        "case {case:?}: one node written is one entity, got {:?}",
        first.result.retrieved_context
    );
    let node_id = first.result.retrieved_context[0]
        .node_id
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: a retrieved node is reported under its id"));
    assert!(
        !node_id.starts_with("~operations/"),
        "case {case:?}: the id must be the node's id in the agent context, not the per-item \
         placeholder a change-set read reports, got {node_id:?}"
    );
    // `GenericNodeId`'s own pattern, `^[\w\-\.#:@/%~]+$`
    // (`smithy_query(query="shape", shape="GenericNodeId")`).
    assert!(
        !node_id.is_empty()
            && node_id.chars().all(|character| {
                character.is_alphanumeric()
                    || "_-.#:@/%~".contains(character)
            }),
        "case {case:?}: the id must satisfy GenericNodeId's pattern, got {node_id:?}"
    );

    // An UPDATE "Changes the properties of a node or edge", merging into what is stored, so
    // the one entity is still one entity and now carries what the update added.
    write(
        &wire,
        case,
        &agent_context,
        vec![ChangeSetOperation::Update(UpdateOperation {
            entity: Entity::nodeId(node_id.clone()),
            properties: properties(&[("summary", "The axle assembly of a truck")]),
        })],
    )
    .await;
    let updated = answered(&wire, case, &ask(&agent_context, question)).await;
    assert_eq!(
        updated
            .result
            .retrieved_context
            .iter()
            .map(|item| (item.node_id.clone(), item.summary.clone()))
            .collect::<Vec<_>>(),
        vec![(
            Some(node_id.clone()),
            Some("The axle assembly of a truck".to_string())
        )],
        "case {case:?}: an update merges into the one entity that is there"
    );

    // Writing the SAME node again names the same entity: "a node's ID comes from its
    // properties", so the second put replaces the first rather than adding a twin.
    write(&wire, case, &agent_context, vec![put_node("Truck Axle", &[])]).await;
    let rewritten = answered(&wire, case, &ask(&agent_context, question)).await;
    assert_eq!(
        rewritten
            .result
            .retrieved_context
            .iter()
            .map(|item| item.node_id.clone())
            .collect::<Vec<_>>(),
        vec![Some(node_id.clone())],
        "case {case:?}: the same node written twice is one entity"
    );

    // A DELETE takes the entity out of the graph, so the retrieval no longer finds it.
    write(
        &wire,
        case,
        &agent_context,
        vec![ChangeSetOperation::Delete(DeleteOperation {
            entity: Entity::nodeId(node_id.clone()),
            properties: None,
        })],
    )
    .await;
    let deleted = answered(&wire, case, &ask(&agent_context, question)).await;
    assert!(
        deleted.result.retrieved_context.is_empty(),
        "case {case:?}: a deleted entity is no longer retrieved, got {:?}",
        deleted.result.retrieved_context
    );
}

/// RULE: the ID a retrieved node is reported under names the KIND of node — the node type's
/// own name, which is the last segment of the `::`-qualified `nodeType`, in lower case — and
/// then the node's own identity: the id property that node type names, or the canonical name
/// it records, or what it is called.
#[tokio::test]
async fn a_retrieved_node_is_reported_under_the_id_built_from_its_type_and_identity() {
    /// One node written, and the ID the retrieval must report it under.
    struct Row {
        case: &'static str,
        /// The properties the node is written with, `nodeType` included.
        properties: Vec<(&'static str, &'static str)>,
        /// The question that finds it.
        question: &'static str,
        node_id: &'static str,
    }

    let rows = [
        Row {
            case: "a concept node recording the id its own type names",
            properties: vec![
                ("nodeType", CONCEPT),
                ("conceptId", "service-interval"),
                ("canonicalName", "Truck service-interval"),
                ("description", "The number of days between two services"),
            ],
            question: "What is the Truck service-interval?",
            node_id: "concept:service-interval",
        },
        Row {
            case: "a node of another type, identified by that type's own id property",
            properties: vec![("nodeType", "AWS::CONTEXT::TABLE"), ("tableId", "orders")],
            question: "Which orders are recorded?",
            node_id: "table:orders",
        },
        Row {
            case: "a canonical name where the type's id property is not recorded",
            properties: vec![
                ("nodeType", CONCEPT),
                ("canonicalName", "truck-axle"),
                ("nodeName", "Truck Axle"),
            ],
            question: "What is the truck-axle?",
            node_id: "concept:truck-axle",
        },
        Row {
            // Neither is recorded, so the node is identified by what it is called; the space
            // is percent-encoded, because `GenericNodeId`'s pattern `^[\w\-\.#:@/%~]+$`
            // carries no space.
            case: "the name it is called where neither of those is recorded",
            properties: vec![("nodeType", CONCEPT), ("nodeName", "Truck Axle")],
            question: "What is the Truck Axle?",
            node_id: "concept:Truck%20Axle",
        },
    ];

    for row in rows {
        let case = row.case;
        let wire = Wire::new();
        let agent_context = given_active_agent_context(&wire, case).await;
        write(
            &wire,
            case,
            &agent_context,
            vec![ChangeSetOperation::Put(PutOperation {
                entity: None,
                properties: properties(&row.properties),
            })],
        )
        .await;

        let answered = answered(&wire, case, &ask(&agent_context, row.question)).await;
        let ids: Vec<Option<String>> = answered
            .result
            .retrieved_context
            .iter()
            .map(|item| item.node_id.clone())
            .collect();
        assert_eq!(
            ids,
            vec![Some(row.node_id.to_string())],
            "case {case:?}: expected the node to be reported under the ID built from its type \
             and identity, got {ids:?}"
        );
    }
}

/// RULE: a request this service cannot answer is refused with the modelled error for its
/// class — and refused BEFORE the stream opens, so no event travels ahead of it.
#[tokio::test]
async fn a_request_the_service_cannot_answer_is_refused_with_its_modelled_error() {
    /// One request that must be refused, and the answer it must be refused with.
    struct Row {
        case: &'static str,
        /// Whether the agent context the request addresses has reached ACTIVE.
        active: bool,
        /// Builds the request from the agent context the case created.
        request: fn(&str) -> AgenticRetrieveStreamInput,
        status: u16,
        code: &'static str,
    }

    let rows = [
        Row {
            case: "an agent context this account does not hold",
            active: true,
            request: |_| ask(ABSENT_AGENT_CONTEXT, "What is the Truck Axle?"),
            status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "an agent context that has not reached ACTIVE",
            active: false,
            request: |id| ask(id, "What is the Truck Axle?"),
            status: 409,
            code: "ConflictException",
        },
        Row {
            case: "a conversation that carries no user turn",
            active: true,
            request: |id| AgenticRetrieveStreamInput {
                agent_context_id: id.to_string(),
                messages: vec![Message {
                    role: ASSISTANT.to_string(),
                    content: "I have nothing to add.".to_string(),
                }],
                ..Default::default()
            },
            status: 400,
            code: "ValidationException",
        },
        Row {
            // `maxIterations` is `@range(2..50)`: "The minimum is 2, because the agent needs
            // at least one planning turn and one acting turn."
            case: "a turn ceiling below the modelled minimum",
            active: true,
            request: |id| AgenticRetrieveStreamInput {
                retrieval_configuration: Some(StreamRetrievalConfiguration {
                    max_iterations: Some(1),
                }),
                ..ask(id, "What is the Truck Axle?")
            },
            status: 400,
            code: "ValidationException",
        },
        Row {
            case: "a turn ceiling one past the modelled maximum",
            active: true,
            request: |id| AgenticRetrieveStreamInput {
                retrieval_configuration: Some(StreamRetrievalConfiguration {
                    max_iterations: Some(51),
                }),
                ..ask(id, "What is the Truck Axle?")
            },
            status: 400,
            code: "ValidationException",
        },
    ];

    for row in rows {
        let case = row.case;
        let wire = Wire::new();
        let agent_context = if row.active {
            given_active_agent_context(&wire, case).await
        } else {
            given_agent_context(&wire, case).await
        };
        let (status, code, message) = wire
            .refused(
                case,
                "AgenticRetrieveStream",
                AGENTIC_RETRIEVE_STREAM_INPUT_SCHEMA,
                &(row.request)(&agent_context),
            )
            .await;
        assert_eq!(
            (status, code.as_str()),
            (row.status, row.code),
            "case {case:?}: expected the modelled refusal of this class, got {status} {code}: \
             {message}"
        );
        assert!(
            !message.is_empty(),
            "case {case:?}: a refusal states why the request was refused"
        );
    }
}

/// RULE: a turn ceiling the model admits is honoured rather than cutting the retrieval short
/// — the retrieval takes one planning turn and one acting turn, which every admitted value
/// allows — so the same question answers the same entities at every value of it.
#[tokio::test]
async fn every_admitted_turn_ceiling_answers_the_same_entities() {
    let case = "the turn ceilings the model admits";
    let wire = Wire::new();
    let agent_context = given_active_agent_context(&wire, case).await;
    write(&wire, case, &agent_context, vec![put_node("Truck Axle", &[])]).await;

    // `@range(2..50)`: both published bounds, and the default a request that names none
    // takes ("If you omit it, AWS Context uses 30").
    let ceilings = [None, Some(2), Some(30), Some(50)];
    let mut answers: Vec<(Option<i32>, Vec<Option<String>>)> = Vec::new();
    for ceiling in ceilings {
        let answered = answered(
            &wire,
            case,
            &AgenticRetrieveStreamInput {
                retrieval_configuration: ceiling.map(|max_iterations| {
                    StreamRetrievalConfiguration {
                        max_iterations: Some(max_iterations),
                    }
                }),
                ..ask(&agent_context, "What is the Truck Axle?")
            },
        )
        .await;
        answers.push((
            ceiling,
            answered
                .result
                .retrieved_context
                .iter()
                .map(|item| item.node_id.clone())
                .collect(),
        ));
    }
    let first = answers[0].1.clone();
    assert!(
        first.len() == 1 && first[0].is_some(),
        "case {case:?}: the written node must answer the question, got {first:?}"
    );
    for (ceiling, found) in &answers {
        assert_eq!(
            *found, first,
            "case {case:?}: ceiling {ceiling:?} must answer the same entities, got {found:?}"
        );
    }
}
