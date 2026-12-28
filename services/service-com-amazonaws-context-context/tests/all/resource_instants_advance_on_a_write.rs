// SPDX-License-Identifier: CC0-1.0

//! What a write does to the instants a resource of this service reports.
//!
//! Three rules, each asserted over a table rather than over the one response a report cites:
//!
//! * every write of a resource moves its `updatedAt` — "When the resource last changed. Equal
//!   to createdAt until the first update" — to the instant the write happened at, leaves
//!   `createdAt` where it stood, and every later read of that resource answers with the pair
//!   the write left;
//! * a stored instant reaches the wire as the instant the store HOLDS, its sub-second part
//!   included, rather than rounded down to the second it fell in;
//! * so a write that lands in the same second as the write before it still reports an instant
//!   later than the one that write left.
//!
//! The rows differ along what the rules generalise over: the resource the write changes (a
//! curation policy and an agent context), the operation that changes it (an edit, a
//! publication, a delete, an update), whether the changed instant is read off the write's own
//! answer or off a later read, and the sub-second part the store holds.
//!
//! Nothing here waits on the clock or measures how long a call took: the instants a resource
//! starts from are PLACED in the store, so each assertion is about what the service reports
//! and not about how fast the host ran it.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateCurationPolicyInput,
    CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, DeleteCurationPolicyInput, DeleteCurationPolicyOutput,
    GetAgentContextOutput, GetCurationPolicyInput, GetCurationPolicyOutput,
    UpdateAgentContextInput, UpdateAgentContextOutput, UpdateCurationPolicyInput,
    UpdateCurationPolicyOutput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    DELETE_CURATION_POLICY_INPUT_SCHEMA, GET_CURATION_POLICY_INPUT_SCHEMA,
    UPDATE_AGENT_CONTEXT_INPUT_SCHEMA, UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{mapping, Wire, SUCCESS};

/// A Cedar policy document, which `policyDocument` takes as "The policy's rules, as a Cedar
/// policy document".
const POLICY_DOCUMENT: &str =
    "permit(principal, action, resource) when { context.entityCount <= 10 };";

/// How far back the instants a row starts from are placed, so the instant a write stamps is
/// unmistakably later than them however long the calls around it took.
const SETTLED_IN_THE_PAST: Duration = Duration::from_secs(3_600);

/// How far a reported instant may sit from the one the store holds: the protocol writes an
/// epoch timestamp as a binary64 number, whose step at a present-day epoch second is well
/// under a microsecond, so a value written through it lands within one of where it started.
const WIRE_INSTANT_TOLERANCE_SECONDS: f64 = 1e-6;

/// One reported instant as the whole second and the sub-second part it carried, rather than as
/// one floating-point number, so a comparison of two of them is their order and not a rounding
/// of it.
fn instant(at: ::aws_smithy_types::DateTime) -> (i64, u32) {
    (at.secs(), at.subsec_nanos())
}

/// The `(createdAt, updatedAt)` pair of one answer.
type Instants = (::aws_smithy_types::DateTime, ::aws_smithy_types::DateTime);

/// Assert the first rule for one row: the write moved `updatedAt` past the instant the
/// resource carried before it, left `createdAt` alone, and a later read reports both
/// unchanged.
fn assert_the_write_moved_the_resource_on(
    case: &str,
    before: Instants,
    written: Instants,
    read_again: Instants,
) {
    let (created_at, settled_updated_at) = before;
    let (written_created_at, written_updated_at) = written;
    let (read_created_at, read_updated_at) = read_again;
    assert_eq!(
        instant(created_at),
        instant(settled_updated_at),
        "case {case:?}: expected a resource nothing has changed yet to report updatedAt equal \
         to createdAt, got {:?} and {:?}",
        instant(settled_updated_at),
        instant(created_at)
    );
    assert!(
        instant(written_updated_at) > instant(settled_updated_at),
        "case {case:?}: expected the write to report an updatedAt after {:?}, got {:?}",
        instant(settled_updated_at),
        instant(written_updated_at)
    );
    assert_eq!(
        instant(written_created_at),
        instant(created_at),
        "case {case:?}: expected the write to leave createdAt at {:?}, got {:?}",
        instant(created_at),
        instant(written_created_at)
    );
    assert_eq!(
        (instant(read_created_at), instant(read_updated_at)),
        (instant(written_created_at), instant(written_updated_at)),
        "case {case:?}: expected a later read to report the instants the write left, \
         ({:?}, {:?}), got ({:?}, {:?})",
        instant(written_created_at),
        instant(written_updated_at),
        instant(read_created_at),
        instant(read_updated_at)
    );
}

