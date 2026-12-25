// SPDX-License-Identifier: CC0-1.0

//! What `DeleteConnection` does, over the wire.
//!
//! The rule, from the operation's own doc: "While any agent context still uses the
//! connection, the request fails with `ConflictException`. Remove the connection from
//! each agent context with UpdateAgentContext … For a `DATABRICKS` or `SNOWFLAKE`
//! connection, `deletionMode` specifies whether AWS Context also deletes the AWS Glue
//! connection … If the connection stays `DELETING`, call DeleteConnection again to
//! finish the cleanup. Deleting a connection that doesn't exist or is already being
//! deleted succeeds, so you can safely retry."
//!
//! So a connection is "used" exactly while some agent context's `connectionMappings`
//! still name it; the refusal names the connection by its ARN and reports the agent
//! contexts that caused the conflict in `resourceId`/`resourceType` rather than in its
//! message text; and once nothing names it the delete is accepted. What the accepted
//! delete still has to remove is "the connectivity resources behind the connection: the
//! AWS Glue connection", which AWS Context holds only behind a third-party connection
//! (`deletionMode` "has no effect on `GLUE_DATA_CATALOG` and `BEDROCK_KNOWLEDGE_BASE`
//! connections"): such a connection reads `DELETING` (`ConnectionStatus`: "The connection
//! is being deleted") until the cleanup finishes — whether a retry finishes it or the
//! clock does — while a connection with nothing behind it is gone with the call.
//!
//! The rows span what the rule generalises over: the identifier FORM the request sent
//! (bare id, ARN), the `deletionMode` it carried (absent, each value the model
//! declares), the NUMBER of agent contexts that map the connection, the POSITION of
//! the mapping among an agent context's mappings, and the kind of data source behind
//! it. Any wait is a poll for the CONDITION, with no assertion about how long it took.

use std::time::{Duration, Instant};

use crate::context_wire::{
    expected_connection_arn, glue_connection_input, mapping, Wire, INGESTION_ROLE_ARN,
};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    CreateAgentContextInput, CreateAgentContextOutput, CreateConnectionInput,
    CreateConnectionOutput, DataSourceLocation, DataSourceReference, DeleteAgentContextInput,
    DeleteConnectionInput, GetConnectionInput, GetConnectionOutput, IngestionConfig,
    UpdateAgentContextInput, CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CONNECTION_INPUT_SCHEMA,
    DELETE_AGENT_CONTEXT_INPUT_SCHEMA, DELETE_CONNECTION_INPUT_SCHEMA, GET_CONNECTION_INPUT_SCHEMA,
    UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
};

/// Every value `DeletionMode` declares, plus the absent member ("If you omit it, the
/// default is `RETAIN`").
///
/// Source: `smithy_query(query="shape", shape="DeletionMode")` — RETAIN and DELETE.
const DELETION_MODES: &[Option<&str>] = &[None, Some("RETAIN"), Some("DELETE")];

/// The connection types AWS Context provisions connectivity resources behind, so that
/// deleting one has something to remove after the call.
///
/// Source: `smithy_query(query="shape", shape="DataSourceReference")` lists every
/// `ConnectionType` — GLUE_DATA_CATALOG, BEDROCK_KNOWLEDGE_BASE, DATABRICKS, SNOWFLAKE
/// — and `deletionMode`'s doc says it "has no effect on `GLUE_DATA_CATALOG` and
/// `BEDROCK_KNOWLEDGE_BASE` connections", leaving these two.
const CONNECTIVITY_BACKED_TYPES: &[&str] = &["DATABRICKS", "SNOWFLAKE"];

/// How long a poll keeps looking before it calls the cleanup lost. Far above the span
/// the service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// A `ConnectionIdentifier` satisfying the member's pattern that names nothing.
const ABSENT: &str = "conn-0000000000000000000000000000beef";

