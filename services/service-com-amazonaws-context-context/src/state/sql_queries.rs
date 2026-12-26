// SPDX-License-Identifier: CC0-1.0

//! The SQL DATA PLANE a query over a connection's tables is answered from: the AWS Glue
//! tables a `SqlQuery` names, the rows those tables really hold, and the typed columns and
//! rows the in-process SQL engine computes over them.
//!
//! A Data Catalog table says where its data lives and how to read it, so the rows a query
//! reads here are the OBJECTS at the table's location decoded by the SerDe the catalog
//! recorded — through the workspace's ONE reading of a catalog table's rows
//! ([`::service_common::catalog_table_rows`]) — and the statement is handed as it stands to
//! the in-process SQL engine this workspace embeds
//! ([`::service_common::sql_wire_planes::sql_engine`]). What that engine answers is what the
//! operation reports: nothing is read off the statement's text and no row or column is
//! synthesised.
//!
//! The catalog is Glue's own store and the data is Amazon S3's own store, so both are read
//! from the services that OWN them rather than from a second copy kept here; each guard is
//! taken for the read and released before the engine runs.

use ::service_common::catalog_table_rows::{self, RowsRefusal};
use ::service_common::sql_wire_planes::sql_engine::{
    Cell, DatabaseEngine, EngineError, EngineView, ResultSet,
};

use crate::ops::types::{
    ResourceNotFoundException, SqlColumnMetadata, SqlRow, SqlTableReference, SqlValue,
    ValidationException,
};

/// The input member a refusal about the tables a query reads names in `fieldList`.
const TABLES_FIELD: &str = "query.sql.tables";

/// The input member a refusal about the statement itself names.
const STATEMENT_FIELD: &str = "query.sql.statement";

/// The most rows ONE table is read out of the object store with for one query.
///
/// CHOSEN, like every other bound here: the rows are held in this process's memory while
/// the statement runs. A table with more rows than this is refused rather than read in
/// part, because answering a query over a slice of a table would answer it over data the
/// account does not hold.
pub const MAX_TABLE_ROWS: usize = 20_000;

/// The most object bytes ONE query reads in all, for the same reason.
pub const MAX_QUERY_BYTES: usize = 8 * 1024 * 1024;

/// The most rows one answer carries: `SqlQuery$statement` — "At most 50,000 rows are
/// returned whatever the statement's own LIMIT."
///
/// The documented ceiling. What bounds this PROCESS is the engine's own, which is stricter
/// and is applied while the answer is still being read out of the engine
/// ([`::service_common::sql_wire_planes::sql_engine::MAX_RESULT_ROWS`],
/// [`::service_common::sql_wire_planes::sql_engine::MAX_RESULT_BYTES`]).
pub const MAX_ANSWER_ROWS: usize = 50_000;

/// The most bytes the values of one answer may hold together: `ExecuteSql` — "If the
/// result's rows are larger than 5 MiB, the call fails with ValidationException."
pub const MAX_ANSWER_BYTES: usize = 5 * 1024 * 1024;

/// Why a `SqlQuery` could not be answered, as the two client-visible classes the calling
/// operation lifts into its own error channel: a reference that names nothing (HTTP 404)
/// and a request the service refuses (HTTP 400).
#[derive(Debug)]
pub enum SqlRefusal {
    /// A table the query reads is not in the account's Data Catalog.
    NotFound(ResourceNotFoundException),
    /// The statement, or the data behind a table it reads, cannot be run as asked.
    Invalid(ValidationException),
}

/// The typed columns and rows `statement` computes over `tables`.
///
/// `tables` is every table the statement reads: "The service does not parse the SQL to find
/// tables, and the engine resolves only the tables listed here"
/// (`SqlQuery$tables`), so exactly those relations are loaded and a statement naming any
/// other relation is answered by the engine the way a statement naming a relation that is
/// not there is.
///
/// `region` is the Region the request was made against, which every table it reads has to be
/// in (`GlueTableArn`: "in your account and the current Region").
pub fn sql_query_answer<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    statement: &str,
    tables: &[SqlTableReference],
) -> Result<(Vec<SqlColumnMetadata>, Vec<SqlRow>), SqlRefusal> {
    read_only_statement(statement)?;
    let relations = relations_of(engine, region, tables)?;
    let answered = computed(statement, &relations)?;
    reported_answer(&answered, &relations)
}

