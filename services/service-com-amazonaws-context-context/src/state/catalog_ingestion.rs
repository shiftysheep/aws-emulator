// SPDX-License-Identifier: CC0-1.0

//! The DATA SOURCE INGESTION of a connected AWS Glue Data Catalog: the change sets a
//! catalog sync publishes into an agent context, and the nodes and edges they write.
//!
//! `Activity.DATA_SOURCE_INGESTION` is "AWS Context ingested content from a connected
//! data source as a REPEATABLE PROJECTION of the source, such as an AWS Glue Data
//! Catalog sync", and `SyncSchedule` documents a `GLUE_DATA_CATALOG` source as
//! EVENT-DRIVEN — specifying a cadence for one is a `ValidationException` — so the sync
//! runs off the catalog's own changes rather than off a caller-supplied schedule and
//! rather than off a caller's call.
//!
//! That makes the projection a DERIVATION: what the connected catalog holds inside the
//! connection's `scope`, read from the service that OWNS that catalog, is what the
//! change sets carry. The store keeps only the digest of what each connection's last
//! sync published ([`StoredAgentContext::ingested_projections`]), so a sync is published
//! again exactly when the source's scoped metadata no longer matches what was ingested —
//! a table created after the agent context became ACTIVE included.
//!
//! WHEN it is published is the clock's: a sync falls due one span after the later of the
//! instant the catalog last changed and the instant the agent context became ACTIVE.
//! Both instants are already recorded, so the due instant is the same for every reader
//! and nothing is timed from whenever a read came along; the change set is materialised
//! by a read once that instant has passed, never slept for.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::{
    AnyValue, ChangeSetOperation, EdgeIdentifier, Entity, PathSegment, PutOperation,
};

/// The `Activity` a change set written by a connected source's own metadata sync
/// carries: `generatedBy`'s own doc — "A sync of a connected data source's own
/// metadata, such as an AWS Glue Data Catalog sync, carries `DATA_SOURCE_INGESTION`."
pub const ACTIVITY_DATA_SOURCE_INGESTION: &str = "DATA_SOURCE_INGESTION";

/// How long after the catalog change it projects a sync's change set falls due.
///
/// The span is the emulator's own choice — the model documents no duration for an
/// event-driven sync — and it is derived from instants the store already holds rather
/// than waited for, so no request ever blocks on it.
pub const CATALOG_SYNC_AFTER: Duration = STATUS_SETTLE_AFTER;

/// The hierarchy level an AWS Glue Data Catalog itself stands at in a connection's
/// scope, from `PathSegment`'s own doc for a `GLUE_DATA_CATALOG` connection.
pub const LEVEL_GLUE_CATALOG: &str = "glueCatalog";

/// The level a database stands at: `pathSegments`' doc names the native AWS Glue branch
/// as "`glueDatabase, glueTable`".
pub const LEVEL_GLUE_DATABASE: &str = "glueDatabase";

/// The level a table stands at, from that same branch.
pub const LEVEL_GLUE_TABLE: &str = "glueTable";

/// The level a COLUMN of a table stands at. The documented branch stops at the table, so
/// a column's node ID extends its table's: it is the one resource of the projection the
/// scope cannot select on its own.
pub const LEVEL_GLUE_COLUMN: &str = "glueColumn";

/// The level that names a SERVICE rather than a resource, from `PathSegment`'s doc: "In a
/// `GLUE_DATA_CATALOG` connection's scope, the level `glueService` names a service
/// instead of a resource."
pub const LEVEL_GLUE_SERVICE: &str = "glueService";

/// The one `glueService` id whose later levels are AWS Glue's own, from that doc's list:
/// "`GLUE` - AWS Glue databases and tables."
pub const GLUE_SERVICE_GLUE: &str = "GLUE";

/// The `nodeType` of a node projecting one AWS Glue database.
///
/// A node type is "up to 128 characters in one or more segments separated by `::`. Each
/// segment starts with an uppercase letter and contains only uppercase letters, digits,
/// and underscores" (`PutOperation`), which is the form of every type below.
pub const NODE_TYPE_DATABASE: &str = "AWS::CONTEXT::DATABASE";

/// The `nodeType` of a node projecting one AWS Glue table.
pub const NODE_TYPE_TABLE: &str = "AWS::CONTEXT::TABLE";

/// The `nodeType` of a node projecting one column of a table.
pub const NODE_TYPE_COLUMN: &str = "AWS::CONTEXT::COLUMN";

/// The `edgeType` joining a database node to a table it holds.
pub const EDGE_TYPE_HAS_TABLE: &str = "HAS_TABLE";

/// The `edgeType` joining a table node to one of its columns, as `PutOperation`'s own
/// example of a well-formed edge type writes it (`HAS_COLUMN`).
pub const EDGE_TYPE_HAS_COLUMN: &str = "HAS_COLUMN";

/// The property carrying the ARN of the database a node projects.
pub const PROPERTY_DATABASE_ARN: &str = "databaseArn";

/// The property carrying the name of the database a table stands in.
pub const PROPERTY_DATABASE_NAME: &str = "databaseName";

/// The property carrying the ID of the database node a table hangs under.
pub const PROPERTY_DATABASE_NODE_ID: &str = "databaseNodeId";

/// The property carrying the ARN of the table a node projects, or that a column belongs
/// to.
pub const PROPERTY_TABLE_ARN: &str = "tableArn";

/// The property carrying the ID of the table node a column hangs under.
pub const PROPERTY_TABLE_NODE_ID: &str = "tableNodeId";

/// The property carrying a column's name as the catalog records it.
pub const PROPERTY_COLUMN_NAME: &str = "columnName";

/// The property carrying the type the Data Catalog records for a column.
pub const PROPERTY_DATA_TYPE: &str = "dataType";

/// The property saying whether a column is one of its table's partition keys.
pub const PROPERTY_PARTITION_KEY: &str = "isPartitionKey";

/// The property carrying the ARNs of every connection of this agent context that reaches
/// the resource a node projects — the member that makes "several connections reach the
/// same AWS Glue Data Catalog table" readable off the graph.
pub const PROPERTY_CONNECTION_ARNS: &str = "connectionArns";