#[tokio::test]
async fn a_connection_an_agent_context_maps_is_refused() {
    // (case, how many agent contexts map it, whether another mapping precedes it,
    //  the deletionMode the delete carries, whether it addresses the ARN form)
    let rows: &[(&str, usize, bool, Option<&str>, bool)] = &[
        ("one agent context, by bare id", 1, false, None, false),
        ("one agent context, by ARN", 1, false, None, true),
        (
            "one agent context, deletionMode RETAIN",
            1,
            false,
            Some("RETAIN"),
            false,
        ),
        (
            "one agent context, deletionMode DELETE",
            1,
            false,
            Some("DELETE"),
            false,
        ),
        (
            "the second mapping of one agent context",
            1,
            true,
            None,
            false,
        ),
        ("two agent contexts", 2, false, None, false),
        ("three agent contexts, by ARN", 3, true, Some("DELETE"), true),
    ];

    for (case, users, preceded, deletion_mode, by_arn) in rows {
        let wire = Wire::new();
        let target = wire.create_connection(case, "target-source").await;
        // An agent context that maps ANOTHER connection must not be reported, which
        // is what keeps the refusal keyed on the mapping rather than on the store
        // holding agent contexts at all.
        let other = wire.create_connection(case, "other-source").await;
        let bystander = create_agent_context(&wire, case, &[&other.id]).await;

        let mut expected_users = Vec::new();
        for _ in 0..*users {
            let mappings: Vec<&str> = if *preceded {
                vec![other.id.as_str(), target.id.as_str()]
            } else {
                vec![target.id.as_str()]
            };
            expected_users.push(create_agent_context(&wire, case, &mappings).await.id);
        }
        expected_users.sort();
        assert!(
            !expected_users.contains(&bystander.id),
            "case {case:?}: the bystander must map only the other connection"
        );

        let identifier = if *by_arn {
            expected_connection_arn(&target.id)
        } else {
            target.id.clone()
        };
        let (status, members) = wire
            .refused_members(
                case,
                "DeleteConnection",
                DELETE_CONNECTION_INPUT_SCHEMA,
                &DeleteConnectionInput {
                    connection_id: identifier.clone(),
                    deletion_mode: deletion_mode.map(str::to_string),
                },
            )
            .await;

        // The refusal's one variable part is the connection's ARN, whichever form the
        // request addressed it with; the agent contexts belong in `resourceId`.
        let expected = format!(
            "Connection {} is linked by one or more graphs; unlink via UpdateAgentContext \
             first, then retry DeleteConnection",
            expected_connection_arn(&target.id)
        );
        let code = members.get("__type").map(String::as_str).unwrap_or_default();
        let message = members.get("message").map(String::as_str).unwrap_or_default();
        assert_eq!(
            (status, code.rsplit('#').next().unwrap_or_default(), message),
            (409, "ConflictException", expected.as_str()),
            "case {case:?}: expected the modelled 409 stating {expected:?}, got \
             ({status}, {code:?}, {message:?})"
        );
        assert_eq!(
            members.get("resourceId").map(String::as_str),
            Some(expected_users.join(",").as_str()),
            "case {case:?}: expected resourceId to name the agent contexts that caused the \
             conflict, got {:?}",
            members.get("resourceId")
        );
        assert_eq!(
            members.get("resourceType").map(String::as_str),
            Some("agent-context"),
            "case {case:?}: expected resourceType \"agent-context\", got {:?}",
            members.get("resourceType")
        );
        for user in &expected_users {
            assert!(
                !message.contains(user.as_str()),
                "case {case:?}: the message must not name the mapping agent context {user:?}, \
                 got {message:?}"
            );
        }

        // A refused delete persisted nothing: the connection is still usable.
        assert_eq!(
            read_connection(&wire, case, &target.id).await.status,
            "ACTIVE",
            "case {case:?}: a refused delete must leave the connection as it was"
        );
    }
}