/// Require that `statement` is what this operation runs: `SqlQuery$statement` — "One
/// read-only SELECT or WITH statement, without a trailing `;`, in PostgreSQL-compatible SQL
/// as the query engine parses it."
///
/// Read by the maintained SQL parser this workspace already parses statements with rather
/// than by scanning the text: the statement has to parse as ONE query, and a query that
/// WRITES — a data-modifying common table expression, which PostgreSQL admits inside a
/// `WITH` clause — is refused with it, because such a statement is not the read-only one the
/// member documents.
///
/// How LONG the query may then run and how much it may answer with is the ENGINE's to bound,
/// not this gate's: the engine interrupts a statement that outlives
/// [`::service_common::sql_wire_planes::sql_engine::STATEMENT_DEADLINE`] (asked every few
/// thousand engine steps, so a statement that allocates nothing and answers nothing — a
/// recursive `WITH` with no stop, an unconstrained join — is stopped), and refuses an answer
/// past [`::service_common::sql_wire_planes::sql_engine::MAX_RESULT_ROWS`] or
/// [`::service_common::sql_wire_planes::sql_engine::MAX_RESULT_BYTES`] while it is still
/// being read out, before this process holds it. Either refusal arrives here as the engine's
/// own message and is reported as the modelled `ValidationException`.
fn read_only_statement(statement: &str) -> Result<(), SqlRefusal> {
    let dialect = ::sqlparser::dialect::PostgreSqlDialect {};
    let parsed = ::sqlparser::parser::Parser::parse_sql(&dialect, statement)
        // The PARSER's own sentence about the statement it could not read, never one
        // written here.
        .map_err(|error| invalid(STATEMENT_FIELD, error.to_string()))?;
    let [::sqlparser::ast::Statement::Query(query)] = parsed.as_slice() else {
        return Err(invalid(
            STATEMENT_FIELD,
            "The statement must be one read-only SELECT or WITH statement.",
        ));
    };
    reads_only(query)
}

/// The most nodes of a parsed query this walk visits.
///
/// CHOSEN, and above what the parser itself admits: the parser bounds how deeply a statement
/// may nest, so this is the belt on a walk over caller-supplied structure rather than the
/// bound the depth is really held to.
const MAX_QUERY_NODES: usize = 4_096;

/// One node of the walk below: a query, or the set expression that is a query's body.
enum QueryNode<'query> {
    Query(&'query ::sqlparser::ast::Query),
    Body(&'query ::sqlparser::ast::SetExpr),
}

/// Require that `query` and everything inside it only READS.
///
/// Walked ITERATIVELY over an explicit stack, with a node budget: the structure is
/// caller-supplied, so neither the depth of this process's own stack nor the number of nodes
/// it visits is left to the statement.
fn reads_only(query: &::sqlparser::ast::Query) -> Result<(), SqlRefusal> {
    use ::sqlparser::ast::SetExpr;
    let mut pending = vec![QueryNode::Query(query)];
    let mut visited = 0usize;
    while let Some(node) = pending.pop() {
        visited += 1;
        if visited > MAX_QUERY_NODES {
            return Err(invalid(
                STATEMENT_FIELD,
                format!(
                    "The statement carries more than the {MAX_QUERY_NODES} parts this service \
                     reads for one query."
                ),
            ));
        }
        match node {
            QueryNode::Query(query) => {
                if let Some(with) = &query.with {
                    for cte in &with.cte_tables {
                        pending.push(QueryNode::Query(&cte.query));
                    }
                }
                pending.push(QueryNode::Body(&query.body));
            }
            QueryNode::Body(body) => match body {
                SetExpr::Query(inner) => pending.push(QueryNode::Query(inner)),
                SetExpr::SetOperation { left, right, .. } => {
                    pending.push(QueryNode::Body(left));
                    pending.push(QueryNode::Body(right));
                }
                // A body that is itself a write — the data-modifying common table
                // expression PostgreSQL admits — is not a read-only statement.
                SetExpr::Insert(_)
                | SetExpr::Update(_)
                | SetExpr::Delete(_)
                | SetExpr::Merge(_) => {
                    return Err(invalid(
                        STATEMENT_FIELD,
                        "The statement must be one read-only SELECT or WITH statement.",
                    ))
                }
                SetExpr::Select(_) | SetExpr::Values(_) | SetExpr::Table(_) => {}
            },
        }
    }
    Ok(())
}

/// One relation the engine is handed: the name a statement reads it under — the table's own
/// ARN, which is how `SqlQuery$statement` says a table is referenced — the columns the
/// catalog declares for it, and the rows the objects at its location hold.
#[derive(Debug)]
struct Relation {
    name: String,
    /// `(column name, the type the Data Catalog records for it)`, in catalog order.
    columns: Vec<(String, String)>,
    rows: Vec<Vec<Option<String>>>,
}

/// Every table `tables` names, resolved and read.
///
/// A table named twice is ONE relation: the engine holds one table per name, and reading
/// the same ARN again would neither add rows nor change the answer.
fn relations_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    tables: &[SqlTableReference],
) -> Result<Vec<Relation>, SqlRefusal> {
    let mut budget = MAX_QUERY_BYTES;
    let mut relations: Vec<Relation> = Vec::new();
    for reference in tables {
        let SqlTableReference::glueTableArn(arn) = reference;
        if relations.iter().any(|held| held.name == *arn) {
            continue;
        }
        relations.push(relation_of(engine, region, arn, &mut budget)?);
    }
    Ok(relations)
}

