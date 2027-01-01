// SPDX-License-Identifier: CC0-1.0

//! The telemetry QUERY a session runs: the record a submitted query is held as, what a
//! query may READ, the window a scan of a datastore is held to, and what a run answers.
//!
//! `StartTelemetryQuery`'s model doc reads "Starts a telemetry query within a session.
//! Submits the provided query string for execution in the specified session. Use
//! GetTelemetryQueryResults to poll for results and check query status", and
//! `GetTelemetryQueryResults`'s reads "Returns the results for the specified query". So a
//! query is a record of THIS store, minted by a start inside one session, addressed
//! afterwards by the id the backend minted for it, and read back by a poll that reports the
//! status and the results it holds — which is why the record below is keyed by that id and
//! carries the session, the owner and what the run produced.
//!
//! It lives beside the store rather than in one operation's file because the start that
//! submits a query, the stop that ends it and the poll that reports it read the same
//! record, and because what a query may name, the id form and the page cursor are
//! properties of the STORE rather than of a single request.
//!
//! ## What a query may read
//!
//! A query string is PARSED, never matched: `sqlparser` reads it, the same way a view's
//! `definition` is read ([`super::view_definition_rejection`]), so a query is admitted for
//! the structure of the SQL the caller wrote rather than for the shape of its text. It has
//! to name where to read telemetry from, every name a `FROM` clause carries has to RESOLVE —
//! against the datastores this account's telemetry is held in ([`TELEMETRY_DATASTORES`]) or
//! against a view the store holds — and reading a view reads whatever its definition names,
//! as that definition stands when the query is submitted. `CreateView` admits a definition
//! for being one SQL query without resolving what is inside it, so a stored view may well
//! name something this account does not hold; that is decided HERE, which is also why
//! redefining a view changes what a query over it reads, and why deleting one leaves its
//! name resolving to nothing.
//!
//! Each name is refused for its OWN fault, so a client is told which relation of the query
//! it has to fix: a name nothing of this account answers to is a table the planner has no
//! table for ([`table_not_found_message`]), a view that resolved but whose definition reads
//! no telemetry is a view that failed to BIND ([`view_bind_failure_message`]), and a query
//! that names nowhere to read from in the first place is the refusal of the SUBMISSION
//! ([`QUERY_MUST_NAME_A_DATASTORE`]).
//!
//! ## What a scan is held to
//!
//! A datastore holds the account's telemetry as it arrives, so a scan is held to the WINDOW
//! it reads: the reading has to bound a range from below and from above. A view carries the
//! window of its own scan, so a query that reads one is already bounded by the definition's
//! window and needs no second window of its own; a query that bounds none anywhere is
//! refused.
//!
//! ## What a run answers
//!
//! A submitted query is ASYNCHRONOUS: `StartTelemetryQuery` "submits the provided query string
//! for execution" and says to "use GetTelemetryQueryResults to poll for results and check query
//! status", so the submission records the query `Running` and answers with its id, and the run
//! happens out of band of that submission ([`run`]). The status is therefore the lifecycle of
//! the record rather than a property of one call: `Running` while the run is in flight, and then
//! the terminal status whoever ended it wrote — `Complete` or `Failed` from the run itself
//! ([`super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::settle_telemetry_query`]),
//! `Cancelled` from a caller that stopped it
//! ([`super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::cancel_telemetry_query`]).
//! A terminal status is final: the first of the two to reach the record wins, so a run that
//! stops after a cancellation records nothing over it, which is what makes a stopped query read
//! back the same `Cancelled` and the same empty result set on every later read.
//!
//! The rows a run reports are what EVALUATING the submitted statement over the telemetry its
//! scan reads projects ([`evaluation`]) — not the records the scan matched: a projection that
//! folds its input, or computes a value without reading a record, answers rows of its own
//! over however many records the input held, and a projection that reports records answers one
//! row per record the window admitted. No operation of THIS API ingests a telemetry record:
//! the records a datastore holds arrived from the service that produced the telemetry
//! ([`super::telemetry_records`]), and the scan reads the records its datastores held when the
//! query was SUBMITTED — the same instant the view definitions it reads through are taken at —
//! so a datastore that holds none is scanned by the same run and answers whatever the
//! evaluation folds an empty input into. A run the engine could not complete is recorded
//! `Failed` rather than as an empty success.

mod derived_schema;
mod evaluation;
mod run;

pub use evaluation::{RunCancellation, RunPermit, MAX_RUN_WAIT, TELEMETRY_INSTANT_FIELD};
pub use run::run_telemetry_query;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::ControlFlow;
use std::sync::atomic::Ordering;

use ::sqlparser::ast::{
    BinaryOperator, Expr, ObjectName, ObjectNamePart, Query, SetExpr, Statement, Visit, Visitor,
};

/// How many query records the store keeps.
///
/// A query result does not live for ever — `GetTelemetryQueryResults` reads the results of a
/// query the service still holds — and this emulator models no retention clock for one, so
/// this is the emulator's OWN bound on the store rather than a claim about any retention
/// period. `StartTelemetryQuery` models no quota failure, so the bound is kept by DROPPING
/// the oldest record rather than by refusing a start: it is what stops
/// [`super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::telemetry_queries`]
/// growing without end however many queries one session runs, and with it the per-request
/// work done under the store lock.
pub const TELEMETRY_QUERY_RETAINED: usize = 1_000;

/// `QueryStatus`'s value for a query whose run is still in flight, which a submitted query is
/// recorded under until something ends it.
pub const QUERY_STATUS_RUNNING: &str = "Running";

/// `QueryStatus`'s value for a query whose run finished.
pub const QUERY_STATUS_COMPLETE: &str = "Complete";

/// `QueryStatus`'s value for a query a caller STOPPED while its run was in flight.
///
/// The enum distinguishes a run that broke ([`QUERY_STATUS_FAILED`]) from one the caller ended
/// on purpose, so a stop that reaches a running query records this rather than the failure of
/// the run it cut short — and with no result set, because a stopped query answers no partial
/// rows.
pub const QUERY_STATUS_CANCELLED: &str = "Cancelled";

/// `QueryStatus`'s value for a run that did not produce a result.
///
/// `StartTelemetryQuery` models no error for a query that only fails once it RUNS — the
/// submission is accepted and the status is what reports the outcome — so a run the engine
/// could not complete is recorded under this status, with no rows, rather than as a complete
/// run that answered none.
pub const QUERY_STATUS_FAILED: &str = "Failed";

