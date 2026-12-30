// SPDX-License-Identifier: CC0-1.0

//! The metadata of a data catalog whose own CONNECTOR FUNCTION serves it, and the requests
//! Athena makes to that function to read it.
//!
//! `DataCatalog$Parameters` documents the `LAMBDA` type as naming the Lambda function (or
//! functions) the catalog is served by — either one function per role
//! ([`crate::state::PARAMETER_METADATA_FUNCTION`] with
//! [`crate::state::PARAMETER_RECORD_FUNCTION`]) or one composite function serving both
//! ([`crate::state::PARAMETER_FUNCTION`], which a stored record resolves into the role keys,
//! see [`crate::state::resolved_data_catalog_parameters`]). The METADATA half of that wiring
//! is what every metadata read of such a catalog goes through: Athena holds no copy of a
//! connector catalog's databases, tables or columns, so `GetTableMetadata`,
//! `ListTableMetadata`, `GetDatabase` and `ListDatabases` each INVOKE the registered metadata
//! function and report what it answered.
//!
//! The invocation is made THROUGH THE EMULATOR this service runs within, over the in-process
//! transport the framework hands each operation
//! (`smithy_server_runtime::OperationContext::callback`), so the function that answers is the
//! one a client created in this emulator's AWS Lambda and nothing is invented here: a catalog
//! whose function answers nothing is a catalog whose metadata cannot be read, and that is what
//! the read reports.
//!
//! # The connector's own wire
//!
//! A connector function is handed ONE JSON document per request and answers with one, each
//! naming its kind under [`TYPE_MEMBER`]: a [`PING_REQUEST`] establishes that the function
//! answers for the catalog at all, and the read itself is then a [`LIST_SCHEMAS_REQUEST`], a
//! [`LIST_TABLES_REQUEST`] or a [`GET_TABLE_REQUEST`] naming the schema and table it asks
//! about. A table's columns come back as the ARROW SCHEMA of the rows that table has
//! ([`SCHEMA_MEMBER`], the Arrow IPC schema message base64-encoded in the response document),
//! which is read here with the same Apache implementation of that format this crate writes a
//! result stream with, and each Arrow field becomes one `Column` of the reported
//! `TableMetadata` ([`athena_type`] gives the type name each Arrow type is reported under).
//!
//! # What a failure reports
//!
//! A refusal here is never this emulator's own sentence: a function that RAISED, and an
//! invocation AWS Lambda itself refused, are both relayed as the exception they reported
//! ([`relayed_failure`]), which is what makes a client's own connector error readable in the
//! `MetadataException` the read answers with.

use std::collections::HashMap;

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
use ::smithy_server_runtime::{EmbeddedEmulator, OperationContext};

use crate::ops::types::{Column, Database, TableMetadata};

/// The member every connector request and response names its kind under.
const TYPE_MEMBER: &str = "@type";

/// The request that establishes that a connector function answers for the catalog: Athena
/// sends it before the metadata request itself, so a function that cannot answer at all is
/// reported before anything is asked of it.
const PING_REQUEST: &str = "PingRequest";

/// The request naming the SCHEMAS (Athena's databases) the catalog holds.
const LIST_SCHEMAS_REQUEST: &str = "ListSchemasRequest";

/// The request naming the TABLES one schema holds.
const LIST_TABLES_REQUEST: &str = "ListTablesRequest";

/// The request asking for ONE table's definition.
const GET_TABLE_REQUEST: &str = "GetTableRequest";

/// The member a `ListSchemasResponse` carries the schema names under.
const SCHEMAS_MEMBER: &str = "schemas";

/// The member a `ListTablesResponse` carries the tables under, each an object naming its
/// schema and its table ([`SCHEMA_NAME_MEMBER`], [`TABLE_NAME_MEMBER`]).
const TABLES_MEMBER: &str = "tables";

/// The member a request and a response name a schema by.
const SCHEMA_NAME_MEMBER: &str = "schemaName";

/// The member a request and a response name a table by. A `GetTableRequest` carries it as an
/// object of the schema and table names; a `ListTablesResponse` entry carries the pair the
/// same way.
const TABLE_NAME_MEMBER: &str = "tableName";

/// The member a `GetTableResponse` carries the table's schema under: an object whose own
/// [`SCHEMA_MEMBER`] is the Arrow schema of the table's rows.
const SCHEMA_MEMBER: &str = "schema";

/// The member a `GetTableResponse` names the table's PARTITION columns under, by name.
const PARTITION_COLUMNS_MEMBER: &str = "partitionColumns";

/// The member every connector request carries the catalog it asks about under.
const CATALOG_NAME_MEMBER: &str = "catalogName";

/// The member every connector request carries the query it belongs to under.
const QUERY_ID_MEMBER: &str = "queryId";

/// The member every connector request carries the calling identity under.
const IDENTITY_MEMBER: &str = "identity";

/// The members of that identity: the principal the call speaks for, the account it belongs
/// to, and the principal tags and groups it carries (neither of which a metadata read of this
/// emulator's own carries any of).
const IDENTITY_ARN_MEMBER: &str = "arn";
const IDENTITY_ACCOUNT_MEMBER: &str = "account";
const IDENTITY_TAGS_MEMBER: &str = "principalTags";
const IDENTITY_GROUPS_MEMBER: &str = "iamGroups";

/// The member a listing request carries its continuation under, and the one it carries the
/// size of the page it asks for under.
const NEXT_TOKEN_MEMBER: &str = "nextToken";
const PAGE_SIZE_MEMBER: &str = "pageSize";

/// The page size a listing asks for when it asks for the WHOLE listing: the metadata reads
/// here page the connector's answer themselves (the pattern a listing filters by and the token
/// it hands back are Athena's own, not the connector's), so the request asks the connector to
/// hold nothing back.
const UNLIMITED_PAGE_SIZE: i64 = -1;

/// The member Lambda's own error document carries the message of a run that RAISED under
/// (`Invoke`: "if present, indicates that an error occurred during function execution. Details
/// about the error are included in the response payload"). The class the document names beside
/// it is the function's OWN, internal to the run, and is not what the failure is relayed as
/// ([`LAMBDA_FUNCTION_EXCEPTION`]).
const ERROR_MESSAGE_MEMBER: &str = "errorMessage";