/// The relation one AWS Glue table ARN stands for: the table the account's Data Catalog
/// holds, and the rows the objects at its location decode as.
fn relation_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    arn: &str,
    budget: &mut usize,
) -> Result<Relation, SqlRefusal> {
    let Some(address) = glue_table_address(arn) else {
        return Err(invalid(
            TABLES_FIELD,
            format!("{arn} is not an AWS Glue table ARN."),
        ));
    };
    // `GlueTableArn` is "An AWS Glue table, by its fully qualified AWS Glue table ARN, in
    // your account and the current Region", so an ARN naming another account's catalog or
    // another Region addresses no table this request may read — and the account and the
    // Region it names are what the catalog is then looked up by.
    if address.catalog_id != ::engine::emulator_account_id() || address.region != region {
        return Err(invalid(
            TABLES_FIELD,
            format!(
                "The AWS Glue table {arn} is not in this account and the Region this request \
                 was made in ({region})."
            ),
        ));
    }
    let Some(catalog) = ::service_com_amazonaws_glue_awsglue::state::service_state(engine) else {
        return Err(invalid(
            TABLES_FIELD,
            format!("The AWS Glue Data Catalog that holds {arn} could not be read."),
        ));
    };
    // What the catalog holds for this table is copied under ITS guard, which is released
    // before the object store is reached.
    let held = {
        let store = catalog.lock();
        store
            .database(&address.region, &address.catalog_id, &address.database)
            .and_then(|database| {
                database.tables.get(&::service_com_amazonaws_glue_awsglue::state::fold_name(
                    &address.table,
                ))
            })
            .cloned()
    };
    let Some(held) = held else {
        return Err(SqlRefusal::NotFound(table_not_found(arn)));
    };
    let storage = held.storage_descriptor.as_ref();
    let columns: Vec<(String, String)> = storage
        .and_then(|storage| storage.columns.clone())
        .unwrap_or_default()
        .into_iter()
        .map(|column| (column.name, column.r#type.unwrap_or_default()))
        .collect();
    if columns.is_empty() {
        return Err(invalid(
            TABLES_FIELD,
            format!("The AWS Glue table {arn} declares no columns for a query to read."),
        ));
    }
    // How the objects at this table's location decode, off the table's own parameters: the
    // workspace's one reading of that, shared with every other service answering a query
    // over a catalog table.
    let format = catalog_table_rows::text_format(
        &storage
            .and_then(|storage| storage.serde_info.as_ref())
            .and_then(|serde| serde.parameters.clone())
            .unwrap_or_default(),
        &held.parameters.clone().unwrap_or_default(),
    );
    let picked: Vec<usize> = (0..columns.len()).collect();
    let bodies = object_bodies(
        engine,
        storage.and_then(|storage| storage.location.as_deref()),
        arn,
        budget,
    )?;
    let mut rows: Vec<Vec<Option<String>>> = Vec::new();
    for body in bodies {
        // Saturating, and the read stops at the bound rather than trusting the reader to
        // answer with no more rows than the room it was given: the cap is this relation's
        // memory bound, so it holds whatever that reader does.
        let room = MAX_TABLE_ROWS.saturating_sub(rows.len());
        if room == 0 {
            return Err(too_many_table_rows(arn));
        }
        match catalog_table_rows::object_rows(&body, &format, &picked, room) {
            Ok(decoded) => rows.extend(decoded),
            // The bytes behind the table are not the format its SerDe declares, or there
            // are more of them than this emulator reads: either way what decoded is a SLICE
            // of the table, and answering the query over it would answer it over part of
            // what the table holds.
            Err(RowsRefusal::Undecodable) => {
                return Err(invalid(
                    TABLES_FIELD,
                    format!(
                        "The data of the AWS Glue table {arn} could not be decoded as the \
                         format its SerDe declares."
                    ),
                ))
            }
            Err(RowsRefusal::TooManyRows) => return Err(too_many_table_rows(arn)),
        }
    }
    Ok(Relation {
        name: arn.to_string(),
        columns,
        rows,
    })
}

/// The refusal a table holding more rows than one query reads draws.
fn too_many_table_rows(arn: &str) -> SqlRefusal {
    invalid(
        TABLES_FIELD,
        format!(
            "The AWS Glue table {arn} holds more than the {MAX_TABLE_ROWS} rows this emulator \
             reads for one query."
        ),
    )
}

/// Where one AWS Glue table lives: the Region and the catalog its ARN addresses, and the
/// database and table names under it.
#[derive(Debug)]
struct GlueTableAddress {
    region: String,
    catalog_id: String,
    database: String,
    table: String,
}

/// The table `arn` addresses, or `None` for a value that is not an AWS Glue table ARN.
///
/// `GlueTableArn`'s pattern is `^arn:aws[a-z-]*:glue:[a-z0-9-]+:\d{12}:table/[^\s]+$` and
/// the member is documented as "An AWS Glue table, by its fully qualified AWS Glue table
/// ARN, in your account and the current Region" — so the ARN names the Region and the
/// account whose Data Catalog the table is read from. The ARN is read through the
/// workspace's ONE parse of a caller-supplied ARN, so this service cannot disagree with any
/// other about what an ARN is.
fn glue_table_address(arn: &str) -> Option<GlueTableAddress> {
    let parsed = ::service_common::arn::parse(arn)?;
    if parsed.vendor != "glue" {
        return None;
    }
    let (database, table) = parsed.resource.strip_prefix("table/")?.split_once('/')?;
    (!database.is_empty() && !table.is_empty()).then(|| GlueTableAddress {
        region: parsed.region.to_string(),
        // The Data Catalog of an account is addressed by that account's own id, which is
        // the ARN's account field.
        catalog_id: parsed.account.to_string(),
        database: database.to_string(),
        table: table.to_string(),
    })
}

/// The bytes of every object under a catalog table's location, charged to `budget`.
///
/// A table whose catalog entry names no location has nothing under it to read, which is an
/// empty relation rather than a failure.
fn object_bodies<Eng: Send + Sync + 'static>(
    engine: &Eng,
    location: Option<&str>,
    arn: &str,
    budget: &mut usize,
) -> Result<Vec<Vec<u8>>, SqlRefusal> {
    let unreadable = |detail: &str| {
        invalid(
            TABLES_FIELD,
            format!("The data of the AWS Glue table {arn} could not be read: {detail}"),
        )
    };
    let Some(location) = location.filter(|at| !at.is_empty()) else {
        return Ok(Vec::new());
    };
    let Some((bucket_name, prefix)) = ::service_common::s3_uri::bucket_and_prefix(location) else {
        return Err(unreadable(&format!(
            "{location} is not an Amazon S3 location"
        )));
    };
    let Some(objects) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine) else {
        return Err(unreadable("there is no object store to read it from"));
    };
    let store = objects.lock();
    let Some(bucket) = store.bucket(&bucket_name) else {
        return Err(unreadable(&format!(
            "the bucket {bucket_name} that {location} names does not exist"
        )));
    };
    let mut bodies = Vec::new();
    for (key, object) in bucket.objects() {
        // Under the location means under it at a KEY BOUNDARY: a key that only shares the
        // prefix's text (`data.csv` beside the location `data/`) is a neighbour of the
        // table's data rather than one of its splits, and neither is a key a reader of a
        // table's location skips.
        if !key_is_under(key, &prefix) || catalog_table_rows::is_hidden_key(key) {
            continue;
        }
        let too_large = &format!(
            "reading it would scan more than the {MAX_QUERY_BYTES} bytes this emulator reads \
             for one query"
        );
        if object.body.len() > *budget {
            return Err(unreadable(too_large));
        }
        *budget -= object.body.len();
        // Taken as one buffer, whose size the object store bounds as well: an object it
        // will not hold as one is past what one query reads either.
        let Some(body) = object.body.read_whole() else {
            return Err(unreadable(too_large));
        };
        bodies.push(body);
    }
    Ok(bodies)
}

