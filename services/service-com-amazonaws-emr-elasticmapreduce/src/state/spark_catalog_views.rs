// SPDX-License-Identifier: CC0-1.0

//! The VIEWS a Spark session DEFINES in the cluster's Hive metastore, which for a cluster whose
//! metastore is the AWS Glue Data Catalog are records of that catalog.
//!
//! A Spark SQL session defines a view with a `CREATE VIEW`, and the session's catalog is what
//! holds it: a Spark driver resolves the name, ANALYSES the body against the relations the name
//! resolves to, and registers the view in the metastore — so the next statement, and every other
//! reader of that catalog, finds it. Two kinds of view are defined that way, and this module
//! applies both against the catalog this emulator holds:
//!
//! * a HIVE view — a plain `CREATE VIEW` — which the metastore holds as an entry of type
//!   [`VIEW_TABLE_TYPE`] carrying the query it was defined by and the columns that query
//!   projects;
//! * a DATA CATALOG view — the `MULTI DIALECT` form — which is the same entry plus the view
//!   definition the catalog keeps for it ("a structure that contains all the information that
//!   defines the view", `TableInput$ViewDefinition`): the dialect representation of the query,
//!   the base tables it is made of ("a list of base table ARNs that make up the view",
//!   `ViewDefinitionInput$SubObjects`), the definer it runs as and whether it is PROTECTED.
//!
//! Nothing is reported as defined that was not. The body is run by the same engine every other
//! statement of the session is ([`super::step_sql_engine`]), so a view over a relation the
//! metastore holds nothing under fails with the driver's own analysis failure, the columns the
//! entry carries are the columns the body really projects, and the entry is written into the one
//! catalog this emulator holds — the view a later `GetTable` reads is the view this statement
//! defined.
//!
//! # Who may define one
//!
//! Defining a view is a WRITE of the metastore made by the role the work runs as, so it is
//! authorized exactly as every other metastore call of that work is
//! ([`super::step_catalog_access`]): the Glue action that writes a catalog entry, on the catalog,
//! the database and the entry itself.
//!
//! A view that runs as its DEFINER — the security a Data Catalog view is defined with — is read
//! by its readers with the definer's own permissions on the tables beneath it, so the definer has
//! to hold the Lake Formation `SELECT` on each of those tables when the view is defined; where
//! Lake Formation governs the catalog and grants it none, the catalog refuses the definition with
//! its own insufficient-permission error rather than registering a view whose reads nothing
//! authorizes. A catalog Lake Formation says nothing about governs nothing, which withholds no
//! definition — the reading every other Lake Formation decision in this tree takes.

use ::service_com_amazonaws_glue_awsglue::ops::types::{
    Column as GlueColumn, StorageDescriptor, TableInput, ViewDefinitionInput,
    ViewRepresentationInput,
};
use ::service_com_amazonaws_glue_awsglue::state as glue_state;
use glue_state::lake_formation::CatalogPermissions;

use super::step_sql_engine::{SessionView, SqlFault, StatementResult};
use super::*;

/// The `TableType` the metastore holds a view under, which is what every reader of the catalog
/// tells a view from a table by.
pub const VIEW_TABLE_TYPE: &str = "VIRTUAL_VIEW";

/// The `ViewDialect` a representation defined by a Spark session carries: "a parameter that
/// specifies the engine type of a specific representation" (`ViewRepresentationInput$Dialect`),
/// whose modelled values are `REDSHIFT | ATHENA | SPARK`.
const SPARK_DIALECT: &str = "SPARK";

/// How many base tables one view definition records, from the member's own modelled bound:
/// `ViewDefinitionInput$SubObjects` is a list of at most 10 ARNs.
const MAX_SUB_OBJECTS: usize = 10;

/// `FailureDetails$Reason` for a statement the catalog refused because the view it defines is a
/// multi-dialect view that is not PROTECTED.
pub const VIEW_NOT_PROTECTED_REASON: &str = "A Data Catalog view is defined as a PROTECTED view.";