/// A curation policy this account holds, created over the wire.
async fn create_policy(wire: &Wire, case: &str, name: &str) -> CreateCurationPolicyOutput {
    wire.served(
        case,
        "CreateCurationPolicy",
        CREATE_CURATION_POLICY_INPUT_SCHEMA,
        &CreateCurationPolicyInput {
            name: name.to_string(),
            policy_document: POLICY_DOCUMENT.to_string(),
            ..Default::default()
        },
        SUCCESS,
    )
    .await
}

/// `GetCurationPolicy` on the working copy of `id`.
async fn read_policy(wire: &Wire, case: &str, id: &str) -> GetCurationPolicyOutput {
    wire.served(
        case,
        "GetCurationPolicy",
        GET_CURATION_POLICY_INPUT_SCHEMA,
        &GetCurationPolicyInput {
            curation_policy_id: id.to_string(),
            version: None,
        },
        SUCCESS,
    )
    .await
}

/// Place both instants of the stored curation policy `id` at `at`, which is where a row's
/// resource stands before the write it asserts about.
fn hold_the_policy_at(wire: &Wire, case: &str, id: &str, at: SystemTime) {
    let state = wire.store();
    let mut store = state.lock();
    let record = store
        .curation_policies
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: the created policy is in the store"));
    record.created_at = at;
    record.updated_at = at;
}

/// The same for the stored agent context `id`.
fn hold_the_agent_context_at(wire: &Wire, case: &str, id: &str, at: SystemTime) {
    let state = wire.store();
    let mut store = state.lock();
    let record = store
        .agent_contexts
        .get_mut(id)
        .unwrap_or_else(|| panic!("case {case:?}: the created agent context is in the store"));
    record.created_at = at;
    record.updated_at = at;
}

