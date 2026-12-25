// SPDX-License-Identifier: CC0-1.0

//! The lookup table record, the reading that turns CSV content into the table it
//! describes, and the bound on how many tables the store holds.
//!
//! It lives beside the store because a lookup table is the store's own resource: the
//! create that writes one, the reads that report its metadata and its content, and the
//! delete that releases its name all reach the same record, and because the CONTENT is
//! read the same way whichever call wrote it — "Creates a lookup table from CSV content
//! [...] Every column is stored as a string" (`CreateLookup`).

use std::collections::{BTreeSet, HashMap};

/// The resource type a lookup table's ARN carries.
///
/// The form the model's own `CreateLookup` example documents for the ARN it answers: this
/// type, then the table's NAME — which is its identity within the account and Region — and
/// then the id the backend minted, which is what `LookupIdentifier`'s doc means by calling
/// the id "the ARN's last segment".
pub const LOOKUP_ARN_RESOURCE_TYPE: &str = "lookup";

/// How a `ConflictException` and a `ResourceNotFoundException` of this service name the
/// lookup table kind in their `resourceType`, which the model calls "Not always present" —
/// the kind as the model's own shapes name it, like the other kinds of this service
/// ([`super::VIEW_RESOURCE_TYPE`]).
pub const LOOKUP_RESOURCE_TYPE: &str = "Lookup";

/// How many characters a `lookupId` carries.
///
/// `LookupIdentifier`'s model doc: "The id assigned to a lookup table at creation: 25
/// characters of lowercase letters and digits, a base-36 encoding of a UUID", which is also
/// what its `@length(min: 25, max: 25)` admits — so every id this backend mints is exactly
/// this long, zero-padded where the encoding is shorter.
pub const LOOKUP_IDENTIFIER_LENGTH: usize = 25;

/// How many columns a lookup table holds.
///
/// `LookupColumnList`'s `@length(max: 100)`
/// (`smithy_query(query="shape",shape="LookupColumnList")`), which is what `GetLookup` and
/// `ListLookups` report the columns in: a header record naming more columns than that
/// describes a table neither read could report.
pub const MAX_LOOKUP_COLUMNS: usize = 100;

/// How long a column name may be — `LookupColumnName`'s `@length(min: 1, max: 128)`.
pub const MAX_LOOKUP_COLUMN_NAME: usize = 128;

/// How many lookup tables the store holds before `CreateLookup` refuses with the modelled
/// `ServiceQuotaExceededException`.
///
/// This emulator models neither Service Quotas nor an account's adjustments, so this is the
/// emulator's OWN bound on the store rather than a claim about any account's limit — set
/// well above any workflow an emulator serves, and lower than the other per-kind bounds of
/// this service because one table's content may be as large as `LookupBody` admits
/// (10 485 760 bytes). It is what stops
/// [`super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::lookups`] — and, with it,
/// `create_lookup_tokens`, which holds one entry per live table and is forgotten by
/// `DeleteLookup` — growing without end, and therefore also the per-request work
/// [`super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::lookup_named`] does under
/// the store lock, which is linear in the number of stored tables.
pub const LOOKUP_QUOTA: usize = 1_000;

/// How many bytes of lookup content the store holds in total before `CreateLookup` refuses
/// with the modelled `ServiceQuotaExceededException`.
///
/// The emulator's OWN bound, for the same reason as [`LOOKUP_QUOTA`] and beside it, because
/// the count alone does not bound the STORE: one table's content may be as large as
/// `LookupBody` admits, so a bound on the bytes is what keeps the whole collection to a size
/// a developer's machine can hold.
pub const MAX_LOOKUP_BYTES_TOTAL: usize = 64 * 1024 * 1024;

/// The whole text a create that names neither content source, or both of them, is refused
/// with.
///
/// The model states the rule itself, on the member it governs:
/// `CreateLookupRequest$body`'s doc reads "The CSV content of the lookup table. Exactly one
/// of body and queryId must be specified"
/// (`smithy_query(query="doc",shape="CreateLookupRequest",member="body")`), so that sentence
/// is the refusal — it names the two members and nothing of the request. A create naming
/// neither names nothing to fill the table from, and a create naming both names two things,
/// which is the one rule stated once.
pub const LOOKUP_SOURCE_REQUIRED: &str = "Exactly one of body and queryId must be specified.";