/// `FailureDetails$Reason` for a statement the catalog refused because the name it defines is
/// already taken.
pub const VIEW_ALREADY_EXISTS_REASON: &str = "The metastore already holds that name.";

/// `FailureDetails$Reason` for a statement the catalog refused because Lake Formation grants the
/// view's definer no `SELECT` on a table the view is made of.
pub const DEFINER_SELECT_REASON: &str =
    "Lake Formation grants the view's definer no access to a table the view reads.";

/// The Glue action that WRITES a catalog entry, which is what the metastore client does to
/// register a view.
///
/// SOURCE: the Glue action that creates a table (`CreateTable`), named on the resources Glue
/// publishes it on, exactly as the metastore client's other calls are
/// ([`super::step_catalog_access`]).
pub const CREATE_TABLE_ACTION: &str = "glue:CreateTable";

/// The Glue action that REPLACES one, for a definition that replaces a view already held.
pub const UPDATE_TABLE_ACTION: &str = "glue:UpdateTable";

/// The Glue action that REMOVES one, which is what a `DROP VIEW` does.
pub const DELETE_TABLE_ACTION: &str = "glue:DeleteTable";

/// What the SECURITY of a view says its readers read it with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ViewSecurity {
    /// `SECURITY DEFINER`: the view is read with the permissions of the principal that defined
    /// it, which is what a Data Catalog view is defined with.
    Definer,
    /// `SECURITY INVOKER`: each reader reads it with its own permissions.
    Invoker,
}

/// The view DDL one statement of a session submits.
#[derive(Debug, Clone)]
pub(super) enum ViewDdl {
    /// A `CREATE [OR REPLACE] [PROTECTED] [MULTI DIALECT] VIEW … AS <query>`.
    Create(CreateView),
    /// A `DROP VIEW [IF EXISTS] <name>`.
    Drop(DropView),
}

/// One `CREATE … VIEW`, as the session submitted it.
#[derive(Debug, Clone)]
pub(super) struct CreateView {
    /// The view the statement defines, resolved in the session's current database when the name
    /// carries no database of its own.
    pub(super) target: TableReference,
    /// Whether the statement declares the view a MULTI DIALECT view, which is the Data Catalog's
    /// own kind of view rather than the metastore's Hive view.
    pub(super) multi_dialect: bool,
    /// Whether it declares it PROTECTED, the flag that "instructs the engine not to push
    /// user-provided operations into the logical plan of the view during query planning"
    /// (`ViewDefinitionInput$IsProtected`).
    pub(super) protected: bool,
    /// What the statement says its readers read it with, and `None` where it says nothing.
    pub(super) security: Option<ViewSecurity>,
    /// Whether an existing view of that name is REPLACED by this definition.
    pub(super) or_replace: bool,
    /// Whether a name already defined leaves this statement doing nothing rather than failing.
    pub(super) if_not_exists: bool,
    /// The whole statement as the session submitted it, which is the text a dialect
    /// representation of the view carries.
    pub(super) statement: String,
    /// The body the view is defined by: the query after `AS`.
    pub(super) query: String,
}

/// One `DROP VIEW`.
#[derive(Debug, Clone)]
pub(super) struct DropView {
    /// The view the statement drops.
    pub(super) target: TableReference,
    /// Whether a name the metastore holds no view under leaves this statement doing nothing.
    pub(super) if_exists: bool,
}