/// RULE: every write of a resource reports an `updatedAt` at the instant the write happened,
/// leaves `createdAt` alone, and is what every later read of the resource answers with.
#[tokio::test]
async fn every_write_moves_the_resources_updated_at_on() {
    let wire = Wire::new();
    let settled = SystemTime::now() - SETTLED_IN_THE_PAST;

    // An EDIT of a curation policy's working copy.
    let case = "an edit of a curation policy's working copy";
    let created = create_policy(&wire, case, "policy-edited").await;
    hold_the_policy_at(&wire, case, &created.id, settled);
    let before = read_policy(&wire, case, &created.id).await;
    let edited: UpdateCurationPolicyOutput = wire
        .served(
            case,
            "UpdateCurationPolicy",
            UPDATE_CURATION_POLICY_INPUT_SCHEMA,
            &UpdateCurationPolicyInput {
                curation_policy_id: created.id.clone(),
                revision_id: created.revision_id.clone(),
                description: Some("an edit that moves updatedAt".to_string()),
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    let read = read_policy(&wire, case, &created.id).await;
    assert_the_write_moved_the_resource_on(
        case,
        (before.created_at, before.updated_at),
        (edited.created_at, edited.updated_at),
        (read.created_at, read.updated_at),
    );

    // The PUBLICATION of a version, which changes the same resource through another
    // operation.
    let case = "the publication of a curation policy version";
    let created = create_policy(&wire, case, "policy-published").await;
    hold_the_policy_at(&wire, case, &created.id, settled);
    let before = read_policy(&wire, case, &created.id).await;
    let published: CreateCurationPolicyVersionOutput = wire
        .served(
            case,
            "CreateCurationPolicyVersion",
            CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
            &CreateCurationPolicyVersionInput {
                curation_policy_id: created.id.clone(),
                revision_id: created.revision_id.clone(),
                client_token: None,
            },
            SUCCESS,
        )
        .await;
    let read = read_policy(&wire, case, &created.id).await;
    assert_the_write_moved_the_resource_on(
        case,
        (before.created_at, before.updated_at),
        (published.created_at, published.updated_at),
        (read.created_at, read.updated_at),
    );

    // The DELETE, whose own answer carries no instant at all: the tombstone's instants are
    // read off the read that still answers for it.
    let case = "the delete that leaves a curation policy's tombstone";
    let created = create_policy(&wire, case, "policy-deleted").await;
    hold_the_policy_at(&wire, case, &created.id, settled);
    let before = read_policy(&wire, case, &created.id).await;
    let _: DeleteCurationPolicyOutput = wire
        .served(
            case,
            "DeleteCurationPolicy",
            DELETE_CURATION_POLICY_INPUT_SCHEMA,
            &DeleteCurationPolicyInput {
                curation_policy_id: created.id.clone(),
            },
            SUCCESS,
        )
        .await;
    let tombstone = read_policy(&wire, case, &created.id).await;
    let read_again = read_policy(&wire, case, &created.id).await;
    assert_the_write_moved_the_resource_on(
        case,
        (before.created_at, before.updated_at),
        (tombstone.created_at, tombstone.updated_at),
        (read_again.created_at, read_again.updated_at),
    );

    // The SAME rule on the other resource of this service, written through its own update.
    let case = "an update of an agent context";
    let held = wire.create_connection(case, "held-connection").await;
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&held.id)],
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    hold_the_agent_context_at(&wire, case, &created.id, settled);
    let before: GetAgentContextOutput = wire.get_agent_context(case, &created.id).await;
    let updated: UpdateAgentContextOutput = wire
        .served(
            case,
            "UpdateAgentContext",
            UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &UpdateAgentContextInput {
                agent_context_id: created.id.clone(),
                description: Some("an update that moves updatedAt".to_string()),
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    let read: GetAgentContextOutput = wire.get_agent_context(case, &created.id).await;
    assert_the_write_moved_the_resource_on(
        case,
        (before.created_at, before.updated_at),
        (updated.created_at, updated.updated_at),
        (read.created_at, read.updated_at),
    );
}

/// One `GetCurationPolicy` of the working copy of `id`, as the BYTES the response carried.
async fn read_policy_body(wire: &Wire, id: &str) -> bytes::Bytes {
    let (_, body) = wire
        .call(
            "GetCurationPolicy",
            GET_CURATION_POLICY_INPUT_SCHEMA,
            &GetCurationPolicyInput {
                curation_policy_id: id.to_string(),
                version: None,
            },
        )
        .await;
    body
}

/// The epoch seconds one `Timestamp` member of a response carries ON THE WIRE.
///
/// Read off the bytes of the item — the tag and the binary64 float
/// [`crate::timestamp_wire_form`] holds every instant of this service to — rather than through
/// a decoder, because what this asserts about is the instant the response WROTE: a reader that
/// keeps only the whole second of an item cannot tell a truncated instant from a reported one.
fn wire_seconds(case: &str, body: &[u8], member: &str) -> f64 {
    // A CBOR text item shorter than 24 bytes: the major type for text, and the length.
    let mut key = vec![0x60 | u8::try_from(member.len()).unwrap_or(0)];
    key.extend_from_slice(member.as_bytes());
    let at = body
        .windows(key.len())
        .position(|window| window == key)
        .unwrap_or_else(|| panic!("case {case:?}: the response carries no {member:?} member"));
    let value = &body[at + key.len()..];
    assert!(
        value.len() >= 10 && value[0] == 0xc1 && value[1] == 0xfb,
        "case {case:?}: expected {member:?} to be written as a tagged binary64 epoch timestamp, \
         got {:?}",
        value
            .iter()
            .take(10)
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    );
    let mut bits = [0_u8; 8];
    bits.copy_from_slice(&value[2..10]);
    f64::from_be_bytes(bits)
}

/// RULE: a stored instant is reported as the instant the store holds — its sub-second part
/// included — rather than rounded down to the second it fell in.
///
/// The rows differ along the sub-second part the store holds: none, one millisecond, most of a
/// second, and almost the whole of one.
#[tokio::test]
async fn a_reported_instant_carries_the_sub_second_part_the_store_holds() {
    let wire = Wire::new();
    let case = "a curation policy whose stored instants carry a sub-second part";
    let created = create_policy(&wire, case, "policy-subsecond").await;

    // (case, the sub-second part of the stored instant)
    let rows: &[(&str, Duration)] = &[
        ("a whole second", Duration::ZERO),
        ("one millisecond past the second", Duration::from_millis(1)),
        ("most of a second past it", Duration::from_millis(875)),
        ("almost the whole second past it", Duration::from_millis(999)),
    ];
    // A fixed second, so nothing here depends on the clock this suite runs under.
    const SECOND: u64 = 1_700_000_000;
    let second = SystemTime::UNIX_EPOCH + Duration::from_secs(SECOND);
    for (case, fraction) in rows {
        hold_the_policy_at(&wire, case, &created.id, second);
        {
            let state = wire.store();
            let mut store = state.lock();
            let record = store
                .curation_policies
                .get_mut(&created.id)
                .unwrap_or_else(|| panic!("case {case:?}: the created policy is in the store"));
            record.updated_at = second + *fraction;
        }
        let body = read_policy_body(&wire, &created.id).await;
        let reported = wire_seconds(case, &body, "updatedAt");
        let held = SECOND as f64 + fraction.as_secs_f64();
        assert!(
            (reported - held).abs() < WIRE_INSTANT_TOLERANCE_SECONDS,
            "case {case:?}: expected the stored instant {held} to be reported as it is held, \
             got {reported}"
        );
        assert_eq!(
            reported.fract() != 0.0,
            !fraction.is_zero(),
            "case {case:?}: expected a sub-second part of {fraction:?} to reach the wire, got \
             {reported}"
        );
    }
}

/// RULE: a write that lands in the SAME second as the one before it still reports an instant
/// later than the one that earlier write left — the case a client reads as "the update did not
/// change anything" when the sub-second part is dropped.
///
/// Two resources, each created and then written straight away, so both instants of each fall in
/// one second.
#[tokio::test]
async fn a_write_in_the_same_second_reports_a_later_instant() {
    let wire = Wire::new();

    let case = "a curation policy edited straight after its create";
    let created = create_policy(&wire, case, "policy-same-second").await;
    let (_, body) = wire
        .call(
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
    let created_at = wire_seconds(case, &body, "createdAt");
    let updated_at = wire_seconds(case, &body, "updatedAt");
    assert!(
        updated_at > created_at,
        "case {case:?}: expected the edit to report an updatedAt after createdAt {created_at}, \
         got {updated_at}"
    );

    let case = "an agent context updated straight after its create";
    let held = wire.create_connection(case, "held-connection").await;
    let agent_context: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&held.id)],
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    let (_, body) = wire
        .call(
            "UpdateAgentContext",
            UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &UpdateAgentContextInput {
                agent_context_id: agent_context.id.clone(),
                description: Some("an update that moves updatedAt".to_string()),
                ..Default::default()
            },
        )
        .await;
    let created_at = wire_seconds(case, &body, "createdAt");
    let updated_at = wire_seconds(case, &body, "updatedAt");
    assert!(
        updated_at > created_at,
        "case {case:?}: expected the update to report an updatedAt after createdAt \
         {created_at}, got {updated_at}"
    );
}