/// The whole text a write that names BOTH content sources at once is refused with, where
/// naming neither leaves the content as it is.
///
/// The model states the rule on the member it governs — `UpdateLookupRequest$body`'s doc reads
/// "The replacement CSV content of the lookup table. Omit to leave the content unchanged. At
/// most one of body and queryId may be specified"
/// (`smithy_query(query="doc",shape="UpdateLookupRequest",member="body")`) — and this is how
/// the service words that rule when it refuses a request for breaking it: a write that may
/// leave the content alone is refused only for naming two things to replace it with.
pub const LOOKUP_SOURCE_AT_MOST_ONE: &str = "only one of body and queryId may be set";

/// The whole text a body that carries no header record is refused with.
///
/// `LookupBody`'s model doc: "The first record is the header and supplies the column names",
/// so content whose first record names no column at all describes no table.
pub const LOOKUP_BODY_HEADER_REQUIRED: &str =
    "body must begin with a header record naming the table's columns.";

/// One lookup table as it is stored: "a named set of rows that telemetry queries can join
/// against" (`CreateLookup`).
///
/// The model declares no single `Lookup` structure — `GetLookup` answers a flat member set
/// and `LookupSummary` is that set again — so the record holds those members once and each
/// operation projects it. The CONTENT is held beside them, because `GetLookupData` reports
/// it and the metadata is derived from it.
#[derive(Debug, Clone)]
pub struct StoredLookup {
    /// Creation order, so `ListLookups`-style enumeration is stable.
    pub seq: u64,
    /// The id the backend minted for this table ([`mint_lookup_id`]), which is what every
    /// lookup operation addresses it by and the last segment of [`Self::arn`].
    pub lookup_id: String,
    /// `GetLookup$name` — the table's name, which is its identity within the account and
    /// Region ("Lookup table names must be unique within the account and Region").
    pub name: String,
    /// `GetLookup$arn` ([`lookup_arn`]).
    pub arn: String,
    /// `GetLookup$description`, when a call named one. An empty string is not held: the
    /// member's doc reads "An empty string is equivalent to omitting this field".
    pub description: Option<String>,
    /// The CSV content this table holds, VERBATIM as the call that last wrote it sent it —
    /// a cell's text is the table's data, so nothing re-renders it. `GetLookupData$rows`
    /// reports it.
    pub body: String,
    /// `GetLookup$columns` — "The column names, in header order", as
    /// [`read_lookup_body`] read them off [`Self::body`]'s header record.
    pub columns: Vec<String>,
    /// `GetLookup$rowCount` — "The number of data rows, excluding the CSV header record".
    pub row_count: i64,
    /// `GetLookup$sizeBytes` — "The size in bytes of the CSV content the table was last
    /// written from", which is [`Self::body`]'s own length in bytes.
    pub size_bytes: i64,
    /// `GetLookup$kmsKeyArn` — the customer managed key the content is encrypted with "if
    /// one was supplied when the table was created". `None` when no call named one, which
    /// is an AWS owned key and not a key this emulator invents.
    pub kms_key_arn: Option<String>,
    /// `GetLookup$createdAt` — when the table was created.
    pub created_at: ::aws_smithy_types::DateTime,
    /// `GetLookup$updatedAt` — "The timestamp when the lookup table's content was last
    /// written": the creation instant until a write moves it.
    pub updated_at: ::aws_smithy_types::DateTime,
    /// The request's `tags`; no modelled lookup operation reads them back yet.
    pub tags: HashMap<String, String>,
}

/// The table one piece of CSV content describes: the content itself and the metadata every
/// read of the table reports, which is DERIVED from it rather than from the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookupContent {
    /// The CSV content, exactly as it was written.
    pub body: String,
    /// The column names its header record names, in header order.
    pub columns: Vec<String>,
    /// How many data records follow that header.
    pub row_count: i64,
}