/// How many bytes of Arrow schema one table's answer may carry.
///
/// The schema comes from the connector rather than from this service, so its size is bounded
/// here: the limit holds a table of several hundred columns comfortably, while keeping both
/// what one answer allocates and how deeply the schema it decodes can nest — a nesting level
/// costs bytes of its own in the encoded message — far below anything the decode of it could be
/// driven to. A column nested deeper than [`MAX_TYPE_NESTING`] is reported typeless on top of
/// that.
const MAX_SCHEMA_BYTES: usize = 64 * 1024;

/// How many table NAMES one listing reads out of the connector, over how many requests.
///
/// The listing follows the connector's own continuation, so both are bounds on what one
/// request can buy: a connector that hands back a token for ever cannot make a listing ask for
/// ever, and one that names tables without end cannot make it hold them all. The name bound is
/// far above the 50 a page can report, so a page is still filled after the listing's
/// `Expression` has narrowed what the connector named; the DEFINITIONS a listing then reads are
/// the ones on the page it answers, one request each.
const MAX_LISTED_TABLES: usize = 1000;
/// See [`MAX_LISTED_TABLES`].
const MAX_LISTED_PAGES: usize = 20;

/// The data catalog a CONNECTOR FUNCTION serves, as a stored record names it: the function
/// the metadata requests are made to, and the catalog name those requests carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectorCatalog {
    /// The `metadata-function` the catalog's stored parameters name — an ARN, or whatever
    /// else the registration wrote there, passed to `Invoke` as the function it names.
    pub function: String,
    /// The catalog every request to that function is made ABOUT: the `catalog` parameter a
    /// resolved composite registration holds ([`crate::state::PARAMETER_CATALOG`]), and
    /// otherwise the catalog's own Athena name — one function can serve several catalogs, so
    /// it is told which one it is answering for.
    pub catalog_name: String,
}

/// The `ConnectorCatalog` the stored `record` names, or `None` for a catalog whose metadata
/// no connector function of this kind serves.
///
/// Only the `LAMBDA` type is one: `DataCatalog$Parameters` documents that type as naming the
/// Lambda function the catalog is served by, while a `GLUE` catalog names a Data Catalog, a
/// `HIVE` catalog an external Apache Hive metastore and a `FEDERATED` catalog a Glue
/// connection. A record of that type that names no metadata function at all names no
/// function to ask.
#[must_use]
pub fn connector_catalog(record: &crate::state::DataCatalogRecord) -> Option<ConnectorCatalog> {
    if record.catalog_type != crate::state::DATA_CATALOG_TYPE_LAMBDA {
        return None;
    }
    let function = record
        .parameters
        .get(crate::state::PARAMETER_METADATA_FUNCTION)?
        .trim()
        .to_string();
    if function.is_empty() {
        return None;
    }
    let catalog_name = record
        .parameters
        .get(crate::state::PARAMETER_CATALOG)
        .cloned()
        .unwrap_or_else(|| record.name.clone());
    Some(ConnectorCatalog {
        function,
        catalog_name,
    })
}

/// One metadata read of a connector-served catalog: everything the requests it makes need,
/// taken from the request being served.
///
/// Holds the in-process transport rather than the operation's context, because the hop it
/// makes is an invocation of a function this emulator holds and nothing of the HTTP request
/// travels with it.
pub struct ConnectorMetadata {
    /// The catalog the requests are made about, and the function they are made to.
    connector: ConnectorCatalog,
    /// The Region the function is invoked in: the one its own ARN names, and otherwise the
    /// Region the metadata read was signed for.
    region: String,
    /// The principal the metadata read speaks for, as `sts:GetCallerIdentity` reports it,
    /// which is the identity every request carries.
    identity_arn: String,
    /// The in-process transport the invocation is made over.
    callback: EmbeddedEmulator,
}