/// The view DDL `text` is, or `None` for text that defines or drops no view.
///
/// The reading is the GRAMMAR's rather than a match on the text: the keywords a view definition
/// is spelled with are consumed in the order the grammar lists them, the name is read as an
/// identifier and everything after `AS` is the body. Text whose keywords do not line up is no
/// view DDL at all, and is left to the rest of the engine to answer for.
pub(super) fn read_view_ddl(text: &str, database: &str) -> Option<ViewDdl> {
    let text = text.trim().trim_end_matches(';').trim();
    if let Some(rest) = keyword(text, "DROP") {
        let rest = keyword(rest, "VIEW")?;
        let (rest, if_exists) = match keyword(rest, "IF").and_then(|rest| keyword(rest, "EXISTS")) {
            Some(rest) => (rest, true),
            None => (rest, false),
        };
        let (name, rest) = identifier(rest)?;
        if !rest.trim().is_empty() {
            return None;
        }
        return Some(ViewDdl::Drop(DropView {
            target: view_reference(&name, database)?,
            if_exists,
        }));
    }
    let rest = keyword(text, "CREATE")?;
    let (rest, or_replace) = match keyword(rest, "OR").and_then(|rest| keyword(rest, "REPLACE")) {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    let (rest, protected) = match keyword(rest, "PROTECTED") {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    let (rest, multi_dialect) = match keyword(rest, "MULTI").and_then(|rest| keyword(rest, "DIALECT"))
    {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    let rest = keyword(rest, "VIEW")?;
    let (rest, if_not_exists) = match keyword(rest, "IF")
        .and_then(|rest| keyword(rest, "NOT"))
        .and_then(|rest| keyword(rest, "EXISTS"))
    {
        Some(rest) => (rest, true),
        None => (rest, false),
    };
    let (name, rest) = identifier(rest)?;
    let rest = keyword(rest, "SECURITY").unwrap_or(rest);
    let (rest, security) = match (keyword(rest, "DEFINER"), keyword(rest, "INVOKER")) {
        (Some(rest), _) => (rest, Some(ViewSecurity::Definer)),
        (_, Some(rest)) => (rest, Some(ViewSecurity::Invoker)),
        _ => (rest, None),
    };
    let query = keyword(rest, "AS")?.trim();
    if query.is_empty() {
        return None;
    }
    Some(ViewDdl::Create(CreateView {
        target: view_reference(&name, database)?,
        multi_dialect,
        protected,
        security,
        or_replace,
        if_not_exists,
        statement: text.to_string(),
        query: query.to_string(),
    }))
}

/// What `rest` holds after the keyword `word`, or `None` when it does not begin with it.
///
/// A keyword is matched without regard to case, as every SQL keyword is, and only where it ENDS
/// there: a name that merely starts with those letters (`viewer`) is no keyword.
fn keyword<'a>(rest: &'a str, word: &str) -> Option<&'a str> {
    let trimmed = rest.trim_start();
    let candidate = trimmed.get(..word.len())?;
    if !candidate.eq_ignore_ascii_case(word) {
        return None;
    }
    let after = &trimmed[word.len()..];
    let ends = after
        .chars()
        .next()
        .is_none_or(|character| !character.is_alphanumeric() && character != '_');
    ends.then_some(after)
}

/// The identifier `rest` begins with and what follows it: a name, possibly qualified and possibly
/// quoted the way a dialect quotes one.
///
/// A quoted part keeps everything inside its quotes, so a name holding a separator or a space is
/// one part; an unquoted part ends at the first character no identifier carries.
fn identifier(rest: &str) -> Option<(String, &str)> {
    let trimmed = rest.trim_start();
    let mut name = String::new();
    let mut remaining = trimmed;
    loop {
        let mut characters = remaining.char_indices();
        let (_, first) = characters.next()?;
        if first == '`' || first == '"' {
            let closing = remaining[first.len_utf8()..].find(first)?;
            let end = first.len_utf8() + closing;
            name.push_str(&remaining[first.len_utf8()..end]);
            remaining = &remaining[end + first.len_utf8()..];
        } else {
            let end = remaining
                .find(|character: char| {
                    !character.is_alphanumeric() && character != '_' && character != '-'
                })
                .unwrap_or(remaining.len());
            if end == 0 {
                return None;
            }
            name.push_str(&remaining[..end]);
            remaining = &remaining[end..];
        }
        match remaining.strip_prefix('.') {
            Some(after) => {
                name.push('.');
                remaining = after;
            }
            None => break,
        }
    }
    (!name.is_empty()).then_some((name, remaining))
}

/// The view a name addresses: its last two parts are the database and the view, the way every
/// other relation name of a statement is resolved ([`super::table_reference`]), and a name with no
/// database of its own resolves in the session's current one.
fn view_reference(name: &str, database: &str) -> Option<TableReference> {
    let parts: Vec<&str> = name.split('.').map(unquote).collect();
    let (qualifier, view) = match parts.as_slice() {
        [view] => (database, *view),
        [qualifier, view] | [_, qualifier, view] => (*qualifier, *view),
        _ => return None,
    };
    (!qualifier.is_empty() && !view.is_empty()).then(|| TableReference {
        database: qualifier.to_string(),
        name: view.to_string(),
    })
}

/// Everything deciding one view definition needs beyond the statement itself.
pub(super) struct ViewDefiner<'a> {
    /// The role the work runs as, which is the principal a view defined by it runs as.
    pub(super) role_arn: Option<&'a str>,
    /// The Region the work's calls are made in, which is the Region whose catalog the view is
    /// registered in and the Region the base tables' ARNs name.
    pub(super) region: &'a str,
    /// What Lake Formation says that role holds in this catalog, and `None` where it said
    /// nothing at all — which withholds no definition.
    pub(super) governance: Option<&'a CatalogPermissions>,
}