#[tokio::test]
async fn a_connection_nothing_maps_is_deleted() {
    // (case, the connection type behind it, how the mapping is removed, the
    //  deletionMode the delete carries)
    let rows: &[(&str, &str, Unmap, Option<&str>)] = &[
        (
            "an event-driven source, mapping removed",
            "GLUE_DATA_CATALOG",
            Unmap::EmptyMappingList,
            DELETION_MODES[0],
        ),
        (
            "an event-driven source, agent context deleted",
            "BEDROCK_KNOWLEDGE_BASE",
            Unmap::DeleteAgentContext,
            DELETION_MODES[1],
        ),
        (
            "a third-party source, mapping removed",
            "SNOWFLAKE",
            Unmap::EmptyMappingList,
            DELETION_MODES[2],
        ),
        (
            "a third-party source, agent context deleted",
            "DATABRICKS",
            Unmap::DeleteAgentContext,
            DELETION_MODES[2],
        ),
        (
            "a connection no agent context ever mapped",
            "GLUE_DATA_CATALOG",
            Unmap::NeverMapped,
            DELETION_MODES[1],
        ),
    ];

    for (case, connection_type, unmap, deletion_mode) in rows {
        let wire = Wire::new();
        let connection: CreateConnectionOutput = wire
            .served(
                case,
                "CreateConnection",
                CREATE_CONNECTION_INPUT_SCHEMA,
                &connection_input(connection_type),
                201,
            )
            .await;

        if !matches!(unmap, Unmap::NeverMapped) {
            let agent_context = create_agent_context(&wire, case, &[&connection.id]).await;
            match unmap {
                Unmap::EmptyMappingList => {
                    // `connectionMappings` on the update: "An empty list removes all
                    // connection links."
                    let _: context::ops::types::UpdateAgentContextOutput = wire
                        .served(
                            case,
                            "UpdateAgentContext",
                            UPDATE_AGENT_CONTEXT_INPUT_SCHEMA,
                            &UpdateAgentContextInput {
                                agent_context_id: agent_context.id.clone(),
                                connection_mappings: Some(Vec::new()),
                                ..Default::default()
                            },
                            200,
                        )
                        .await;
                }
                Unmap::DeleteAgentContext => {
                    let (status, body) = wire
                        .call(
                            "DeleteAgentContext",
                            DELETE_AGENT_CONTEXT_INPUT_SCHEMA,
                            &DeleteAgentContextInput {
                                agent_context_id: agent_context.id.clone(),
                            },
                        )
                        .await;
                    assert_eq!(
                        status,
                        204,
                        "case {case:?}: DeleteAgentContext must serve the setup, got {status}: \
                         {:?}",
                        String::from_utf8_lossy(&body)
                    );
                }
                Unmap::NeverMapped => unreachable!(),
            }
        }

        delete_connection(&wire, case, &connection.id, *deletion_mode).await;

        if CONNECTIVITY_BACKED_TYPES.contains(connection_type) {
            // The connectivity resources behind a third-party connection are still
            // being removed, which is a state of its own: the caller reads it back
            // before the cleanup finishes.
            assert_eq!(
                read_connection(&wire, case, &connection.id).await.status,
                "DELETING",
                "case {case:?}: a connection with connectivity resources behind it must read \
                 DELETING while they are removed"
            );

            // "If the connection stays DELETING, call DeleteConnection again to finish
            // the cleanup."
            delete_connection(&wire, case, &connection.id, *deletion_mode).await;
        }

        // Whatever was behind it has been removed, so the record is gone.
        let (status, code, message) = wire
            .refused(
                case,
                "GetConnection",
                GET_CONNECTION_INPUT_SCHEMA,
                &GetConnectionInput {
                    connection_id: connection.id.clone(),
                },
            )
            .await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (
                404,
                "ResourceNotFoundException",
                format!("Connection not found: {}", connection.id).as_str()
            ),
            "case {case:?}: a finished cleanup leaves no record, got ({status}, {code:?}, \
             {message:?})"
        );

        // The delete stays safe to retry once the record is gone.
        delete_connection(&wire, case, &connection.id, *deletion_mode).await;
    }
}