/// The datastores this account's telemetry is held in, which are what a query may read
/// besides the views the store holds.
///
/// `ListTelemetryFields` takes a `dataSetName` and reports "the telemetry fields available
/// in the specified dataset, granular to telemetry type", so the account's telemetry is
/// held in named collections; the model fixes no name for one, and recorded behavior calls
/// the collection a query's `FROM` clause names a DATASTORE
/// ([`QUERY_MUST_NAME_A_DATASTORE`]). The account's own telemetry is in the datastore named
/// below, which is the one every account has and the one a query reads when it names no
/// view. A name that is neither it nor a view the store holds resolves to nothing
/// ([`datastore_not_found_message`]).
pub const TELEMETRY_DATASTORES: &[&str] = &[DEFAULT_DATASTORE];

/// The datastore the account's own telemetry is held in.
pub const DEFAULT_DATASTORE: &str = "default";

/// The prefix every view name carries — `ViewName`'s `@pattern` is
/// How a `ResourceNotFoundException` of this service names the telemetry query kind in its
/// `resourceType`, which the model calls "Not always present".
pub const TELEMETRY_QUERY_RESOURCE_TYPE: &str = "TelemetryQuery";

/// The message a read or a stop of a query the caller submitted none of earns.
///
/// Recorded behavior: wholly FIXED text naming the resource kind, in sentence case and with
/// no trailing period, carrying nothing of the id the request addressed the query by.
pub const TELEMETRY_QUERY_NOT_FOUND_MESSAGE: &str = "Query not found";

/// How many result rows one page carries when the request names no `maxResults`.
///
/// `GetTelemetryQueryResults$maxResults` is "the maximum number of result rows to return
/// per page" and documents no default, so a request that names none takes a FULL page: the
/// maximum its `@range(min: 1, max: 1000)` admits.
pub const DEFAULT_RESULT_ROWS_PER_PAGE: i32 = 1_000;

/// How every refusal of a query string this service could not run reads: the fixed opening
/// of a refusal whose detail follows it verbatim.
///
/// Recorded behavior: a query string the service reads but cannot run is refused as an
/// invalid SQL VALIDATION error, with the fixed text below and then the one thing that is
/// wrong with it, in sentence case and with no trailing period
/// ([`QUERY_MUST_NAME_A_DATASTORE`] is the recorded whole of one such refusal).
pub const INVALID_SQL_VALIDATION: &str = "Invalid SQL: validation error: ";

/// How a refusal of text no SQL parser can read opens; the parser's own rendering of what is
/// wrong with it follows verbatim.
///
/// Recorded behavior: the SQL layer's own prefix and then the compiler's reading of the text
/// — what it expected, the token it stopped on and that token's line and column — because
/// the defect is in the TEXT rather than in what the text asks for, and nothing but the text
/// says where it stopped making sense. The parser's crate-level prefix, which names the
/// parser rather than the fault, is not part of it (`super::parser_detail`).
pub const INVALID_SQL: &str = "Invalid SQL: ";

/// The whole text a refusal of one statement that is not a query carries.
pub const QUERY_MUST_BE_A_SELECT_QUERY: &str =
    "Invalid SQL: validation error: Only SELECT statements are supported";

/// The whole text a refusal of anything but one statement carries.
pub const QUERY_MUST_BE_ONE_STATEMENT: &str =
    "Invalid SQL: validation error: Exactly one SELECT statement is required";

/// The whole text a refusal of a request this service THROTTLED carries.
///
/// `ThrottlingException` is documented "The request was throttled due to exceeding the allowed
/// request rate", and that answer is worded the same way across the services that model it:
/// the fixed sentence below, carrying nothing of the request. It is what a start that finds no
/// place among the runs this process evaluates at once is answered with.
pub const REQUEST_THROTTLED_MESSAGE: &str = "Rate exceeded";

/// The whole text a refusal of a SUBMITTED query that itself names no datastore carries.
///
/// Recorded behavior, verbatim: wholly FIXED text, naming the clause that has to carry a
/// datastore and withholding everything of the query that did not. It is the refusal of a
/// query whose own `FROM` clauses name nowhere to read telemetry from — one with no `FROM`
/// clause at all, and one whose only sources are names it defined for itself. A query that
/// DOES name a relation gets a refusal of that relation instead: a name nothing answers to
/// is reported as a table the planner has no table for ([`table_not_found_message`]), and a
/// view whose own definition reads no datastore is reported as a view that failed to BIND
/// ([`view_bind_failure_message`]).
pub const QUERY_MUST_NAME_A_DATASTORE: &str =
    "Invalid SQL: validation error: At least one datastore is required in FROM clause";

/// What is wrong with a reading that reaches no datastore, as a refusal states it: the
/// clause of [`QUERY_MUST_NAME_A_DATASTORE`] that says what the fault IS, without the
/// opening that refusal of a submitted query carries.
///
/// A view's definition is not what the caller submitted, so what the bind frame around it
/// quotes is the fault rather than the refusal of a submission
/// ([`view_bind_failure_message`]) — one rule, worded once, read by both.
fn datastore_required_clause() -> &'static str {
    QUERY_MUST_NAME_A_DATASTORE
        .strip_prefix(INVALID_SQL)
        .unwrap_or(QUERY_MUST_NAME_A_DATASTORE)
}

/// The whole text a refusal of a query whose `FROM` clause names a view that could not be
/// BOUND carries, for the view `named` as that clause named it.
///
/// A view is the query it is defined by, and a definition is admitted for being one SQL
/// query without resolving what it reads (`CreateView`), so whether a stored view is a
/// relation a query can read is decided when a query NAMES it: the planner binds the view by
/// reading its body as a query of telemetry, and a body that reads no datastore fails that
/// reading.
///
/// Recorded behavior: the planner's own bind frame — that planning failed, which view it
/// failed to bind, in backticks, and then the view BODY's own fault under the frame that
/// says the body is what was read. The one variable part is the view name; everything else
/// is fixed text. It is a different fault from a submitted query that names no datastore
/// itself ([`QUERY_MUST_NAME_A_DATASTORE`]), which is why it is worded differently and names
/// the relation at fault.
pub fn view_bind_failure_message(named: &str) -> String {
    format!(
        "Error during planning: Failed to bind view `{named}`: Error during planning: view \
         body parse failed: {}",
        datastore_required_clause()
    )
}