impl LookupContent {
    /// "The size in bytes of the CSV content the table was last written from"
    /// (`GetLookupResponse$sizeBytes`), which is this content's own length in bytes.
    pub fn size_bytes(&self) -> i64 {
        i64::try_from(self.body.len()).unwrap_or(i64::MAX)
    }
}

impl StoredLookup {
    /// Write `content` as this table's content, as of `written_at`.
    ///
    /// The ONE place a table's content is written after it exists, because the metadata every
    /// read reports is DERIVED from the content rather than held beside it: the columns its
    /// header record names, the number of data records under that header, and the content's
    /// own byte length all move together with the body, and `updatedAt` is "The timestamp
    /// when the lookup table's content was last written" (`GetLookupResponse$updatedAt`). A
    /// content write replaces the whole table — "Replacing the content replaces every row:
    /// there is no partial row update" (`UpdateLookup`) — so nothing of the previous content
    /// survives it.
    pub fn write_content(&mut self, content: LookupContent, written_at: ::aws_smithy_types::DateTime) {
        self.size_bytes = content.size_bytes();
        self.body = content.body;
        self.columns = content.columns;
        self.row_count = content.row_count;
        self.updated_at = written_at;
    }
}

/// Why `name` is not a column a lookup table can be read by, or `None` when it is one.
///
/// A column name is a `LookupColumnName`
/// (`smithy_query(query="shape",shape="LookupColumnList")`): `@length(min: 1, max: 128)` and
/// `^[a-z_][a-z0-9_]*$`, the same class `LookupName` admits — "lowercase letters, digits and
/// underscores, not starting with a digit". The names come from the content rather than from
/// a modelled member, so nothing has checked them by the time a write is handled; a header
/// naming a column outside the class describes a table whose `columns` no read could report.
fn column_name_rejection(name: &str) -> Option<String> {
    let admitted = !name.is_empty()
        && name.len() <= MAX_LOOKUP_COLUMN_NAME
        && name
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    (!admitted).then(|| {
        format!(
            "body's header record names the column {name:?}, which is not a column name of \
             at most {MAX_LOOKUP_COLUMN_NAME} lowercase letters, digits and underscores, not \
             starting with a digit."
        )
    })
}

/// Read CSV content as the lookup table it describes, or say why it describes none.
///
/// "The first record is the header and supplies the column names; every column is stored as
/// a string" (`LookupBody`), so the content is parsed by the `csv` crate rather than split
/// as text: a quoted field carrying a comma, a newline or an escaped quote is ONE field, as
/// CSV defines it. The `Err` is the whole text the write is refused with, because each thing
/// that can be wrong with the content is a different fault:
///
/// * content no CSV reader reads, and a data record whose field count disagrees with the
///   header's — a table's rows are keyed by its column names, so a short or long record
///   names no value for some column;
/// * a header record naming no column at all ([`LOOKUP_BODY_HEADER_REQUIRED`]);
/// * a header naming the same column twice, which leaves every value under it ambiguous;
/// * a column name outside the class a column name is drawn from
///   ([`column_name_rejection`]), or more columns than a table holds
///   ([`MAX_LOOKUP_COLUMNS`]).
///
/// The ONE reading of lookup content in this service, so a table filled from CSV and a table
/// filled from a query's results are held to the same rule and read back the same way.
pub fn read_lookup_body(body: &str) -> Result<LookupContent, String> {
    let mut reader = ::csv::ReaderBuilder::new()
        .has_headers(true)
        // A record must carry exactly the header's fields: a lookup table's rows are keyed
        // by its column names.
        .flexible(false)
        .from_reader(body.as_bytes());
    let columns: Vec<String> = reader
        .headers()
        .map_err(|error| lookup_body_message(&error))?
        .iter()
        .map(str::to_string)
        .collect();
    if columns.iter().all(|column| column.trim().is_empty()) {
        return Err(LOOKUP_BODY_HEADER_REQUIRED.to_string());
    }
    if columns.len() > MAX_LOOKUP_COLUMNS {
        return Err(format!(
            "body's header record names {} columns, more than the {MAX_LOOKUP_COLUMNS} a \
             lookup table holds.",
            columns.len()
        ));
    }
    // Compared through a set, so a wide header costs one pass rather than one per column.
    let mut seen = BTreeSet::new();
    for column in &columns {
        if let Some(reason) = column_name_rejection(column) {
            return Err(reason);
        }
        if !seen.insert(column.as_str()) {
            return Err(format!(
                "body's header record names the column {column:?} more than once."
            ));
        }
    }
    let mut row_count: i64 = 0;
    for record in reader.records() {
        record.map_err(|error| lookup_body_message(&error))?;
        row_count = row_count.saturating_add(1);
    }
    Ok(LookupContent {
        body: body.to_string(),
        columns,
        row_count,
    })
}