/// How many operations ONE change set carries: `ChangeSetOperationList`'s own
/// `@length(max: 1000)`, which is also what `items` is bounded by on the read that pages
/// them back. A projection larger than this is published as several change sets, which is
/// what `ListChangeSets` reports "one or more" of.
pub const MAX_OPERATIONS_PER_CHANGE_SET: usize = 1_000;

/// How many databases one connection's projection reads out of the catalog.
///
/// The emulator's OWN ceiling, like every other bound this store keeps: the projection is
/// held in this process's memory while it is written, so a catalog grown past this is
/// projected in part rather than allowed to grow the store without bound.
pub const MAX_INGESTED_DATABASES: usize = 100;

/// How many tables one connection's projection reads, for the same reason.
pub const MAX_INGESTED_TABLES: usize = 500;

/// How many columns one connection's projection reads, for the same reason.
pub const MAX_INGESTED_COLUMNS: usize = 2_000;

/// How many of an agent context's mapped connections one pass reads a catalog for:
/// `ConnectionMappingList`'s own `@length(max: 20)`, which is how many sources one agent
/// context can map at all.
pub const MAX_MAPPED_CONNECTIONS_READ: usize = 20;

/// How many operations ONE pass writes, across every source the agent context it settles
/// maps.
///
/// The emulator's OWN ceiling, and the bound on the work one REQUEST can trigger: a read
/// settles one agent context, and a sync whose projection does not fit in what is left of
/// this budget stays outstanding — it is still due, so the next pass publishes it. Twice
/// what one source's projection can reach, so a source is never too large to be published
/// at all.
pub const MAX_INGESTED_OPERATIONS_PER_PASS: usize = 2
    * (MAX_INGESTED_DATABASES + 2 * MAX_INGESTED_TABLES + 2 * MAX_INGESTED_COLUMNS);

/// What one connected AWS Glue Data Catalog is read for: where the catalog lives, and
/// which of its databases and tables the connection's `scope` selects.
#[derive(Debug, Clone)]
pub struct CatalogScope {
    /// The ARN of the connection whose data source this is, which is also how an agent
    /// context's `connectionMappings` name it once resolved.
    pub connection_arn: String,
    /// The Region the catalog is addressed in, from the data source's own ARN.
    pub region: String,
    /// The `CatalogId` the Data Catalog is held under, which is the account segment of
    /// that ARN.
    pub catalog_id: String,
    /// The selectors the scope carries, or EMPTY for the whole data source:
    /// `DataSourceScope` — "If you omit it or the list is empty, the connection ingests
    /// the whole data source."
    pub selections: Vec<CatalogSelection>,
}

/// One selector of a scope, read along the native AWS Glue branch: the database it names
/// and, where it reaches that far, the one table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogSelection {
    /// The `glueDatabase` segment's id, or `None` when the selector stops above it.
    pub database: Option<String>,
    /// The `glueTable` segment's id, or `None` when the selector stops above it.
    pub table: Option<String>,
}

impl CatalogSelection {
    /// Whether this selector admits the database stored under the folded name
    /// `database`: a selector that names none selects every database under it.
    fn admits_database(&self, database: &str) -> bool {
        self.database
            .as_deref()
            .is_none_or(|named| folded(named) == database)
    }

    /// Whether it admits the table stored under the folded name `table`, by the same
    /// rule.
    fn admits_table(&self, table: &str) -> bool {
        self.table
            .as_deref()
            .is_none_or(|named| folded(named) == table)
    }
}

impl CatalogScope {
    /// Whether the scope selects the database stored under the folded name `database`.
    pub fn selects_database(&self, database: &str) -> bool {
        self.selections.is_empty()
            || self
                .selections
                .iter()
                .any(|selection| selection.admits_database(database))
    }

    /// Whether the scope selects the table stored under the folded name `table` of that
    /// database.
    pub fn selects_table(&self, database: &str, table: &str) -> bool {
        self.selections.is_empty()
            || self.selections.iter().any(|selection| {
                selection.admits_database(database) && selection.admits_table(table)
            })
    }
}

/// What one ingestion pass read out of the Data Catalog, keyed by the ARN of the
/// connection whose scope reached it.
pub type ReadCatalog = BTreeMap<String, Vec<ReadDatabase>>;

/// One scoped database as the projection reads it.
#[derive(Debug, Clone)]
pub struct ReadDatabase {
    pub arn: String,
    /// The name the catalog holds it under.
    pub name: String,
    pub tables: Vec<ReadTable>,
    /// The instant the catalog wrote this database, which is one of the source changes a
    /// sync is timed from.
    pub changed_at: SystemTime,
}

/// One scoped table as the projection reads it.
#[derive(Debug, Clone)]
pub struct ReadTable {
    pub arn: String,
    pub name: String,
    pub columns: Vec<ReadColumn>,
    /// The instant the catalog last wrote this table — the EVENT an event-driven sync
    /// answers.
    pub changed_at: SystemTime,
}

/// One column of a scoped table as the projection reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadColumn {
    pub name: String,
    /// The type the Data Catalog records for the column, or `None` when it records none.
    pub data_type: Option<String>,
    /// Whether the column is one of the table's partition keys.
    pub partition_key: bool,
}

impl StoredChangeSet {
    /// A change set a connected source's own metadata sync has just published.
    ///
    /// `due` is the instant the sync fell due, which is when the content landed: the
    /// change set is created and applied at that instant rather than at the instant a
    /// read materialised it. A sync's content is readable by every reader of the agent
    /// context, which `AccessControl.NO_ACL` is.
    ///
    /// `held_for_review` is the agent context's own curation decision — a policy "decides
    /// whether a change to an agent context is held for review as curation proposals
    /// instead of applied automatically" — so a held sync stands PENDING, waiting for its
    /// curator rather than for the clock, and an unheld one is already PUBLISHED.
    pub fn ingested(
        id: &str,
        agent_context_id: &str,
        connection_arn: &str,
        operations: Vec<ChangeSetOperation>,
        held_for_review: bool,
        due: SystemTime,
        seq: u64,
    ) -> Self {
        Self {
            id: id.to_string(),
            agent_context_id: agent_context_id.to_string(),
            status: if held_for_review {
                CHANGE_SET_STATUS_PENDING.to_string()
            } else {
                CHANGE_SET_STATUS_PUBLISHED.to_string()
            },
            access_control: ACCESS_CONTROL_NO_ACL.to_string(),
            generated_by: Some(ACTIVITY_DATA_SOURCE_INGESTION.to_string()),
            // "The ARN of the connection that produced this change set."
            connection_arn: Some(connection_arn.to_string()),
            version: FIRST_CHANGE_SET_VERSION,
            operations,
            created_at: due,
            updated_at: due,
            // Nothing is owed: a PUBLISHED change set stands in a status
            // `ChangeSetStatus` calls final, and a PENDING one moves "when the proposal
            // is decided", which is a curator's call rather than the clock's.
            applies_at: None,
            seq,
        }
    }
}