/// The longest window one scan may read, as the refusal of a scan that does not bound its
/// own window states it ([`time_range_not_bounded_message`]).
///
/// It belongs to the refusal rather than to a check of its own: a reading that bounds no
/// window reads a range longer than any limit, which is what that refusal says of it. A
/// reading that DOES bound one is admitted on the bound it carries.
const MAX_SCAN_RANGE_DAYS: u32 = 365;

/// The whole text a refusal of a scan whose reading bounds no window carries, for the table
/// that scan would have read.
///
/// Recorded behavior: the fixed text names the longest range a scan may read and then what to
/// add to bound one — the predicate, the datastore's own timestamp field, and the two
/// instants it is held between, in the units that field carries. `<start_ns>` and `<end_ns>`
/// are part of that fixed text: they are what the CALLER is told to put in, not values this
/// service fills in. The one variable part is the table, taken from the reading of the
/// query's `FROM` clause. Unlike the sibling clause on a query that names no datastore
/// ([`QUERY_MUST_NAME_A_DATASTORE`]), the recorded text of this one carries no `Invalid SQL:`
/// opening.
pub fn time_range_not_bounded_message(table: &str) -> String {
    format!(
        "validation error: Time range for table '{table}' exceeds {MAX_SCAN_RANGE_DAYS} days. \
         Add WHERE `@timestamp` BETWEEN <start_ns> AND <end_ns>."
    )
}

/// The whole text a refusal of a start in a session that has been STOPPED carries.
///
/// Recorded behavior, verbatim: the two fixed sentences — that the session is over, and
/// what to call to get another one — carrying nothing of the request. It is the refusal
/// `StopTelemetryQuerySession`'s doc describes the effect of: "After a session is stopped it
/// cannot be reused".
pub const SESSION_TERMINATED_MESSAGE: &str =
    "Session has been terminated. Please call StartSession to create a new session.";

/// The whole text a refusal of a start against a session id the caller holds nothing under
/// carries, for the `session_id` the request named.
///
/// The operation models no `ResourceNotFoundException`, so an id nothing was ever minted
/// under — and an id another caller's session was minted under, since a session belongs to
/// the principal that started it — is a parameter specified incorrectly.
///
/// Recorded behavior: the fixed text `session ` and ` not found` around the id the request
/// addressed the session by, taken verbatim from the request, so the refusal says WHICH
/// session resolved to nothing when several are in flight.
pub fn session_not_found_message(session_id: &str) -> String {
    format!("session {session_id} not found")
}

/// How deep a query may read through views before the reading is refused.
///
/// A view's definition may name another view, so reading is recursive; this bounds that
/// recursion, and the visited set that goes with it stops a cycle two views define between
/// them — a name a reading cannot read through is a name it did not resolve
/// ([`table_not_found_message`]).
const MAX_VIEW_BINDING_DEPTH: usize = 10;

/// How many view definitions ONE request may read through, whatever its query string names.
///
/// The emulator's OWN bound, and the one that caps the work a query string can ask for:
/// `queryString` is `@length(1..64000)`, so one query may name a great many relations, and
/// each may stand for a view that names more — the work is the PRODUCT of the two. This
/// bounds that product (see [`Reading`]): far above any query a client writes, and far below
/// what would hold the store's lock for long. Beyond it a name reads as one the service did
/// not resolve, the same answer [`MAX_VIEW_BINDING_DEPTH`] gives.
const MAX_VIEW_DEFINITIONS_READ: usize = 256;

/// How a refusal names a name in a `FROM` clause that is not a table this query can read.
///
/// Recorded behavior: the SQL planner's own failure to BIND the name, naming it in single
/// quotes, with no trailing period. It is the refusal of every name a `FROM` clause carries
/// that the planner has no table for — a datastore the account does not have, and a view the
/// store holds nothing under, one a delete released among them.
pub fn table_not_found_message(named: &str) -> String {
    format!("Error during planning: table '{named}' not found")
}

/// The whole text a refusal of a query that reads a column out of a relation IT defined which
/// that relation does not produce carries.
///
/// A relation the statement defines — a sub-query in a `FROM` clause, a common table expression
/// — produces exactly the columns its projection answers, so the planner resolves a reference
/// into one against that column list and refuses a reference it cannot resolve before the
/// statement runs ([`derived_schema`]). A datastore is read schema-on-read, so no column of one
/// is a column that does not exist and nothing about it is refused here.
///
/// Recorded behavior: the planner's own SCHEMA fault — the fixed opening, the qualified column
/// the statement named, and then the columns the relation does produce, qualified the same way
/// and listed in the order it projects them, with a closing period. The qualified column comes
/// from the query string; the valid list comes from the relation's own projection, so neither
/// is a value of any one request. A relation that produces none is reported by the opening
/// alone, since there is no list to give.
pub fn no_field_named_message(column: &str, valid_fields: &[String]) -> String {
    if valid_fields.is_empty() {
        return format!("Schema error: No field named {column}.");
    }
    format!(
        "Schema error: No field named {column}. Valid fields are {}.",
        valid_fields.join(", ")
    )
}

/// A telemetry query as persisted.
///
/// The model declares no query structure beyond what `GetTelemetryQueryResults` answers —
/// the status, the rows and the statistics — so the record holds that plus the session it
/// ran in, the owner a read is scoped by, the string it ran and when it was submitted.
#[derive(Debug, Clone)]
pub struct StoredTelemetryQuery {
    /// Submission order, so the oldest record is the one a bounded store drops and a row
    /// page is stable.
    pub seq: u64,
    /// The id the backend minted for this query, which is what a caller addresses it by
    /// ([`mint_telemetry_query_id`]).
    pub query_id: String,
    /// The session the query was submitted in, which `StartTelemetryQuery` answers with.
    pub session_id: String,
    /// The principal that submitted the query ([`super::caller_principal`]), which is the
    /// caller that may read and stop it.
    pub owner: String,
    /// The query string as submitted.
    pub query_string: String,
    /// When the query was submitted.
    pub submitted_at: ::aws_smithy_types::DateTime,
    /// The status its run has reached, a `QueryStatus` value: [`QUERY_STATUS_RUNNING`] from
    /// the submission until the run settles it or a stop cancels it.
    pub status: String,
    /// The columns its run projected, in the order it projected them.
    ///
    /// `GetTelemetryQueryResults` answers each row as a map, so the ORDER is not a fact
    /// that read reports — but it is a fact about the result set, and the one reader that
    /// needs it is a lookup table filled from this query: "The column names, in header
    /// order" (`GetLookup$columns`). A row carries no entry for a null, so the columns
    /// cannot be recovered from the rows either. Empty for a run that produced no result
    /// set at all.
    pub columns: Vec<String>,
    /// The rows its run projected.
    pub rows: Vec<HashMap<String, String>>,
    /// How many bytes of telemetry the scan read.
    pub bytes_scanned: f64,
    /// How many telemetry records the scan read.
    pub records_scanned: i64,
    /// How many of them matched the query.
    pub records_matched: i64,
    /// What tells this query's run to stop, read by the engine as it works
    /// ([`RunCancellation`]).
    ///
    /// Held on the record because the run outlives the submission that handed it over: a stop
    /// addresses the query by its id, and what it has to reach is the run in flight for that
    /// id. A record whose run is over keeps it, already set or not, so nothing has to be
    /// pruned beside the record it belongs to.
    pub cancellation: RunCancellation,
}