impl ConnectorMetadata {
    /// The reader of `connector` for the request `ctx` is serving.
    pub fn new<Eng: Send + Sync + 'static>(
        engine: &Eng,
        ctx: &OperationContext<'_>,
        connector: ConnectorCatalog,
    ) -> Self {
        let signed_for = crate::state::authorization::region_from_request(ctx.parts());
        let region = ::service_common::arn::region_of(&connector.function, LAMBDA_ARN_NAMESPACE)
            .unwrap_or(&signed_for)
            .to_string();
        Self {
            connector,
            region,
            identity_arn: crate::state::authorization::caller_principal(engine, ctx),
            callback: ctx.callback().clone(),
        }
    }

    /// The metadata of ONE table of `database`, as the connector describes it.
    ///
    /// The miss of a table is the CONNECTOR's answer: a table it does not describe is a
    /// request it raises on, and that exception is what this reports.
    pub async fn table(&self, database: &str, table: &str) -> Result<TableMetadata, String> {
        self.ping().await?;
        self.described(database, table).await
    }

    /// The same table WITHOUT the ping that precedes a read: the step that establishes the
    /// function answers for the catalog belongs to the READ, so a listing that describes
    /// several tables makes it once rather than once per table.
    async fn described(&self, database: &str, table: &str) -> Result<TableMetadata, String> {
        let answered = self
            .ask(::serde_json::json!({
                TYPE_MEMBER: GET_TABLE_REQUEST,
                IDENTITY_MEMBER: self.identity(),
                QUERY_ID_MEMBER: query_id(),
                CATALOG_NAME_MEMBER: self.connector.catalog_name,
                TABLE_NAME_MEMBER: {
                    SCHEMA_NAME_MEMBER: database,
                    TABLE_NAME_MEMBER: table,
                },
            }))
            .await?;
        self.table_metadata(&answered, table)
    }

    /// The names of the tables `database` holds, in the order the connector listed them.
    ///
    /// The connector's own continuation is followed to the end
    /// ([`NEXT_TOKEN_MEMBER`]), so a connector that answers its tables a page at a time
    /// reports all of them and not just its first page — bounded by [`MAX_LISTED_TABLES`]
    /// names over at most [`MAX_LISTED_PAGES`] requests, which is what keeps one listing's
    /// work finite whatever the connector hands back.
    pub async fn tables(&self, database: &str) -> Result<Vec<String>, String> {
        self.ping().await?;
        let mut names: Vec<String> = Vec::new();
        let mut cursor: Option<String> = None;
        for _page in 0..MAX_LISTED_PAGES {
            let answered = self
                .ask(::serde_json::json!({
                    TYPE_MEMBER: LIST_TABLES_REQUEST,
                    IDENTITY_MEMBER: self.identity(),
                    QUERY_ID_MEMBER: query_id(),
                    CATALOG_NAME_MEMBER: self.connector.catalog_name,
                    SCHEMA_NAME_MEMBER: database,
                    NEXT_TOKEN_MEMBER: cursor,
                    PAGE_SIZE_MEMBER: UNLIMITED_PAGE_SIZE,
                }))
                .await?;
            let Some(listed) = answered.get(TABLES_MEMBER).and_then(|value| value.as_array())
            else {
                return Err(self.unreadable_answer(LIST_TABLES_REQUEST));
            };
            names.extend(listed.iter().filter_map(|entry| {
                entry
                    .get(TABLE_NAME_MEMBER)
                    .and_then(|name| name.as_str())
                    .map(str::to_string)
            }));
            cursor = answered
                .get(NEXT_TOKEN_MEMBER)
                .and_then(|value| value.as_str())
                .filter(|token| !token.is_empty())
                .map(str::to_string);
            if cursor.is_none() || names.len() >= MAX_LISTED_TABLES {
                break;
            }
        }
        names.truncate(MAX_LISTED_TABLES);
        Ok(names)
    }

    /// The metadata of each of `tables` of `database`, as the connector describes them.
    ///
    /// One request per table, so a LISTING asks for the definitions of the tables on the page
    /// it is answering rather than of every table the connector named.
    pub async fn described_tables(
        &self,
        database: &str,
        tables: &[String],
    ) -> Result<Vec<TableMetadata>, String> {
        let mut described = Vec::with_capacity(tables.len());
        for table in tables {
            described.push(self.described(database, table).await?);
        }
        Ok(described)
    }

    /// The names of the databases the catalog holds, in the order the connector listed them.
    pub async fn databases(&self) -> Result<Vec<String>, String> {
        self.ping().await?;
        self.listed_databases().await
    }

    /// The same listing without the ping, for the reason [`Self::described`] states.
    async fn listed_databases(&self) -> Result<Vec<String>, String> {
        let answered = self
            .ask(::serde_json::json!({
                TYPE_MEMBER: LIST_SCHEMAS_REQUEST,
                IDENTITY_MEMBER: self.identity(),
                QUERY_ID_MEMBER: query_id(),
                CATALOG_NAME_MEMBER: self.connector.catalog_name,
            }))
            .await?;
        let Some(listed) = answered.get(SCHEMAS_MEMBER).and_then(|value| value.as_array()) else {
            return Err(self.unreadable_answer(LIST_SCHEMAS_REQUEST));
        };
        Ok(listed
            .iter()
            .filter_map(|entry| entry.as_str().map(str::to_string))
            .collect())
    }

    /// ONE database of the catalog, which exists exactly while the connector lists it.
    ///
    /// The connector describes a schema by nothing but its name, so the reported database
    /// carries that name and no description or properties — there is nothing else for it to
    /// report. The name is matched without regard to case, the way every metadata read here
    /// resolves a database name, and the reported name is the connector's own spelling of it.
    pub async fn database(&self, name: &str) -> Result<Database, String> {
        let listed = self.databases().await?;
        let held = listed
            .into_iter()
            .find(|schema| schema.eq_ignore_ascii_case(name))
            .ok_or_else(|| crate::state::database_not_found(name))?;
        Ok(Database {
            name: held,
            description: None,
            parameters: None,
        })
    }

    /// Establish that the function answers for this catalog at all.
    ///
    /// What the answer CARRIES is the connector's own capability report, which this read asks
    /// nothing of; what matters here is that the invocation was performed and the function
    /// did not raise, because a function that cannot answer the ping cannot answer the read
    /// either.
    async fn ping(&self) -> Result<(), String> {
        self.ask(::serde_json::json!({
            TYPE_MEMBER: PING_REQUEST,
            IDENTITY_MEMBER: self.identity(),
            QUERY_ID_MEMBER: query_id(),
            CATALOG_NAME_MEMBER: self.connector.catalog_name,
        }))
        .await
        .map(|_answered| ())
    }

    /// The identity every request carries: the principal this read speaks for and the account
    /// it belongs to.
    fn identity(&self) -> ::serde_json::Value {
        ::serde_json::json!({
            IDENTITY_ARN_MEMBER: self.identity_arn,
            IDENTITY_ACCOUNT_MEMBER: ::engine::emulator_account_id(),
            IDENTITY_TAGS_MEMBER: ::serde_json::Map::new(),
            IDENTITY_GROUPS_MEMBER: Vec::<String>::new(),
        })
    }

    /// Hand `request` to the connector function and answer the document it returned.
    ///
    /// The invocation is synchronous — the read has nothing to answer until the function has
    /// — and both ways it can fail to produce a document are relayed as the connector's own
    /// exception: a run that raised, and an invocation AWS Lambda refused.
    async fn ask(&self, request: ::serde_json::Value) -> Result<::serde_json::Value, String> {
        let answered = self
            .client()
            .invoke()
            .function_name(&self.connector.function)
            .invocation_type(::aws_sdk_lambda::types::InvocationType::RequestResponse)
            .payload(::aws_smithy_types::Blob::new(request.to_string().into_bytes()))
            .send()
            .await;
        let output = match answered {
            Ok(output) => output,
            Err(error) => {
                let detail = error.message().map(str::to_string).unwrap_or_else(|| {
                    ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string()
                });
                return Err(relayed_failure(&service_exception(error.code()), &detail));
            }
        };
        let payload = output
            .payload
            .map(::aws_smithy_types::Blob::into_inner)
            .unwrap_or_default();
        let document = ::serde_json::from_slice::<::serde_json::Value>(&payload).ok();
        // "FunctionError: if present, indicates that an error occurred during function
        // execution" — the run RAISED, and its payload is the error document the runtime
        // wrote, which is where the exception this relays comes from.
        if output
            .function_error
            .as_deref()
            .is_some_and(|signal| !signal.trim().is_empty())
        {
            let message = document
                .as_ref()
                .and_then(|document| document.get(ERROR_MESSAGE_MEMBER))
                .and_then(|value| value.as_str())
                .unwrap_or_default();
            return Err(relayed_failure(LAMBDA_FUNCTION_EXCEPTION, message));
        }
        document
            .ok_or_else(|| relayed_failure(LAMBDA_SERIALIZATION_EXCEPTION, NO_DOCUMENT_ANSWERED))
    }

    /// The Lambda client one hop is made with: the emulator's own in-process transport, so
    /// the function that answers is the one this emulator holds and no connection is opened.
    /// The Region selects the endpoint the client is configured for; the transport serves it
    /// in process whatever that label says.
    fn client(&self) -> ::aws_sdk_lambda::Client {
        let config = ::aws_sdk_lambda::Config::builder()
            .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
            .http_client(self.callback.http_client())
            .credentials_provider(self.callback.aws_credentials_provider())
            .region(::aws_sdk_lambda::config::Region::new(self.region.clone()))
            .endpoint_url(format!("https://lambda.{}.amazonaws.com", self.region))
            // The transport is in-process: there is nothing to retry, time out or watch for
            // a stalled stream, and each of those would need a sleep implementation this
            // client is not given. The function's own `Timeout` bounds the run.
            .retry_config(::aws_sdk_lambda::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_lambda::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_lambda::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_lambda::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_lambda::Client::from_conf(config)
    }

    /// The `TableMetadata` the connector's `answered` document describes, for the table a
    /// request named.
    fn table_metadata(
        &self,
        answered: &::serde_json::Value,
        requested: &str,
    ) -> Result<TableMetadata, String> {
        let schema = self.table_schema(answered)?;
        let partitions = partition_column_names(answered);
        let mut columns: Vec<Column> = Vec::new();
        let mut partition_keys: Vec<Column> = Vec::new();
        for field in schema.fields() {
            let column = Column {
                name: field.name().clone(),
                r#type: athena_type(field.data_type()),
                comment: None,
            };
            // A partition column is reported as a PARTITION KEY and not a second time among
            // the columns, which is how the Data Catalog's own tables report the two sets.
            if partitions.iter().any(|named| named == field.name()) {
                partition_keys.push(column);
            } else {
                columns.push(column);
            }
        }
        // The table's own properties are the custom metadata its schema carries — what the
        // connector states ABOUT the table beside its fields — so a schema carrying none
        // reports no properties rather than an empty set.
        let parameters: HashMap<String, String> = schema
            .metadata()
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        Ok(TableMetadata {
            name: answered
                .get(TABLE_NAME_MEMBER)
                .and_then(|named| named.get(TABLE_NAME_MEMBER))
                .and_then(|value| value.as_str())
                .unwrap_or(requested)
                .to_string(),
            // The connector describes the table's SHAPE; a creation or access instant and a
            // table type are the Data Catalog's own members, and it states none of them.
            create_time: None,
            last_access_time: None,
            table_type: None,
            columns: (!columns.is_empty()).then_some(columns),
            partition_keys: (!partition_keys.is_empty()).then_some(partition_keys),
            parameters: (!parameters.is_empty()).then_some(parameters),
        })
    }

    /// The Arrow schema the connector's `GetTableResponse` carries.
    ///
    /// The schema is read from the ANSWER, so its size is the connector's choice rather than
    /// this emulator's: the encoded text is measured before it is decoded and the bytes before
    /// they are converted, both against [`MAX_SCHEMA_BYTES`], so neither the decode nor the
    /// conversion can be driven past that by what came back.
    fn table_schema(
        &self,
        answered: &::serde_json::Value,
    ) -> Result<::arrow_schema::Schema, String> {
        let carried = answered
            .get(SCHEMA_MEMBER)
            .and_then(|schema| schema.get(SCHEMA_MEMBER).or(Some(schema)))
            .and_then(|value| value.as_str())
            .ok_or_else(|| self.unreadable_answer(GET_TABLE_REQUEST))?;
        // Base64 carries three bytes in four characters, so this is the longest text that can
        // hold a schema of the size above, measured before anything is allocated for it.
        if carried.len() > MAX_SCHEMA_BYTES.saturating_mul(4).saturating_div(3).saturating_add(4) {
            return Err(self.unreadable_answer(GET_TABLE_REQUEST));
        }
        let bytes = ::aws_smithy_types::base64::decode(carried)
            .map_err(|_| self.unreadable_answer(GET_TABLE_REQUEST))?;
        if bytes.len() > MAX_SCHEMA_BYTES {
            return Err(self.unreadable_answer(GET_TABLE_REQUEST));
        }
        arrow_schema(&bytes).ok_or_else(|| self.unreadable_answer(GET_TABLE_REQUEST))
    }

    /// What a read reports for an answer that is not the response its request asks for: the
    /// function answered, so this is the connector's own doing, relayed as such.
    fn unreadable_answer(&self, request: &str) -> String {
        relayed_failure(
            LAMBDA_SERIALIZATION_EXCEPTION,
            &format!("{request} was not answered with a response this request can read"),
        )
    }
}

