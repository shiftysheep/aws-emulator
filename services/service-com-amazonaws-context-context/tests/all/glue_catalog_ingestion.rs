// SPDX-License-Identifier: CC0-1.0

//! The DATA SOURCE INGESTION a connected AWS Glue Data Catalog publishes into an agent
//! context, end to end over the wire.
//!
//! The rule, from the model: `Activity.DATA_SOURCE_INGESTION` is "AWS Context ingested
//! content from a connected data source as a repeatable projection of the source, such as
//! an AWS Glue Data Catalog sync", and `SyncSchedule` documents a `GLUE_DATA_CATALOG`
//! source as EVENT-DRIVEN — a cadence for one is a `ValidationException`. So once an
//! ACTIVE agent context maps an ACTIVE `GLUE_DATA_CATALOG` connection, AWS Context
//! publishes change sets carrying `generatedBy=DATA_SOURCE_INGESTION` whose operations
//! write the nodes and edges projecting the SCOPED databases, their tables and their
//! columns — a table the catalog gains afterwards included, because the source is
//! event-driven.
//!
//! The catalog the projection is read from is Glue's OWN store, written here through
//! Glue's own API, so what the change sets carry is the metadata the account really
//! holds rather than a second copy kept by this service. Both services are this crate's
//! own dependencies, so the suite is mounted here rather than in the router.
//!
//! The rows differ along what the rule generalises over: how many columns a table
//! declares, whether a column is a partition key, whether the catalog records a type for
//! it, how many tables a database holds, and whether the connection's scope selects the
//! database a table stands in. The waits are polls for the CONDITION — the suite looks
//! again until the sync has published or a generous deadline passes, and asserts nothing
//! about how long it took.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_context_context as context;

use context::ops::types::{
    AnyValue, ChangeSetOperation, CreateAgentContextInput, CreateAgentContextOutput,
    CreateConnectionInput, CreateConnectionOutput, DataSourceLocation, DataSourceReference,
    DataSourceScope, Entity, GetChangeSetInput, GetChangeSetOutput, IngestionConfig,
    ListChangeSetOperationsInput, ListChangeSetOperationsOutput, ListChangeSetsInput,
    ListChangeSetsOutput, PathSegment, PutOperation, ResourceSelector,
    CREATE_AGENT_CONTEXT_INPUT_SCHEMA, CREATE_CONNECTION_INPUT_SCHEMA, GET_CHANGE_SET_INPUT_SCHEMA,
    LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA, LIST_CHANGE_SETS_INPUT_SCHEMA,
};

use crate::context_wire::{
    expected_connection_arn, mapping, Wire, ACCOUNT, GLUE_CATALOG_ARN, INGESTION_ROLE_ARN, REGION,
};

/// The database the connection's scope selects.
const SCOPED_DATABASE: &str = "context_ingest_db";

/// A database of the same catalog that the scope does NOT select.
const OTHER_DATABASE: &str = "context_other_db";

/// `ChangeSetStatus`: "AWS Context applied the change set."
const PUBLISHED: &str = "PUBLISHED";

/// The `Activity` a catalog sync's change set carries.
const DATA_SOURCE_INGESTION: &str = "DATA_SOURCE_INGESTION";

/// The `nodeType` of a node projecting one catalog table.
const NODE_TYPE_TABLE: &str = "AWS::CONTEXT::TABLE";

/// The `nodeType` of a node projecting one column of a table.
const NODE_TYPE_COLUMN: &str = "AWS::CONTEXT::COLUMN";

/// The `edgeType` joining a table node to one of its columns.
const HAS_COLUMN: &str = "HAS_COLUMN";

/// How long a poll keeps looking before it calls the sync lost. Far above the span the
/// service records, so a loaded or slow host still passes.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a poll waits between looks.
const BETWEEN_LOOKS: Duration = Duration::from_millis(50);

/// One table of the fixture: its name and the columns the catalog records for it, as
/// `(column, the type the catalog records, whether it is a partition key)`.
struct TableFixture {
    name: &'static str,
    columns: &'static [(&'static str, Option<&'static str>, bool)],
}

/// The tables of the SCOPED database: the rows the rule is asserted over.
const SCOPED_TABLES: &[TableFixture] = &[
    TableFixture {
        name: "orders",
        columns: &[
            ("order_id", Some("int"), false),
            ("label", Some("string"), false),
            ("ordered_on", Some("date"), true),
        ],
    },
    TableFixture {
        name: "one_column",
        columns: &[("only", Some("bigint"), false)],
    },
    TableFixture {
        name: "untyped",
        columns: &[("plain", None, false)],
    },
];