impl StoredTelemetryQuery {
    /// What share of the run has been done, as `QueryStatistics$percentComplete` reports it:
    /// all of it once the run finished, and none of it for a run that did not.
    pub fn percent_complete(&self) -> i32 {
        if self.status == QUERY_STATUS_COMPLETE {
            100
        } else {
            0
        }
    }

    /// Whether its run is still in flight, which is the one status anything may still write a
    /// terminal one over.
    pub fn is_running(&self) -> bool {
        self.status == QUERY_STATUS_RUNNING
    }
}

/// What running a query produced.
///
/// The status and the counts are part of the answer rather than decoration: `QueryStatus` and
/// `QueryStatistics` report them, and they are read off the same run the rows are.
#[derive(Debug, Clone)]
pub struct TelemetryScan {
    /// The status the run reached: complete, or failed where it produced no result at all.
    pub status: String,
    /// The columns the run projected, in the order it projected them. Empty for a run that
    /// produced no result set at all.
    pub columns: Vec<String>,
    /// One row per result row the run projected.
    pub rows: Vec<HashMap<String, String>>,
    /// How many bytes of telemetry the scan read.
    pub bytes_scanned: f64,
    /// How many records the scan read.
    pub records_scanned: i64,
    /// How many records the run matched.
    pub records_matched: i64,
}

impl TelemetryScan {
    /// What a run that produced no result at all answers: the failed status and nothing else.
    ///
    /// `StartTelemetryQuery` models no error for a query that only fails once it RUNS, so this
    /// is what the status reports instead — for a run the engine could not complete and for one
    /// that did not answer at all ([`run`]).
    #[must_use]
    pub fn unfinished() -> Self {
        Self {
            status: QUERY_STATUS_FAILED.to_string(),
            columns: Vec::new(),
            rows: Vec::new(),
            bytes_scanned: 0.0,
            records_scanned: 0,
            records_matched: 0,
        }
    }
}

/// A query string the store ADMITTED: the statement it is, and the definition of each view
/// its reading resolved through, which is what the run then evaluates.
///
/// The two halves are separate because the admission READS THE STORE and the run does not: the
/// store's lock is held for the reading, and the engine does its work outside that lock, so
/// what one caller's query string asks the engine for cannot hold up another caller's request.
/// The run reads the definitions THIS reading resolved, so it reads a view exactly as that
/// view stood when the query was submitted, whatever happens to it afterwards.
#[derive(Debug, Clone)]
pub struct AdmittedQuery {
    /// The one query the submitted string is.
    statement: Statement,
    /// Each view the reading went through, as the one query its definition is.
    views: Vec<(String, Statement)>,
    /// The telemetry the run scans: the records each of the account's datastores held when
    /// the query was submitted, taken by the same reading the views were.
    records: super::ScannedTelemetry,
}

impl AdmittedQuery {
    /// Run it, over the telemetry this account's datastores hold.
    ///
    /// For a caller with nothing to stop the run with; [`Self::run_cancelled_by`] is the same
    /// run under a signal that stops it.
    #[must_use]
    pub fn run(&self) -> TelemetryScan {
        self.run_cancelled_by(&evaluation::RunCancellation::default())
    }

    /// Run it, stopping when `cancellation` says to.
    ///
    /// The statement is EVALUATED ([`evaluation`]) over the telemetry this scan reads — the
    /// records the account's datastores held when the query was submitted — and the rows are
    /// what its projection answers over that input.
    ///
    /// `bytesScanned` and `recordsScanned` are read off that input: what the scan READ, which
    /// is every record of the datastores the statement could have matched, whatever the
    /// projection then answered. `recordsMatched` is "the number of records that matched the
    /// query criteria": the records the run produced as its result, which is the whole result
    /// set rather than the page a read of it reports.
    #[must_use]
    pub fn run_cancelled_by(&self, cancellation: &evaluation::RunCancellation) -> TelemetryScan {
        let scanned_records = self
            .records
            .values()
            .map(Vec::len)
            .fold(0_usize, usize::saturating_add);
        // Read off the records the scan read: the count of bytes a datastore holds is far
        // inside the integers a double represents exactly, and the member is modelled as one.
        #[allow(clippy::cast_precision_loss)]
        let scanned_bytes = self
            .records
            .values()
            .flatten()
            .fold(0_usize, |held, record| held.saturating_add(record.bytes()))
            as f64;
        let run = evaluation::evaluate(
            &self.statement,
            TELEMETRY_DATASTORES,
            &self.records,
            &self.views,
            cancellation,
        );
        let projection = match run {
            Ok(projection) => projection,
            Err(_) => {
                // That the run failed is recorded; the engine's own account of the failure is
                // not, because it quotes the statement — and the caller's query text belongs
                // in the store rather than in a log (see `ops::start_telemetry_query`). The
                // caller is told the same thing the record holds: the run produced no result.
                ::tracing::info!(
                    operation = "StartTelemetryQuery",
                    outcome = "run_failed",
                    "cloudwatchomni telemetry query run"
                );
                return TelemetryScan::unfinished();
            }
        };
        TelemetryScan {
            status: QUERY_STATUS_COMPLETE.to_string(),
            records_matched: i64::try_from(projection.rows.len()).unwrap_or(i64::MAX),
            columns: projection.columns,
            rows: projection.rows,
            bytes_scanned: scanned_bytes,
            records_scanned: i64::try_from(scanned_records).unwrap_or(i64::MAX),
        }
    }
}

