// SPDX-License-Identifier: CC0-1.0

//! How this service puts an instant on the wire.
//!
//! One rule, asserted over a table rather than over the one response a report cites:
//! every modelled `Timestamp` member this service answers is written as the protocol's
//! own timestamp — under `rpcv2Cbor`, an RFC 8949 epoch date-time item, which is a
//! TAGGED item rather than a bare number — and carries the whole second the thing it
//! reports happened in, the resolution this API publishes an instant at. So a client
//! decoding the member against its generated model reads a timestamp, and reading it as
//! an integer epoch, comparing it or round-tripping it answers with the same instant.
//!
//! The rows differ along what the rule generalises over: the operation that answers
//! (a create, a read, a publication, an edit), the resource it answers about (a curation
//! policy and an agent context) and the member it carries the instant in.

use aws_smithy_cbor::data::Type;
use aws_smithy_schema::codec::Codec;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateCurationPolicyInput,
    CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, GetAgentContextInput, GetAgentContextOutput,
    GetCurationPolicyInput, GetCurationPolicyOutput, UpdateCurationPolicyInput,
    UpdateCurationPolicyOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    GET_AGENT_CONTEXT_INPUT_SCHEMA, GET_CURATION_POLICY_INPUT_SCHEMA,
    UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{mapping, Wire};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a
/// Cedar policy document".
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// The two members every response reporting one of this service's resources carries an
/// instant in, both `@required`: `createdAt` is "The date and time when the … was
/// created" and `updatedAt` is "When the resource last changed".
const RESOURCE_INSTANTS: &[&str] = &["createdAt", "updatedAt"];

/// One timestamp member as the response carried it: the CBOR item type it was written
/// as, and the instant it decoded to.
#[derive(Debug)]
struct OnTheWire {
    datatype: Type,
    seconds: f64,
}

/// One call's raw body and its decoded output, so the same answer is read both as the
/// bytes the wire carried and as the shape a client decodes.
async fn call<I, O>(wire: &Wire, case: &str, operation: &str, schema: &aws_smithy_schema::Schema, input: &I) -> (Vec<u8>, O)
where
    I: aws_smithy_schema::serde::SerializableStruct,
    O: DeserializableStruct,
{
    let (status, body) = wire.call(operation, schema, input).await;
    assert_eq!(
        status,
        200,
        "case {case:?}: expected {operation} to answer 200, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
    let codec = CborCodec::default();
    let mut deserializer = codec.create_deserializer(&body);
    let output = O::deserialize(&mut deserializer)
        .unwrap_or_else(|error| panic!("case {case:?}: {operation}'s output: {error}"));
    (body.to_vec(), output)
}

/// Every member of `wanted` the top-level CBOR map of `body` carries, read as a
/// timestamp.
///
/// The response arrives written either with its member count or indefinitely, so both
/// are walked; a member this table does not ask about is skipped whatever it holds.
fn timestamps(case: &str, body: &[u8], wanted: &[&str]) -> Vec<(String, OnTheWire)> {
    let mut decoder = aws_smithy_cbor::Decoder::new(body);
    let declared = decoder
        .map()
        .unwrap_or_else(|error| panic!("case {case:?}: the response is not a CBOR map: {error}"));
    let mut found = Vec::new();
    let mut read = 0_u64;
    loop {
        let at_key = decoder
            .datatype()
            .unwrap_or_else(|error| panic!("case {case:?}: the response ends early: {error}"));
        match declared {
            Some(members) if read >= members => break,
            None if matches!(at_key, Type::Break) => break,
            _ => {}
        }
        let key = decoder
            .str()
            .unwrap_or_else(|error| panic!("case {case:?}: a response key is not text: {error}"))
            .into_owned();
        let datatype = decoder.datatype().unwrap_or_else(|error| {
            panic!("case {case:?}: the response ends at the value of {key:?}: {error}")
        });
        if wanted.contains(&key.as_str()) {
            // A timestamp item is read back as a timestamp: a value written as anything
            // else is what the datatype beside it reports.
            let seconds = decoder
                .timestamp()
                .map(|at| at.as_secs_f64())
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: {key:?} is a {datatype:?}, which does not read as a \
                         timestamp: {error}"
                    )
                });
            found.push((key, OnTheWire { datatype, seconds }));
        } else {
            decoder.skip().unwrap_or_else(|error| {
                panic!("case {case:?}: the value of {key:?} does not read: {error}")
            });
        }
        read += 1;
    }
    found
}