/// Materialise the data-source ingestions of ONE agent context that the clock has
/// already made due, reading each connected AWS Glue Data Catalog from the service that
/// owns it.
///
/// `identifier` is the agent context the request addresses, which is the only one a read
/// settles: the work one request can trigger is then bounded by that agent context's own
/// `connectionMappings` (at most [`MAX_MAPPED_CONNECTIONS_READ`]) rather than by how many
/// agent contexts the account holds.
///
/// Three steps, each holding ONE guard: the store says which catalogs that agent
/// context's connections reach, the catalog is read under its own guard, and the store is
/// then settled against what was read. Nothing of the Data Catalog is kept here — a second
/// copy could disagree with Glue's own reads — and no guard is held while another is
/// taken.
pub fn settle_catalog_ingestions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<ComAmazonawsContextContextState>,
    identifier: &str,
    now: SystemTime,
) {
    let scopes = state.lock().catalog_ingestion_scopes(identifier, now);
    if scopes.is_empty() {
        return;
    }
    let read = read_scoped_catalog(engine, &scopes);
    state
        .lock()
        .settle_data_source_ingestions(identifier, now, &read);
}

/// Everything `scopes` reaches in the Data Catalog, keyed by connection ARN.
///
/// An engine that holds no Data Catalog at all reaches no table, which is an empty read
/// rather than a failure: a connection whose source holds nothing projects nothing.
pub fn read_scoped_catalog<Eng: Send + Sync + 'static>(
    engine: &Eng,
    scopes: &[CatalogScope],
) -> ReadCatalog {
    let Some(catalog) = ::service_com_amazonaws_glue_awsglue::state::service_state(engine) else {
        return ReadCatalog::new();
    };
    let store = catalog.lock();
    scopes
        .iter()
        .map(|scope| (scope.connection_arn.clone(), scoped_databases(&store, scope)))
        .collect()
}

/// The databases, tables and columns one scope reaches, in the catalog's own order.
fn scoped_databases(
    store: &::service_com_amazonaws_glue_awsglue::state::ComAmazonawsGlueAwsglueState,
    scope: &CatalogScope,
) -> Vec<ReadDatabase> {
    let Some(catalog) = store.catalogs.get(&scope.catalog_id) else {
        return Vec::new();
    };
    let mut databases = Vec::new();
    let mut tables_read = 0usize;
    let mut columns_read = 0usize;
    for database in catalog.databases_ordered(&scope.region) {
        if databases.len() >= MAX_INGESTED_DATABASES {
            break;
        }
        if !scope.selects_database(&database.name) {
            continue;
        }
        let mut tables = Vec::new();
        for table in database.tables_ordered() {
            if tables_read >= MAX_INGESTED_TABLES || columns_read >= MAX_INGESTED_COLUMNS {
                break;
            }
            if !scope.selects_table(&database.name, &table.name) {
                continue;
            }
            let columns = table_columns(table);
            tables_read += 1;
            columns_read += columns.len();
            tables.push(ReadTable {
                arn: ::service_com_amazonaws_glue_awsglue::state::table_arn(
                    &scope.region,
                    &scope.catalog_id,
                    &database.name,
                    &table.name,
                ),
                name: table.name.clone(),
                columns,
                changed_at: table.update_time,
            });
        }
        databases.push(ReadDatabase {
            arn: ::service_com_amazonaws_glue_awsglue::state::database_arn(
                &scope.region,
                &scope.catalog_id,
                &database.name,
            ),
            name: database.name.clone(),
            tables,
            changed_at: database.create_time,
        });
    }
    databases
}

/// The columns one catalog table declares: the data columns its storage descriptor
/// carries, then its partition keys — "a slice of table data" is addressed by those, so
/// they are columns of the table that the projection marks as such.
fn table_columns(
    table: &::service_com_amazonaws_glue_awsglue::state::TableEntry,
) -> Vec<ReadColumn> {
    let data_columns = table
        .storage_descriptor
        .as_ref()
        .and_then(|storage| storage.columns.as_ref())
        .into_iter()
        .flatten()
        .map(|column| (column, false));
    let partition_keys = table
        .partition_keys
        .as_ref()
        .into_iter()
        .flatten()
        .map(|column| (column, true));
    data_columns
        .chain(partition_keys)
        .take(MAX_INGESTED_COLUMNS)
        .map(|(column, partition_key)| ReadColumn {
            name: column.name.clone(),
            data_type: column
                .r#type
                .clone()
                .filter(|recorded| !recorded.is_empty()),
            partition_key,
        })
        .collect()
}

impl ComAmazonawsContextContextState {
    /// The connected AWS Glue Data Catalogs the agent context `identifier` addresses
    /// ingests from, as the scopes one ingestion pass reads them under.
    ///
    /// ONE agent context's, because an ingestion is published INTO an agent context and a
    /// read settles only the agent context it addresses: what a request reads out of the
    /// Data Catalog is bounded by that agent context's own `connectionMappings`, which
    /// `ConnectionMappingList` bounds at [`MAX_MAPPED_CONNECTIONS_READ`].
    ///
    /// A connection is read only while it is ACTIVE — `connectionMappings` requires each
    /// mapped connection to "exist, be owned by your account, and be ACTIVE" — and only
    /// for an agent context that reads ACTIVE at `now`, because that is what an ingestion
    /// is owed to. Asking whether it does leaves the record for its own reader to settle.
    pub fn catalog_ingestion_scopes(&self, identifier: &str, now: SystemTime) -> Vec<CatalogScope> {
        let Some(context) = self.agent_contexts.get(agent_context_id_of(identifier)) else {
            return Vec::new();
        };
        if !context.is_active_at(now) {
            return Vec::new();
        }
        let mut scopes: Vec<CatalogScope> = Vec::new();
        for mapping in &context.connection_mappings {
            if scopes.len() >= MAX_MAPPED_CONNECTIONS_READ {
                break;
            }
            let mapped = mapping.connection_id.as_str();
            if scopes.iter().any(|scope| scope.connection_arn == mapped) {
                continue;
            }
            let Some(connection) = self.connection(mapped) else {
                continue;
            };
            if let Some(scope) = catalog_scope(connection) {
                scopes.push(scope);
            }
        }
        scopes
    }