/// The refusal for content the CSV reader would not read, as the defect it reported: a
/// record disagreeing with the header names both counts and the line it is at, so a caller
/// can find the record in the content it sent.
fn lookup_body_message(error: &::csv::Error) -> String {
    match error.kind() {
        ::csv::ErrorKind::UnequalLengths {
            pos,
            expected_len,
            len,
        } => format!(
            "body record at line {} carries {len} fields but the header record names \
             {expected_len}.",
            pos.as_ref().map_or(0, ::csv::Position::line)
        ),
        _ => format!("body is not valid CSV content: {error}"),
    }
}

/// Render a result set as the CSV content a lookup table holds: a header record of the
/// column names the run projected, in the order it projected them, then one record per
/// result row.
///
/// A column a row carries no value for is written as an empty field, because a row of a
/// result set carries no entry for a null ([`super::StoredTelemetryQuery::rows`]) while a
/// CSV record carries one field per column.
///
/// `None` for a run that projected no column at all: there is no header record to write, so
/// there is no content to build a table from.
pub fn query_results_as_lookup_body(
    columns: &[String],
    rows: &[HashMap<String, String>],
) -> Option<String> {
    if columns.is_empty() {
        return None;
    }
    let mut writer = ::csv::Writer::from_writer(Vec::new());
    // Writing into a `Vec` cannot fail, and neither can finishing the records over one.
    writer.write_record(columns).ok()?;
    for row in rows {
        let values: Vec<&str> = columns
            .iter()
            .map(|column| row.get(column).map_or("", String::as_str))
            .collect();
        writer.write_record(&values).ok()?;
    }
    String::from_utf8(writer.into_inner().ok()?).ok()
}

/// A fresh `lookupId`.
///
/// `LookupIdentifier`'s model doc: "The id assigned to a lookup table at creation: 25
/// characters of lowercase letters and digits, a base-36 encoding of a UUID" — so this is a
/// fresh v4 UUID's 128 bits in base 36, left-padded with the alphabet's zero digit to the
/// [`LOOKUP_IDENTIFIER_LENGTH`] the shape fixes, since an encoding shorter than that is
/// still the same number.
pub fn mint_lookup_id() -> String {
    let encoded = super::base36(super::fresh_uuid_bits());
    format!("{encoded:0>LOOKUP_IDENTIFIER_LENGTH$}")
}

/// Why a store holding `tables` lookup tables, and `prospective_bytes` of content once the
/// one being created is added, may not hold another — or `None` when it may.
///
/// Each bound says what it is on its own, because they bound different things: how MANY
/// tables the account holds, and how much content they hold TOGETHER. A pure reading of the
/// two numbers, so the decision is one thing to state and one thing to check.
pub fn lookup_bounds_refusal(tables: usize, prospective_bytes: usize) -> Option<String> {
    if tables >= LOOKUP_QUOTA {
        return Some(format!(
            "this account already holds the maximum of {LOOKUP_QUOTA} lookup tables in this \
             region"
        ));
    }
    lookup_bytes_refusal(prospective_bytes)
}

