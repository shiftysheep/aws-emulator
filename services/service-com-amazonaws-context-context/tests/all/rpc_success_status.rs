// SPDX-License-Identifier: CC0-1.0

//! The HTTP status line a successful AWS Context call draws, over the wire.
//!
//! The rule: this service speaks ONE protocol
//! (`smithy_query(query="service_info")` reports `protocols: [rpcv2Cbor]`), an RPC
//! protocol — the operation is named in the request path and both documents travel in
//! the body — so an operation's `@http` method, URI and `code:` describe a REST
//! interface this wire never offers and say nothing about its status. Every success is
//! therefore HTTP 200 carrying the operation's output shape as a CBOR document,
//! including an output shape declared with NO members, which encodes as an empty CBOR
//! map rather than as an absent body.
//!
//! The rows span what the rule generalises over: the modelled `@http` code the
//! operation carries (200, 201, 202 and 204 — every code this model uses), whether the
//! output shape has members or none at all, which resource the call is about, and —
//! for the idempotent delete — each success BRANCH its own doc names (a resource the
//! account holds, one whose cleanup is still running, and one that does not exist).

use std::time::{Duration, Instant};

use aws_smithy_schema::codec::Codec;
use aws_smithy_schema::serde::SerializableStruct;
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateConnectionOutput,
    CreateCurationPolicyInput, CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, DeleteAgentContextInput, DeleteAgentContextOutput,
    DeleteConnectionInput, DeleteConnectionOutput, DeleteResourcePolicyInput,
    DeleteResourcePolicyOutput, ImportDataDictionaryTaskConfiguration, InputDocument,
    PutResourcePolicyInput, PutResourcePolicyOutput, StartTaskInput, StartTaskOutput,
    TaskInputConfiguration, CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CONNECTION_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    DELETE_AGENT_CONTEXT_INPUT_SCHEMA, DELETE_CONNECTION_INPUT_SCHEMA,
    DELETE_RESOURCE_POLICY_INPUT_SCHEMA, PUT_RESOURCE_POLICY_INPUT_SCHEMA, START_TASK_INPUT_SCHEMA,
};

use crate::context_wire::{connection_input, glue_connection_input, mapping, Wire, SUCCESS};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document".
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// A `ResourcePolicy` document the shape admits, for the policy write and the delete
/// that follows it.
const RESOURCE_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[]}"#;

/// A `connectionId` satisfying the member's pattern that names nothing — the delete
/// branch for "a connection that doesn't exist".
const ABSENT_CONNECTION: &str = "conn-00000000000000000000000000000000";

/// A connection type AWS Context provisions connectivity resources behind, so that the
/// delete leaves the record `DELETING` and the retry that finishes the cleanup is a
/// success branch of its own.
///
/// Source: `deletionMode`'s doc — it "has no effect on `GLUE_DATA_CATALOG` and
/// `BEDROCK_KNOWLEDGE_BASE` connections", leaving the third-party types.
const CONNECTIVITY_BACKED_TYPE: &str = "DATABRICKS";

/// How long a case waits for a transition the clock owes, looking again until it holds.
const DEADLINE: Duration = Duration::from_secs(30);

/// How long a case waits between two looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(50);