/// Apply one view DDL against the Data Catalog, answering what the statement came to.
///
/// `access` is what the role the work runs as may do in the metastore, used exactly as a statement
/// that reads those relations uses it: the view's body is RESOLVED as that role, and the entry the
/// definition writes is written as that role.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_view_ddl(
    catalog: &::engine::ServiceState<glue_state::ComAmazonawsGlueAwsglueState>,
    catalog_id: &str,
    access: Option<&StepCatalogAccess>,
    definer: &ViewDefiner<'_>,
    ddl: &ViewDdl,
    database: &str,
    now: SystemTime,
    views: &[SessionView],
) -> Result<StatementResult, SqlFault> {
    match ddl {
        ViewDdl::Create(view) => create_view(
            catalog, catalog_id, access, definer, view, database, now, views,
        ),
        ViewDdl::Drop(view) => drop_view(catalog, catalog_id, access, view),
    }
}

/// Define one view in the catalog, or answer the refusal the catalog answered with.
#[allow(clippy::too_many_arguments)]
fn create_view(
    catalog: &::engine::ServiceState<glue_state::ComAmazonawsGlueAwsglueState>,
    catalog_id: &str,
    access: Option<&StepCatalogAccess>,
    definer: &ViewDefiner<'_>,
    view: &CreateView,
    database: &str,
    now: SystemTime,
    views: &[SessionView],
) -> Result<StatementResult, SqlFault> {
    // A view of the DATA CATALOG is defined as a PROTECTED view: the catalog holds the definition
    // every engine reads the view by, so one that is not protected is refused rather than
    // registered as a definition no engine is held to.
    if view.multi_dialect && !view.protected {
        return Err(SqlFault::Driver(StepFailure {
            reason: VIEW_NOT_PROTECTED_REASON.to_string(),
            message: view_not_protected_message(&view.target),
        }));
    }
    let Some(body) = parse_statements(&view.query) else {
        return Err(SqlFault::NotPerformed);
    };
    let [body] = body.as_slice() else {
        return Err(SqlFault::NotPerformed);
    };
    if !reads_only(body) {
        return Err(SqlFault::NotPerformed);
    }
    // What the view is MADE OF: the tables its body resolves in the metastore, which are the base
    // tables the definition records and the tables its definer has to be able to read.
    let sources = super::step_sql_engine::catalog_references(body, database, views);
    // Whether the name is free, and whether what is already there is a view this definition may
    // replace, decided before anything is read: the statement defines nothing in either case.
    let existing = stored_kind(&catalog.lock(), catalog_id, &view.target);
    match existing {
        StoredKind::Table => {
            return Err(SqlFault::Driver(StepFailure {
                reason: VIEW_ALREADY_EXISTS_REASON.to_string(),
                message: table_already_exists_message(&view.target),
            }))
        }
        StoredKind::View if view.if_not_exists => return Ok(StatementResult::Applied),
        StoredKind::View if !view.or_replace => {
            return Err(SqlFault::Driver(StepFailure {
                reason: VIEW_ALREADY_EXISTS_REASON.to_string(),
                message: view_already_exists_message(&view.target),
            }))
        }
        StoredKind::View | StoredKind::Absent => {}
    }
    // The WRITE this definition is, authorized as the role the work runs as — a definition that
    // replaces a view already held is the write that replaces a catalog entry.
    let written = if matches!(existing, StoredKind::View) {
        UPDATE_TABLE_ACTION
    } else {
        CREATE_TABLE_ACTION
    };
    if let Some(refused) =
        access.and_then(|access| access.entry_write_refusal(written, &view.target))
    {
        return Err(SqlFault::Driver(refused));
    }
    // A view read with its DEFINER's permissions is read with what that principal may read, so the
    // definer holds the `SELECT` on every table beneath it when the view is defined. A view read
    // by each INVOKER with its own permissions asks nothing of the definer.
    if view.security != Some(ViewSecurity::Invoker) {
        if let Some(permissions) = definer.governance {
            for source in &sources {
                if permissions
                    .table_read_scope(&source.database, &source.name)
                    .is_none()
                {
                    return Err(SqlFault::Driver(StepFailure {
                        reason: DEFINER_SELECT_REASON.to_string(),
                        message: definer_select_message(source),
                    }));
                }
            }
        }
    }
    // The relations the body reads are RESOLVED in the metastore, which is a call of the role the
    // work runs as: a body naming a table that role may not read is refused with the catalog's own
    // error before anything is defined, exactly as a statement that reads it is.
    if let Some(access) = access {
        for source in &sources {
            if let Some(refused) = access.table_refusal(source) {
                return Err(SqlFault::Driver(refused));
            }
        }
    }
    // The body is ANALYSED against what the metastore declares for those relations, and the
    // columns the definition records are the columns it really projects. A body the catalog or
    // the engine refused is the statement's own failure.
    let projected = super::step_sql_engine::projected_columns(
        catalog, catalog_id, body, database, views,
    )?;
    let columns: Vec<GlueColumn> = projected
        .columns
        .iter()
        .map(|column| GlueColumn {
            name: column.name.clone(),
            r#type: Some(
                super::spark_session_sql::spark_type(column.declared_type.as_deref())
                    .unwrap_or(DEFAULT_COLUMN_TYPE)
                    .to_string(),
            ),
            ..GlueColumn::default()
        })
        .collect();
    let input = view_input(view, definer, &columns, &sources);
    let mut store = catalog.lock();
    let Some(entry) = store.database_in_any_region_mut(catalog_id, &view.target.database) else {
        return Err(SqlFault::Driver(StepFailure {
            reason: TABLE_NOT_FOUND_REASON.to_string(),
            message: table_not_found_message(&view.target),
        }));
    };
    let database_name = entry.name.clone();
    let key = glue_state::fold_name(&view.target.name);
    match entry.tables.get_mut(&key) {
        // A definition that REPLACES a view already held is a write of that entry's definition,
        // which is what moves its version and archives the one it replaces.
        Some(held) => held.apply_input(&input, now, true),
        None => {
            if !entry.can_store_table() {
                return Err(SqlFault::NotPerformed);
            }
            entry.tables.insert(
                key,
                glue_state::TableEntry::from_input(
                    &input,
                    &database_name,
                    catalog_id,
                    // `CreatedBy` is "the person or entity who created the table", and the
                    // principal that created this one is the role the work runs as — the
                    // identity every metastore call of this session is made with, and the one
                    // the definition names as the view's definer. That is also the principal
                    // Lake Formation renders a table's creation-time grants for, so a view
                    // this session defines is one its definer can read back. Work that named
                    // no role creates it as the identity this emulator's own credential
                    // speaks for.
                    Some(
                        definer
                            .role_arn
                            .map_or_else(glue_state::request_principal, str::to_string),
                    ),
                    now,
                ),
            );
        }
    }
    Ok(StatementResult::Applied)
}