/// Why this account's lookup tables may not hold `prospective_bytes` of content together —
/// or `None` when they may.
///
/// The byte bound on its own, because a write that REPLACES one table's content moves how
/// much the collection holds without changing how many tables it holds: the count bound is
/// not that write's to check, the byte bound is.
pub fn lookup_bytes_refusal(prospective_bytes: usize) -> Option<String> {
    (prospective_bytes > MAX_LOOKUP_BYTES_TOTAL).then(|| {
        format!(
            "the lookup tables of this account may hold at most {MAX_LOOKUP_BYTES_TOTAL} bytes \
             of content in total in this region"
        )
    })
}

/// The content a write that names a `queryId` fills its table with, or the text to refuse
/// that write with.
///
/// "The identifier of a query whose results become the lookup table's content" (`queryId`):
/// the rows are the ones the query COMPUTED over the telemetry the account held when it ran
/// ([`super::StoredTelemetryQuery`]), rendered as the CSV a lookup table holds and then read
/// back through the same reading a submitted body goes through — so a table filled from a
/// query is held to the rule a table filled from CSV is, and reads back the same way.
///
/// An id this caller submitted no query under names no result set at all, and so does a run
/// that produced none: both are refused, with the id withheld or named as this service words
/// each. Shared by the create that first fills a table and the update that replaces its
/// content, so one `queryId` names one content whichever call named it.
pub fn lookup_content_from_query(
    store: &super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState,
    owner: &str,
    query_id: &str,
) -> Result<LookupContent, String> {
    let Some(query) = store.telemetry_query(owner, query_id) else {
        return Err(super::TELEMETRY_QUERY_NOT_FOUND_MESSAGE.to_string());
    };
    let rendered = (query.status == super::QUERY_STATUS_COMPLETE)
        .then(|| query_results_as_lookup_body(&query.columns, &query.rows))
        .flatten();
    match rendered {
        Some(body) => read_lookup_body(&body),
        None => Err(format!(
            "queryId {query_id} names a query that produced no results to fill a lookup \
             table from."
        )),
    }
}

/// The ARN of a lookup table, in this service's ARN namespace.
///
/// The form the model's own `CreateLookup` example documents: the `lookup` resource type,
/// the table's name and then the id the backend minted for it — the id last, which is what
/// `LookupIdentifier`'s doc states by calling it "the ARN's last segment". A table created
/// under a name that was released and taken again therefore has a different ARN, in both
/// segments.
pub fn lookup_arn(region: &str, name: &str, lookup_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("{LOOKUP_ARN_RESOURCE_TYPE}/{name}/{lookup_id}"),
    )
}

impl super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState {
    /// The lookup table this account holds under `name`, or `None` when it holds none.
    ///
    /// A table's name is its identity within the account and Region, while the store keys
    /// tables by the id every lookup operation addresses them by — so the name is resolved
    /// by reading the records, bounded by [`LOOKUP_QUOTA`].
    pub fn lookup_named(&self, name: &str) -> Option<&StoredLookup> {
        self.lookups.values().find(|stored| stored.name == name)
    }