    /// Materialise the ingestions of the agent context `identifier` addresses that the
    /// clock has already made due, against `read`.
    ///
    /// The activation that agent context was owed is materialised first — the same write
    /// every read of the record performs — because an ingestion is owed to an ACTIVE
    /// agent context and is timed from the instant it became one.
    pub fn settle_data_source_ingestions(
        &mut self,
        identifier: &str,
        now: SystemTime,
        read: &ReadCatalog,
    ) {
        let Some(agent_context_id) = self
            .settled_agent_context(identifier, now)
            .filter(|context| context.status == STATUS_ACTIVE)
            .map(|context| context.id.clone())
        else {
            return;
        };
        self.publish_due_ingestions(&agent_context_id, now, read);
    }

    /// The due syncs of ONE agent context: for each connected source whose scoped
    /// metadata no longer matches what its last sync published, the change sets writing
    /// the projection of that source.
    ///
    /// Nothing is BUILT before both short-circuits are passed: a source whose watermark
    /// is the one its last sync projected, and a sync the clock has not made due yet, are
    /// both answered off values the read already carries, so a request served in the
    /// steady state does no projection work at all.
    fn publish_due_ingestions(
        &mut self,
        agent_context_id: &str,
        now: SystemTime,
        read: &ReadCatalog,
    ) {
        let Some(context) = self.agent_contexts.get(agent_context_id) else {
            return;
        };
        let Some(active_since) = context.active_since else {
            return;
        };
        let mut connections: Vec<String> = Vec::new();
        for mapping in &context.connection_mappings {
            let arn = mapping.connection_id.clone();
            if read.contains_key(&arn) && !connections.contains(&arn) {
                connections.push(arn);
            }
        }
        if connections.is_empty() {
            return;
        }
        let held_for_review = self.change_is_held_for_review(agent_context_id);
        // What ONE pass may write, so the work a request triggers is bounded by this
        // budget rather than by the number of sources the agent context maps. A sync left
        // unpublished is still due, and the next pass publishes it.
        let mut budget = MAX_INGESTED_OPERATIONS_PER_PASS;
        for connection_arn in &connections {
            let databases = read.get(connection_arn).map(Vec::as_slice).unwrap_or(&[]);
            let watermark = source_watermark(databases, &connections);
            let ingested = self
                .agent_contexts
                .get(agent_context_id)
                .and_then(|context| context.ingested_watermarks.get(connection_arn))
                .cloned();
            if ingested.as_deref() == Some(watermark.as_str()) {
                continue;
            }
            let due = sync_due_at(databases, active_since);
            if now < due {
                continue;
            }
            let operations =
                ingestion_operations(databases, &reaching_connections(&connections, read));
            if operations.is_empty() || operations.len() > budget {
                continue;
            }
            budget -= operations.len();
            if !self.publish_ingestion(
                agent_context_id,
                connection_arn,
                operations,
                held_for_review,
                due,
            ) {
                continue;
            }
            if let Some(context) = self.agent_contexts.get_mut(agent_context_id) {
                context
                    .ingested_watermarks
                    .insert(connection_arn.clone(), watermark);
            }
        }
    }

    /// Write `operations` as the change sets one sync published, or answer `false` when
    /// the agent context has no room left for them — in which case the sync stays
    /// outstanding and is published once it has.
    fn publish_ingestion(
        &mut self,
        agent_context_id: &str,
        connection_arn: &str,
        operations: Vec<ChangeSetOperation>,
        held_for_review: bool,
        due: SystemTime,
    ) -> bool {
        let chunks = operations.chunks(MAX_OPERATIONS_PER_CHANGE_SET);
        let room = MAX_CHANGE_SETS_PER_AGENT_CONTEXT
            .saturating_sub(self.change_set_count_of(agent_context_id));
        if chunks.len() > room {
            return false;
        }
        for chunk in operations.chunks(MAX_OPERATIONS_PER_CHANGE_SET) {
            let id = self.mint_change_set_id();
            let seq = self.next_seq();
            self.change_sets.insert(
                id.clone(),
                StoredChangeSet::ingested(
                    &id,
                    agent_context_id,
                    connection_arn,
                    chunk.to_vec(),
                    held_for_review,
                    due,
                    seq,
                ),
            );
        }
        true
    }
}

/// The scope one stored connection is read under, or `None` when nothing of an AWS Glue
/// Data Catalog is reached through it.
///
/// A source of another `ConnectionType` is not a Data Catalog, and a connection that has
/// not reached ACTIVE is not one an agent context ingests from.
fn catalog_scope(connection: &StoredConnection) -> Option<CatalogScope> {
    if connection.data_source.r#type != CONNECTION_TYPE_GLUE_DATA_CATALOG
        || connection.status != STATUS_ACTIVE
    {
        return None;
    }
    let (region, catalog_id) = catalog_address(&connection.data_source.location.arn)?;
    let selectors = connection
        .scope
        .as_ref()
        .and_then(|scope| scope.selectors.as_ref());
    let mut selections = Vec::new();
    let mut selected = false;
    for selector in selectors.into_iter().flatten() {
        selected = true;
        // A selector along another service's branch names no AWS Glue database, so it
        // reaches nothing this projection writes.
        if let Some(selection) = glue_selection(&selector.path) {
            selections.push(selection);
        }
    }
    // A scope that named only other services' resources selects no Glue database; it is
    // not the absent scope that "ingests the whole data source".
    if selected && selections.is_empty() {
        return None;
    }
    Some(CatalogScope {
        connection_arn: connection.arn.clone(),
        region,
        catalog_id,
        selections,
    })
}

