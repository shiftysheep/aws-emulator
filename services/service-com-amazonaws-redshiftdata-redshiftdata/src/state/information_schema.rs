// SPDX-License-Identifier: CC0-1.0

//! The standard `information_schema` views over the database a submitted
//! statement runs on.
//!
//! WHICH views there are, which columns each one carries and what every row says
//! are not decided here: they are the ONE reading this tree already serves these
//! views from ([`::service_common::sql_wire_planes::catalog_views`]), the same
//! one the native endpoint of a provisioned cluster answers a client from. This
//! module is the SEAM that reaches it from this service's own store.
//!
//! The seam exists because the two surfaces hold the database differently. A
//! front end serves a session and runs its statements through
//! [`::service_common::sql_wire_planes::sql_engine::Statements`]; a submitted
//! statement runs on a `rusqlite::Connection` this crate owns, under the bound
//! of the execution it belongs to. So the catalog is read the way this store
//! reads it ([`super::wire_front_end::declared_columns_of`], which is also what
//! the cluster's own front end reads it with) and handed to the shared builder,
//! which puts the views on the connection's temporary schema immediately before
//! the statement that references one runs.
//!
//! Converging on that one reading is the point: one emulated database is served
//! through both surfaces, so a view built twice would let a client read two
//! different answers about the same table.

use ::service_common::sql_wire_planes::catalog_views;
use ::service_common::sql_wire_planes::sql_engine::{
    self, EngineError, EngineView, ResultSet, Statements,
};

/// Which of the standard views the relations a statement references name — the
/// shared module's own answer, so a name is recognised here exactly as the other
/// surface recognises it: QUALIFIED with the schema these views live in, because
/// a search path does not carry it.
pub use catalog_views::referenced;

/// Put `views` on the connection's TEMPORARY schema, holding the catalog of the
/// database `database` as it stands now.
///
/// Dropped and rebuilt per statement by the shared builder, because the catalog
/// has moved on since the last statement read it.
///
/// The walk of the catalog and the statements that build the views run on the
/// connection as it stands, under the bound of the EXECUTION this
/// materialisation is part of (installed before the statement runs, see
/// `run_sql`): nothing here installs a bound of its own, which would clear that
/// one for everything after it.
pub fn materialise(
    connection: &rusqlite::Connection,
    database: &str,
    views: &[&'static str],
) -> Result<(), EngineError> {
    let columns = super::wire_front_end::declared_columns_of(connection);
    let engine = StoreConnection { connection };
    catalog_views::materialise_with(
        &engine,
        &mut EngineView::default(),
        database,
        views,
        &columns,
    )
}

/// What the shared builder's statements run on: THIS store's own connection.
///
/// The builder issues only the statements that BUILD a view — a drop, a create
/// and the inserts that fill it — and reads the rows of none of them, so what is
/// answered is the count the engine reported for each. The session view is not
/// read either: it feeds the server functions of a front end's session, and a
/// submitted statement's own session is bound where that statement runs
/// ([`super::functions::bind_session`]).
struct StoreConnection<'a> {
    connection: &'a rusqlite::Connection,
}

impl Statements for StoreConnection<'_> {
    fn execute_as(&self, _view: &mut EngineView, sql: &str) -> Result<ResultSet, EngineError> {
        let affected = self
            .connection
            .execute(sql, [])
            .map_err(sql_engine::classify)?;
        Ok(ResultSet {
            affected: u64::try_from(affected).unwrap_or_default(),
            ..ResultSet::default()
        })
    }
}