impl super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState {
    /// The OPEN session `owner` holds under `session_id`, or `None` when that caller holds
    /// none open under it.
    ///
    /// A terminated session "cannot be reused" (`StopTelemetryQuerySession`), so it is not a
    /// session a query may be submitted in; a session another caller started is not this
    /// caller's either.
    pub fn open_query_session(
        &self,
        owner: &str,
        session_id: &str,
    ) -> Option<&super::StoredQuerySession> {
        self.query_sessions
            .get(session_id)
            .filter(|stored| stored.owner == owner && stored.stopped_at.is_none())
    }

    /// Why `session_id` is not a session `owner` may submit a query in, or `None` when it is
    /// one.
    ///
    /// The two are different answers: a session this caller STOPPED is a session it held, so
    /// the refusal says the session is over and what to call for another
    /// ([`SESSION_TERMINATED_MESSAGE`]), while an id this caller never held a session under
    /// says that no session is held under THAT id ([`session_not_found_message`]) — a
    /// session another caller started is that same answer, since a session belongs to the
    /// principal that started it.
    pub fn query_session_rejection(&self, owner: &str, session_id: &str) -> Option<String> {
        match self.query_sessions.get(session_id) {
            Some(stored) if stored.owner != owner => Some(session_not_found_message(session_id)),
            Some(stored) if stored.stopped_at.is_some() => {
                Some(SESSION_TERMINATED_MESSAGE.to_string())
            }
            Some(_) => None,
            None => Some(session_not_found_message(session_id)),
        }
    }

    /// Record `query` as submitted, keeping the store's bound: the oldest record is dropped
    /// when the store is already holding its retained count, so the results of the most
    /// recent queries are what it keeps.
    pub fn insert_telemetry_query(&mut self, query: StoredTelemetryQuery) {
        while self.telemetry_queries.len() >= TELEMETRY_QUERY_RETAINED {
            let Some(oldest) = self
                .telemetry_queries
                .values()
                .min_by_key(|held| held.seq)
                .map(|held| held.query_id.clone())
            else {
                break;
            };
            self.telemetry_queries.remove(&oldest);
        }
        self.telemetry_queries.insert(query.query_id.clone(), query);
    }

    /// Record what the run of `query_id` produced, where that run is still the one the record
    /// is waiting for.
    ///
    /// Written by the run itself rather than by the submission, because the run happens out of
    /// band of it ([`run`]). A record the store no longer holds has nothing left to write on,
    /// and one that has already reached a TERMINAL status is not written over: a caller that
    /// stopped the query is what put that status there, and the run it cut short does not
    /// un-cancel it.
    pub fn settle_telemetry_query(&mut self, query_id: &str, scan: TelemetryScan) {
        let Some(stored) = self
            .telemetry_queries
            .get_mut(query_id)
            .filter(|held| held.is_running())
        else {
            return;
        };
        stored.status = scan.status;
        stored.columns = scan.columns;
        stored.rows = scan.rows;
        stored.bytes_scanned = scan.bytes_scanned;
        stored.records_scanned = scan.records_scanned;
        stored.records_matched = scan.records_matched;
    }

    /// Stop the query `owner` submitted under `query_id`: `None` when that caller submitted
    /// none under it, and otherwise whether THIS call is the one that cancelled a run in
    /// flight.
    ///
    /// "Stops a running telemetry query": a run still in flight is told to stop
    /// ([`RunCancellation`]) and its record reaches the terminal status of a query the caller
    /// ended, with no result set at all — a stopped run answers no partial rows, and the run it
    /// cut short writes nothing over that status afterwards
    /// ([`Self::settle_telemetry_query`]).
    ///
    /// A query that is already over is left exactly as it is, and the call is still a success:
    /// the operation is `@idempotent`, so a stop repeated on a query this caller stopped
    /// answers the same success and changes neither the status nor the rows, and stopping a run
    /// that finished on its own changes nothing about what it produced.
    pub fn cancel_telemetry_query(&mut self, owner: &str, query_id: &str) -> Option<bool> {
        let stored = self
            .telemetry_queries
            .get_mut(query_id)
            .filter(|held| held.owner == owner)?;
        if !stored.is_running() {
            return Some(false);
        }
        // The engine is told to stop before the status is written, so the run that is still in
        // flight is already on its way out when the record reports the cancellation.
        stored.cancellation.store(true, Ordering::SeqCst);
        stored.status = QUERY_STATUS_CANCELLED.to_string();
        stored.columns.clear();
        stored.rows.clear();
        stored.bytes_scanned = 0.0;
        stored.records_scanned = 0;
        stored.records_matched = 0;
        Some(true)
    }

    /// The query `owner` submitted under `query_id`, or `None` when that caller submitted
    /// none under it.
    ///
    /// An id nothing was minted under and an id another caller holds are the same answer: a
    /// query belongs to the principal that submitted it.
    pub fn telemetry_query(&self, owner: &str, query_id: &str) -> Option<&StoredTelemetryQuery> {
        self.telemetry_queries
            .get(query_id)
            .filter(|stored| stored.owner == owner)
    }