/// The Region and the `CatalogId` a `GLUE_DATA_CATALOG` data source's location names, or
/// `None` for a location that is not an AWS Glue Data Catalog ARN.
///
/// `dataSource.location` is "Where the data source lives … an AWS Glue Data Catalog ARN
/// (`:catalog` or `:catalog/<path>`)", and a Data Catalog is held under the id of the
/// account that owns it, which is the ARN's account segment. The ARN is read through the
/// workspace's ONE parse of a resource ARN, so this service cannot disagree with any
/// other about what an ARN is.
fn catalog_address(arn: &str) -> Option<(String, String)> {
    let parsed = ::service_common::arn::parse(arn)?;
    if parsed.vendor != "glue" {
        return None;
    }
    let resource = parsed.resource;
    if resource != "catalog" && !resource.starts_with("catalog/") {
        return None;
    }
    Some((parsed.region.to_string(), parsed.account.to_string()))
}

/// The database and table one selector names along the native AWS Glue branch, or `None`
/// when the selector names another service's resources.
fn glue_selection(path: &[PathSegment]) -> Option<CatalogSelection> {
    let mut selection = CatalogSelection::default();
    for segment in path {
        match segment.level.as_str() {
            // The catalog itself is where the connection's data source already points.
            LEVEL_GLUE_CATALOG => {}
            LEVEL_GLUE_DATABASE => selection.database = Some(segment.id.clone()),
            LEVEL_GLUE_TABLE => selection.table = Some(segment.id.clone()),
            // "Every later segment of the selector must name a level of that service",
            // so a selector that names another service reaches no AWS Glue database.
            LEVEL_GLUE_SERVICE if segment.id == GLUE_SERVICE_GLUE => {}
            _ => return None,
        }
    }
    Some(selection)
}

/// The folded form of a name the catalog holds under one: `DatabaseInput$Name` and
/// `TableInput$Name` are documented as case-folded, and the catalog's own reads resolve a
/// name through that fold, so a scope's id is compared the same way.
fn folded(name: &str) -> String {
    ::service_com_amazonaws_glue_awsglue::state::fold_name(name)
}

/// Which of `connections` reach each database and table of the read, keyed by the
/// resource's ARN.
///
/// A node of the graph is ONE node however many connections project it, so the node a
/// sync writes carries every connection of the agent context that reaches it rather than
/// only the one whose change set wrote it.
fn reaching_connections(connections: &[String], read: &ReadCatalog) -> BTreeMap<String, Vec<String>> {
    let mut reaching: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for connection_arn in connections {
        for database in read.get(connection_arn).into_iter().flatten() {
            reaching
                .entry(database.arn.clone())
                .or_default()
                .push(connection_arn.clone());
            for table in &database.tables {
                reaching
                    .entry(table.arn.clone())
                    .or_default()
                    .push(connection_arn.clone());
            }
        }
    }
    reaching
}

/// When the sync projecting `databases` fell due: one span after the later of the last
/// change to the source and the instant the agent context became ACTIVE.
///
/// Both instants are already on the store, so the answer does not depend on when it is
/// asked — a sync of a table created after the agent context became ACTIVE falls due one
/// span after the catalog wrote that table.
fn sync_due_at(databases: &[ReadDatabase], active_since: SystemTime) -> SystemTime {
    let changed_at = databases
        .iter()
        .flat_map(|database| {
            std::iter::once(database.changed_at)
                .chain(database.tables.iter().map(|table| table.changed_at))
        })
        .max()
        .unwrap_or(active_since);
    changed_at.max(active_since) + CATALOG_SYNC_AFTER
}

/// The projection of `databases` as the operations one sync writes: the node of each
/// database, of each of its tables and of each of their columns, with the edges that join
/// them.
fn ingestion_operations(
    databases: &[ReadDatabase],
    reaching: &BTreeMap<String, Vec<String>>,
) -> Vec<ChangeSetOperation> {
    let mut operations = Vec::new();
    for database in databases {
        let database_node = node_id(LEVEL_GLUE_DATABASE, &database.arn);
        operations.push(node_put(
            &database_node,
            database_properties(database, reaching),
        ));
        for table in &database.tables {
            let table_node = node_id(LEVEL_GLUE_TABLE, &table.arn);
            operations.push(node_put(
                &table_node,
                table_properties(database, &database_node, table, reaching),
            ));
            operations.push(edge_put(&database_node, &table_node, EDGE_TYPE_HAS_TABLE));
            for column in &table.columns {
                let column_node = column_node_id(&table.arn, &column.name);
                operations.push(node_put(
                    &column_node,
                    column_properties(table, &table_node, column, reaching),
                ));
                operations.push(edge_put(&table_node, &column_node, EDGE_TYPE_HAS_COLUMN));
            }
        }
    }
    operations
}

/// The properties of a database's node.
fn database_properties(
    database: &ReadDatabase,
    reaching: &BTreeMap<String, Vec<String>>,
) -> HashMap<String, AnyValue> {
    HashMap::from([
        (NODE_TYPE_PROPERTY.to_string(), text(NODE_TYPE_DATABASE)),
        (NODE_NAME_PROPERTY.to_string(), text(&database.name)),
        (PROPERTY_DATABASE_ARN.to_string(), text(&database.arn)),
        (
            PROPERTY_CONNECTION_ARNS.to_string(),
            connection_arns(reaching, &database.arn),
        ),
    ])
}

/// The properties of a table's node.
fn table_properties(
    database: &ReadDatabase,
    database_node: &str,
    table: &ReadTable,
    reaching: &BTreeMap<String, Vec<String>>,
) -> HashMap<String, AnyValue> {
    HashMap::from([
        (NODE_TYPE_PROPERTY.to_string(), text(NODE_TYPE_TABLE)),
        (NODE_NAME_PROPERTY.to_string(), text(&table.name)),
        (PROPERTY_TABLE_ARN.to_string(), text(&table.arn)),
        (PROPERTY_DATABASE_NAME.to_string(), text(&database.name)),
        (PROPERTY_DATABASE_NODE_ID.to_string(), text(database_node)),
        (
            PROPERTY_CONNECTION_ARNS.to_string(),
            connection_arns(reaching, &table.arn),
        ),
    ])
}

