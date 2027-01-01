// SPDX-License-Identifier: CC0-1.0

//! WHAT CALLER SQL MAY DO inside this data plane: the authorizer every connection carries and
//! the two allow-lists it reads.
//!
//! The statement a Data API call carries is run by a real engine, so every host primitive that
//! engine ships with has to be taken away deliberately. This module is the DEFAULT-DENY rule
//! that does it ([`confine_to_data_plane`], installed by [`Database::open`] before any caller
//! statement can reach the connection) and the two lists it admits by name: the pure functions
//! a statement may compute with ([`PERMITTED_FUNCTIONS`]) and the schema introspection this
//! data plane itself runs ([`SCHEMA_INTROSPECTION_PRAGMAS`]). Both are ALLOW-LISTS, so a
//! capability a future engine build adds is refused until it is reviewed and named here.

use super::*;

/// The only pragmas caller SQL — and this module's own schema introspection — may
/// run: `table_info`/`table_xinfo` report the columns a table declares, which is
/// where `columnMetadata`'s types and nullability come from, and `data_version`
/// reports only whether ANOTHER connection has committed to this database since
/// this one last looked ([`Database::committed_elsewhere`]). They read this
/// database's own schema and its own commit mark and nothing else; every other
/// pragma (temp-file paths, journal and schema-writing switches) is refused. The
/// first two names, prefixed `pragma_`, are the only virtual-table modules a
/// statement reaches, so one rule governs both the statement form (`PRAGMA
/// table_info(t)`) and the table-valued form (`pragma_table_info(t)`) this module
/// itself queries.
pub(super) const SCHEMA_INTROSPECTION_PRAGMAS: &[&str] = &["table_info", "table_xinfo", "data_version"];

/// Every SQL function caller SQL may call — an ALLOW-LIST, so a function a future
/// SQLite or `rusqlite` build defines is refused until it is reviewed and named
/// here, rather than allowed because no one added it to a list of refusals.
///
/// The names are SQLite's own documented library functions: the core scalar
/// functions (<https://sqlite.org/lang_corefunc.html>), the date and time
/// functions (<https://sqlite.org/lang_datefunc.html>) and the three date and
/// time KEYWORDS the engine resolves as functions of the same names
/// (<https://sqlite.org/lang_expr.html>), the aggregate functions
/// (<https://sqlite.org/lang_aggfunc.html>), the built-in window functions
/// (<https://sqlite.org/windowfunctions.html>), the math functions
/// (<https://sqlite.org/lang_mathfunc.html>) and the JSON functions
/// (<https://sqlite.org/json1.html>) — every one of which computes over the
/// values in this database, or over the clock, and nothing else.
///
/// The ONE function beside them is this data plane's own reader of a binary value's
/// input format (`postgres::binary_input_reader`), which [`Database::open`] defines
/// and the authorizer admits by that same name.
///
/// `repeat` is the one function of the DATABASE's own library that the engine behind this
/// data plane does not have: both of the engines this API serves document
/// `repeat(string, count)` ("Repeats string the specified number of times"), so
/// [`Database::open`] defines it and it is named here like any other function caller SQL
/// may call. It computes over its arguments and nothing else.
///
/// The DATE AND TIME built-ins of the two engines are not named here either: they belong to
/// the dialect of the engine the addressed cluster RUNS rather than to this list, so they are
/// defined from the one table every surface of a cluster reads
/// ([`::service_common::sql_dialect_time`]) and admitted by name from it
/// ([`confine_to_data_plane`]) — as are the system-information built-ins beside them
/// ([`dialect_builtins`]).
///
/// DELIBERATELY ABSENT, so they are denied by the default arm: `load_extension`
/// (the engine's own code loader), the `sqlite3` shell's file functions
/// (`readfile`, `writefile`, `edit`, `fsdir`), `sqlite_dbpage` and
/// `fts3_tokenizer`, and the build-reporting functions (`sqlite_version`,
/// `sqlite_source_id`, `sqlite_compileoption_get`, `sqlite_compileoption_used`,
/// `sqlite_offset`) — none of which a Data API client needs.
pub(super) const PERMITTED_FUNCTIONS: &[&str] = &[
    // Core scalar functions.
    "abs",
    "changes",
    "char",
    "coalesce",
    "concat",
    "concat_ws",
    "format",
    "glob",
    "hex",
    "iif",
    "ifnull",
    "instr",
    "last_insert_rowid",
    "length",
    "like",
    "likelihood",
    "likely",
    "lower",
    "ltrim",
    "max",
    "min",
    "nullif",
    "octet_length",
    "printf",
    "quote",
    "random",
    "randomblob",
    "replace",
    // The one function of the database's own library the engine does not have, defined by
    // this data plane (`string_repeated`).
    "repeat",
    "round",
    "rtrim",
    "sign",
    "soundex",
    "substr",
    "substring",
    "total_changes",
    "trim",
    "typeof",
    "unhex",
    "unicode",
    "unlikely",
    "upper",
    "zeroblob",
    // Date and time functions.
    "current_date",
    "current_time",
    "current_timestamp",
    "date",
    "datetime",
    "julianday",
    "strftime",
    "time",
    "timediff",
    "unixepoch",
    // Aggregate functions (`max`/`min`/`count` double as scalars above).
    "avg",
    "count",
    "group_concat",
    "string_agg",
    "sum",
    "total",
    // Built-in window functions.
    "cume_dist",
    "dense_rank",
    "first_value",
    "lag",
    "last_value",
    "lead",
    "nth_value",
    "ntile",
    "percent_rank",
    "rank",
    "row_number",
    // Math functions.
    "acos",
    "acosh",
    "asin",
    "asinh",
    "atan",
    "atan2",
    "atanh",
    "ceil",
    "ceiling",
    "cos",
    "cosh",
    "degrees",
    "exp",
    "floor",
    "ln",
    "log",
    "log10",
    "log2",
    "mod",
    "pi",
    "pow",
    "power",
    "radians",
    "sin",
    "sinh",
    "sqrt",
    "tan",
    "tanh",
    "trunc",
    // JSON functions, including the `->` and `->>` operators SQLite implements as
    // functions of those names.
    "->",
    "->>",
    "json",
    "json_array",
    "json_array_length",
    "json_error_position",
    "json_extract",
    "json_group_array",
    "json_group_object",
    "json_insert",
    "json_object",
    "json_patch",
    "json_pretty",
    "json_quote",
    "json_remove",
    "json_replace",
    "json_set",
    "json_type",
    "json_valid",
];