#[tokio::test]
async fn a_connected_catalog_publishes_its_scoped_projection_as_ingestion_change_sets() {
    let case = "an agent context mapping a GLUE_DATA_CATALOG connection scoped to a database";
    let wire = Wire::with_data_catalog();
    given_catalog(&wire, case).await;
    let connection = given_connection(&wire, case).await;
    let agent_context = given_active_agent_context(&wire, case, &connection.id).await;

    let published = poll_until_ingested(&wire, case, &agent_context).await;
    assert!(
        !published.is_empty(),
        "case {case:?}: expected the catalog sync to publish at least one \
         {DATA_SOURCE_INGESTION} change set, got none"
    );

    // Every published change set is the work of the connection that produced it, which
    // `GetChangeSet` reports as its `connectionArn`.
    for change_set_id in &published {
        let read: GetChangeSetOutput = wire
            .served(
                case,
                "GetChangeSet",
                GET_CHANGE_SET_INPUT_SCHEMA,
                &GetChangeSetInput {
                    agent_context_id: agent_context.clone(),
                    change_set_id: change_set_id.clone(),
                },
                200,
            )
            .await;
        assert_eq!(
            (
                read.generated_by.as_deref(),
                read.status.as_str(),
                read.connection_arn.as_deref()
            ),
            (
                Some(DATA_SOURCE_INGESTION),
                PUBLISHED,
                Some(expected_connection_arn(&connection.id).as_str())
            ),
            "case {case:?}: expected the sync's change set to name the activity, the \
             applied status and the connection that produced it, got {read:?}"
        );
    }

    let operations = ingested_operations(&wire, case, &agent_context, &published).await;
    assert_projects_the_scoped_tables(case, &operations, SCOPED_TABLES);

    // The scope selects one database, so nothing of the other one is projected.
    let other_table = glue_table_arn(OTHER_DATABASE, "unscoped");
    assert!(
        !operations.iter().any(|operation| {
            text_property(operation, "tableArn") == Some(other_table.clone())
        }),
        "case {case:?}: expected no node of the database the scope does not select, got \
         {operations:?}"
    );
}

#[tokio::test]
async fn a_table_the_catalog_gains_after_the_agent_context_is_active_is_ingested_too() {
    let case = "a table created in the scoped database after the agent context was ACTIVE";
    let wire = Wire::with_data_catalog();
    given_catalog(&wire, case).await;
    let connection = given_connection(&wire, case).await;
    let agent_context = given_active_agent_context(&wire, case, &connection.id).await;
    let first = poll_until_ingested(&wire, case, &agent_context).await;
    assert!(
        !first.is_empty(),
        "case {case:?}: the first sync must publish before a later catalog change is asked \
         about"
    );

    // The source is event-driven, so the catalog's own write is the event.
    let late = TableFixture {
        name: "arrived_late",
        columns: &[("late_id", Some("int"), false), ("part", Some("string"), true)],
    };
    given_table(&wire, case, SCOPED_DATABASE, &late).await;

    let started = Instant::now();
    let late_table = glue_table_arn(SCOPED_DATABASE, late.name);
    let mut operations = Vec::new();
    while started.elapsed() < DEADLINE {
        let published = poll_until_ingested(&wire, case, &agent_context).await;
        operations = ingested_operations(&wire, case, &agent_context, &published).await;
        if operations
            .iter()
            .any(|operation| text_property(operation, "tableArn") == Some(late_table.clone()))
        {
            break;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    assert_projects_the_scoped_tables(case, &operations, &[late]);
}

/// Require that `operations` carry the node of each table of `tables` and one
/// `HAS_COLUMN` edge per column it declares, each joining the table's node to a column
/// node carrying what the catalog records for that column.
fn assert_projects_the_scoped_tables(
    case: &str,
    operations: &[ChangeSetOperation],
    tables: &[TableFixture],
) {
    for table in tables {
        let table_arn = glue_table_arn(SCOPED_DATABASE, table.name);
        let table_node = expected_node_id("glueTable", &table_arn);
        let node = operations
            .iter()
            .find(|operation| {
                text_property(operation, "nodeType") == Some(NODE_TYPE_TABLE.to_string())
                    && text_property(operation, "tableArn") == Some(table_arn.clone())
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {NODE_TYPE_TABLE} node for {table_arn}, got \
                     {operations:?}"
                )
            });
        // The sync built the ID its own edges name as an endpoint, so the item it wrote
        // names the node rather than standing under a placeholder.
        assert_eq!(
            node_id_of(node),
            Some(table_node.clone()),
            "case {case:?}: expected the table node to be named by the ID the sync built, \
             got {node:?}"
        );

        let reached: Vec<String> = operations
            .iter()
            .filter_map(|operation| edge_to(operation, HAS_COLUMN, &table_node))
            .collect();
        let expected: Vec<String> = table
            .columns
            .iter()
            .map(|(column, _, _)| {
                expected_node_id("glueColumn", &format!("{table_arn}/{column}"))
            })
            .collect();
        assert_eq!(
            reached, expected,
            "case {case:?}: expected one {HAS_COLUMN} edge from {table_node} per column \
             {table_arn} declares, got {reached:?}"
        );

        for (column, data_type, partition_key) in table.columns {
            let node = operations
                .iter()
                .find(|operation| {
                    text_property(operation, "nodeType") == Some(NODE_TYPE_COLUMN.to_string())
                        && text_property(operation, "tableArn") == Some(table_arn.clone())
                        && text_property(operation, "columnName") == Some((*column).to_string())
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a {NODE_TYPE_COLUMN} node for \
                         {table_arn}.{column}, got {operations:?}"
                    )
                });
            assert_eq!(
                (
                    node_id_of(node),
                    text_property(node, "dataType"),
                    bool_property(node, "isPartitionKey"),
                    text_property(node, "tableNodeId"),
                ),
                (
                    Some(expected_node_id(
                        "glueColumn",
                        &format!("{table_arn}/{column}")
                    )),
                    data_type.map(str::to_string),
                    Some(*partition_key),
                    Some(table_node.clone()),
                ),
                "case {case:?}: expected the column node of {table_arn}.{column} to carry \
                 what the catalog records for it, got {node:?}"
            );
        }
    }
}