/// The properties of a column's node.
fn column_properties(
    table: &ReadTable,
    table_node: &str,
    column: &ReadColumn,
    reaching: &BTreeMap<String, Vec<String>>,
) -> HashMap<String, AnyValue> {
    let mut properties = HashMap::from([
        (NODE_TYPE_PROPERTY.to_string(), text(NODE_TYPE_COLUMN)),
        (NODE_NAME_PROPERTY.to_string(), text(&column.name)),
        (PROPERTY_COLUMN_NAME.to_string(), text(&column.name)),
        (
            PROPERTY_PARTITION_KEY.to_string(),
            AnyValue::boolValue(column.partition_key),
        ),
        (PROPERTY_TABLE_NODE_ID.to_string(), text(table_node)),
        (PROPERTY_TABLE_ARN.to_string(), text(&table.arn)),
        (
            PROPERTY_CONNECTION_ARNS.to_string(),
            connection_arns(reaching, &table.arn),
        ),
    ]);
    // A column the catalog records no type for carries none: the property reports what
    // the Data Catalog holds rather than a type this service picked.
    if let Some(data_type) = &column.data_type {
        properties.insert(PROPERTY_DATA_TYPE.to_string(), text(data_type));
    }
    properties
}

/// The connections reaching `arn`, as the property carrying them.
fn connection_arns(reaching: &BTreeMap<String, Vec<String>>, arn: &str) -> AnyValue {
    AnyValue::stringListValue(reaching.get(arn).cloned().unwrap_or_default())
}

/// One property value carrying text.
fn text(value: &str) -> AnyValue {
    AnyValue::stringValue(value.to_string())
}

/// A put of a node, naming the node it writes.
///
/// "A node needs no `entity`, and AWS Context builds a node's ID from its `nodeType` and
/// identity properties" — which is what [`node_id`] is. The ID the sync built is written
/// on the item because the edges of the same sync "name[] its endpoints by these built
/// IDs": an item reporting no ID at all would leave an endpoint of its own edges
/// unreadable.
fn node_put(node: &str, properties: HashMap<String, AnyValue>) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::nodeId(node.to_string())),
        properties,
    })
}

/// A put of an edge: "An edge names its endpoints in `entity.edgeId` and its type in
/// `properties.edgeType`."
fn edge_put(from: &str, to: &str, edge_type: &str) -> ChangeSetOperation {
    ChangeSetOperation::Put(PutOperation {
        entity: Some(Entity::edgeId(EdgeIdentifier {
            from: from.to_string(),
            to: to.to_string(),
        })),
        properties: HashMap::from([(EDGE_TYPE_PROPERTY.to_string(), text(edge_type))]),
    })
}

/// The ID of the node projecting one AWS Glue resource: the hierarchy LEVEL the resource
/// stands at, then the resource's own ARN.
///
/// The level is what a connection's scope names the resource by (`PathSegment`), and the
/// ARN is what identifies the one resource, so the ID is readable by a caller that holds
/// either. It is percent-encoded, so every node ID is a value of `GenericNodeId`
/// whatever the resource is named.
pub fn node_id(level: &str, arn: &str) -> String {
    format!("{level}:{}", encoded(arn))
}

/// The ID of the node projecting one column, which stands under its table's: the table's
/// ARN and the column's name identify the column, as the catalog addresses one.
pub fn column_node_id(table_arn: &str, column: &str) -> String {
    format!(
        "{LEVEL_GLUE_COLUMN}:{}",
        encoded(&format!("{table_arn}/{column}"))
    )
}

/// The characters a node ID carries as they stand: RFC 3986's unreserved set, and nothing
/// else — so a resource's ARN travels in an ID as ONE opaque, URL-safe segment, whatever
/// characters the resource is named with.
const NODE_ID_UNRESERVED: ::percent_encoding::AsciiSet = ::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// `text` percent-encoded for a node ID.
fn encoded(text: &str) -> String {
    ::percent_encoding::utf8_percent_encode(text, &NODE_ID_UNRESERVED).to_string()
}