/// Whether `key` names an object under the key path `prefix`.
///
/// The location of a table is a PLACE, so what is under it is what lies below that path:
/// the empty prefix is the whole bucket, a prefix ending in the key separator is matched as
/// it stands, and one that does not is matched with the separator — so a key that merely
/// begins with the same text is not read as one of the table's splits.
fn key_is_under(key: &str, prefix: &str) -> bool {
    let trimmed = prefix.trim_end_matches('/');
    if trimmed.is_empty() {
        return true;
    }
    key.strip_prefix(trimmed)
        .is_some_and(|under| under.starts_with('/'))
}

/// Load `relations` into a fresh in-process engine and run `statement` over them.
///
/// The engine is the one this workspace embeds for its SQL data planes: in memory, bounded
/// and confined to its own tables. Each relation is held in it through the one load of a
/// catalog relation into that engine, and the statement is handed over as it stands.
fn computed(statement: &str, relations: &[Relation]) -> Result<ResultSet, SqlRefusal> {
    let engine = DatabaseEngine::open().map_err(refused_by_the_engine)?;
    let mut view = EngineView::default();
    for relation in relations {
        catalog_table_rows::load_relation(
            &engine,
            &mut view,
            &relation.name,
            &relation.columns,
            &relation.rows,
        )
        .map_err(refused_by_the_engine)?;
    }
    engine.execute_as(&mut view, statement).map_err(refused_by_the_engine)
}

/// A statement the ENGINE refused, carrying the engine's own message about it.
fn refused_by_the_engine(error: EngineError) -> SqlRefusal {
    invalid(STATEMENT_FIELD, error.message)
}