/// Drop one view from the catalog, or answer the refusal the catalog answered with.
fn drop_view(
    catalog: &::engine::ServiceState<glue_state::ComAmazonawsGlueAwsglueState>,
    catalog_id: &str,
    access: Option<&StepCatalogAccess>,
    view: &DropView,
) -> Result<StatementResult, SqlFault> {
    if let Some(refused) =
        access.and_then(|access| access.entry_write_refusal(DELETE_TABLE_ACTION, &view.target))
    {
        return Err(SqlFault::Driver(refused));
    }
    let mut store = catalog.lock();
    let not_found = || {
        if view.if_exists {
            Ok(StatementResult::Applied)
        } else {
            Err(SqlFault::Driver(StepFailure {
                reason: TABLE_NOT_FOUND_REASON.to_string(),
                message: table_not_found_message(&view.target),
            }))
        }
    };
    let Some(entry) = store.database_in_any_region_mut(catalog_id, &view.target.database) else {
        return not_found();
    };
    let key = glue_state::fold_name(&view.target.name);
    match entry.tables.get(&key) {
        // A `DROP VIEW` names a VIEW, so an entry of that name that is a table is not what it
        // addresses and is left exactly where it is.
        Some(held) if !is_view(held) => Err(SqlFault::Driver(StepFailure {
            reason: VIEW_ALREADY_EXISTS_REASON.to_string(),
            message: not_a_view_message(&view.target),
        })),
        Some(_) => {
            entry.tables.remove(&key);
            Ok(StatementResult::Applied)
        }
        None => not_found(),
    }
}

