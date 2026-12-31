// SPDX-License-Identifier: CC0-1.0

//! The resolution an instant this service publishes is quoted at.
//!
//! Two rules, each asserted over a table rather than over the one response a report cites:
//!
//! * every modelled `Timestamp` this service answers is published as epoch seconds quoted to
//!   the millisecond — the finest sub-second part this API states an instant to — and never
//!   at the full remainder the host's clock happened to read;
//! * and the ORDER of two writes survives that resolution: a write that lands inside the same
//!   published instant as the one before it still reports an instant later than the one that
//!   write left, because `updatedAt` is "when the resource last changed".
//!
//! The rows differ along what the rules generalise over: the operation that answers (a
//! create, a read, a listing, an edit, a publication, a delete, an update), the resource it
//! answers about (a curation policy, a connection, an agent context), the member the instant
//! travels in, and the sub-second remainder the store holds (none, a nanosecond, a
//! microsecond, a whole millisecond, a nanosecond short of the next one, most of a second).
//!
//! Nothing here waits on the clock or measures how long a call took: the instants a row
//! starts from are PLACED in the store, so each assertion is about what the service
//! publishes and not about how fast the host ran it.

use std::time::{Duration, SystemTime};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateConnectionOutput,
    CreateCurationPolicyInput, CreateCurationPolicyOutput, CreateCurationPolicyVersionInput,
    CreateCurationPolicyVersionOutput, DeleteCurationPolicyInput, DeleteCurationPolicyOutput,
    GetAgentContextInput, GetAgentContextOutput, GetConnectionInput, GetConnectionOutput,
    GetCurationPolicyInput, GetCurationPolicyOutput, ListConnectionsInput, ListConnectionsOutput,
    ListCurationPoliciesInput, ListCurationPoliciesOutput, UpdateAgentContextInput,
    UpdateAgentContextOutput, UpdateCurationPolicyInput, UpdateCurationPolicyOutput,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CONNECTION_INPUT_SCHEMA,
    CREATE_CURATION_POLICY_INPUT_SCHEMA, CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
    DELETE_CURATION_POLICY_INPUT_SCHEMA, GET_AGENT_CONTEXT_INPUT_SCHEMA,
    GET_CONNECTION_INPUT_SCHEMA, GET_CURATION_POLICY_INPUT_SCHEMA, LIST_CONNECTIONS_INPUT_SCHEMA,
    LIST_CURATION_POLICIES_INPUT_SCHEMA, UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
    UPDATE_CURATION_POLICY_INPUT_SCHEMA,
};

use crate::context_wire::{
    glue_connection_input, mapping, wire_instant, Wire, POLICY_DOCUMENT, SUCCESS,
};

/// The two members every response reporting one of this service's resources carries an
/// instant in, both `@required`: `createdAt` is "The date and time when the … was created"
/// and `updatedAt` is "When the resource last changed".
const RESOURCE_INSTANTS: &[&str] = &["createdAt", "updatedAt"];

/// How far a published epoch-seconds value may sit from a whole number of milliseconds and
/// still be one, in milliseconds: the wire carries it as a binary64 number, which holds a
/// present-day epoch second to well under a microsecond — about 2.4e-4 of a millisecond — so
/// this slack admits that representation error and nothing coarser. A value quoted at the
/// clock's own remainder, which is what this rule is about, sits tenths of a millisecond or
/// more away.
const MILLISECOND_SLACK: f64 = 0.01;

/// A fixed epoch second the placed instants are built from, so nothing here depends on the
/// clock the suite runs under.
const SECOND: u64 = 1_700_000_000;

/// Assert one published instant is epoch seconds quoted to the millisecond.
fn assert_quoted_to_the_millisecond(case: &str, member: &str, seconds: f64) {
    let millis = seconds * 1_000.0;
    assert!(
        (millis - millis.round()).abs() < MILLISECOND_SLACK,
        "case {case:?}: expected {member:?} to be published as a whole number of milliseconds, \
         got {seconds} ({millis} ms)"
    );
    assert!(
        seconds > 0.0,
        "case {case:?}: expected {member:?} to carry the instant it reports, got {seconds}"
    );
}

/// Assert every instant `body` carries is quoted to the millisecond.
fn assert_published_instants(case: &str, body: &[u8]) {
    for member in RESOURCE_INSTANTS {
        assert_quoted_to_the_millisecond(case, member, wire_instant(case, body, member));
    }
}