/// What the engine answered, as the operation reports it: one `SqlColumnMetadata` per
/// result column and the rows as positionally typed values.
fn reported_answer(
    answered: &ResultSet,
    relations: &[Relation],
) -> Result<(Vec<SqlColumnMetadata>, Vec<SqlRow>), SqlRefusal> {
    // "At most 50,000 rows are returned whatever the statement's own LIMIT"
    // (`SqlQuery$statement`).
    let answered_rows: Vec<&Vec<Cell>> = answered.rows.iter().take(MAX_ANSWER_ROWS).collect();
    let column_metadata: Vec<SqlColumnMetadata> = answered
        .columns
        .iter()
        .enumerate()
        .map(|(position, column)| {
            // A column the engine reports a DECLARED type for came from one of the loaded
            // relations, so its type is the one the Data Catalog records for that column;
            // a computed column has no declaration anywhere, and the only type it has is
            // the storage class of the values it answered with.
            let described = column
                .declared_type
                .as_ref()
                .and_then(|_| catalog_type(relations, &column.name))
                .map(|data_type| ColumnType::of_catalog_type(&data_type))
                .unwrap_or_else(|| {
                    ColumnType::of_values(
                        answered_rows.iter().filter_map(|row| row.get(position)),
                    )
                });
            described.reported(&column.name)
        })
        .collect();

    let mut held = 0usize;
    let mut rows = Vec::with_capacity(answered_rows.len());
    for row in answered_rows {
        let mut values = Vec::with_capacity(row.len());
        for (position, cell) in row.iter().enumerate() {
            let Some(column) = column_metadata.get(position) else {
                break;
            };
            let value = sql_value(cell, column)?;
            held = held.saturating_add(value_bytes(&value));
            if held > MAX_ANSWER_BYTES {
                // `ExecuteSql`: "If the result's rows are larger than 5 MiB, the call fails
                // with ValidationException. Add a LIMIT clause or select fewer columns."
                return Err(invalid(
                    STATEMENT_FIELD,
                    "The result's rows are larger than 5 MiB. Add a LIMIT clause or select \
                     fewer columns.",
                ));
            }
            values.push(value);
        }
        rows.push(SqlRow { values });
    }
    Ok((column_metadata, rows))
}

/// The type the Data Catalog records for the column `name` of one of the loaded relations.
///
/// `SqlColumnMetadata$name` is "The column name or alias as the engine reports it. Not
/// unique", so two relations may declare a column of the same name; they are searched in
/// the order the query listed them, which is the order a statement's own `FROM` resolves an
/// unqualified column in.
fn catalog_type(relations: &[Relation], name: &str) -> Option<String> {
    relations
        .iter()
        .flat_map(|relation| relation.columns.iter())
        .find(|(column, _)| column == name)
        .or_else(|| {
            relations
                .iter()
                .flat_map(|relation| relation.columns.iter())
                .find(|(column, _)| column.eq_ignore_ascii_case(name))
        })
        .map(|(_, data_type)| data_type.clone())
}

/// `SqlType`'s values (`shared_types::SQL_TYPE_VALUES`), named where the mapping below
/// reaches for them.
const TYPE_BOOLEAN: &str = "BOOLEAN";
const TYPE_TINYINT: &str = "TINYINT";
const TYPE_SMALLINT: &str = "SMALLINT";
const TYPE_INTEGER: &str = "INTEGER";
const TYPE_BIGINT: &str = "BIGINT";
const TYPE_REAL: &str = "REAL";
const TYPE_DOUBLE: &str = "DOUBLE";
const TYPE_DECIMAL: &str = "DECIMAL";
const TYPE_VARCHAR: &str = "VARCHAR";
const TYPE_VARBINARY: &str = "VARBINARY";
const TYPE_DATE: &str = "DATE";
const TYPE_TIME: &str = "TIME";
const TYPE_TIMESTAMP: &str = "TIMESTAMP";
const TYPE_INTERVAL: &str = "INTERVAL";
const TYPE_ARRAY: &str = "ARRAY";
const TYPE_STRUCT: &str = "STRUCT";
const TYPE_MAP: &str = "MAP";
const TYPE_UNKNOWN: &str = "UNKNOWN";

/// The time zone a column of an instant carries: `SqlColumnMetadata$timeZone` — "TIMESTAMP
/// only: set when the engine stores an instant, for example `UTC`" — and an instant is held
/// in UTC.
const INSTANT_TIME_ZONE: &str = "UTC";

/// The total digits a Data Catalog `decimal` carrying no width of its own has, which is
/// Hive's own default for the type (`decimal` is `decimal(10,0)`).
const DEFAULT_DECIMAL_PRECISION: i32 = 10;

/// The digits after the decimal point that same default carries.
const DEFAULT_DECIMAL_SCALE: i32 = 0;

/// The widest DECIMAL a Data Catalog column can be: Hive's `decimal` carries a precision of
/// 1 to 38 digits, and a scale no wider than its own precision. A catalog type naming a
/// width outside that is held at the nearest one the type really has, so no width a client
/// wrote into a table definition decides how much this process lays out for one value.
const DECIMAL_PRECISION: ::std::ops::RangeInclusive<i32> = 1..=38;