    /// How many bytes of content this account's lookup tables hold in total, which is what
    /// [`MAX_LOOKUP_BYTES_TOTAL`] bounds.
    pub fn lookup_bytes(&self) -> usize {
        self.lookups
            .values()
            .fold(0_usize, |held, stored| {
                held.saturating_add(stored.body.len())
            })
    }
    /// Every stored lookup table in creation order, skipping everything at or before
    /// `after_seq` — which is what a listing walks, so a page resumes where the last one
    /// stopped however the map is ordered.
    pub fn lookups_after(&self, after_seq: u64) -> Vec<&StoredLookup> {
        let mut held: Vec<&StoredLookup> = self
            .lookups
            .values()
            .filter(|stored| stored.seq > after_seq)
            .collect();
        held.sort_by_key(|stored| stored.seq);
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_s_bounds_are_stated_one_at_a_time() {
        // Rows span each bound at its limit, one past it, and well inside it, because the two
        // bound different things and each states what it is on its own.
        let full = format!(
            "this account already holds the maximum of {LOOKUP_QUOTA} lookup tables in this \
             region"
        );
        let heavy = format!(
            "the lookup tables of this account may hold at most {MAX_LOOKUP_BYTES_TOTAL} bytes \
             of content in total in this region"
        );
        for (case, tables, bytes, expected) in [
            ("an empty store", 0, 0, None),
            (
                "one table short of the count bound, at the byte bound",
                LOOKUP_QUOTA - 1,
                MAX_LOOKUP_BYTES_TOTAL,
                None,
            ),
            (
                "at the count bound",
                LOOKUP_QUOTA,
                0,
                Some(full.as_str()),
            ),
            (
                "past the count bound",
                LOOKUP_QUOTA + 1,
                0,
                Some(full.as_str()),
            ),
            (
                "one byte past the byte bound",
                1,
                MAX_LOOKUP_BYTES_TOTAL + 1,
                Some(heavy.as_str()),
            ),
            (
                "far past the byte bound",
                1,
                MAX_LOOKUP_BYTES_TOTAL * 2,
                Some(heavy.as_str()),
            ),
        ] {
            let actual = lookup_bounds_refusal(tables, bytes);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn a_minted_id_is_the_length_the_shape_fixes() {
        for case in 0..16 {
            let id = mint_lookup_id();
            assert_eq!(
                id.chars().count(),
                LOOKUP_IDENTIFIER_LENGTH,
                "case {case}: expected {LOOKUP_IDENTIFIER_LENGTH} characters, got {id:?}"
            );
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                "case {case}: expected lowercase letters and digits, got {id:?}"
            );
        }
    }

    /// The column names `columns` spells, as a header record names them.
    fn names(columns: &[&str]) -> Vec<String> {
        columns.iter().map(|column| (*column).to_string()).collect()
    }

    #[test]
    fn content_names_its_columns_and_counts_the_records_after_the_header() {
        // Rows differ along what the rule generalises over: how many columns and records the
        // content carries, the CSV forms a field can take (quoted, carrying the delimiter, a
        // newline, an escaped quote, an empty value), and the line terminator.
        for (case, body, columns, row_count) in [
            ("a header alone", "region\n".to_string(), names(&["region"]), 0),
            (
                "one column, one record",
                "region\nus-east-1\n".to_string(),
                names(&["region"]),
                1,
            ),
            (
                "several columns and records",
                "region,team,tier\nus-east-1,core,1\neu-west-1,search,2\n".to_string(),
                names(&["region", "team", "tier"]),
                2,
            ),
            (
                "no trailing newline",
                "region,team\nus-east-1,core".to_string(),
                names(&["region", "team"]),
                1,
            ),
            (
                "CRLF terminators",
                "region,team\r\nus-east-1,core\r\n".to_string(),
                names(&["region", "team"]),
                1,
            ),
            (
                "a quoted field carrying the delimiter",
                "region,note\nus-east-1,\"core, search\"\n".to_string(),
                names(&["region", "note"]),
                1,
            ),
            (
                "a quoted field carrying a newline and an escaped quote",
                "region,note\nus-east-1,\"two\nlines \"\"quoted\"\"\"\n".to_string(),
                names(&["region", "note"]),
                1,
            ),
            (
                "an empty field",
                "region,team\nus-east-1,\n".to_string(),
                names(&["region", "team"]),
                1,
            ),
            (
                "a name at the longest the column class admits",
                format!("{}\nvalue\n", "c".repeat(MAX_LOOKUP_COLUMN_NAME)),
                vec!["c".repeat(MAX_LOOKUP_COLUMN_NAME)],
                1,
            ),
            (
                "as many columns as a table holds",
                one_record_of(MAX_LOOKUP_COLUMNS),
                columns_of(MAX_LOOKUP_COLUMNS),
                1,
            ),
        ] {
            let read = read_lookup_body(&body)
                .unwrap_or_else(|reason| panic!("case {case:?}: expected content, got {reason:?}"));
            assert_eq!(
                read.columns, columns,
                "case {case:?}: expected columns {columns:?}, got {:?}",
                read.columns
            );
            assert_eq!(
                read.row_count, row_count,
                "case {case:?}: expected {row_count} records, got {}",
                read.row_count
            );
            assert_eq!(
                read.body, body,
                "case {case:?}: the content is held verbatim, got {:?}",
                read.body
            );
        }
    }

    /// The column names of a header naming `columns` columns.
    fn columns_of(columns: usize) -> Vec<String> {
        (0..columns).map(|index| format!("c{index}")).collect()
    }

    /// CSV content whose header names `columns` columns, with one data record under it.
    fn one_record_of(columns: usize) -> String {
        let header = columns_of(columns).join(",");
        let record: Vec<&str> = (0..columns).map(|_| "v").collect();
        format!("{header}\n{}\n", record.join(","))
    }

    #[test]
    fn content_no_table_can_be_read_by_is_refused() {
        // Rows differ along WHY the content describes no table: a record that disagrees with
        // the header, a header naming nothing, a repeated column, a column outside the class
        // a column name is drawn from — one row per boundary of that class — and more
        // columns than a table holds.
        for (case, body, expected) in [
            (
                "a record shorter than the header",
                "region,team\nus-east-1\n".to_string(),
                "body record at line 2 carries 1 fields but the header record names 2."
                    .to_string(),
            ),
            (
                "a record longer than the header",
                "region\nus-east-1,core\n".to_string(),
                "body record at line 2 carries 2 fields but the header record names 1."
                    .to_string(),
            ),
            (
                "a header naming no column",
                "\n".to_string(),
                LOOKUP_BODY_HEADER_REQUIRED.to_string(),
            ),
            (
                "a column named twice",
                "region,region\nus-east-1,eu-west-1\n".to_string(),
                "body's header record names the column \"region\" more than once.".to_string(),
            ),
            (
                "a column starting with a digit",
                "1region\nus-east-1\n".to_string(),
                column_name_rejection("1region").expect("outside the class"),
            ),
            (
                "a column carrying an uppercase letter",
                "Region\nus-east-1\n".to_string(),
                column_name_rejection("Region").expect("outside the class"),
            ),
            (
                "a column carrying a hyphen",
                "region-id\nus-east-1\n".to_string(),
                column_name_rejection("region-id").expect("outside the class"),
            ),
            (
                "a column one character longer than the class admits",
                format!("{}\nvalue\n", "c".repeat(MAX_LOOKUP_COLUMN_NAME + 1)),
                column_name_rejection(&"c".repeat(MAX_LOOKUP_COLUMN_NAME + 1))
                    .expect("outside the class"),
            ),
            (
                "one column more than a table holds",
                one_record_of(MAX_LOOKUP_COLUMNS + 1),
                format!(
                    "body's header record names {} columns, more than the \
                     {MAX_LOOKUP_COLUMNS} a lookup table holds.",
                    MAX_LOOKUP_COLUMNS + 1
                ),
            ),
        ] {
            let actual = read_lookup_body(&body);
            assert_eq!(
                actual.as_ref().err().map(String::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    #[test]
    fn a_result_set_renders_as_content_the_same_reading_reads_back() {
        let columns = vec!["region".to_string(), "team".to_string()];
        let rows = vec![
            HashMap::from([
                ("region".to_string(), "us-east-1".to_string()),
                ("team".to_string(), "core".to_string()),
            ]),
            // A row carrying no entry for a column: a null is written as an empty field.
            HashMap::from([("region".to_string(), "eu-west-1".to_string())]),
        ];
        let body = query_results_as_lookup_body(&columns, &rows)
            .expect("a projected column list renders content");
        let read = read_lookup_body(&body)
            .unwrap_or_else(|reason| panic!("the rendered content reads back, got {reason:?}"));
        assert_eq!(
            read.columns, columns,
            "the header record names the projected columns, got {:?}",
            read.columns
        );
        assert_eq!(
            read.row_count,
            2,
            "one record per result row, got {}",
            read.row_count
        );
        assert_eq!(
            body, "region,team\nus-east-1,core\neu-west-1,\n",
            "expected one record per row with an empty field for the absent value, got {body:?}"
        );
        assert_eq!(
            query_results_as_lookup_body(&[], &rows),
            None,
            "a run that projected no column names no header record"
        );
    }
}