/// The ID a node of one AWS Glue resource carries, as a client reads it: the resource's
/// hierarchy level (`PathSegment`'s `glueDatabase`/`glueTable`), then its ARN
/// percent-encoded as one opaque segment — every character outside RFC 3986's unreserved
/// set written as its byte.
fn expected_node_id(level: &str, arn: &str) -> String {
    let encoded: String = arn
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect();
    format!("{level}:{encoded}")
}

/// The ARN of one table of this account's Data Catalog.
fn glue_table_arn(database: &str, table: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT}:table/{database}/{table}")
}

/// The node one item NAMES, when the item is a put of a node.
fn node_id_of(operation: &ChangeSetOperation) -> Option<String> {
    match operation {
        ChangeSetOperation::Put(PutOperation {
            entity: Some(Entity::nodeId(node)),
            ..
        }) => Some(node.clone()),
        _ => None,
    }
}

/// The text one property of an item carries, or `None` when the item is not a put, has no
/// such property, or carries a value of another of `AnyValue`'s types.
fn text_property(operation: &ChangeSetOperation, key: &str) -> Option<String> {
    match put_properties(operation)?.get(key) {
        Some(AnyValue::stringValue(text)) => Some(text.clone()),
        _ => None,
    }
}

/// The boolean one property of an item carries, by the same rule.
fn bool_property(operation: &ChangeSetOperation, key: &str) -> Option<bool> {
    match put_properties(operation)?.get(key) {
        Some(AnyValue::boolValue(value)) => Some(*value),
        _ => None,
    }
}

/// The properties of an item that is a put.
fn put_properties(operation: &ChangeSetOperation) -> Option<&HashMap<String, AnyValue>> {
    match operation {
        ChangeSetOperation::Put(PutOperation { properties, .. }) => Some(properties),
        _ => None,
    }
}

/// The node an item joins `from` to, when the item is a put of an edge of type
/// `edge_type` that starts at `from`.
fn edge_to(operation: &ChangeSetOperation, edge_type: &str, from: &str) -> Option<String> {
    let ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::edgeId(edge)),
        properties,
    }) = operation
    else {
        return None;
    };
    let carried = match properties.get("edgeType") {
        Some(AnyValue::stringValue(text)) => text.as_str(),
        _ => return None,
    };
    (carried == edge_type && edge.from == from).then(|| edge.to.clone())
}

/// The Data Catalog this account holds, written through Glue's own API: the scoped
/// database with its tables, and another database the connection's scope leaves out.
async fn given_catalog(wire: &Wire, case: &str) {
    for database in [SCOPED_DATABASE, OTHER_DATABASE] {
        wire.glue(
            case,
            "CreateDatabase",
            &json!({ "DatabaseInput": { "Name": database } }),
        )
        .await;
    }
    for table in SCOPED_TABLES {
        given_table(wire, case, SCOPED_DATABASE, table).await;
    }
    given_table(
        wire,
        case,
        OTHER_DATABASE,
        &TableFixture {
            name: "unscoped",
            columns: &[("id", Some("int"), false)],
        },
    )
    .await;
}