/// The type a column of a view whose projection the engine declared no storage class for is
/// recorded under: a computed column answers the values it answers, and the catalog records a
/// column it knows no narrower type for as text.
const DEFAULT_COLUMN_TYPE: &str = "string";

/// What the catalog already holds under a view's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StoredKind {
    /// Nothing at all.
    Absent,
    /// A view, which a definition may replace.
    View,
    /// A table, which a view definition never replaces.
    Table,
}

/// What the catalog holds under `target`.
fn stored_kind(
    store: &glue_state::ComAmazonawsGlueAwsglueState,
    catalog_id: &str,
    target: &TableReference,
) -> StoredKind {
    let held = store
        .database_in_any_region(catalog_id, &target.database)
        .and_then(|database| database.tables.get(&glue_state::fold_name(&target.name)));
    match held {
        None => StoredKind::Absent,
        Some(entry) if is_view(entry) => StoredKind::View,
        Some(_) => StoredKind::Table,
    }
}

/// Whether a stored entry IS a view: its own `TableType`, which is what every reader of the
/// catalog tells a view from a table by.
pub(super) fn is_view(entry: &glue_state::TableEntry) -> bool {
    entry
        .table_type
        .as_deref()
        .is_some_and(|table_type| table_type.eq_ignore_ascii_case(VIEW_TABLE_TYPE))
}

/// The catalog definition one view definition writes.
///
/// The entry is a view of the metastore — its type, the query it was defined by and the columns
/// that query projects over a storage descriptor with no location, because there is no data under
/// a view — and a MULTI DIALECT view carries the definition the Data Catalog keeps for it beside
/// that.
fn view_input(
    view: &CreateView,
    definer: &ViewDefiner<'_>,
    columns: &[GlueColumn],
    sources: &[TableReference],
) -> TableInput {
    TableInput {
        name: view.target.name.clone(),
        table_type: Some(VIEW_TABLE_TYPE.to_string()),
        view_original_text: Some(view.query.clone()),
        view_expanded_text: Some(view.query.clone()),
        storage_descriptor: Some(StorageDescriptor {
            columns: Some(columns.to_vec()),
            // A view has no data, so its location is empty rather than absent: the catalog holds
            // a storage descriptor for it with nothing under it.
            location: Some(String::new()),
            ..StorageDescriptor::default()
        }),
        view_definition: view.multi_dialect.then(|| ViewDefinitionInput {
            is_protected: Some(view.protected),
            definer: definer.role_arn.map(str::to_string),
            representations: Some(vec![ViewRepresentationInput {
                dialect: Some(SPARK_DIALECT.to_string()),
                view_original_text: Some(view.statement.clone()),
                view_expanded_text: Some(view.query.clone()),
                ..ViewRepresentationInput::default()
            }]),
            sub_objects: Some(
                sources
                    .iter()
                    .take(MAX_SUB_OBJECTS)
                    .map(|source| table_arn(definer.region, source))
                    .collect(),
            ),
            ..ViewDefinitionInput::default()
        }),
        ..TableInput::default()
    }
}