/// Every instant in `body` is a tagged epoch item carrying a whole second.
fn assert_instants(case: &str, body: &[u8], wanted: &[&str]) {
    let found = timestamps(case, body, wanted);
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    for member in wanted {
        assert!(
            names.contains(member),
            "case {case:?}: expected the response to carry {member:?}, got {names:?}"
        );
    }
    for (member, on_the_wire) in &found {
        assert!(
            matches!(on_the_wire.datatype, Type::Tag),
            "case {case:?}: expected {member:?} to be written as a tagged epoch \
             timestamp, got {on_the_wire:?}"
        );
        assert_eq!(
            on_the_wire.seconds.fract(),
            0.0,
            "case {case:?}: expected {member:?} to carry a whole second, got {on_the_wire:?}"
        );
        assert!(
            on_the_wire.seconds > 0.0,
            "case {case:?}: expected {member:?} to carry the instant it happened at, got \
             {on_the_wire:?}"
        );
    }
}

/// Every operation of this service that reports an instant writes it as the protocol's
/// timestamp, at whole-second resolution.
#[tokio::test]
async fn every_reported_instant_is_a_whole_second_timestamp() {
    let wire = Wire::new();

    // A curation policy, created, read, edited and published: each answer reports the
    // whole resource, so each carries both of its instants.
    let case = "the create of a curation policy";
    let (body, created): (Vec<u8>, CreateCurationPolicyOutput) = call(
        &wire,
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        &CreateCurationPolicyInput {
            name: "policy-instants".to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            ..Default::default()
        },
    )
    .await;
    assert_instants(case, &body, RESOURCE_INSTANTS);

    let case = "the read of a curation policy";
    let (body, _): (Vec<u8>, GetCurationPolicyOutput) = call(
        &wire,
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: created.id.clone(),
            version: None,
        },
    )
    .await;
    assert_instants(case, &body, RESOURCE_INSTANTS);

    let case = "the edit of a curation policy";
    let (body, edited): (Vec<u8>, UpdateCurationPolicyOutput) = call(
        &wire,
        case,
        "UpdateCurationPolicy",
        UPDATE_CURATION_POLICY_INPUT_SCHEMA,
        &UpdateCurationPolicyInput {
            curation_policy_id: created.id.clone(),
            revision_id: created.revision_id.clone(),
            description: Some("an edit that moves updatedAt".to_string()),
            ..Default::default()
        },
    )
    .await;
    assert_instants(case, &body, RESOURCE_INSTANTS);

    let case = "the publication of a curation policy";
    let (body, _): (Vec<u8>, CreateCurationPolicyVersionOutput) = call(
        &wire,
        case,
        "CreateCurationPolicyVersion",
        CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
        &CreateCurationPolicyVersionInput {
            curation_policy_id: created.id.clone(),
            revision_id: edited.revision_id.clone(),
            client_token: None,
        },
    )
    .await;
    assert_instants(case, &body, RESOURCE_INSTANTS);

    // The same rule on the other resource of this service, whose create and read carry
    // the same two members.
    let held = wire.create_connection("a held connection", "my-source").await;
    let case = "the create of an agent context";
    let (body, agent_context): (Vec<u8>, CreateAgentContextOutput) = call(
        &wire,
        case,
        "CreateAgentContext",
        CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
        &CreateAgentContextInput {
            connection_mappings: vec![mapping(&held.id)],
            ..Default::default()
        },
    )
    .await;
    assert_instants(case, &body, RESOURCE_INSTANTS);

    let case = "the read of an agent context";
    let (body, _): (Vec<u8>, GetAgentContextOutput) = call(
        &wire,
        case,
        "GetAgentContext",
        GET_AGENT_CONTEXT_INPUT_SCHEMA,
        &GetAgentContextInput {
            agent_context_id: agent_context.id.clone(),
        },
    )
    .await;
    assert_instants(case, &body, RESOURCE_INSTANTS);
}