/// The most fractional-second digits a TIME or TIMESTAMP carries, which is the finest
/// resolution those types are written at (nanoseconds). Bounded for the same reason.
const MAX_FRACTIONAL_SECOND_DIGITS: i32 = 9;

/// What one result column IS: the portable type a client reads its values under, the
/// engine's own name for that type, and the width and zone the type carries.
#[derive(Debug)]
struct ColumnType {
    sql_type: &'static str,
    type_name: String,
    precision: Option<i32>,
    scale: Option<i32>,
    time_zone: Option<String>,
}

impl ColumnType {
    /// A type carrying no width and no zone.
    fn plain(sql_type: &'static str, type_name: &str) -> Self {
        Self {
            sql_type,
            type_name: type_name.to_string(),
            precision: None,
            scale: None,
            time_zone: None,
        }
    }

    /// The portable type a Data Catalog column of `data_type` reads as.
    ///
    /// The catalog records a column's type as the Hive type text a client wrote
    /// (`com.amazonaws.glue#Column$Type`), so each Hive type maps to the `SqlType` whose
    /// values a client reads it under, and the width a parameterised type names
    /// (`decimal(12,2)`, `timestamp(6)`) is reported as the precision and scale
    /// `SqlColumnMetadata` carries — "DECIMAL: total digits … digits after the decimal
    /// point. TIME and TIMESTAMP: fractional-second digits."
    fn of_catalog_type(data_type: &str) -> Self {
        let lowered = data_type.trim().to_ascii_lowercase();
        let (base, arguments) = match lowered.split_once(['(', '<']) {
            Some((base, rest)) => (base.trim(), rest.trim_end_matches([')', '>'])),
            None => (lowered.as_str(), ""),
        };
        match base {
            "boolean" => Self::plain(TYPE_BOOLEAN, "Boolean"),
            "tinyint" | "byte" => Self::plain(TYPE_TINYINT, "Int8"),
            "smallint" | "short" => Self::plain(TYPE_SMALLINT, "Int16"),
            "int" | "integer" => Self::plain(TYPE_INTEGER, "Int32"),
            "bigint" | "long" => Self::plain(TYPE_BIGINT, "Int64"),
            "float" | "real" => Self::plain(TYPE_REAL, "Float32"),
            "double" | "double precision" => Self::plain(TYPE_DOUBLE, "Float64"),
            "decimal" | "numeric" => Self::decimal(arguments),
            "string" | "varchar" | "char" => Self::plain(TYPE_VARCHAR, "Utf8"),
            "binary" | "varbinary" => Self::plain(TYPE_VARBINARY, "Binary"),
            "date" => Self::plain(TYPE_DATE, "Date32"),
            "time" => Self::timed(TYPE_TIME, "Time64", arguments, false),
            "timestamp" => Self::timed(TYPE_TIMESTAMP, "Timestamp", arguments, false),
            "timestamptz"
            | "timestamp with time zone"
            | "timestamp with local time zone" => {
                Self::timed(TYPE_TIMESTAMP, "Timestamp", arguments, true)
            }
            // Hive writes an interval type as `interval_year_month` or `interval_day_time`.
            other if other.starts_with("interval") => {
                Self::plain(TYPE_INTERVAL, "Interval(MONTH_DAY_NANO)")
            }
            "array" => Self::plain(TYPE_ARRAY, "List"),
            "struct" => Self::plain(TYPE_STRUCT, "Struct"),
            "map" => Self::plain(TYPE_MAP, "Map"),
            // "UNKNOWN": a type this service has no portable type for, whose values are
            // reported as NULL (`SqlValue$stringValue`).
            _ => Self::plain(TYPE_UNKNOWN, "Null"),
        }
    }

    /// A DECIMAL of the width `arguments` names (`12,2`), else the catalog type's own
    /// default width — each held to the width the type can really have
    /// ([`DECIMAL_PRECISION`]).
    fn decimal(arguments: &str) -> Self {
        let mut widths = arguments.split(',').filter_map(|part| part.trim().parse::<i32>().ok());
        let precision = widths
            .next()
            .unwrap_or(DEFAULT_DECIMAL_PRECISION)
            .clamp(*DECIMAL_PRECISION.start(), *DECIMAL_PRECISION.end());
        let scale = widths
            .next()
            .unwrap_or(DEFAULT_DECIMAL_SCALE)
            .clamp(DEFAULT_DECIMAL_SCALE, precision);
        Self {
            sql_type: TYPE_DECIMAL,
            // The engine's own name for a decimal of this width, as
            // `SqlColumnMetadata$typeName` writes one: `Decimal(12, 2, 128)`.
            type_name: format!("Decimal({precision}, {scale}, 128)"),
            precision: Some(precision),
            scale: Some(scale),
            time_zone: None,
        }
    }