/// The WATERMARK of the source one sync projected: what a later pass compares the
/// source's scoped metadata against without building the projection at all.
///
/// It moves exactly when the projection would: the catalog stamps every write to a table
/// (`TableEntry::update_time`), so a changed table, column or type moves the instant; the
/// counts move when a database, table or column is added or dropped; and the reaching
/// connections are in it because every node the sync writes carries them.
fn source_watermark(databases: &[ReadDatabase], connections: &[String]) -> String {
    let changed = databases
        .iter()
        .flat_map(|database| {
            std::iter::once(database.changed_at)
                .chain(database.tables.iter().map(|table| table.changed_at))
        })
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tables: usize = databases.iter().map(|database| database.tables.len()).sum();
    let columns: usize = databases
        .iter()
        .flat_map(|database| database.tables.iter())
        .map(|table| table.columns.len())
        .sum();
    format!(
        "{changed}|{}|{tables}|{columns}|{}",
        databases.len(),
        connections.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        DataSourceLocation, DataSourceReference, IngestionConfig, ResourceSelector,
    };

    /// The Region and account every fixture below stands in.
    const REGION: &str = "us-west-2";
    const CATALOG: &str = "arn:aws:glue:us-west-2:000000000000:catalog";

    /// A stored `GLUE_DATA_CATALOG` connection over `CATALOG`, scoped by `selectors`.
    fn connection(selectors: Option<Vec<ResourceSelector>>) -> StoredConnection {
        StoredConnection {
            id: "conn-00000000000000000000000000000001".to_string(),
            arn: connection_arn(REGION, "conn-00000000000000000000000000000001"),
            name: "catalog".to_string(),
            data_source: DataSourceReference {
                r#type: CONNECTION_TYPE_GLUE_DATA_CATALOG.to_string(),
                location: DataSourceLocation {
                    arn: CATALOG.to_string(),
                },
            },
            scope: selectors.map(|selectors| DataSourceScope {
                selectors: Some(selectors),
            }),
            access_config: None,
            sync_schedule: None,
            ingestion_config: IngestionConfig {
                role_arn: "arn:aws:iam::000000000000:role/Ingestion".to_string(),
            },
            glue_connection_mappings: Vec::new(),
            status: STATUS_ACTIVE.to_string(),
            sub_status: None,
            settles_at: None,
            failure: None,
            acknowledgements: Vec::new(),
            tags: BTreeMap::new(),
            created_at: SystemTime::UNIX_EPOCH,
            updated_at: SystemTime::UNIX_EPOCH,
            deletion_due: None,
            seq: 1,
        }
    }

    /// One selector over the segments `(level, id)`.
    fn selector(segments: &[(&str, &str)]) -> ResourceSelector {
        ResourceSelector {
            path: segments
                .iter()
                .map(|(level, id)| PathSegment {
                    level: (*level).to_string(),
                    id: (*id).to_string(),
                })
                .collect(),
        }
    }

    /// One row of the scope table: the case, the selectors the connection's scope
    /// carries, and the `(database, table, selected)` expectations over them.
    type ScopeCase<'a> = (
        &'a str,
        Option<Vec<ResourceSelector>>,
        &'a [(&'a str, &'a str, bool)],
    );

    /// A scope selects exactly the catalog resources its selectors name, whatever form
    /// the selectors take — and a selector along another service's branch selects none of
    /// AWS Glue's own.
    ///
    /// The levels are `PathSegment`'s own: `glueCatalog`, the native branch
    /// `glueDatabase, glueTable`, and `glueService`, whose `GLUE` id is "AWS Glue
    /// databases and tables".
    #[test]
    fn a_scope_selects_the_catalog_resources_its_selectors_name() {
        let cases: &[ScopeCase<'_>] = &[
            (
                "no scope at all ingests the whole data source",
                None,
                &[("sales", "orders", true), ("other", "items", true)],
            ),
            (
                "a selector naming one database",
                Some(vec![selector(&[
                    (LEVEL_GLUE_CATALOG, CATALOG),
                    (LEVEL_GLUE_DATABASE, "sales"),
                ])]),
                &[("sales", "orders", true), ("other", "items", false)],
            ),
            (
                "a selector naming one table",
                Some(vec![selector(&[
                    (LEVEL_GLUE_DATABASE, "sales"),
                    (LEVEL_GLUE_TABLE, "orders"),
                ])]),
                &[("sales", "orders", true), ("sales", "items", false)],
            ),
            (
                "two selectors naming two databases",
                Some(vec![
                    selector(&[(LEVEL_GLUE_DATABASE, "sales")]),
                    selector(&[(LEVEL_GLUE_DATABASE, "other")]),
                ]),
                &[
                    ("sales", "orders", true),
                    ("other", "items", true),
                    ("third", "rows", false),
                ],
            ),
            (
                "a selector naming the service whose resources are AWS Glue's own",
                Some(vec![selector(&[
                    (LEVEL_GLUE_CATALOG, CATALOG),
                    (LEVEL_GLUE_SERVICE, GLUE_SERVICE_GLUE),
                ])]),
                &[("sales", "orders", true)],
            ),
            (
                "an id the catalog folded to another case",
                Some(vec![selector(&[(LEVEL_GLUE_DATABASE, "SALES")])]),
                &[("sales", "orders", true), ("other", "items", false)],
            ),
        ];

        for (case, selectors, expectations) in cases {
            let scope = catalog_scope(&connection(selectors.clone()))
                .unwrap_or_else(|| panic!("case {case:?}: the connection reaches a catalog"));
            assert_eq!(
                (scope.region.as_str(), scope.catalog_id.as_str()),
                (REGION, ::engine::emulator_account_id()),
                "case {case:?}: the catalog is the one the data source's ARN names, got \
                 {scope:?}"
            );
            for (database, table, selected) in *expectations {
                assert_eq!(
                    scope.selects_table(database, table),
                    *selected,
                    "case {case:?}: expected {database}.{table} selected={selected}, got \
                     {:?}",
                    scope.selects_table(database, table)
                );
            }
        }

        // A selector along a federated source's branch names no AWS Glue database.
        let federated = connection(Some(vec![selector(&[
            (LEVEL_GLUE_CATALOG, CATALOG),
            ("redshiftNamespace", "ns"),
        ])]));
        assert!(
            catalog_scope(&federated).is_none(),
            "case \"a selector along another service's branch\": expected no AWS Glue \
             database to be reached, got {:?}",
            catalog_scope(&federated)
        );

        // A source of another type is not a Data Catalog at all.
        let other = StoredConnection {
            data_source: DataSourceReference {
                r#type: CONNECTION_TYPE_BEDROCK_KNOWLEDGE_BASE.to_string(),
                location: DataSourceLocation {
                    arn: "arn:aws:bedrock:us-west-2:000000000000:knowledge-base/kb".to_string(),
                },
            },
            ..connection(None)
        };
        assert!(
            catalog_scope(&other).is_none(),
            "case \"another connection type\": expected no AWS Glue Data Catalog to be \
             reached, got {:?}",
            catalog_scope(&other)
        );
    }

    /// The projection writes one node per catalog resource and joins each table to its
    /// columns with a `HAS_COLUMN` edge, whatever the table declares.
    #[test]
    fn the_projection_writes_a_has_column_edge_for_every_declared_column() {
        // (case, the columns the catalog records for the table)
        let cases: &[(&str, &[ReadColumn])] = &[
            ("a table with no columns at all", &[]),
            (
                "a table with one typed column",
                &[ReadColumn {
                    name: "id".to_string(),
                    data_type: Some("int".to_string()),
                    partition_key: false,
                }],
            ),
            (
                "a table with a column the catalog records no type for",
                &[ReadColumn {
                    name: "untyped".to_string(),
                    data_type: None,
                    partition_key: false,
                }],
            ),
            (
                "a table with data columns and a partition key",
                &[
                    ReadColumn {
                        name: "id".to_string(),
                        data_type: Some("bigint".to_string()),
                        partition_key: false,
                    },
                    ReadColumn {
                        name: "label".to_string(),
                        data_type: Some("string".to_string()),
                        partition_key: false,
                    },
                    ReadColumn {
                        name: "dt".to_string(),
                        data_type: Some("date".to_string()),
                        partition_key: true,
                    },
                ],
            ),
        ];

        for (case, columns) in cases {
            let table_arn = ::service_com_amazonaws_glue_awsglue::state::table_arn(
                REGION,
                "000000000000",
                "sales",
                "orders",
            );
            let database = ReadDatabase {
                arn: ::service_com_amazonaws_glue_awsglue::state::database_arn(
                    REGION,
                    "000000000000",
                    "sales",
                ),
                name: "sales".to_string(),
                tables: vec![ReadTable {
                    arn: table_arn.clone(),
                    name: "orders".to_string(),
                    columns: columns.to_vec(),
                    changed_at: SystemTime::UNIX_EPOCH,
                }],
                changed_at: SystemTime::UNIX_EPOCH,
            };
            let reaching = reaching_connections(
                &["arn:aws:context:us-west-2:000000000000:connection/conn-1".to_string()],
                &ReadCatalog::from([(
                    "arn:aws:context:us-west-2:000000000000:connection/conn-1".to_string(),
                    vec![database.clone()],
                )]),
            );
            let operations = ingestion_operations(&[database], &reaching);

            // One node for the database, one for the table and one per column, plus the
            // edge joining each child to its parent.
            assert_eq!(
                operations.len(),
                3 + 2 * columns.len(),
                "case {case:?}: expected a node and an edge per catalog resource, got \
                 {operations:?}"
            );
            let table_node = node_id(LEVEL_GLUE_TABLE, &table_arn);
            let column_edges: Vec<&EdgeIdentifier> = operations
                .iter()
                .filter_map(|operation| match operation {
                    ChangeSetOperation::Put(PutOperation {
                        entity: Some(Entity::edgeId(edge)),
                        properties,
                    }) if properties.get(EDGE_TYPE_PROPERTY).is_some_and(|value| {
                        matches!(value, AnyValue::stringValue(kind) if kind == EDGE_TYPE_HAS_COLUMN)
                    }) =>
                    {
                        Some(edge)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                column_edges.len(),
                columns.len(),
                "case {case:?}: expected one {EDGE_TYPE_HAS_COLUMN} edge per declared \
                 column, got {column_edges:?}"
            );
            for (edge, column) in column_edges.iter().zip(columns.iter()) {
                assert_eq!(
                    (edge.from.as_str(), edge.to.as_str()),
                    (
                        table_node.as_str(),
                        column_node_id(&table_arn, &column.name).as_str()
                    ),
                    "case {case:?}: expected the edge to join the table node to the \
                     column's own node, got {edge:?}"
                );
            }
        }
    }

    /// A sync falls due one span after the later of the last change to the source and the
    /// instant the agent context became ACTIVE — never from when a read asked.
    #[test]
    fn a_sync_falls_due_one_span_after_the_later_of_the_source_change_and_the_activation() {
        let epoch = SystemTime::UNIX_EPOCH;
        let table_changed = epoch + Duration::from_secs(600);
        let database = |table_changed: SystemTime| ReadDatabase {
            arn: "arn:aws:glue:us-west-2:000000000000:database/sales".to_string(),
            name: "sales".to_string(),
            tables: vec![ReadTable {
                arn: "arn:aws:glue:us-west-2:000000000000:table/sales/orders".to_string(),
                name: "orders".to_string(),
                columns: Vec::new(),
                changed_at: table_changed,
            }],
            changed_at: epoch,
        };

        // (case, the source's last change, the activation, the instant the sync is owed)
        let cases: &[(&str, SystemTime, SystemTime, SystemTime)] = &[
            (
                "a table the catalog wrote before the agent context was active",
                epoch,
                table_changed,
                table_changed + CATALOG_SYNC_AFTER,
            ),
            (
                "a table the catalog wrote after the agent context was active",
                table_changed,
                epoch,
                table_changed + CATALOG_SYNC_AFTER,
            ),
        ];

        for (case, changed, active_since, expected) in cases {
            let due = sync_due_at(&[database(*changed)], *active_since);
            assert_eq!(
                due, *expected,
                "case {case:?}: expected the sync one span after the later instant, got \
                 {due:?}"
            );
        }
    }

    /// The watermark a later pass compares the source against moves exactly when what the
    /// projection would write moves: a table the catalog wrote again, a table or column
    /// added or dropped, or another connection reaching the same source.
    #[test]
    fn the_source_watermark_moves_when_the_scoped_metadata_moves() {
        let epoch = SystemTime::UNIX_EPOCH;
        let column = |name: &str| ReadColumn {
            name: name.to_string(),
            data_type: Some("int".to_string()),
            partition_key: false,
        };
        let table = |name: &str, columns: Vec<ReadColumn>, changed_at: SystemTime| ReadTable {
            arn: format!("arn:aws:glue:us-west-2:000000000000:table/sales/{name}"),
            name: name.to_string(),
            columns,
            changed_at,
        };
        let database = |tables: Vec<ReadTable>| ReadDatabase {
            arn: "arn:aws:glue:us-west-2:000000000000:database/sales".to_string(),
            name: "sales".to_string(),
            tables,
            changed_at: epoch,
        };
        let one = vec!["arn:aws:context:us-west-2:000000000000:connection/conn-1".to_string()];
        let two = vec![
            "arn:aws:context:us-west-2:000000000000:connection/conn-1".to_string(),
            "arn:aws:context:us-west-2:000000000000:connection/conn-2".to_string(),
        ];
        let ingested = source_watermark(
            &[database(vec![table("orders", vec![column("id")], epoch)])],
            &one,
        );

        // (case, the source as it now stands, the connections reaching it, whether the
        // watermark must have moved)
        let cases: &[(&str, Vec<ReadDatabase>, &Vec<String>, bool)] = &[
            (
                "the same source, unchanged",
                vec![database(vec![table("orders", vec![column("id")], epoch)])],
                &one,
                false,
            ),
            (
                "the catalog wrote the table again",
                vec![database(vec![table(
                    "orders",
                    vec![column("id")],
                    epoch + Duration::from_secs(60),
                )])],
                &one,
                true,
            ),
            (
                "the table gained a column",
                vec![database(vec![table(
                    "orders",
                    vec![column("id"), column("label")],
                    epoch,
                )])],
                &one,
                true,
            ),
            (
                "the database gained a table",
                vec![database(vec![
                    table("orders", vec![column("id")], epoch),
                    table("shipments", vec![column("id")], epoch),
                ])],
                &one,
                true,
            ),
            (
                "the scoped database is gone",
                Vec::new(),
                &one,
                true,
            ),
            (
                "a second connection reaches the same source",
                vec![database(vec![table("orders", vec![column("id")], epoch)])],
                &two,
                true,
            ),
        ];

        for (case, databases, connections, moved) in cases {
            let watermark = source_watermark(databases, connections);
            assert_eq!(
                watermark != ingested,
                *moved,
                "case {case:?}: expected the watermark to have moved={moved}, got \
                 {watermark:?} against {ingested:?}"
            );
        }
    }
}