#[tokio::test]
async fn a_deleting_connection_disappears_once_its_cleanup_falls_due() {
    let wire = Wire::new();
    let case = "a connection left to the clock";
    // A connection with connectivity resources behind it is the one whose removal
    // outlives the call that asked for it.
    let connection: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &connection_input(CONNECTIVITY_BACKED_TYPES[0]),
            201,
        )
        .await;

    delete_connection(&wire, case, &connection.id, None).await;
    assert_eq!(
        read_connection(&wire, case, &connection.id).await.status,
        "DELETING",
        "case {case:?}: a caller reading straight after the delete still sees the transient state"
    );

    // The cleanup the delete recorded falls due whether or not anybody calls: look
    // again until the record is gone, with no assertion about how long it took.
    let started = Instant::now();
    let mut status = 0;
    while started.elapsed() < DEADLINE {
        status = wire
            .call(
                "GetConnection",
                GET_CONNECTION_INPUT_SCHEMA,
                &GetConnectionInput {
                    connection_id: connection.id.clone(),
                },
            )
            .await
            .0;
        if status == 404 {
            break;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    assert_eq!(
        status, 404,
        "case {case:?}: the cleanup the delete recorded must fall due, last read answered {status}"
    );
}

#[tokio::test]
async fn deleting_a_connection_this_account_does_not_hold_succeeds() {
    // "Deleting a connection that doesn't exist … succeeds, so you can safely retry."
    let wire = Wire::new();
    let held = wire.create_connection("a held connection", "a-source").await;
    delete_connection(&wire, "the held connection", &held.id, None).await;
    delete_connection(&wire, "the same connection again", &held.id, None).await;

    // (case, the identifier the retry addresses)
    let rows: &[(&str, String)] = &[
        ("a bare id nothing was ever created for", ABSENT.to_string()),
        ("the ARN form of the same id", expected_connection_arn(ABSENT)),
        ("a connection this account just deleted", held.id.clone()),
        (
            "the ARN form of the deleted connection",
            expected_connection_arn(&held.id),
        ),
    ];
    for (case, identifier) in rows {
        for mode in DELETION_MODES {
            let case = format!("{case}, deletionMode {mode:?}");
            delete_connection(&wire, &case, identifier, *mode).await;
        }
    }
}

/// How a row of [`a_connection_nothing_maps_is_deleted`] stops an agent context from
/// using the connection.
#[derive(Debug, Clone, Copy)]
enum Unmap {
    /// `UpdateAgentContext` with an empty `connectionMappings` list.
    EmptyMappingList,
    /// `DeleteAgentContext` on the whole agent context.
    DeleteAgentContext,
    /// Nothing mapped it in the first place.
    NeverMapped,
}

/// Require that `DeleteConnection` SERVES the request: its modelled success is 204
/// with no body, so the status is the whole answer.
async fn delete_connection(wire: &Wire, case: &str, identifier: &str, mode: Option<&str>) {
    let (status, body) = wire
        .call(
            "DeleteConnection",
            DELETE_CONNECTION_INPUT_SCHEMA,
            &DeleteConnectionInput {
                connection_id: identifier.to_string(),
                deletion_mode: mode.map(str::to_string),
            },
        )
        .await;
    assert_eq!(
        status,
        204,
        "case {case:?}: expected DeleteConnection to answer 204, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// `GetConnection` on a connection the account still holds.
async fn read_connection(wire: &Wire, case: &str, identifier: &str) -> GetConnectionOutput {
    wire.served(
        case,
        "GetConnection",
        GET_CONNECTION_INPUT_SCHEMA,
        &GetConnectionInput {
            connection_id: identifier.to_string(),
        },
        200,
    )
    .await
}

/// One agent context mapping each of `connection_ids`, in that order.
async fn create_agent_context(
    wire: &Wire,
    case: &str,
    connection_ids: &[&str],
) -> CreateAgentContextOutput {
    wire.served(
        case,
        "CreateAgentContext",
        CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
        &CreateAgentContextInput {
            connection_mappings: connection_ids.iter().map(|id| mapping(id)).collect(),
            ..Default::default()
        },
        201,
    )
    .await
}

/// A `CreateConnection` request for `connection_type`, carrying only the members the
/// model requires. `GLUE_DATA_CATALOG` reuses the harness's own request.
fn connection_input(connection_type: &str) -> CreateConnectionInput {
    if connection_type == "GLUE_DATA_CATALOG" {
        return glue_connection_input("catalog-source");
    }
    CreateConnectionInput {
        name: format!("src-{}", connection_type.to_lowercase().replace('_', "-")),
        data_source: DataSourceReference {
            r#type: connection_type.to_string(),
            location: DataSourceLocation {
                arn: format!(
                    "arn:aws:glue:us-west-2:000000000000:connection/{}",
                    connection_type.to_lowercase()
                ),
            },
        },
        ingestion_config: IngestionConfig {
            role_arn: INGESTION_ROLE_ARN.to_string(),
        },
        ..Default::default()
    }
}