    /// A TIME or TIMESTAMP whose fractional-second digits `arguments` may name, carrying the
    /// zone of an instant when the catalog type is one.
    fn timed(sql_type: &'static str, engine_type: &str, arguments: &str, instant: bool) -> Self {
        let zone = instant.then(|| INSTANT_TIME_ZONE.to_string());
        let unit = match sql_type {
            // The unit each engine type is written with in
            // `SqlColumnMetadata$typeName`'s own example (`Timestamp(MICROSECOND, UTC)`).
            TYPE_TIME => "NANOSECOND",
            _ => "MICROSECOND",
        };
        let type_name = match &zone {
            Some(zone) => format!("{engine_type}({unit}, {zone})"),
            None => format!("{engine_type}({unit})"),
        };
        Self {
            sql_type,
            type_name,
            precision: arguments
                .trim()
                .parse::<i32>()
                .ok()
                .map(|digits| digits.clamp(0, MAX_FRACTIONAL_SECOND_DIGITS)),
            scale: None,
            time_zone: zone,
        }
    }

    /// The type a COMPUTED column has: the storage class of the values the engine answered
    /// with, which is all the engine declares about a column no relation holds.
    ///
    /// A column whose every value is NULL has no class at all, which is what the model's
    /// "UNKNOWN" stands for — "An UNKNOWN column's values are NULL".
    fn of_values<'cells>(cells: impl Iterator<Item = &'cells Cell>) -> Self {
        let mut described: Option<Self> = None;
        for cell in cells {
            let class = match cell {
                Cell::Null => continue,
                Cell::Integer(_) => Self::plain(TYPE_BIGINT, "Int64"),
                Cell::Real(_) => Self::plain(TYPE_DOUBLE, "Float64"),
                Cell::Text(_) => Self::plain(TYPE_VARCHAR, "Utf8"),
                Cell::Blob(_) => Self::plain(TYPE_VARBINARY, "Binary"),
            };
            // A column holding values of more than one class is reported as text, which is
            // the one class every value of it can be read as.
            if described.as_ref().is_some_and(|held| held.sql_type != class.sql_type) {
                return Self::plain(TYPE_VARCHAR, "Utf8");
            }
            described = Some(class);
        }
        described.unwrap_or_else(|| Self::plain(TYPE_UNKNOWN, "Null"))
    }

    /// This column as the wire reports it, under the name the engine answered with.
    fn reported(self, name: &str) -> SqlColumnMetadata {
        SqlColumnMetadata {
            name: name.to_string(),
            r#type: self.sql_type.to_string(),
            type_name: self.type_name,
            // A Data Catalog column carries no NOT NULL constraint and a computed column
            // over one carries none either, so every result column can hold NULL.
            nullable: true,
            precision: self.precision,
            scale: self.scale,
            time_zone: self.time_zone,
        }
    }
}

/// One value of the answer, as the member `column`'s type fixes: "Exactly one member is
/// set, and the column's `type` determines which member" (`SqlValue`).
fn sql_value(cell: &Cell, column: &SqlColumnMetadata) -> Result<SqlValue, SqlRefusal> {
    // A SQL NULL is `nullValue`, whatever the column's type — "Specifies whether the value
    // is a SQL NULL. Always `true` when present" — and so is every value of an UNKNOWN
    // column.
    if matches!(cell, Cell::Null) || column.r#type == TYPE_UNKNOWN {
        return Ok(SqlValue::nullValue(true));
    }
    match column.r#type.as_str() {
        TYPE_BOOLEAN => boolean_value(cell, column),
        TYPE_TINYINT | TYPE_SMALLINT | TYPE_INTEGER | TYPE_BIGINT => long_value(cell, column),
        TYPE_REAL | TYPE_DOUBLE => double_value(cell, column),
        TYPE_DECIMAL => Ok(SqlValue::stringValue(decimal_text(cell, column.scale))),
        TYPE_VARBINARY => Ok(SqlValue::blobValue(blob_bytes(cell))),
        TYPE_ARRAY | TYPE_STRUCT | TYPE_MAP => json_value(cell, column),
        // VARCHAR "and the types whose exact form is text": DATE, TIME, TIMESTAMP and
        // INTERVAL, each of which the catalog's own data carries as the text the column
        // holds.
        _ => Ok(SqlValue::stringValue(text_of(cell))),
    }
}

/// A BOOLEAN column's value: "A BOOLEAN column value."
fn boolean_value(cell: &Cell, column: &SqlColumnMetadata) -> Result<SqlValue, SqlRefusal> {
    let text = text_of(cell);
    match text.trim().to_ascii_lowercase().as_str() {
        "true" | "t" | "1" => Ok(SqlValue::booleanValue(true)),
        "false" | "f" | "0" => Ok(SqlValue::booleanValue(false)),
        _ => Err(unreturnable(column)),
    }
}