/// One answer the table recorded: the operation, the case, and the `@http` code that
/// operation's model carries.
type Answer = (&'static str, String, u16);

#[tokio::test]
async fn every_successful_call_answers_the_protocols_status_with_its_output_document() {
    let wire = Wire::new();
    let mut answers: Vec<Answer> = Vec::new();

    // `@http` code 201, an output shape with members.
    let connection: CreateConnectionOutput = answered(
        &wire,
        &mut answers,
        "a connection created",
        "CreateConnection",
        CREATE_CONNECTION_INPUT_SCHEMA,
        &glue_connection_input("status-source"),
        201,
    )
    .await;

    let agent_context: CreateAgentContextOutput = answered(
        &wire,
        &mut answers,
        "an agent context created",
        "CreateAgentContext",
        CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
        &CreateAgentContextInput {
            connection_mappings: vec![mapping(&connection.id)],
            ..Default::default()
        },
        201,
    )
    .await;

    let policy: CreateCurationPolicyOutput = answered(
        &wire,
        &mut answers,
        "a curation policy created",
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        &CreateCurationPolicyInput {
            name: "status-policy".to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            ..Default::default()
        },
        201,
    )
    .await;

    let _: CreateCurationPolicyVersionOutput = answered(
        &wire,
        &mut answers,
        "the policy's first version published",
        "CreateCurationPolicyVersion",
        CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
        &CreateCurationPolicyVersionInput {
            curation_policy_id: policy.id.clone(),
            revision_id: policy.revision_id.clone(),
            client_token: None,
        },
        201,
    )
    .await;

    // `@http` code 200, the one an operation of this service may also carry: the
    // control row, so the table states the status of a whole class and not of the
    // codes that differ from it.
    let stored_policy: PutResourcePolicyOutput = answered(
        &wire,
        &mut answers,
        "a resource policy attached",
        "PutResourcePolicy",
        PUT_RESOURCE_POLICY_INPUT_SCHEMA,
        &PutResourcePolicyInput {
            resource_arn: agent_context.arn.clone(),
            policy: RESOURCE_POLICY.to_string(),
            expected_revision_id: None,
        },
        200,
    )
    .await;

    // `@http` code 204, an output shape declared with NO members.
    let _: DeleteResourcePolicyOutput = answered(
        &wire,
        &mut answers,
        "the resource policy removed",
        "DeleteResourcePolicy",
        DELETE_RESOURCE_POLICY_INPUT_SCHEMA,
        &DeleteResourcePolicyInput {
            resource_arn: agent_context.arn.clone(),
            expected_revision_id: Some(stored_policy.revision_id.clone()),
        },
        204,
    )
    .await;

    // `@http` code 202, on an agent context that has settled — the task is started on
    // a resource that is ready to run one.
    poll_until_active(&wire, "an agent context to start a task on", &agent_context.id).await;
    let _: StartTaskOutput = answered(
        &wire,
        &mut answers,
        "a task started",
        "StartTask",
        START_TASK_INPUT_SCHEMA,
        &StartTaskInput {
            agent_context_id: agent_context.id.clone(),
            client_token: None,
            description: None,
            input_configuration: TaskInputConfiguration::importDataDictionary(
                ImportDataDictionaryTaskConfiguration {
                    documents: vec![InputDocument {
                        name: "entities.csv".to_string(),
                        content_type: "CSV".to_string(),
                        content: b"id\n1\n".to_vec(),
                    }],
                },
            ),
            access_control_config: None,
        },
        202,
    )
    .await;

    let _: DeleteAgentContextOutput = answered(
        &wire,
        &mut answers,
        "the agent context deleted",
        "DeleteAgentContext",
        DELETE_AGENT_CONTEXT_INPUT_SCHEMA,
        &DeleteAgentContextInput {
            agent_context_id: agent_context.id.clone(),
        },
        204,
    )
    .await;

    // Each success BRANCH of the idempotent delete: a connection the account holds and
    // nothing maps, one whose cleanup is still running, and one that never existed.
    let _: DeleteConnectionOutput = answered(
        &wire,
        &mut answers,
        "a connection nothing maps deleted",
        "DeleteConnection",
        DELETE_CONNECTION_INPUT_SCHEMA,
        &DeleteConnectionInput {
            connection_id: connection.id.clone(),
            deletion_mode: None,
        },
        204,
    )
    .await;

    let backed: CreateConnectionOutput = answered(
        &wire,
        &mut answers,
        "a connection with connectivity resources behind it",
        "CreateConnection",
        CREATE_CONNECTION_INPUT_SCHEMA,
        &connection_input(CONNECTIVITY_BACKED_TYPE),
        201,
    )
    .await;
    for case in [
        "a connection whose cleanup starts",
        "the same connection, still being deleted",
    ] {
        let _: DeleteConnectionOutput = answered(
            &wire,
            &mut answers,
            case,
            "DeleteConnection",
            DELETE_CONNECTION_INPUT_SCHEMA,
            &DeleteConnectionInput {
                connection_id: backed.id.clone(),
                deletion_mode: None,
            },
            204,
        )
        .await;
    }

    let _: DeleteConnectionOutput = answered(
        &wire,
        &mut answers,
        "a connection this account never held",
        "DeleteConnection",
        DELETE_CONNECTION_INPUT_SCHEMA,
        &DeleteConnectionInput {
            connection_id: ABSENT_CONNECTION.to_string(),
            deletion_mode: None,
        },
        204,
    )
    .await;

    // Every code this model gives an implemented operation was exercised, so no row
    // can quietly stop covering one of them.
    let mut covered: Vec<u16> = answers.iter().map(|(_, _, code)| *code).collect();
    covered.sort_unstable();
    covered.dedup();
    assert_eq!(
        covered,
        vec![200, 201, 202, 204],
        "case \"the table\": every modelled @http code must be exercised, got {answers:?}"
    );
}

/// Dispatch one call, require the protocol's success status and an output DOCUMENT,
/// and decode it.
///
/// `modelled_code` is the `@http` code the operation's model carries, named only so a
/// failure says which binding the answer followed.
async fn answered<I: SerializableStruct, O: DeserializableStruct>(
    wire: &Wire,
    answers: &mut Vec<Answer>,
    case: &str,
    operation: &'static str,
    input_schema: &Schema,
    input: &I,
    modelled_code: u16,
) -> O {
    let (status, body) = wire.call(operation, input_schema, input).await;
    assert_eq!(
        status,
        SUCCESS,
        "case {case:?}: expected {operation} to answer {SUCCESS} rather than its modelled \
         @http code {modelled_code}, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
    let mut decoder = ::aws_smithy_cbor::Decoder::new(&body);
    decoder.map().unwrap_or_else(|error| {
        panic!(
            "case {case:?}: {operation}'s body must be the output shape's CBOR map, got {:?}: \
             {error}",
            String::from_utf8_lossy(&body)
        )
    });
    answers.push((operation, case.to_string(), modelled_code));
    let codec = CborCodec::default();
    let mut deserializer = codec.create_deserializer(&body);
    O::deserialize(&mut deserializer)
        .unwrap_or_else(|error| panic!("case {case:?}: {operation}'s output: {error}"))
}

/// Look at the agent context until its creation has settled, or a generous deadline
/// passes — the state a task is started from.
async fn poll_until_active(wire: &Wire, case: &str, agent_context_id: &str) {
    let started = Instant::now();
    while started.elapsed() < DEADLINE {
        if wire.get_agent_context(case, agent_context_id).await.status == "ACTIVE" {
            return;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    panic!("case {case:?}: the agent context never reached ACTIVE");
}