/// The ARN one base table of a view is recorded under: the table resource Glue publishes under
/// its catalog's own ARN, which is what [`super::step_catalog_access`] authorizes a call on it on.
fn table_arn(region: &str, table: &TableReference) -> String {
    ::engine::emulator_arn(
        "glue",
        region,
        &format!("table/{}/{}", table.database, table.name),
    )
}

/// What the catalog answers when the view a definition declares a MULTI DIALECT view is not
/// PROTECTED.
///
/// The one variable part is the view the statement named, taken from the statement; the rest
/// states the rule the catalog holds such a definition to.
#[must_use]
pub fn view_not_protected_message(view: &TableReference) -> String {
    format!(
        "Cannot define the Data Catalog view {}.{}: a multi dialect view is defined as a \
         PROTECTED view.",
        view.database, view.name
    )
}

/// What a Spark driver raises when the name a `CREATE VIEW` defines is already a TABLE of the
/// metastore.
///
/// The driver words both cases of a name already held the same way, because it is one check
/// against the relation the catalog holds: the view it was asked to create exists already, and
/// the statement that would replace or drop it is the one the sentence names. The variable part
/// is the name the statement defined, taken from the statement.
#[must_use]
pub fn table_already_exists_message(view: &TableReference) -> String {
    view_already_exists_message(view)
}

/// What it raises when the name is already a VIEW and the statement did not say to replace it:
/// the sentence a Spark driver's own view definition raises for a name the catalog already
/// holds, naming the statements that would replace or drop it.
#[must_use]
pub fn view_already_exists_message(view: &TableReference) -> String {
    format!(
        "Cannot create view {}.{}, because it already exists. Please use \"CREATE OR REPLACE \
         VIEW\" to replace, or use \"DROP VIEW\" first.",
        view.database, view.name
    )
}

/// What it raises when a `DROP VIEW` names an entry the metastore holds as a table: the
/// sentence a Spark driver raises for a drop of the wrong kind of relation, naming the
/// statement that drops the kind the catalog really holds.
#[must_use]
pub fn not_a_view_message(view: &TableReference) -> String {
    format!(
        "Cannot drop a table with DROP VIEW: {}.{}. Please use DROP TABLE instead.",
        view.database, view.name
    )
}

/// What the catalog answers when Lake Formation grants the view's definer no access to a table the
/// view reads: the sentence that catalog words an insufficient Lake Formation permission with
/// (`::service_com_amazonaws_glue_awsglue::state::messages`), naming the permission a read of a
/// table's data needs and the table it is required on.
#[must_use]
pub fn definer_select_message(source: &TableReference) -> String {
    glue_state::messages::insufficient_lake_formation_permission(
        SELECT_PERMISSION,
        &format!("{}.{}", source.database, source.name),
    )
}