/// A TINYINT, SMALLINT, INTEGER or BIGINT column's value.
fn long_value(cell: &Cell, column: &SqlColumnMetadata) -> Result<SqlValue, SqlRefusal> {
    match cell {
        Cell::Integer(value) => Ok(SqlValue::longValue(*value)),
        Cell::Real(value) if value.fract() == 0.0 => Ok(SqlValue::longValue(*value as i64)),
        Cell::Text(text) => text
            .trim()
            .parse::<i64>()
            .map(SqlValue::longValue)
            .map_err(|_| unreturnable(column)),
        _ => Err(unreturnable(column)),
    }
}

/// A REAL or DOUBLE column's value: `doubleValue`, "except NaN and infinities, which are
/// `stringValue` (`NaN`, `Infinity`, `-Infinity`)".
fn double_value(cell: &Cell, column: &SqlColumnMetadata) -> Result<SqlValue, SqlRefusal> {
    let value = match cell {
        Cell::Real(value) => *value,
        Cell::Integer(value) => *value as f64,
        Cell::Text(text) => text.trim().parse::<f64>().map_err(|_| unreturnable(column))?,
        _ => return Err(unreturnable(column)),
    };
    if value.is_nan() {
        return Ok(SqlValue::stringValue("NaN".to_string()));
    }
    if value.is_infinite() {
        return Ok(SqlValue::stringValue(
            if value.is_sign_negative() {
                "-Infinity"
            } else {
                "Infinity"
            }
            .to_string(),
        ));
    }
    Ok(SqlValue::doubleValue(value))
}

/// A DECIMAL column's value as `stringValue` carries it: the exact form, "in plain
/// notation", at the column's own scale — which is no wider than a decimal of that catalog
/// type can be ([`DECIMAL_PRECISION`]), so what one value lays out is bounded here as well
/// as where the type was read.
fn decimal_text(cell: &Cell, scale: Option<i32>) -> String {
    let digits = scale
        .unwrap_or(DEFAULT_DECIMAL_SCALE)
        .clamp(DEFAULT_DECIMAL_SCALE, *DECIMAL_PRECISION.end()) as usize;
    match cell {
        Cell::Integer(value) => format!("{:.digits$}", *value as f64),
        Cell::Real(value) => format!("{value:.digits$}"),
        // Text the column already holds in its exact form is that form.
        other => text_of(other),
    }
}

/// An ARRAY, STRUCT or MAP column's value, "as JSON text".
///
/// The value is reported only where the data behind the column really is that text; a
/// complex value in another form is one "of a type the service cannot return", which
/// `SqlValue$stringValue` says fails the request.
fn json_value(cell: &Cell, column: &SqlColumnMetadata) -> Result<SqlValue, SqlRefusal> {
    let text = text_of(cell);
    match ::serde_json::from_str::<::serde_json::Value>(&text) {
        Ok(_) => Ok(SqlValue::jsonValue(text)),
        Err(_) => Err(unreturnable(column)),
    }
}

/// The bytes a VARBINARY column's value carries.
fn blob_bytes(cell: &Cell) -> Vec<u8> {
    match cell {
        Cell::Blob(bytes) => bytes.clone(),
        other => text_of(other).into_bytes(),
    }
}

/// One value as the TEXT it stands for.
fn text_of(cell: &Cell) -> String {
    match cell {
        Cell::Null => String::new(),
        Cell::Integer(value) => value.to_string(),
        Cell::Real(value) => value.to_string(),
        Cell::Text(text) => text.clone(),
        Cell::Blob(bytes) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// How many bytes of this process's memory one reported value holds, for the bound on one
/// answer.
fn value_bytes(value: &SqlValue) -> usize {
    match value {
        SqlValue::nullValue(_) | SqlValue::booleanValue(_) => 1,
        SqlValue::longValue(_) | SqlValue::doubleValue(_) => 8,
        SqlValue::stringValue(text) | SqlValue::jsonValue(text) => text.len(),
        SqlValue::blobValue(bytes) => bytes.len(),
    }
}

/// The refusal a value the service has no member for draws: `SqlValue$stringValue` — "A
/// non-null value of a type the service cannot return fails the request with
/// ValidationException (cast the column to VARCHAR)."
fn unreturnable(column: &SqlColumnMetadata) -> SqlRefusal {
    invalid(
        STATEMENT_FIELD,
        format!(
            "The column {} holds a non-null value this service cannot return as its {} type. \
             Cast the column to VARCHAR.",
            column.name, column.r#type
        ),
    )
}

/// The modelled 404 for a table the account's Data Catalog does not hold.
///
/// `ResourceType` names no Data Catalog table, so the error reports the ARN the request
/// carried as its `resourceId` and nothing for the type.
fn table_not_found(arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("AWS Glue table not found: {arn}"),
        resource_id: Some(arn.to_string()),
        resource_type: None,
    }
}

/// The modelled 400 for a query this service refuses, naming the input member it is about.
fn invalid(field: &str, message: impl Into<String>) -> SqlRefusal {
    SqlRefusal::Invalid(super::field_validation(field, message))
}