/// Register one catalog table, declaring its data columns and its partition keys as the
/// catalog records them.
async fn given_table(wire: &Wire, case: &str, database: &str, table: &TableFixture) {
    let column = |(name, data_type, _): &(&str, Option<&str>, bool)| match data_type {
        Some(data_type) => json!({ "Name": name, "Type": data_type }),
        None => json!({ "Name": name }),
    };
    let columns: Vec<Value> = table
        .columns
        .iter()
        .filter(|(_, _, partition_key)| !partition_key)
        .map(column)
        .collect();
    let partition_keys: Vec<Value> = table
        .columns
        .iter()
        .filter(|(_, _, partition_key)| *partition_key)
        .map(column)
        .collect();
    wire.glue(
        case,
        "CreateTable",
        &json!({
            "DatabaseName": database,
            "TableInput": {
                "Name": table.name,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": { "Columns": columns },
                "PartitionKeys": partition_keys,
            },
        }),
    )
    .await;
}

/// A connection over this account's Data Catalog whose scope selects one database.
async fn given_connection(wire: &Wire, case: &str) -> CreateConnectionOutput {
    let connection: CreateConnectionOutput = wire
        .served(
            case,
            "CreateConnection",
            CREATE_CONNECTION_INPUT_SCHEMA,
            &CreateConnectionInput {
                name: "ingest-catalog".to_string(),
                data_source: DataSourceReference {
                    r#type: "GLUE_DATA_CATALOG".to_string(),
                    location: DataSourceLocation {
                        arn: GLUE_CATALOG_ARN.to_string(),
                    },
                },
                scope: Some(DataSourceScope {
                    selectors: Some(vec![ResourceSelector {
                        path: vec![
                            PathSegment {
                                level: "glueCatalog".to_string(),
                                id: GLUE_CATALOG_ARN.to_string(),
                            },
                            PathSegment {
                                level: "glueDatabase".to_string(),
                                id: SCOPED_DATABASE.to_string(),
                            },
                        ],
                    }]),
                }),
                ingestion_config: IngestionConfig {
                    role_arn: INGESTION_ROLE_ARN.to_string(),
                },
                ..Default::default()
            },
            200,
        )
        .await;
    assert_eq!(
        connection.status, "ACTIVE",
        "case {case:?}: a published GLUE_DATA_CATALOG connection is returned ready, got \
         {:?}",
        connection.status
    );
    connection
}

/// An agent context mapping `connection_id`, polled until it reads ACTIVE: an ingestion
/// is published into an ACTIVE agent context.
async fn given_active_agent_context(wire: &Wire, case: &str, connection_id: &str) -> String {
    let created: CreateAgentContextOutput = wire
        .served(
            case,
            "CreateAgentContext",
            CREATE_AGENT_CONTEXT_INPUT_SCHEMA,
            &CreateAgentContextInput {
                name: Some("ingest-context".to_string()),
                connection_mappings: vec![mapping(connection_id)],
                ..Default::default()
            },
            200,
        )
        .await;
    let started = Instant::now();
    while started.elapsed() < DEADLINE {
        if wire.get_agent_context(case, &created.id).await.status == "ACTIVE" {
            return created.id;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    panic!("case {case:?}: the agent context never reached ACTIVE");
}

/// Poll `ListChangeSets` until the catalog sync has published, and return the ids of the
/// change sets it published.
async fn poll_until_ingested(wire: &Wire, case: &str, agent_context_id: &str) -> Vec<String> {
    let started = Instant::now();
    let mut published = Vec::new();
    while started.elapsed() < DEADLINE {
        let page: ListChangeSetsOutput = wire
            .served(
                case,
                "ListChangeSets",
                LIST_CHANGE_SETS_INPUT_SCHEMA,
                &ListChangeSetsInput {
                    agent_context_id: agent_context_id.to_string(),
                    status: PUBLISHED.to_string(),
                    generated_by: Some(DATA_SOURCE_INGESTION.to_string()),
                    ..Default::default()
                },
                200,
            )
            .await;
        published = page.items.iter().map(|item| item.id.clone()).collect();
        if !published.is_empty() {
            return published;
        }
        ::tokio::time::sleep(BETWEEN_LOOKS).await;
    }
    published
}

/// Every operation the change sets `published` hold, in the order each change set carries
/// them.
async fn ingested_operations(
    wire: &Wire,
    case: &str,
    agent_context_id: &str,
    published: &[String],
) -> Vec<ChangeSetOperation> {
    let mut operations = Vec::new();
    for change_set_id in published {
        let mut next_token = None;
        loop {
            let page: ListChangeSetOperationsOutput = wire
                .served(
                    case,
                    "ListChangeSetOperations",
                    LIST_CHANGE_SET_OPERATIONS_INPUT_SCHEMA,
                    &ListChangeSetOperationsInput {
                        agent_context_id: agent_context_id.to_string(),
                        change_set_id: change_set_id.clone(),
                        max_results: None,
                        next_token,
                    },
                    200,
                )
                .await;
            operations.extend(page.items);
            next_token = page.next_token;
            if next_token.is_none() {
                break;
            }
        }
    }
    operations
}