/// `at` as the epoch-seconds value the service publishes it as: the whole millisecond it
/// falls in.
fn published(at: SystemTime) -> f64 {
    let since = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch");
    since.as_secs() as f64 + f64::from(since.subsec_millis()) / 1_000.0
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

/// One `GetCurationPolicy` of the working copy of `id`, as the bytes it answered with and the
/// policy it reported.
async fn read_policy(
    wire: &Wire,
    case: &str,
    id: &str,
) -> (bytes::Bytes, GetCurationPolicyOutput) {
    wire.answered(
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

/// RULE: a stored instant is published as epoch seconds quoted to the millisecond, whatever
/// sub-second remainder the store holds.
#[tokio::test]
async fn a_stored_instant_is_published_quoted_to_the_millisecond() {
    let wire = Wire::new();
    let created = create_policy(&wire, "a stored curation policy", "policy-resolution").await;
    let second = SystemTime::UNIX_EPOCH + Duration::from_secs(SECOND);

    // (case, the sub-second remainder the store holds, the milliseconds it is published as)
    let rows: &[(&str, Duration, u64)] = &[
        ("a whole second", Duration::ZERO, 0),
        ("a nanosecond past the second", Duration::from_nanos(1), 0),
        ("a microsecond past the second", Duration::from_micros(1), 0),
        ("a whole millisecond past it", Duration::from_millis(1), 1),
        (
            "a nanosecond short of the next millisecond",
            Duration::new(0, 1_999_999),
            1,
        ),
        (
            "most of a second, finer than a millisecond",
            Duration::new(0, 876_543_210),
            876,
        ),
    ];

    for (case, remainder, published_millis) in rows {
        wire.hold_the_policy_at(case, &created.id, second, second + *remainder);
        let (body, _) = read_policy(&wire, case, &created.id).await;
        let reported = wire_instant(case, &body, "updatedAt");
        assert_quoted_to_the_millisecond(case, "updatedAt", reported);
        let expected = published(second + Duration::from_millis(*published_millis));
        assert!(
            (reported - expected).abs() * 1_000.0 < MILLISECOND_SLACK,
            "case {case:?}: expected the stored instant to be published as {expected}, got \
             {reported}"
        );
    }
}

/// RULE: every operation of this service that reports an instant publishes it quoted to the
/// millisecond — on every resource of this service and in every projection of one.
#[tokio::test]
async fn every_reported_instant_is_published_quoted_to_the_millisecond() {
    let wire = Wire::new();

    // A curation policy, created, read, listed, edited and published: each answer reports the
    // whole resource or its summary, so each carries both of its instants.
    let case = "the create of a curation policy";
    let (body, created): (_, CreateCurationPolicyOutput) = wire
        .answered(
            case,
            "CreateCurationPolicy",
            CREATE_CURATION_POLICY_INPUT_SCHEMA,
            &CreateCurationPolicyInput {
                name: "policy-published-instants".to_string(),
                policy_document: POLICY_DOCUMENT.to_string(),
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    let case = "the read of a curation policy";
    let (body, _) = read_policy(&wire, case, &created.id).await;
    assert_published_instants(case, &body);

    let case = "the listing of the curation policies";
    let (body, _): (_, ListCurationPoliciesOutput) = wire
        .answered(
            case,
            "ListCurationPolicies",
            LIST_CURATION_POLICIES_INPUT_SCHEMA,
            &ListCurationPoliciesInput::default(),
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    let case = "the edit of a curation policy's working copy";
    let (body, edited): (_, UpdateCurationPolicyOutput) = wire
        .answered(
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
    assert_published_instants(case, &body);

    let case = "the publication of a curation policy version";
    let (body, _): (_, CreateCurationPolicyVersionOutput) = wire
        .answered(
            case,
            "CreateCurationPolicyVersion",
            CREATE_CURATION_POLICY_VERSION_INPUT_SCHEMA,
            &CreateCurationPolicyVersionInput {
                curation_policy_id: created.id.clone(),
                revision_id: edited.revision_id.clone(),
                client_token: None,
            },
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    // The other two resources of this service, each created, read and listed through its own
    // operations.
    let case = "the create of a connection";
    let (body, connection): (_, CreateConnectionOutput) = wire
        .answered(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &glue_connection_input("held-connection"),
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    let case = "the read of a connection";
    let (body, _): (_, GetConnectionOutput) = wire
        .answered(
            case,
            "GetConnection",
            GET_CONNECTION_INPUT_SCHEMA,
            &GetConnectionInput {
                connection_id: connection.id.clone(),
            },
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    let case = "the listing of the connections";
    let (body, _): (_, ListConnectionsOutput) = wire
        .answered(
            case,
            "ListConnections",
            LIST_CONNECTIONS_INPUT_SCHEMA,
            &ListConnectionsInput::default(),
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    let case = "the create of an agent context";
    let (body, agent_context): (_, CreateAgentContextOutput) = wire
        .answered(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);

    let case = "the read of an agent context";
    let (body, _): (_, GetAgentContextOutput) = wire
        .answered(
            case,
            "GetAgentContext",
            GET_AGENT_CONTEXT_INPUT_SCHEMA,
            &GetAgentContextInput {
                agent_context_id: agent_context.id.clone(),
            },
            SUCCESS,
        )
        .await;
    assert_published_instants(case, &body);
}

/// Assert the write `body` answers with moved the resource on: `updatedAt` is the next
/// instant the published form can express after the one the record stood at, and it is past
/// `createdAt`, which the write left where it was.
fn assert_moved_on(case: &str, body: &[u8], next_published: f64) {
    let created_at = wire_instant(case, body, "createdAt");
    let updated_at = wire_instant(case, body, "updatedAt");
    assert_quoted_to_the_millisecond(case, "updatedAt", updated_at);
    assert!(
        updated_at > created_at,
        "case {case:?}: expected the write to report an updatedAt after createdAt {created_at}, \
         got {updated_at}"
    );
    assert!(
        (updated_at - next_published).abs() * 1_000.0 < MILLISECOND_SLACK,
        "case {case:?}: expected the write to report the next published instant \
         {next_published}, got {updated_at}"
    );
}

/// RULE: a write that lands inside the SAME published instant as the one before it still
/// reports an instant later than the one that write left.
///
/// Each row's resource is held at an instant the clock has not reached, so the write's own
/// reading cannot fall past it — the case of two writes inside one published instant, with
/// nothing depending on how fast the host ran. The rows differ along the resource the write
/// changes and the operation that changes it (an edit, a publication, a delete, an update).
#[tokio::test]
async fn a_write_inside_one_published_instant_still_reports_a_later_one() {
    let wire = Wire::new();
    // An instant the clock cannot have reached while this suite runs, so every write below
    // lands inside the published instant the record it changes already stands at.
    let held = SystemTime::now() + Duration::from_secs(3_600);
    let next_published = published(held) + 0.001;

    let case = "an edit of a curation policy's working copy";
    let created = create_policy(&wire, case, "policy-same-instant").await;
    wire.hold_the_policy_at(case, &created.id, held, held);
    let (body, _): (_, UpdateCurationPolicyOutput) = wire
        .answered(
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
    assert_moved_on(case, &body, next_published);

    let case = "the publication of a curation policy version";
    let created = create_policy(&wire, case, "policy-same-instant-publish").await;
    wire.hold_the_policy_at(case, &created.id, held, held);
    let (body, _): (_, CreateCurationPolicyVersionOutput) = wire
        .answered(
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
    assert_moved_on(case, &body, next_published);

    // The delete answers with no instant at all: its tombstone's instants are read off the
    // read that still answers for it.
    let case = "the delete that leaves a curation policy's tombstone";
    let created = create_policy(&wire, case, "policy-same-instant-delete").await;
    wire.hold_the_policy_at(case, &created.id, held, held);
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
    let (body, _) = read_policy(&wire, case, &created.id).await;
    assert_moved_on(case, &body, next_published);

    // The same rule on another resource of this service, written through its own update.
    let case = "an update of an agent context";
    let connection = wire.create_connection(case, "held-connection").await;
    let agent_context: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                connection_mappings: vec![mapping(&connection.id)],
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    wire.hold_the_agent_context_at(case, &agent_context.id, held);
    let (body, _): (_, UpdateAgentContextOutput) = wire
        .answered(
            case,
            "UpdateAgentContext",
            UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &UpdateAgentContextInput {
                agent_context_id: agent_context.id.clone(),
                description: Some("an update that moves updatedAt".to_string()),
                ..Default::default()
            },
            SUCCESS,
        )
        .await;
    assert_moved_on(case, &body, next_published);
}