/// What caller SQL may do inside this emulator's data plane — the authorizer every
/// connection carries.
///
/// DEFAULT DENY: an action not named here is refused, so an engine capability this
/// emulator has not considered cannot be reached from a request. What is allowed is
/// reading and writing this database's own tables, the DDL that defines them,
/// transactions, and pure functions over the values in them. What is refused, and
/// why it matters: `ATTACH`/`DETACH` would make a host path visible to SQL (and
/// `VACUUM INTO` is implemented by attaching its output file), `PRAGMA` reaches
/// engine configuration including temp-file paths, and a virtual table other than
/// the schema introspection this module runs is arbitrary registered code. The
/// functions and the virtual-table modules are allow-listed by name
/// ([`PERMITTED_FUNCTIONS`], [`SCHEMA_INTROSPECTION_PRAGMAS`]), so a capability
/// this emulator has not reviewed is refused rather than allowed for want of an
/// entry in a list of refusals.
pub(super) fn confine_to_data_plane(context: AuthContext<'_>) -> Authorization {
    match context.action {
        AuthAction::Select
        | AuthAction::Read { .. }
        | AuthAction::Insert { .. }
        | AuthAction::Update { .. }
        | AuthAction::Delete { .. }
        | AuthAction::Transaction { .. }
        | AuthAction::Savepoint { .. }
        | AuthAction::Recursive
        | AuthAction::CreateTable { .. }
        | AuthAction::CreateTempTable { .. }
        | AuthAction::CreateIndex { .. }
        | AuthAction::CreateTempIndex { .. }
        | AuthAction::CreateView { .. }
        | AuthAction::CreateTempView { .. }
        | AuthAction::CreateTrigger { .. }
        | AuthAction::CreateTempTrigger { .. }
        | AuthAction::DropTable { .. }
        | AuthAction::DropTempTable { .. }
        | AuthAction::DropIndex { .. }
        | AuthAction::DropTempIndex { .. }
        | AuthAction::DropView { .. }
        | AuthAction::DropTempView { .. }
        | AuthAction::DropTrigger { .. }
        | AuthAction::DropTempTrigger { .. }
        | AuthAction::AlterTable { .. }
        | AuthAction::Reindex { .. }
        | AuthAction::Analyze { .. } => Authorization::Allow,
        // Pure computation over the values in those tables, as an ALLOW-LIST: a
        // function this emulator has not reviewed — including one a future engine
        // build defines — falls through to the deny arm below.
        AuthAction::Function { function_name } => {
            if PERMITTED_FUNCTIONS
                .iter()
                .any(|allowed| function_name.eq_ignore_ascii_case(allowed))
                || function_name.eq_ignore_ascii_case(postgres::binary_input_reader())
                || function_name.eq_ignore_ascii_case(postgres::float_input_reader())
                || function_name.eq_ignore_ascii_case(postgres::array_output_writer())
                || function_name.eq_ignore_ascii_case(postgres::array_input_reader())
                || function_name.eq_ignore_ascii_case(postgres::zoned_instant_writer())
                || function_name.eq_ignore_ascii_case(postgres::instant_input_reader())
                // The BUILT-INS of the engine the addressed cluster runs, named by the one
                // module that defines them ([`dialect_builtins`]): each computes over the
                // clock or over the database the call addressed and nothing else, and the ones
                // the cluster's own family does not define are refused by that definition
                // rather than by this list.
                || dialect_builtins::is_engine_builtin(function_name)
            {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        // The schema introspection THIS module runs for `columnMetadata`
        // (`pragma_table_info`), by EXACT name, and nothing else: every other
        // module — a registered extension, `sqlite_dbpage`, an FTS or RTREE table
        // — is refused.
        AuthAction::CreateVtable { module_name, .. } => {
            let module = module_name.to_ascii_lowercase();
            match module.strip_prefix("pragma_") {
                Some(pragma) if SCHEMA_INTROSPECTION_PRAGMAS.contains(&pragma) => {
                    Authorization::Allow
                }
                _ => Authorization::Deny,
            }
        }
        AuthAction::Pragma { pragma_name, .. } => {
            if SCHEMA_INTROSPECTION_PRAGMAS
                .iter()
                .any(|allowed| pragma_name.eq_ignore_ascii_case(allowed))
            {
                Authorization::Allow
            } else {
                Authorization::Deny
            }
        }
        // Everything that could reach outside this emulator's own state, and
        // everything this emulator has not considered.
        _ => Authorization::Deny,
    }
}