/// The Lake Formation permission a read of a table's DATA needs, which is what a view read with
/// its definer's permissions needs on the tables beneath it, in the display form that service's
/// own refusals name a permission in.
const SELECT_PERMISSION: &str = "Select";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the view DDL a session submits is read off the statement's own keywords — the kind of
    /// view, whether it is protected, whether it replaces one, the security its readers read it
    /// with, the name it defines and the body it is defined by — and text that is no view DDL is
    /// read as none.
    ///
    /// The rows differ along what the rule generalises over: the kind of view, each modifier the
    /// grammar admits, how the name is qualified and quoted, and the statement classes that are no
    /// view DDL at all.
    #[test]
    fn a_view_definition_is_read_off_its_own_keywords() {
        // (case, statement, the view it defines as `<database>.<name>`, multi dialect, protected)
        let defined: &[(&str, &str, &str, bool, bool)] = &[
            (
                "a plain Hive view",
                "CREATE VIEW readable AS SELECT id FROM sales.orders",
                "shop.readable",
                false,
                false,
            ),
            (
                "a protected multi dialect view with a security clause",
                "CREATE PROTECTED MULTI DIALECT VIEW sales.protected_view SECURITY DEFINER AS \
                 SELECT id FROM sales.orders",
                "sales.protected_view",
                true,
                true,
            ),
            (
                "an unprotected multi dialect view",
                "create multi dialect view sales.plain_view as select 1 as one",
                "sales.plain_view",
                true,
                false,
            ),
            (
                "a replacement of a view named in a catalog-qualified name",
                "CREATE OR REPLACE VIEW glue_catalog.sales.v AS SELECT 1 AS one",
                "sales.v",
                false,
                false,
            ),
            (
                "a quoted name",
                "CREATE VIEW `sales`.`quoted` AS SELECT 1 AS one",
                "sales.quoted",
                false,
                false,
            ),
            (
                "a definition that tolerates a name already defined",
                "CREATE VIEW IF NOT EXISTS sales.kept AS SELECT 1 AS one;",
                "sales.kept",
                false,
                false,
            ),
        ];
        for (case, statement, target, multi_dialect, protected) in defined {
            let read = read_view_ddl(statement, "shop");
            let Some(ViewDdl::Create(view)) = read else {
                panic!("case {case}: expected a view definition, got {read:?}");
            };
            assert_eq!(
                format!("{}.{}", view.target.database, view.target.name),
                *target,
                "case {case}: expected the view {target}, got {:?}",
                view.target
            );
            assert_eq!(
                (view.multi_dialect, view.protected),
                (*multi_dialect, *protected),
                "case {case}: expected multi dialect {multi_dialect} and protected {protected}, \
                 got {:?}",
                (view.multi_dialect, view.protected)
            );
            assert!(
                view.query.to_ascii_uppercase().starts_with("SELECT"),
                "case {case}: expected the body after AS, got {:?}",
                view.query
            );
        }
        // Text that defines no view: another statement class, a definition with no body, and a
        // name that merely begins with a keyword. A reading that cannot be completed answers
        // none rather than part of one, whatever the text is.
        let oversized = format!("CREATE VIEW sales.{} AS SELECT 1", "n".repeat(100_000));
        for (case, statement) in [
            ("a query", "SELECT id FROM sales.orders".to_string()),
            ("a table definition", "CREATE TABLE sales.t (id INT)".to_string()),
            ("a view definition with no body", "CREATE VIEW sales.v".to_string()),
            (
                "a definition truncated before its name",
                "CREATE PROTECTED MULTI DIALECT VIEW".to_string(),
            ),
            (
                "a definition whose quoted name is never closed",
                "CREATE VIEW `sales`.`unclosed AS SELECT 1".to_string(),
            ),
            (
                "a word that only begins with one",
                "CREATEVIEW sales.v AS SELECT 1".to_string(),
            ),
            ("nothing at all", String::new()),
        ] {
            assert!(
                read_view_ddl(&statement, "shop").is_none(),
                "case {case}: expected no view DDL to be read"
            );
        }
        // A name longer than any catalog holds is still READ as the definition it is — what
        // bounds the text is the bound on the statement a session may submit at all
        // (`super::spark_session_sql`), ahead of this reading.
        let read = read_view_ddl(&oversized, "shop");
        assert!(
            matches!(read, Some(ViewDdl::Create(_))),
            "case an oversized name: expected the definition to be read, got {read:?}"
        );
        let dropped = read_view_ddl("DROP VIEW IF EXISTS sales.gone", "shop");
        let Some(ViewDdl::Drop(drop)) = dropped else {
            panic!("case a drop: expected a drop, got {dropped:?}");
        };
        assert!(
            drop.if_exists && drop.target.name == "gone" && drop.target.database == "sales",
            "case a drop: expected the view sales.gone tolerated absent, got {drop:?}"
        );
    }
}