    /// Admit `query_string` as a query this account can run, or answer why it is not one.
    ///
    /// Decided against the STORE, because what a query may read is what the ACCOUNT holds:
    /// the datastores its telemetry is in and the views it has defined, each view read
    /// through its definition as that definition now stands. The reading is scoped to the
    /// account rather than to the calling principal, which is what the resources it reads
    /// are scoped to: the datastore holds the account's own telemetry, and a view's name is
    /// its identity "within the account and region" (`CreateView`), so `GetView`, `ListViews`
    /// and `DeleteView` answer one caller of this account with what another defined. What IS
    /// the caller's own — the session a query runs in, and the query record itself, with the
    /// rows it produced — is scoped to the principal by the operations that address it
    /// ([`Self::query_session_rejection`], [`Self::telemetry_query`]), so no caller reads a
    /// record another caller submitted.
    ///
    /// One call does the reading the refusal and the RUN both need, so the statement is parsed
    /// once and the run evaluates exactly what was admitted ([`AdmittedQuery`]).
    pub fn admit_telemetry_query(&self, query_string: &str) -> Result<AdmittedQuery, String> {
        let statement = match super::read_one_query(query_string) {
            // One query: a query of telemetry reads it.
            super::OneQuery::Query(statement) => statement,
            // One statement of another kind — a mutation, a definition, a transaction
            // control. A telemetry query reads telemetry, so the kind is the defect.
            super::OneQuery::NotAQuery => return Err(QUERY_MUST_BE_A_SELECT_QUERY.to_string()),
            // Any other count: more than one statement, or text carrying none at all.
            super::OneQuery::NotOneStatement => {
                return Err(QUERY_MUST_BE_ONE_STATEMENT.to_string())
            }
            // Text no SQL parser can read as statements at all. ITS diagnosis is the
            // refusal: the expectation, the offending token and that token's position are
            // facts about the submitted text, which is what the caller has to fix.
            super::OneQuery::Unreadable(diagnosis) => {
                return Err(format!("{INVALID_SQL}{}", super::parser_detail(&diagnosis)))
            }
        };

        // One reading of the store per request, which is what bounds the work a query
        // string can ask for: every view definition it walks is read through this budget.
        let mut reading = Reading {
            store: self,
            definitions_left: MAX_VIEW_DEFINITIONS_READ,
            read_views: Vec::new(),
        };

        // ONE reading of the whole statement answers everything the rest of the rules are
        // about: the name it stopped on, which datastore it reaches, whether a view it names
        // failed to bind, and whether anything it reads through bounds the window it scans.
        let reach = reading
            .reading_of(&statement, 0, &mut HashSet::new())
            // A name that nothing of this account answers to — at any depth, so a name
            // inside a view as well as the view itself — is where the reading stopped.
            .map_err(|missing| table_not_found_message(&missing))?;

        let datastore = match (reach.unbindable_view, reach.datastore) {
            // A name of the query's `FROM` resolved to a view the planner could not BIND:
            // the view is the query its definition is, and that definition reads no
            // telemetry, so the refusal is of THAT relation and names it.
            (Some(view), _) => return Err(view_bind_failure_message(&view)),
            // The query names nowhere to read telemetry from at all: no `FROM` clause, or
            // only names it defined for itself.
            (None, None) => return Err(QUERY_MUST_NAME_A_DATASTORE.to_string()),
            (None, Some(datastore)) => datastore,
        };

        // Every column the statement reads out of a relation IT defined has to be one that
        // relation produces: the planner resolves a reference into a sub-query or a common
        // table expression against the projection that relation is written as, so one it
        // cannot resolve is refused before the statement runs rather than admitted as a run
        // that then fails. Read after the relations are resolved, because a reference is
        // resolved against relations the planner has already bound.
        if let Some((column, valid_fields)) = derived_schema::unproduced_column(&statement) {
            return Err(no_field_named_message(&column, &valid_fields));
        }

        // The window the reading scans, over the statement AND the definitions it reads
        // through: a view carries the window of its own scan, so a query over one needs no
        // second window of its own. The refusal names the datastore the scan would have read,
        // which is the table the reading reached.
        if !reach.bounds_a_window {
            return Err(time_range_not_bounded_message(&datastore));
        }

        Ok(AdmittedQuery {
            statement: *statement,
            views: reading.read_views,
            // The telemetry the run scans, taken HERE: the scan reads the records its
            // datastores hold as of the submission, the same instant the view definitions
            // above are read at, so what one run reads cannot change under it.
            records: self.scanned_telemetry(TELEMETRY_DATASTORES),
        })
    }
}

/// What reading a statement through the store found.
#[derive(Debug, Default, Clone)]
struct Reach {
    /// The first of the account's datastores the reading reaches, which is the table a
    /// refusal of what that reading would have scanned names; `None` when it reaches none.
    datastore: Option<String>,
    /// The first name of THIS statement's `FROM` clauses that resolved to a view the planner
    /// could not bind — a view whose definition reads no datastore — as that clause named
    /// it; `None` when every view it names binds.
    ///
    /// It is a fact about the statement that NAMED the view rather than about the whole
    /// descent, so a reading records the views its own clauses name and not the ones a view
    /// it read through names: the refusal says which relation of the statement it is about
    /// ([`view_bind_failure_message`]).
    unbindable_view: Option<String>,
    /// Whether anything the reading passes through bounds the window it scans.
    bounds_a_window: bool,
}

/// ONE request's reading of the views the store holds, and the budget that bounds it.
///
/// Reading a name means reading the definition of every view behind it, and a query string
/// names as many as its modelled `@length(1..64000)` leaves room for, each of which may name
/// more: the work is the PRODUCT of what the caller writes and what the account has defined.
/// This bounds that product — the budget is per REQUEST and is shared by every name the
/// query carries, so one query string reads at most [`MAX_VIEW_DEFINITIONS_READ`] view
/// definitions however it is written, and one reading answers every rule rather than walking
/// the same views once per rule. [`MAX_VIEW_BINDING_DEPTH`] and the path below bound ONE
/// descent; this is what bounds how many descents there are.
///
/// That bound is also what the STORE's lock is held for: the whole reading is at most
/// [`MAX_VIEW_DEFINITIONS_READ`] readings of a `@length(1..10000)` definition, so the span
/// one request holds the lock for does not depend on how much the caller wrote.
struct Reading<'store> {
    /// The store the reading resolves against.
    store: &'store super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState,
    /// How many view definitions this request may still read.
    definitions_left: usize,
    /// Each view the reading went through, as the one query its definition is — which is what
    /// the RUN then reads that view through, so the evaluation reads exactly what the
    /// admission read.
    read_views: Vec<(String, Statement)>,
}