/// The names a `GetTableResponse` lists as the table's partition columns.
fn partition_column_names(answered: &::serde_json::Value) -> Vec<String> {
    answered
        .get(PARTITION_COLUMNS_MEMBER)
        .and_then(|value| value.as_array())
        .map(|listed| {
            listed
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The Arrow schema `bytes` carry, in either encapsulation the format states for a schema
/// message: the length-prefixed message, with or without the continuation marker in front of
/// it, and the bare flatbuffer message.
fn arrow_schema(bytes: &[u8]) -> Option<::arrow_schema::Schema> {
    if let Ok(schema) = ::arrow_ipc::convert::try_schema_from_ipc_buffer(bytes) {
        return Some(schema);
    }
    // A BARE flatbuffer message carries none of the framing the reader above requires, so it
    // is framed the way the format states a message is — a four-byte little-endian length
    // ahead of the message — and read through that same FALLIBLE reader. Reading it that way
    // rather than converting the flatbuffer by hand is what keeps a malformed schema an
    // answer of `None` instead of a decode this code would have to judge itself.
    let length = u32::try_from(bytes.len()).ok()?;
    let mut framed = Vec::with_capacity(bytes.len() + 4);
    framed.extend_from_slice(&length.to_le_bytes());
    framed.extend_from_slice(bytes);
    ::arrow_ipc::convert::try_schema_from_ipc_buffer(&framed).ok()
}

/// What a column of `arrow` type is reported as, in the type names Athena reports a
/// connector-served table's columns under.
///
/// Source: Athena's "Data types in Amazon Athena" reference, whose SQL column gives the name
/// each type is reported under — `boolean`, the four signed integer widths (`tinyint`,
/// `smallint`, the 32-bit `int` and `bigint`), `real` and `double`, the unbounded `varchar`
/// and `varbinary`, `date` and `timestamp`, the parameterised `decimal(precision, scale)`, and
/// the bracketed `array<…>`, `map<…,…>` and `struct<name:type,…>`. RECORDED BEHAVIOUR for the
/// 32-bit integer: that reference writes the DDL spelling `int` beside the SQL spelling
/// `integer`, and a connector-served column is reported under the shorter one.
///
/// An Arrow type with no Athena counterpart is reported with no type at all (`Column$Type` is
/// an optional member) rather than under the name of a type it is not — and so is one nested
/// deeper than [`MAX_TYPE_NESTING`], which is what keeps this walk over a schema the CONNECTOR
/// supplied bounded.
fn athena_type(arrow: &::arrow_schema::DataType) -> Option<String> {
    nested_athena_type(arrow, 0)
}

/// How many levels of element type one reported column may nest.
///
/// The schema this walk reads comes from the connector's own answer, so the depth it may reach
/// is the connector's choice rather than this emulator's: without a ceiling, a schema nesting a
/// list inside a list without end would drive the walk as deep as the answer says. The limit is
/// far above any type a catalog column carries — the Data Catalog's own reader of a declared
/// type stops at the same order of nesting — so no real column is reported typeless because of
/// it.
const MAX_TYPE_NESTING: usize = 32;

/// [`athena_type`] at `depth` levels of element type, which is what bounds the walk.
fn nested_athena_type(arrow: &::arrow_schema::DataType, depth: usize) -> Option<String> {
    use ::arrow_schema::DataType;
    if depth > MAX_TYPE_NESTING {
        return None;
    }
    let nested = depth.saturating_add(1);
    let name = match arrow {
        DataType::Boolean => "boolean".to_string(),
        DataType::Int8 => "tinyint".to_string(),
        DataType::Int16 | DataType::UInt8 => "smallint".to_string(),
        DataType::Int32 | DataType::UInt16 => "int".to_string(),
        DataType::Int64 | DataType::UInt32 | DataType::UInt64 => "bigint".to_string(),
        DataType::Float16 | DataType::Float32 => "real".to_string(),
        DataType::Float64 => "double".to_string(),
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => "varchar".to_string(),
        DataType::Binary
        | DataType::LargeBinary
        | DataType::BinaryView
        | DataType::FixedSizeBinary(_) => "varbinary".to_string(),
        DataType::Date32 => "date".to_string(),
        DataType::Date64 | DataType::Timestamp(_, _) => "timestamp".to_string(),
        DataType::Decimal128(precision, scale) | DataType::Decimal256(precision, scale) => {
            format!("decimal({precision},{scale})")
        }
        DataType::List(element)
        | DataType::LargeList(element)
        | DataType::FixedSizeList(element, _) => {
            format!("array<{}>", nested_athena_type(element.data_type(), nested)?)
        }
        DataType::Struct(fields) => {
            let mut members: Vec<String> = Vec::with_capacity(fields.len());
            for field in fields {
                members.push(format!(
                    "{}:{}",
                    field.name(),
                    nested_athena_type(field.data_type(), nested)?
                ));
            }
            format!("struct<{}>", members.join(","))
        }
        DataType::Map(entries, _) => {
            let ::arrow_schema::DataType::Struct(pair) = entries.data_type() else {
                return None;
            };
            let key = pair.first()?;
            let value = pair.get(1)?;
            format!(
                "map<{},{}>",
                nested_athena_type(key.data_type(), nested)?,
                nested_athena_type(value.data_type(), nested)?
            )
        }
        _ => return None,
    };
    Some(name)
}

/// The ARN namespace of the service a connector function belongs to, which is what the
/// Region the function is invoked in is read out of.
const LAMBDA_ARN_NAMESPACE: &str = "lambda";

/// What a relayed failure states as the message of an answer that carried no document at all.
const NO_DOCUMENT_ANSWERED: &str = "no response document";

/// The fixed text a relayed failure opens with, before the exception the invocation ended in.
///
/// RECORDED BEHAVIOUR: a metadata read whose connector invocation ended in an exception is
/// reported as that exception and nothing else — this text, then the exception as the Java SDK
/// Athena invokes a connector through states one, its fully qualified class followed by its own
/// message after a colon. Nothing about the invoked function is part of it.
const RELAY_PREFIX: &str = "Failed to invoke lambda function due to ";

/// The class a RUN THAT RAISED is relayed as: the exception the Lambda invoker raises for an
/// invocation whose run reported an error, carrying that run's own message. Whatever the
/// handler raised INSIDE the function is the function's own class and stays there, so no
/// connector-internal class is reported.
const LAMBDA_FUNCTION_EXCEPTION: &str =
    "com.amazonaws.services.lambda.invoke.LambdaFunctionException";

/// The class an ANSWER THE REQUEST CANNOT READ is relayed as: the invoker's own exception for a
/// payload it cannot read as the response the request asks for.
const LAMBDA_SERIALIZATION_EXCEPTION: &str =
    "com.amazonaws.services.lambda.invoke.LambdaSerializationException";

/// Where each AWS Lambda SERVICE exception class lives in that same SDK — the model package of
/// the Lambda client, which holds one class per error code `Invoke` answers with — and the
/// client's base exception class, which is what a refusal naming no code at all is.
const LAMBDA_MODEL_PACKAGE: &str = "com.amazonaws.services.lambda.model.";
const LAMBDA_SERVICE_EXCEPTION: &str = "com.amazonaws.services.lambda.model.AWSLambdaException";

/// The failure a metadata read of a connector-served catalog reports, as Athena relays the
/// exception the connector's own invocation ended in: the class of that exception and the
/// message it carried.
///
/// The wording is Athena's own for a federated metadata read, not a sentence written here, so a
/// client reading the `MetadataException` reads its own connector's error. The variable part is
/// taken from the answer: the message is the one the function or AWS Lambda reported, and the
/// class is the one the hop ended in. An exception carrying no message at all is stated by its
/// class alone, the way such an exception states itself.
#[must_use]
pub fn relayed_failure(exception: &str, message: &str) -> String {
    let message = message.trim();
    if message.is_empty() {
        format!("{RELAY_PREFIX}{exception}")
    } else {
        format!("{RELAY_PREFIX}{exception}: {message}")
    }
}

/// The class an invocation AWS LAMBDA ITSELF REFUSED is relayed as: the service exception of
/// the error code it answered with, and the client's base exception for a refusal that named no
/// code.
fn service_exception(code: Option<&str>) -> String {
    match code.map(str::trim).filter(|code| !code.is_empty()) {
        Some(code) => format!("{LAMBDA_MODEL_PACKAGE}{code}"),
        None => LAMBDA_SERVICE_EXCEPTION.to_string(),
    }
}

/// The id one metadata read names itself to the connector by: a query id of the form Athena
/// mints for every unit of work a connector is asked about.
fn query_id() -> String {
    ::uuid::Uuid::new_v4().to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::state::{
        resolved_data_catalog_parameters, DataCatalogRecord, DATA_CATALOG_TYPE_FEDERATED,
        DATA_CATALOG_TYPE_GLUE, DATA_CATALOG_TYPE_HIVE, DATA_CATALOG_TYPE_LAMBDA,
    };

    /// A stored record of `catalog_type` whose parameters a create of `parameters` resolved.
    fn record(name: &str, catalog_type: &str, parameters: &[(&str, &str)]) -> DataCatalogRecord {
        let submitted: std::collections::HashMap<String, String> = parameters
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        DataCatalogRecord {
            name: name.to_string(),
            catalog_type: catalog_type.to_string(),
            description: None,
            parameters: resolved_data_catalog_parameters(name, catalog_type, submitted),
            connection_type: None,
            create_complete_at: std::time::SystemTime::UNIX_EPOCH,
            tags: Vec::new(),
        }
    }

    /// One row of [`a_connector_catalog_is_the_lambda_type_that_names_a_metadata_function`]:
    /// what a failing assertion calls it, the stored record read, and the `(function, catalog)`
    /// the connector it names resolves to.
    type ConnectorRow = (
        &'static str,
        DataCatalogRecord,
        Option<(&'static str, &'static str)>,
    );

    /// RULE: a catalog's metadata is read through a connector function exactly when the
    /// catalog's own stored parameters name one — the `LAMBDA` type's metadata function,
    /// however the registration stated it — and the catalog those requests are made about is
    /// the one the record resolved.
    #[test]
    fn a_connector_catalog_is_the_lambda_type_that_names_a_metadata_function() {
        // The rows differ along the registration's own form: each `DataCatalogType`, and each
        // of the two parameter sets `DataCatalog$Parameters` documents for the LAMBDA type.
        let function = "arn:aws:lambda:eu-west-2:000000000000:function:parts";
        let rows: [ConnectorRow; 7] = [
            (
                "a LAMBDA catalog with a function per role",
                record(
                    "split",
                    DATA_CATALOG_TYPE_LAMBDA,
                    &[
                        ("metadata-function", function),
                        ("record-function", function),
                    ],
                ),
                Some((function, "split")),
            ),
            (
                "a LAMBDA catalog with one composite function",
                record("composite", DATA_CATALOG_TYPE_LAMBDA, &[("function", function)]),
                // The composite registration resolves to the function under both role keys
                // beside the catalog the function is told it answers for.
                Some((function, "composite")),
            ),
            (
                "a LAMBDA catalog whose composite form names the catalog itself",
                record(
                    "named",
                    DATA_CATALOG_TYPE_LAMBDA,
                    &[("function", function), ("catalog", "upstream")],
                ),
                Some((function, "upstream")),
            ),
            (
                "a LAMBDA catalog naming a function by name rather than by ARN",
                record("by_name", DATA_CATALOG_TYPE_LAMBDA, &[("function", "parts")]),
                Some(("parts", "by_name")),
            ),
            (
                "a LAMBDA catalog naming no function at all",
                record("bare", DATA_CATALOG_TYPE_LAMBDA, &[("sdk-version", "1.0")]),
                None,
            ),
            (
                "a HIVE catalog, whose metastore is not this connector",
                record(
                    "hive",
                    DATA_CATALOG_TYPE_HIVE,
                    &[("metadata-function", function)],
                ),
                None,
            ),
            (
                "a GLUE catalog, which names a Data Catalog",
                record(
                    "glue",
                    DATA_CATALOG_TYPE_GLUE,
                    &[("catalog-id", "000000000000")],
                ),
                None,
            ),
        ];
        for (case, held, expected) in rows {
            let actual = connector_catalog(&held);
            let expected = expected.map(|(function, catalog_name)| ConnectorCatalog {
                function: function.to_string(),
                catalog_name: catalog_name.to_string(),
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // The one remaining type, kept out of the table above because its parameters name a
        // connection rather than a function.
        let federated = record(
            "federated",
            DATA_CATALOG_TYPE_FEDERATED,
            &[("connection-type", "MYSQL")],
        );
        let actual = connector_catalog(&federated);
        assert!(
            actual.is_none(),
            "case \"a FEDERATED catalog\": expected no connector function, got {actual:?}"
        );
    }

    /// One field of a schema under test.
    fn field(name: &str, data_type: ::arrow_schema::DataType) -> ::arrow_schema::Field {
        ::arrow_schema::Field::new(name, data_type, true)
    }

    /// RULE: every Arrow type an Athena data type has a counterpart for is reported under that
    /// type's catalog name, and one with no counterpart is reported with no type.
    #[test]
    fn an_arrow_field_is_reported_as_the_catalog_type_it_is() {
        use ::arrow_schema::{DataType, Field, Fields, TimeUnit};
        // The rows differ along the KIND of Arrow type: each integer width signed and
        // unsigned, both floating widths, the character and binary types, the two date
        // encodings, a zoned and an unzoned instant, the parameterised decimal, the three
        // nested types and a type Athena has no counterpart for.
        let rows: Vec<(&str, DataType, Option<&str>)> = vec![
            ("a boolean", DataType::Boolean, Some("boolean")),
            ("an 8-bit integer", DataType::Int8, Some("tinyint")),
            ("a 16-bit integer", DataType::Int16, Some("smallint")),
            ("a 32-bit integer", DataType::Int32, Some("int")),
            ("a 64-bit integer", DataType::Int64, Some("bigint")),
            ("an unsigned 8-bit integer", DataType::UInt8, Some("smallint")),
            ("an unsigned 32-bit integer", DataType::UInt32, Some("bigint")),
            ("a single-precision float", DataType::Float32, Some("real")),
            ("a double-precision float", DataType::Float64, Some("double")),
            ("a string", DataType::Utf8, Some("varchar")),
            ("a large string", DataType::LargeUtf8, Some("varchar")),
            ("a binary", DataType::Binary, Some("varbinary")),
            ("a 16-byte fixed binary", DataType::FixedSizeBinary(16), Some("varbinary")),
            ("a day-resolution date", DataType::Date32, Some("date")),
            ("a millisecond-resolution date", DataType::Date64, Some("timestamp")),
            (
                "an unzoned instant",
                DataType::Timestamp(TimeUnit::Microsecond, None),
                Some("timestamp"),
            ),
            (
                "a zoned instant",
                DataType::Timestamp(TimeUnit::Millisecond, Some("UTC".into())),
                Some("timestamp"),
            ),
            (
                "an exact decimal",
                DataType::Decimal128(12, 4),
                Some("decimal(12,4)"),
            ),
            (
                "a list of strings",
                DataType::List(Arc::new(field("element", DataType::Utf8))),
                Some("array<varchar>"),
            ),
            (
                "a record of two members",
                DataType::Struct(Fields::from(vec![
                    field("city", DataType::Utf8),
                    field("zip", DataType::Int32),
                ])),
                Some("struct<city:varchar,zip:int>"),
            ),
            (
                "a map of strings to integers",
                DataType::Map(
                    Arc::new(Field::new(
                        "entries",
                        DataType::Struct(Fields::from(vec![
                            field("key", DataType::Utf8),
                            field("value", DataType::Int64),
                        ])),
                        false,
                    )),
                    false,
                ),
                Some("map<varchar,bigint>"),
            ),
            (
                "a nested list of records",
                DataType::List(Arc::new(field(
                    "element",
                    DataType::Struct(Fields::from(vec![field("id", DataType::Int64)])),
                ))),
                Some("array<struct<id:bigint>>"),
            ),
            ("a type Athena has no counterpart for", DataType::Null, None),
            (
                "a duration, which Athena has no counterpart for",
                DataType::Duration(TimeUnit::Second),
                None,
            ),
        ];
        for (case, arrow, expected) in rows {
            let actual = athena_type(&arrow);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The Arrow IPC schema message `fields` and `metadata` make up, as a connector carries
    /// it: base64 of the bytes the format states for a schema.
    fn encoded_schema(
        fields: Vec<::arrow_schema::Field>,
        metadata: &[(&str, &str)],
    ) -> String {
        let schema = ::arrow_schema::Schema::new(fields).with_metadata(
            metadata
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect::<std::collections::HashMap<String, String>>(),
        );
        let mut bytes: Vec<u8> = Vec::new();
        let writer = ::arrow_ipc::writer::StreamWriter::try_new(&mut bytes, &schema)
            .expect("the schema is written");
        writer.into_inner().expect("the stream finishes");
        ::aws_smithy_types::base64::encode(&bytes)
    }

    /// A reader of a connector that is never invoked, for the readings of an ANSWER.
    fn reader() -> ConnectorMetadata {
        ConnectorMetadata {
            connector: ConnectorCatalog {
                function: "arn:aws:lambda:us-east-1:000000000000:function:parts".to_string(),
                catalog_name: "parts_catalog".to_string(),
            },
            region: "us-east-1".to_string(),
            identity_arn: "arn:aws:iam::000000000000:root".to_string(),
            // A handle over an empty router: these readings are of an ANSWER, so nothing
            // here invokes anything.
            callback: EmbeddedEmulator::from_router(
                ::smithy_server_runtime::MultiServiceRouter::new(),
            ),
        }
    }

    /// RULE: a connector's answer for one table is reported as the table's own metadata —
    /// every field of the Arrow schema a column carrying its name and its type, the fields the
    /// answer names as partition columns reported as partition keys instead, and the schema's
    /// own custom metadata the table's properties.
    #[test]
    fn a_get_table_answer_is_reported_as_the_tables_metadata() {
        use ::arrow_schema::DataType;
        let answered = ::serde_json::json!({
            TYPE_MEMBER: "GetTableResponse",
            CATALOG_NAME_MEMBER: "parts_catalog",
            TABLE_NAME_MEMBER: { SCHEMA_NAME_MEMBER: "inventory", TABLE_NAME_MEMBER: "parts" },
            SCHEMA_MEMBER: {
                SCHEMA_MEMBER: encoded_schema(
                    vec![
                        field("part_id", DataType::Int64),
                        field("title", DataType::Utf8),
                        field("in_stock", DataType::Boolean),
                        field("region", DataType::Utf8),
                    ],
                    &[("sourceTable", "parts")],
                ),
            },
            PARTITION_COLUMNS_MEMBER: ["region"],
        });
        let reported = reader()
            .table_metadata(&answered, "parts")
            .expect("the answer describes the table");
        assert_eq!(
            reported.name, "parts",
            "the reported table must be the one the connector named, got {:?}",
            reported.name
        );
        let columns: Vec<(String, Option<String>)> = reported
            .columns
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|column| (column.name, column.r#type))
            .collect();
        let expected = vec![
            ("part_id".to_string(), Some("bigint".to_string())),
            ("title".to_string(), Some("varchar".to_string())),
            ("in_stock".to_string(), Some("boolean".to_string())),
        ];
        assert_eq!(
            columns, expected,
            "case \"the described columns\": expected {expected:?}, got {columns:?}"
        );
        let partition_keys: Vec<(String, Option<String>)> = reported
            .partition_keys
            .clone()
            .unwrap_or_default()
            .into_iter()
            .map(|column| (column.name, column.r#type))
            .collect();
        assert_eq!(
            partition_keys,
            vec![("region".to_string(), Some("varchar".to_string()))],
            "case \"the partition keys\": expected the partition column, got {partition_keys:?}"
        );
        assert_eq!(
            reported
                .parameters
                .as_ref()
                .and_then(|properties| properties.get("sourceTable"))
                .map(String::as_str),
            Some("parts"),
            "case \"the table properties\": expected the schema's own metadata, got {:?}",
            reported.parameters
        );
    }

    /// RULE: a column nested deeper than a reported type may nest is reported with no type at
    /// all, so the schema the CONNECTOR chose cannot drive the walk over it without bound.
    #[test]
    fn a_type_nested_past_the_limit_is_reported_typeless() {
        use ::arrow_schema::DataType;
        // The rows differ along the depth: the deepest level that is still reported, one past
        // it, and one far past it.
        let rows: [(&str, usize, bool); 3] = [
            ("a list nested to the deepest reported level", MAX_TYPE_NESTING, true),
            ("one level deeper than that", MAX_TYPE_NESTING + 1, false),
            ("far deeper than that", MAX_TYPE_NESTING * 100, false),
        ];
        for (case, levels, reported) in rows {
            let mut arrow = DataType::Utf8;
            for _ in 0..levels {
                arrow = DataType::List(Arc::new(field("element", arrow)));
            }
            let actual = athena_type(&arrow);
            assert_eq!(
                actual.is_some(),
                reported,
                "case {case:?}: expected a reported type: {reported}, got {actual:?}"
            );
        }
    }

    /// RULE: a metadata read whose connector invocation ended in an exception reports that
    /// exception and nothing else — the fixed relay text, the exception's own class, and its own
    /// message — so nothing about the invoked function appears in what the client reads.
    #[test]
    fn a_relayed_failure_states_the_exception_the_invocation_ended_in() {
        // The rows differ along the exception a hop can end in and the message it carries: a run
        // that raised, with and without a message of its own; an invocation AWS Lambda refused,
        // under a code it names and under none; and an answer the request cannot read.
        let rows: [(&str, String, &str); 6] = [
            (
                "a run that raised",
                LAMBDA_FUNCTION_EXCEPTION.to_string(),
                "no table warehouse.bins",
            ),
            (
                "a run that raised without a message",
                LAMBDA_FUNCTION_EXCEPTION.to_string(),
                "",
            ),
            (
                "an invocation refused for a function Lambda does not hold",
                service_exception(Some("ResourceNotFoundException")),
                "Function not found: parts",
            ),
            (
                "an invocation refused for too many requests",
                service_exception(Some("TooManyRequestsException")),
                "Rate exceeded",
            ),
            (
                "an invocation refused under no code at all",
                service_exception(None),
                "the invocation did not complete",
            ),
            (
                "an answer the request cannot read",
                LAMBDA_SERIALIZATION_EXCEPTION.to_string(),
                NO_DOCUMENT_ANSWERED,
            ),
        ];
        for (case, exception, message) in rows {
            let expected = if message.is_empty() {
                format!("Failed to invoke lambda function due to {exception}")
            } else {
                format!("Failed to invoke lambda function due to {exception}: {message}")
            };
            let actual = relayed_failure(&exception, message);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.contains("LambdaFunction[") && !actual.contains("GENERIC_USER_ERROR"),
                "case {case:?}: the relay must state only the exception, got {actual:?}"
            );
        }
    }

    /// RULE: the service exception class a refused invocation is relayed as is the Lambda
    /// client's own class for the code the refusal named, and its base class for a refusal that
    /// named none.
    #[test]
    fn a_refused_invocation_names_the_lambda_client_exception_class() {
        // The rows differ along the code the refusal named: codes `Invoke` documents as its
        // errors (`Invoke` → Errors: ResourceNotFoundException, InvalidRequestContentException,
        // TooManyRequestsException), and the forms that name no code at all.
        let rows: [(&str, Option<&str>, &str); 5] = [
            (
                "a function Lambda does not hold",
                Some("ResourceNotFoundException"),
                "com.amazonaws.services.lambda.model.ResourceNotFoundException",
            ),
            (
                "a request body Lambda would not take",
                Some("InvalidRequestContentException"),
                "com.amazonaws.services.lambda.model.InvalidRequestContentException",
            ),
            (
                "a throttled invocation",
                Some("TooManyRequestsException"),
                "com.amazonaws.services.lambda.model.TooManyRequestsException",
            ),
            (
                "a refusal naming no code",
                None,
                "com.amazonaws.services.lambda.model.AWSLambdaException",
            ),
            (
                "a refusal whose code is blank",
                Some("   "),
                "com.amazonaws.services.lambda.model.AWSLambdaException",
            ),
        ];
        for (case, code, expected) in rows {
            let actual = service_exception(code);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an answer that is not the response the request asks for is reported as the
    /// exception the invoker ended in — never as metadata.
    #[test]
    fn an_answer_that_describes_no_table_is_a_relayed_failure() {
        let rows: [(&str, ::serde_json::Value); 5] = [
            ("an answer with no schema at all", ::serde_json::json!({})),
            (
                "an answer whose schema is not base64",
                ::serde_json::json!({ SCHEMA_MEMBER: { SCHEMA_MEMBER: "not base64 at all!" } }),
            ),
            (
                "an answer whose schema is base64 of something else",
                ::serde_json::json!({
                    SCHEMA_MEMBER: { SCHEMA_MEMBER: ::aws_smithy_types::base64::encode("hello") },
                }),
            ),
            (
                "an answer whose schema is a number",
                ::serde_json::json!({ SCHEMA_MEMBER: { SCHEMA_MEMBER: 7 } }),
            ),
            (
                "an answer carrying more schema than one table's answer may",
                ::serde_json::json!({
                    SCHEMA_MEMBER: {
                        SCHEMA_MEMBER: "A".repeat(MAX_SCHEMA_BYTES.saturating_mul(2)),
                    },
                }),
            ),
        ];
        let reader = reader();
        for (case, answered) in rows {
            let reported = reader.table_metadata(&answered, "parts");
            let Err(message) = reported else {
                panic!("case {case:?}: expected a relayed failure, got {reported:?}");
            };
            assert!(
                message.starts_with("Failed to invoke lambda function due to ")
                    && message.contains(LAMBDA_SERIALIZATION_EXCEPTION),
                "case {case:?}: expected the exception the invoker ended in, got {message:?}"
            );
        }
    }
}