impl Reading<'_> {
    /// The definition of the view `named`, read as the one query it is, or `None` when the
    /// store holds no such view, its definition is not one query, or this request has spent
    /// its budget.
    ///
    /// A definition this request cannot afford to read reads as a name that does not
    /// resolve, the same answer a depth beyond [`MAX_VIEW_BINDING_DEPTH`] gets: a bound the
    /// service hits is a reading it did not complete, never a reading it guessed at.
    fn definition_of(&mut self, named: &str) -> Option<Statement> {
        let view = self.store.views.get(named)?;
        if self.definitions_left == 0 {
            return None;
        }
        self.definitions_left -= 1;
        super::one_query_of(&view.definition)
    }

    /// What reading `statement` through the store finds, or the name it stopped on.
    ///
    /// A datastore answers to its own name. A view answers through its definition, so both
    /// what the reading reaches and the name it stops on may come from INSIDE a view rather
    /// than from the view itself — which is what makes a redefinition change what a query
    /// over that view reads. A view whose definition reads no datastore is a view the planner
    /// cannot BIND, and the name this statement called it by is recorded on the reach, since
    /// that is the relation a refusal of it is about. `on_path` carries the views the current
    /// descent is inside, so a cycle two views define between them stops the reading while
    /// two names reading one third view each read it.
    fn reading_of(
        &mut self,
        statement: &Statement,
        depth: usize,
        on_path: &mut HashSet<String>,
    ) -> Result<Reach, String> {
        let mut reach = Reach {
            datastore: None,
            unbindable_view: None,
            bounds_a_window: bounds_a_range(statement),
        };
        for named in read_tables(statement) {
            if is_datastore(&named) {
                // The first datastore the reading names is the one a refusal reports, so a
                // reading that reaches several keeps the one it reached first.
                if reach.datastore.is_none() {
                    reach.datastore = Some(named);
                }
                continue;
            }
            // A name this descent is already inside, or one it cannot afford to read, is
            // where the reading stopped — as is a name nothing of this account answers to.
            if depth >= MAX_VIEW_BINDING_DEPTH || !on_path.insert(named.clone()) {
                return Err(named);
            }
            let read = match self.definition_of(&named) {
                Some(inside) => {
                    let read = self.reading_of(&inside, depth + 1, on_path);
                    // One entry per view, however many of the statement's names read it: the
                    // run reads each view once, through the definition this reading read.
                    if !self.read_views.iter().any(|(held, _)| *held == named) {
                        self.read_views.push((named.clone(), inside));
                    }
                    read
                }
                None => Err(named.clone()),
            };
            on_path.remove(&named);
            let inside = read?;
            // The view resolved, and reading its definition reached no telemetry: it is a
            // view that does not bind, under the name THIS statement named it by — the first
            // such name, so a statement naming several reports the one it named first.
            if inside.datastore.is_none() && reach.unbindable_view.is_none() {
                reach.unbindable_view = Some(named.clone());
            }
            if reach.datastore.is_none() {
                reach.datastore = inside.datastore;
            }
            reach.bounds_a_window |= inside.bounds_a_window;
        }
        Ok(reach)
    }
}

/// Whether `named` is one of the account's telemetry datastores.
fn is_datastore(named: &str) -> bool {
    TELEMETRY_DATASTORES.contains(&named)
}

/// How deeply a statement this service admits may nest.
///
/// A statement's nesting is what every walk of its parse tree — this store's readings of it and
/// the rewriting the engine is handed — descends through, and a caller chooses it: the text a
/// `queryString` or a view `definition` may carry is thousands of characters, and a chain such
/// as `SELECT 1 UNION SELECT 1 UNION …` nests once per link, which the parser's own recursive
/// descent never counts. The bound is the store's OWN, set far above any statement a reader
/// writes — the parser's own default limit is 50 levels — and a statement past it is refused
/// at admission, so no walk of an admitted statement can descend further than this.
pub(super) const MAX_STATEMENT_NESTING: usize = 100;

/// Whether `statement` nests deeper than this store admits ([`MAX_STATEMENT_NESTING`]).
///
/// Read with the same bounded walk: the walk STOPS at the limit rather than descending to the
/// bottom of whatever was submitted, so reading the depth costs no more stack than admitting
/// the statement does.
pub(super) fn nests_too_deeply(statement: &Statement) -> bool {
    StatementWalk::of(statement).too_deep
}

/// The tables `statement` reads: every relation it names, at any depth, less the names it
/// defined for itself in a `WITH` clause.
///
/// A dotted name is read as the name it spells (`view.errors` is one view, not a table
/// `errors` in a schema `view`), and a quoted identifier reads as its value, so a view
/// addressed as `"view"."errors"` resolves like the bare name.
fn read_tables(statement: &Statement) -> Vec<String> {
    let walk = StatementWalk::of(statement);
    walk.relations
        .iter()
        .filter(|named| !walk.defined.contains(*named))
        .cloned()
        .collect()
}

/// What ONE reading of a statement collects: the relations it names, the names it defined for
/// itself, the directions each of its fields is bounded in, and every field it names.
///
/// The three readings taken off a statement share one walk — and so one visitor — because each
/// is a pass over the same parse tree, and the parser's walk is compiled once per visitor it is
/// driven with.
#[derive(Debug, Default)]
pub(super) struct StatementWalk {
    /// Every relation named, in the order the walk met them, each once.
    relations: Vec<String>,
    /// The names a `WITH` clause defined, which no table has to resolve.
    defined: HashSet<String>,
    /// The relations already recorded, so one named twice is recorded once.
    seen: HashSet<String>,
    /// Field name -> the bounds the statement puts on it.
    bounded: HashMap<String, Bounds>,
    /// Every field named, each once: the fields of the record the statement reads.
    pub(super) fields: BTreeSet<String>,
    /// How many levels of the parse tree the walk currently stands in.
    depth: usize,
    /// Whether the walk met a level past [`MAX_STATEMENT_NESTING`], at which point it stopped
    /// rather than descending further.
    too_deep: bool,
}

impl StatementWalk {
    /// What one walk of `statement` collects.
    pub(super) fn of(statement: &Statement) -> Self {
        let mut walk = Self::default();
        let _ = statement.visit(&mut walk);
        walk
    }

    /// Record that `field` is bounded below, above, or both.
    fn record(&mut self, field: String, below: bool, above: bool) {
        let bounds = self.bounded.entry(field).or_default();
        bounds.below |= below;
        bounds.above |= above;
    }

    /// Step one level DOWN the parse tree, answering whether the walk may read that level at
    /// all — a level past the nesting this store admits ends the walk where it stands.
    fn descend(&mut self) -> ControlFlow<()> {
        self.depth = self.depth.saturating_add(1);
        if self.depth > MAX_STATEMENT_NESTING {
            self.too_deep = true;
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }

    /// Step back UP a level.
    fn ascend(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    /// Record what `expression` bounds, where it bounds a field at all.
    fn record_bounds(&mut self, expression: &Expr) {
        match expression {
            // `field BETWEEN low AND high` bounds the field on both sides at once; the
            // negated form excludes a range rather than bounding one.
            Expr::Between {
                expr,
                negated: false,
                ..
            } => {
                if let Some(field) = field_name(expr) {
                    self.record(field, true, true);
                }
            }
            Expr::BinaryOp { left, op, right } => {
                let (below, above) = match op {
                    BinaryOperator::Gt | BinaryOperator::GtEq => (true, false),
                    BinaryOperator::Lt | BinaryOperator::LtEq => (false, true),
                    _ => (false, false),
                };
                if below || above {
                    // `field > x` bounds the field below and `x > field` bounds it above:
                    // which side the field stands on decides which bound it gets.
                    if let Some(field) = field_name(left) {
                        self.record(field, below, above);
                    } else if let Some(field) = field_name(right) {
                        self.record(field, above, below);
                    }
                }
            }
            _ => {}
        }
    }

    /// Record the field `expression` names, where it names one.
    fn record_field(&mut self, expression: &Expr) {
        let named = match expression {
            Expr::Identifier(ident) => Some(ident.value.clone()),
            // A qualified name is the field its last part spells; what qualifies it is the
            // relation it is read from.
            Expr::CompoundIdentifier(parts) => parts.last().map(|ident| ident.value.clone()),
            _ => None,
        };
        if let Some(named) = named.filter(|named| !named.is_empty()) {
            self.fields.insert(named);
        }
    }
}

impl Visitor for StatementWalk {
    /// The walk never stops early: every relation and every expression of the statement is
    /// read.
    type Break = ();

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        for cte in query.with.iter().flat_map(|with| with.cte_tables.iter()) {
            self.defined.insert(cte.alias.name.value.clone());
        }
        // How many branches a set operation chains is read BEFORE the walk descends into them,
        // because the parser builds that chain without recursion of its own: a statement
        // chaining more of them than this store walks is stopped where it stands rather than
        // read to the bottom.
        if chains_past(&query.body, MAX_STATEMENT_NESTING.saturating_sub(self.depth)) {
            self.too_deep = true;
            return ControlFlow::Break(());
        }
        self.descend()
    }

    fn post_visit_query(&mut self, _query: &Query) -> ControlFlow<Self::Break> {
        self.ascend();
        ControlFlow::Continue(())
    }

    fn pre_visit_relation(&mut self, relation: &ObjectName) -> ControlFlow<Self::Break> {
        let named = dotted_name(relation);
        if self.seen.insert(named.clone()) {
            self.relations.push(named);
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expression: &Expr) -> ControlFlow<Self::Break> {
        self.record_bounds(expression);
        self.record_field(expression);
        self.descend()
    }

    fn post_visit_expr(&mut self, _expression: &Expr) -> ControlFlow<Self::Break> {
        self.ascend();
        ControlFlow::Continue(())
    }
}

/// Whether the branches `body` chains nest deeper than `levels`.
///
/// Read over an explicit list of the branches still to read rather than by calling itself, so a
/// statement chaining thousands of branches costs one entry of that list each instead of one
/// stack frame each.
fn chains_past(body: &SetExpr, levels: usize) -> bool {
    let mut unread: Vec<(&SetExpr, usize)> = vec![(body, 1)];
    while let Some((body, depth)) = unread.pop() {
        if depth > levels {
            return true;
        }
        if let SetExpr::SetOperation { left, right, .. } = body {
            unread.push((left, depth.saturating_add(1)));
            unread.push((right, depth.saturating_add(1)));
        }
    }
    false
}

/// The name an `ObjectName` spells: its identifier parts' values joined by the period that
/// separated them.
fn dotted_name(relation: &ObjectName) -> String {
    let parts: Vec<String> = relation
        .0
        .iter()
        .map(|part| {
            ObjectNamePart::as_ident(part)
                .map_or_else(|| part.to_string(), |ident| ident.value.clone())
        })
        .collect();
    parts.join(".")
}

/// Whether `statement` bounds the window a scan reads: some field constrained from BELOW
/// and from ABOVE.
///
/// Decided on the FORM of the constraint rather than on the name of the field it is on, so
/// whichever field a dataset carries its instants in, a `BETWEEN` over it and a pair of
/// comparisons around it both bound the scan, and a predicate that selects values without
/// bounding a range does not.
fn bounds_a_range(statement: &Statement) -> bool {
    StatementWalk::of(statement)
        .bounded
        .values()
        .any(|bounds| bounds.below && bounds.above)
}

/// The two sides a field can be bounded on.
#[derive(Debug, Default, Clone, Copy)]
struct Bounds {
    /// A lower bound: `field >= x`, `field > x` or a `BETWEEN`'s low end.
    below: bool,
    /// An upper bound: `field <= x`, `field < x` or a `BETWEEN`'s high end.
    above: bool,
}

/// The field an expression names, when it names one: an identifier, bare or qualified.
fn field_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Identifier(ident) => Some(ident.value.clone()),
        Expr::CompoundIdentifier(parts) => parts
            .last()
            .map(|ident| ident.value.clone())
            .filter(|value| !value.is_empty()),
        Expr::Nested(inner) => field_name(inner),
        _ => None,
    }
}

/// A fresh query id.
///
/// The model states no format for it beyond `@length(1..64)` and `^[a-z0-9-]+$` on
/// `StartTelemetryQueryResponse$queryId`; every other id this backend mints and documents no
/// prefix for is a v4 UUID, and a canonical lowercase UUID is 36 characters drawn from
/// exactly that character class, so that is what this mints — as a session id is
/// ([`super::mint_query_session_id`]).
pub fn mint_telemetry_query_id() -> String {
    super::fresh_uuid()
}

/// The prefix a result-row page token carries, so a token minted for one collection cannot
/// be replayed against another.
const TELEMETRY_QUERY_ROW_PAGE_TOKEN_PREFIX: &str = "telemetry-query-rows:";

/// What a result-row page token is minted under: the collection AND the query whose rows it
/// resumes, so a token minted while paging one query's results names no resume point in
/// another's.
fn telemetry_query_row_page_scope(query_id: &str) -> String {
    format!("{TELEMETRY_QUERY_ROW_PAGE_TOKEN_PREFIX}{query_id}:")
}

/// Mint the opaque `nextToken` that resumes a read of `query_id`'s results after `rows` rows.
pub fn encode_telemetry_query_row_page_token(query_id: &str, rows: u64) -> String {
    super::encode_page_token(&telemetry_query_row_page_scope(query_id), rows)
}

/// Read a result-row `nextToken` back, or `None` when it is not one this service minted for a
/// read of `query_id`'s results — a token of another query's results among them.
pub fn decode_telemetry_query_row_page_token(query_id: &str, token: &str) -> Option<u64> {
    super::decode_page_token(&telemetry_query_row_page_scope(query_id), token)
}

#[cfg(test)]
mod tests;

/// The rows an aggregation of an EMPTY input answers, which this store used to fold by
/// reading the statement's select list instead of running it. Its own cover, kept beside the
/// rest so the supersession is pinned: the engine has to answer every one of those folds.
#[cfg(test)]
mod superseded_aggregation;
