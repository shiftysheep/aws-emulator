// SPDX-License-Identifier: CC0-1.0

//! WHICH PARTITION of an Apache Iceberg table a row belongs to, and what a reader reports
//! about that partition.
//!
//! An Iceberg table is partitioned by a TRANSFORM of one of its columns rather than by a
//! column of its own: `PARTITIONED BY (day(ts))` partitions by the UTC day of `ts`, and `ts`
//! stays a column the records carry (hidden partitioning). What a table is partitioned by is
//! stated in its METADATA DOCUMENT, as the partition spec — each field naming the field's own
//! name, the transform and the source column it reads ([`fields_of`]).
//!
//! So a writer of such a table cannot put every row of a write into one data file: the file a
//! row lands in is decided by the value the spec's transforms give that row ([`Field::value`]),
//! and every data file holds the rows of exactly one partition, whose values its manifest entry
//! records. This module is the ONE computation of those values for every writer of such a table
//! in this workspace, so two writers cannot place the same row in different partitions, and the
//! ONE statement of what each transform's value IS — its type, its storage and the text a reader
//! reports it as — so a writer and a reader cannot disagree about a partition either.
//!
//! The transforms and their result types are Apache Iceberg's own
//! (`identity`, `year`, `month`, `day`, `hour`, `bucket[N]`, `truncate[W]`, `void`), and the
//! hashing a bucketing transform is computed with is the 32-bit MurmurHash3 that specification
//! requires, taken from the implementation of that hash rather than written again here.

/// The partition field id Iceberg assigns a spec's fields from: "partition field IDs must be
/// assigned from 1000".
pub const FIRST_PARTITION_FIELD_ID: i64 = 1000;

/// How many fields one partition spec read here may hold.
///
/// A CHOSEN bound: the spec is read out of a metadata document, which lives in the object store
/// where a caller can write one, so this is what keeps a read of it from being handed an
/// unbounded number of fields. Far above the handful of transforms a table is partitioned by.
const MAX_SPEC_FIELDS: usize = 128;

/// One TRANSFORM a partition spec states, as Iceberg's own partition-transform vocabulary
/// writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Transform {
    /// `identity`: the source value, unmodified.
    Identity,
    /// `year`: the years from 1970 of a date or timestamp.
    Year,
    /// `month`: the months from 1970-01-01 of a date or timestamp.
    Month,
    /// `day`: the days from 1970-01-01 of a date or timestamp.
    Day,
    /// `hour`: the hours from 1970-01-01T00:00:00 of a timestamp.
    Hour,
    /// `bucket[N]`: the hash of the value, modulo N.
    Bucket(u32),
    /// `truncate[W]`: the value truncated to the width W.
    Truncate(u32),
    /// `void`: no value at all, whatever the source holds.
    Void,
}

impl Transform {
    /// The transform `stated` names, or `None` for text that names none of them.
    ///
    /// A width is written inside brackets after the transform's name, which is how a partition
    /// spec states one (`bucket[16]`, `truncate[4]`).
    #[must_use]
    pub fn named(stated: &str) -> Option<Self> {
        let stated = stated.trim().to_ascii_lowercase();
        let (name, width) = match stated.split_once('[') {
            Some((name, rest)) => (
                name.trim().to_string(),
                rest.strip_suffix(']')?.trim().parse::<u32>().ok(),
            ),
            None => (stated, None),
        };
        match (name.as_str(), width) {
            ("identity", None) => Some(Self::Identity),
            ("year", None) => Some(Self::Year),
            ("month", None) => Some(Self::Month),
            ("day", None) => Some(Self::Day),
            ("hour", None) => Some(Self::Hour),
            ("void", None) => Some(Self::Void),
            ("bucket", Some(width)) if width > 0 => Some(Self::Bucket(width)),
            ("truncate", Some(width)) if width > 0 => Some(Self::Truncate(width)),
            _ => None,
        }
    }
}

/// The STORAGE one partition value is held in, which is the Avro type a manifest entry records
/// it under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A 32-bit number, which is what every date-and-time transform and a bucketing one answer.
    Int,
    /// A 64-bit number.
    Long,
    /// A truth value.
    Boolean,
    /// Text.
    String,
}

impl Kind {
    /// The name an Avro schema declares this storage under.
    #[must_use]
    pub fn avro_type(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Long => "long",
            Self::Boolean => "boolean",
            Self::String => "string",
        }
    }
}

/// ONE field of a partition spec: what it is named, the transform it applies and the column it
/// reads that transform through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The field's own name, as the spec states it.
    pub name: String,
    /// The transform it applies.
    pub transform: Transform,
    /// The name of the column it reads.
    pub column: String,
    /// The ICEBERG type that column holds, as the metadata document's schema states it.
    pub column_type: String,
}

/// One row's value for the column a partition field reads, in the form the writer holds it.
///
/// A writer holds a row's cells in the storage its own data file writes them as — a timestamp as
/// microseconds, a date as whole days, a number as a number, everything else as the text the row
/// carries — so each of those is a form a partition value is computed from directly, and a
/// reading that has only text parses it ([`Cell::Text`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cell<'v> {
    /// The row holds no value for the column.
    Null,
    /// A truth value.
    Boolean(bool),
    /// A whole number.
    Number(i64),
    /// A number that is not a whole one.
    Decimal(f64),
    /// MICROSECONDS since the epoch, as Iceberg states a timestamp.
    Micros(i64),
    /// Whole DAYS since the epoch, as Iceberg states a date.
    Days(i64),
    /// The text the row carries, which a date or a timestamp is read out of where the writer
    /// holds one as text.
    Text(&'v str),
}

/// ONE partition value: what a data file's manifest entry records for one field of the spec.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Value {
    /// No value, which is what a `void` transform and a null source answer.
    Null,
    /// A 32-bit number.
    Int(i32),
    /// A 64-bit number.
    Long(i64),
    /// A truth value.
    Boolean(bool),
    /// Text.
    Text(String),
}

/// How many microseconds one day is.
const MICROS_IN_DAY: i64 = 86_400_000_000;

/// How many microseconds one hour is.
const MICROS_IN_HOUR: i64 = 3_600_000_000;

/// How many months one year is, for the months-from-the-epoch a `month` transform answers.
const MONTHS_IN_YEAR: i64 = 12;

/// The year the epoch falls in, which every date-and-time transform counts from.
const EPOCH_YEAR: i64 = 1970;

impl Field {
    /// The STORAGE a value of this field is held in, which its transform fixes: every
    /// date-and-time transform and a bucketing one answer a 32-bit number, and the transforms
    /// that answer the source value itself are held as that column is.
    #[must_use]
    pub fn kind(&self) -> Kind {
        match self.transform {
            Transform::Year
            | Transform::Month
            | Transform::Day
            | Transform::Hour
            | Transform::Bucket(_) => Kind::Int,
            Transform::Identity | Transform::Truncate(_) | Transform::Void => {
                source_kind(&self.column_type)
            }
        }
    }

    /// The value this field gives the row whose source column holds `cell`.
    #[must_use]
    pub fn value(&self, cell: Cell<'_>) -> Value {
        if self.transform == Transform::Void || cell == Cell::Null {
            return Value::Null;
        }
        match self.transform {
            Transform::Void => Value::Null,
            Transform::Identity => identity(&self.column_type, cell),
            Transform::Year => calendar(cell)
                .map_or(Value::Null, |(year, _)| Value::Int(clamped(year - EPOCH_YEAR))),
            Transform::Month => calendar(cell).map_or(Value::Null, |(year, month)| {
                Value::Int(clamped((year - EPOCH_YEAR) * MONTHS_IN_YEAR + month - 1))
            }),
            Transform::Day => epoch_days(cell).map_or(Value::Null, |days| Value::Int(clamped(days))),
            Transform::Hour => {
                epoch_micros(cell).map_or(Value::Null, |micros| {
                    Value::Int(clamped(micros.div_euclid(MICROS_IN_HOUR)))
                })
            }
            Transform::Bucket(width) => bucket(cell, width),
            Transform::Truncate(width) => truncate(&self.column_type, cell, width),
        }
    }

    /// The type a reader REPORTS this field as, written as a data catalog declares a column's
    /// type — so the field of the partition structure a metadata table reports carries the type
    /// the value really has.
    ///
    /// The date-and-time transforms answer a value of Iceberg's own result type for them: the
    /// `day` transform's value is a DATE (which is what Athena's own Iceberg documentation
    /// states for a `day()` partition field), and the other three are whole numbers counted from
    /// the epoch. A transform that answers the source value itself reports that column's own
    /// type.
    #[must_use]
    pub fn reported_type(&self) -> String {
        match self.transform {
            Transform::Day => "date".to_string(),
            Transform::Year | Transform::Month | Transform::Hour | Transform::Bucket(_) => {
                "int".to_string()
            }
            Transform::Identity | Transform::Truncate(_) | Transform::Void => {
                hive_type_of(&self.column_type)
            }
        }
    }

    /// The TEXT a reader reports `value` as, for a value of this field — the form a result set
    /// carries a value of [`Self::reported_type`] in, which for a date is the calendar day it
    /// names and for a timestamp the date and time.
    #[must_use]
    pub fn displayed(&self, value: &Value) -> Option<String> {
        let reported = self.reported_type();
        match value {
            Value::Null => None,
            Value::Int(number) if reported == "date" => day_text(i64::from(*number)),
            Value::Long(number) if reported == "timestamp" => instant_text(*number),
            Value::Int(number) => Some(number.to_string()),
            Value::Long(number) => Some(number.to_string()),
            Value::Boolean(flag) => Some(flag.to_string()),
            Value::Text(text) => Some(text.clone()),
        }
    }
}

/// The fields the partition spec of the metadata document `document` states, in spec order, and
/// NO field for a table that partitions nothing.
///
/// The spec a document is CURRENTLY partitioned by is the one its `default-spec-id` names among
/// the specs it holds; a document that states a spec but no default is read as its first. Each
/// field names its source column by the field id of the table's schema, which is where the
/// column's name and type are read from — a field naming a column the schema does not hold is
/// no field a row can be placed by, so it is left out.
#[must_use]
pub fn fields_of(document: &::serde_json::Value) -> Vec<Field> {
    let specs = document.get("partition-specs").and_then(::serde_json::Value::as_array);
    let stated = match specs {
        Some(specs) => {
            let default = document
                .get("default-spec-id")
                .and_then(::serde_json::Value::as_i64);
            specs
                .iter()
                .find(|spec| {
                    default.is_none_or(|default| {
                        spec.get("spec-id").and_then(::serde_json::Value::as_i64) == Some(default)
                    })
                })
                .or_else(|| specs.first())
                .and_then(|spec| spec.get("fields"))
                .and_then(::serde_json::Value::as_array)
                .cloned()
        }
        // Version 1 of the format states the current spec in a singular member beside the list,
        // as the list of its fields.
        None => document
            .get("partition-spec")
            .and_then(::serde_json::Value::as_array)
            .cloned(),
    };
    let columns = schema_columns(document);
    stated
        .unwrap_or_default()
        .iter()
        .take(MAX_SPEC_FIELDS)
        .filter_map(|field| {
            let name = field.get("name").and_then(::serde_json::Value::as_str)?;
            let transform =
                Transform::named(field.get("transform").and_then(::serde_json::Value::as_str)?)?;
            let source = field.get("source-id").and_then(::serde_json::Value::as_i64)?;
            let (column, column_type) = columns
                .iter()
                .find(|(id, _, _)| *id == source)
                .map(|(_, column, column_type)| (column.clone(), column_type.clone()))?;
            Some(Field {
                name: name.to_string(),
                transform,
                column,
                column_type,
            })
        })
        .collect()
}

/// The columns the document's CURRENT schema declares, each as its field id, its name and the
/// Iceberg type it holds.
fn schema_columns(document: &::serde_json::Value) -> Vec<(i64, String, String)> {
    let current = document
        .get("current-schema-id")
        .and_then(::serde_json::Value::as_i64);
    let schema = document
        .get("schemas")
        .and_then(::serde_json::Value::as_array)
        .and_then(|schemas| {
            schemas
                .iter()
                .find(|schema| {
                    current.is_none_or(|current| {
                        schema.get("schema-id").and_then(::serde_json::Value::as_i64)
                            == Some(current)
                    })
                })
                .or_else(|| schemas.first())
        })
        .or_else(|| document.get("schema"));
    schema
        .and_then(|schema| schema.get("fields"))
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .take(MAX_SPEC_FIELDS)
        .filter_map(|field| {
            Some((
                field.get("id").and_then(::serde_json::Value::as_i64)?,
                field
                    .get("name")
                    .and_then(::serde_json::Value::as_str)?
                    .to_string(),
                field
                    .get("type")
                    .and_then(::serde_json::Value::as_str)
                    .unwrap_or("string")
                    .to_string(),
            ))
        })
        .collect()
}

/// One row's cell read out of the TEXT a writer holds it as, as the column's own Iceberg type:
/// a date as whole days, a timestamp as microseconds, a whole number as a number, and every
/// other type as the text itself.
///
/// The seam for a writer whose rows are the text a result set reports — which is how this
/// workspace's query engine carries a calendar value — so that such a writer places a row in the
/// same partition as one holding the value in its own storage.
#[must_use]
pub fn cell_of_text<'v>(column_type: &str, text: &'v str) -> Cell<'v> {
    match base_type(column_type).as_str() {
        "date" => parsed_instant(text).map_or(Cell::Text(text), |micros| {
            Cell::Days(micros.div_euclid(MICROS_IN_DAY))
        }),
        "timestamp" | "timestamptz" => {
            parsed_instant(text).map_or(Cell::Text(text), Cell::Micros)
        }
        "int" | "long" => text
            .trim()
            .parse::<i64>()
            .map_or(Cell::Text(text), Cell::Number),
        "boolean" => text
            .trim()
            .parse::<bool>()
            .map_or(Cell::Text(text), Cell::Boolean),
        _ => Cell::Text(text),
    }
}

/// ONE PARTITION of a table and the rows of a write that fall in it: the partition's values,
/// one per field of the spec, and those rows as the writer holds them.
pub type PartitionGroup<R> = (Vec<(String, Value)>, Vec<R>);

/// The rows `rows` GROUPED by the partition of the table they belong to, in the order of those
/// partitions' values — each group as the partition's own values, one per field of `spec`, and
/// the rows that fall in it.
///
/// `value` is what one row holds for one field of the spec, which is the one thing a writer of
/// such a table has to supply: a writer holds its rows in its own form, and reads a cell out of
/// one through the field's own transform ([`Field::value`]).
///
/// `max_partitions` is how many groups the caller writes for one write. A write whose rows fall
/// into more than that is `None`: how many partitions a write touches is the PRODUCT of its rows
/// and the distinct values its partition column holds, both of which the request decides, and
/// each group becomes a data file the caller builds in memory — so the fan-out is bounded here,
/// before any of it is built, and the caller reports it rather than writing part of it.
///
/// The ONE grouping for every writer of such a table in this workspace, so two writers cannot
/// place one row in different files. A table that partitions nothing has ONE group holding every
/// row, under no partition at all, which is the single data file such a write has always
/// produced.
#[must_use]
pub fn grouped_by_partition<R>(
    spec: &[Field],
    rows: Vec<R>,
    max_partitions: usize,
    value: impl Fn(&R, &Field) -> Value,
) -> Option<Vec<PartitionGroup<R>>> {
    use ::std::collections::BTreeMap;

    if spec.is_empty() {
        return Some(vec![(Vec::new(), rows)]);
    }
    let mut grouped: BTreeMap<Vec<Value>, Vec<R>> = BTreeMap::new();
    for row in rows {
        let partition: Vec<Value> = spec.iter().map(|field| value(&row, field)).collect();
        if !grouped.contains_key(&partition) && grouped.len() >= max_partitions {
            return None;
        }
        grouped.entry(partition).or_default().push(row);
    }
    Some(
        grouped
            .into_iter()
            .map(|(partition, rows)| {
                let fields = spec
                    .iter()
                    .zip(partition)
                    .map(|(field, held)| (field.name.clone(), held))
                    .collect();
                (fields, rows)
            })
            .collect(),
    )
}

/// WHERE the data files of one partition of a table live, relative to the table's own data
/// directory: one segment per field of the spec, written as the field's name, an equals sign
/// and the text that field's value is reported as — which is how Iceberg lays a partitioned
/// table's data out. EMPTY for a table that partitions nothing.
///
/// `values` is what one data file holds for the spec's fields; a field it states no value for
/// is written as the spelling a path gives a partition value that is not there
/// ([`NULL_PARTITION_VALUE`]).
///
/// Both halves of a segment are PERCENT-ENCODED, which is how Iceberg writes a partition value
/// into a path: a field's name comes from the table's metadata document and its value from a
/// row, both of which a caller writes, so a value carrying a path separator or a parent-directory
/// step would otherwise resolve somewhere other than under the table's own data directory. The
/// encoding leaves every segment one path step that names no directory of its own.
#[must_use]
pub fn partition_path(spec: &[Field], values: &[(String, Value)]) -> String {
    let segments: Vec<String> = spec
        .iter()
        .map(|field| {
            let held = values
                .iter()
                .find(|(name, _)| *name == field.name)
                .map(|(_, value)| value);
            let text = held
                .and_then(|value| field.displayed(value))
                .unwrap_or_else(|| NULL_PARTITION_VALUE.to_string());
            path_segment(&field.name, &text)
        })
        .collect();
    segments.join("/")
}

/// ONE segment of such a path: the field's name and its value, each percent-encoded, with the
/// equals sign between them — and the spelling of an absent value where that would leave a
/// segment naming nothing or a directory of its own.
fn path_segment(field: &str, text: &str) -> String {
    let segment = format!("{}={}", escaped(field), escaped(text));
    match segment.as_str() {
        "" | "." | ".." => NULL_PARTITION_VALUE.to_string(),
        _ => segment,
    }
}

/// One half of a path segment with every character a path or a URI reads as structure escaped,
/// so what it names is one step of the path and nothing else.
fn escaped(text: &str) -> String {
    ::percent_encoding::utf8_percent_encode(text, PATH_SEGMENT_ESCAPES).to_string()
}

/// The characters a half of a path segment is written with escapes for: the control characters,
/// the separators a path and a URI are taken apart at, the escape character itself, and the
/// characters an object store or a shell reads as structure. The calendar and numeric spellings
/// a partition value is reported in pass through as they stand.
const PATH_SEGMENT_ESCAPES: &::percent_encoding::AsciiSet = &::percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'&')
    .add(b'\'')
    .add(b'*')
    .add(b'+')
    .add(b'/')
    .add(b':')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'\\')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// How a partition value NOTHING was computed for is written in a data file's path: Iceberg's
/// own spelling for an absent partition value, which it takes from Hive's.
pub const NULL_PARTITION_VALUE: &str = "__HIVE_DEFAULT_PARTITION__";

/// The storage a column of the Iceberg type `column_type` is held in.
fn source_kind(column_type: &str) -> Kind {
    match base_type(column_type).as_str() {
        "boolean" => Kind::Boolean,
        "int" | "date" => Kind::Int,
        "long" | "timestamp" | "timestamptz" => Kind::Long,
        _ => Kind::String,
    }
}

/// The name a DATA CATALOG declares a column of the Iceberg type `column_type` under: the two
/// vocabularies take their names from the same set and spell a few of them differently, so a
/// type whose names differ is mapped and every other is carried through with the parameters it
/// has.
fn hive_type_of(column_type: &str) -> String {
    let base = base_type(column_type);
    match base.as_str() {
        "long" => "bigint".to_string(),
        "uuid" | "fixed" => "string".to_string(),
        "timestamptz" => "timestamp".to_string(),
        _ => column_type.trim().to_ascii_lowercase(),
    }
}

/// The type name of `column_type` without the parameters a parameterised one carries.
fn base_type(column_type: &str) -> String {
    let text = column_type.trim().to_ascii_lowercase();
    text.split_once('(')
        .map_or(text.clone(), |(base, _)| base.trim().to_string())
}

/// The value an `identity` transform gives `cell`, held as the source column is.
fn identity(column_type: &str, cell: Cell<'_>) -> Value {
    let kind = source_kind(column_type);
    match cell {
        Cell::Null => Value::Null,
        Cell::Boolean(flag) => Value::Boolean(flag),
        Cell::Number(number) | Cell::Days(number) | Cell::Micros(number) => match kind {
            Kind::Int => Value::Int(clamped(number)),
            Kind::String => Value::Text(number.to_string()),
            Kind::Boolean => Value::Boolean(number != 0),
            Kind::Long => Value::Long(number),
        },
        Cell::Decimal(number) => Value::Text(number.to_string()),
        Cell::Text(text) => match kind {
            Kind::Int => text
                .trim()
                .parse::<i32>()
                .map_or_else(|_| Value::Text(text.to_string()), Value::Int),
            Kind::Long => text
                .trim()
                .parse::<i64>()
                .map_or_else(|_| Value::Text(text.to_string()), Value::Long),
            Kind::Boolean | Kind::String => Value::Text(text.to_string()),
        },
    }
}

/// The value a `bucket[width]` transform gives `cell`: the 32-bit MurmurHash3 of the value's own
/// binary form, modulo the width.
///
/// Iceberg hashes a whole number, a date and a timestamp as the eight little-endian bytes of the
/// number they are held as, and text as its UTF-8 bytes; the hash is taken as a non-negative
/// number before the remainder, which is what makes every bucket id one of `0..width`.
fn bucket(cell: Cell<'_>, width: u32) -> Value {
    let hashed = match cell {
        Cell::Null => return Value::Null,
        Cell::Boolean(flag) => return Value::Int(i32::from(flag) % clamped_width(width)),
        Cell::Number(number) | Cell::Days(number) | Cell::Micros(number) => {
            hash_of(&number.to_le_bytes())
        }
        Cell::Decimal(number) => hash_of(number.to_string().as_bytes()),
        Cell::Text(text) => hash_of(text.as_bytes()),
    };
    Value::Int((hashed & i32::MAX) % clamped_width(width))
}

/// The width a remainder is taken over, which is never zero.
fn clamped_width(width: u32) -> i32 {
    i32::try_from(width).unwrap_or(i32::MAX).max(1)
}

/// The 32-bit MurmurHash3 of `bytes`, seeded with zero — the hash Iceberg's own bucketing
/// transform is defined by, computed by the implementation of that hash.
fn hash_of(bytes: &[u8]) -> i32 {
    ::murmur3::murmur3_32(&mut ::std::io::Cursor::new(bytes), 0)
        .map(|hash| i32::from_ne_bytes(hash.to_ne_bytes()))
        .unwrap_or_default()
}

/// The value a `truncate[width]` transform gives `cell`: text cut to that many characters, and a
/// number lowered to the multiple of the width at or below it.
fn truncate(column_type: &str, cell: Cell<'_>, width: u32) -> Value {
    let characters = usize::try_from(width.max(1)).unwrap_or(usize::MAX);
    let width = i64::from(width.max(1));
    match cell {
        Cell::Null => Value::Null,
        Cell::Text(text) => Value::Text(text.chars().take(characters).collect()),
        Cell::Number(number) | Cell::Days(number) | Cell::Micros(number) => {
            let lowered = number.div_euclid(width).saturating_mul(width);
            match source_kind(column_type) {
                Kind::Int => Value::Int(clamped(lowered)),
                Kind::String => Value::Text(lowered.to_string()),
                _ => Value::Long(lowered),
            }
        }
        other => identity(column_type, other),
    }
}

/// The MICROSECONDS since the epoch `cell` names, for a cell that names an instant at all.
fn epoch_micros(cell: Cell<'_>) -> Option<i64> {
    match cell {
        Cell::Micros(micros) => Some(micros),
        Cell::Days(days) => days.checked_mul(MICROS_IN_DAY),
        Cell::Number(number) => Some(number),
        Cell::Text(text) => parsed_instant(text),
        Cell::Null | Cell::Boolean(_) | Cell::Decimal(_) => None,
    }
}

/// The whole DAYS since the epoch `cell` names.
fn epoch_days(cell: Cell<'_>) -> Option<i64> {
    match cell {
        Cell::Days(days) => Some(days),
        other => Some(epoch_micros(other)?.div_euclid(MICROS_IN_DAY)),
    }
}

/// The year and the month `cell` falls in.
fn calendar(cell: Cell<'_>) -> Option<(i64, i64)> {
    use ::chrono::Datelike;

    let day = calendar_day(epoch_days(cell)?)?;
    Some((i64::from(day.year()), i64::from(day.month())))
}

/// The calendar day the epoch falls on.
fn epoch_day() -> Option<::chrono::NaiveDate> {
    ::chrono::NaiveDate::from_ymd_opt(1970, 1, 1)
}

/// The calendar day `days` whole days after the epoch, and `None` where that is no day of the
/// calendar at all.
///
/// Both the SPAN and the day it reaches are asked for as questions the calendar may answer with
/// nothing: a day count comes from a row's own cell, so a magnitude no span of days can hold is
/// a value this reading answers nothing for rather than one it is handed to the calendar.
fn calendar_day(days: i64) -> Option<::chrono::NaiveDate> {
    epoch_day()?.checked_add_signed(::chrono::TimeDelta::try_days(days)?)
}

/// The ISO-8601 calendar day `days` whole days after the epoch names.
fn day_text(days: i64) -> Option<String> {
    Some(calendar_day(days)?.format("%Y-%m-%d").to_string())
}

/// The date and time `micros` microseconds after the epoch names, as a result set reports a
/// timestamp: the calendar day and the time of day to the millisecond.
fn instant_text(micros: i64) -> Option<String> {
    let instant = ::chrono::DateTime::from_timestamp_micros(micros)?;
    Some(instant.naive_utc().format("%Y-%m-%d %H:%M:%S%.3f").to_string())
}

/// The instant the text `text` names, as microseconds since the epoch: an ISO-8601 date and time
/// with or without a zone offset, the space-separated spelling a result set reports a timestamp
/// in, or a calendar date on its own (which names that day's first instant).
fn parsed_instant(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(offset) = ::chrono::DateTime::parse_from_rfc3339(text) {
        return Some(offset.timestamp_micros());
    }
    for format in INSTANT_FORMATS {
        if let Ok(local) = ::chrono::NaiveDateTime::parse_from_str(text, format) {
            return Some(local.and_utc().timestamp_micros());
        }
    }
    let day = ::chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    Some(day.and_time(::chrono::NaiveTime::MIN).and_utc().timestamp_micros())
}

/// The spellings of a date and time with no zone offset a value may be carried as: ISO-8601's
/// own, and the space-separated form a SQL result set reports a timestamp in.
const INSTANT_FORMATS: &[&str] = &[
    "%Y-%m-%dT%H:%M:%S%.f",
    "%Y-%m-%dT%H:%M:%S",
    "%Y-%m-%dT%H:%M",
    "%Y-%m-%d %H:%M:%S%.f",
    "%Y-%m-%d %H:%M:%S",
    "%Y-%m-%d %H:%M",
];

/// `number` as the 32-bit number a partition value is held as, held to that width.
fn clamped(number: i64) -> i32 {
    i32::try_from(number).unwrap_or(if number.is_negative() {
        i32::MIN
    } else {
        i32::MAX
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spec of a table partitioned by `transform` over a column of `column_type`.
    fn field(transform: &str, column_type: &str) -> Field {
        let document = ::serde_json::json!({
            "current-schema-id": 0,
            "schemas": [{
                "schema-id": 0,
                "fields": [
                    { "id": 1, "name": "id", "type": "string" },
                    { "id": 2, "name": "ts", "type": column_type },
                ],
            }],
            "default-spec-id": 0,
            "partition-specs": [{
                "spec-id": 0,
                "fields": [
                    { "name": "ts_part", "transform": transform, "source-id": 2, "field-id": 1000 },
                ],
            }],
        });
        fields_of(&document)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("the spec states one field for {transform}"))
    }

    /// One row of the transform table below: what the row is, the transform the spec states, the
    /// Iceberg type of the column it reads, the cell one row holds for that column, and the type
    /// and the text the partition it names is reported as.
    type TransformCase = (
        &'static str,
        &'static str,
        &'static str,
        Cell<'static>,
        &'static str,
        Option<&'static str>,
    );

    /// One row of the path table below: what the row is, the spec, the values one data file
    /// holds for its fields, and the path that file lives under.
    type PathCase = (
        &'static str,
        Vec<Field>,
        Vec<(String, Value)>,
        &'static str,
    );

    /// RULE: the partition a row belongs to is the value the spec's transform gives the row's
    /// source column, in the transform's own result type.
    ///
    /// The rows differ along what the rule generalises over: which transform the spec states,
    /// the type of the column it reads, the form the writer holds that cell in, and a value on
    /// either side of a day boundary.
    #[test]
    fn a_transform_places_a_row_in_the_partition_its_value_names() {
        let midnight = 1_713_398_400_000_000i64; // 2024-04-18T00:00:00Z, in microseconds.
        let morning = midnight + 8 * MICROS_IN_HOUR;
        // (case, transform, the column's Iceberg type, the cell, the reported type, the text)
        let cases: Vec<TransformCase> = vec![
            (
                "a day transform over a timestamp",
                "day",
                "timestamp",
                Cell::Micros(morning),
                "date",
                Some("2024-04-18"),
            ),
            (
                "the last microsecond of that day",
                "day",
                "timestamp",
                Cell::Micros(midnight + MICROS_IN_DAY - 1),
                "date",
                Some("2024-04-18"),
            ),
            (
                "the first microsecond of the next day",
                "day",
                "timestamp",
                Cell::Micros(midnight + MICROS_IN_DAY),
                "date",
                Some("2024-04-19"),
            ),
            (
                "a day transform over the text a result set carries",
                "day",
                "timestamp",
                Cell::Text("2024-04-18 23:59:30.000"),
                "date",
                Some("2024-04-18"),
            ),
            (
                "a day transform over an ISO-8601 instant",
                "day",
                "timestamp",
                Cell::Text("2024-04-19T00:00:45Z"),
                "date",
                Some("2024-04-19"),
            ),
            (
                "a day transform over a date column",
                "day",
                "date",
                Cell::Days(19_831),
                "date",
                Some("2024-04-18"),
            ),
            (
                "an hour transform",
                "hour",
                "timestamp",
                Cell::Micros(morning),
                "int",
                Some("475952"),
            ),
            (
                "a month transform",
                "month",
                "timestamp",
                Cell::Micros(morning),
                "int",
                Some("651"),
            ),
            (
                "a year transform",
                "year",
                "timestamp",
                Cell::Micros(morning),
                "int",
                Some("54"),
            ),
            (
                "an identity transform over text",
                "identity",
                "string",
                Cell::Text("r-1"),
                "string",
                Some("r-1"),
            ),
            (
                "an identity transform over a whole number",
                "identity",
                "long",
                Cell::Number(41),
                "bigint",
                Some("41"),
            ),
            (
                "a truncating transform over text",
                "truncate[2]",
                "string",
                Cell::Text("abcdef"),
                "string",
                Some("ab"),
            ),
            (
                "a truncating transform over a number",
                "truncate[10]",
                "int",
                Cell::Number(47),
                "int",
                Some("40"),
            ),
            (
                "a void transform, which places every row in the same partition",
                "void",
                "string",
                Cell::Text("r-1"),
                "string",
                None,
            ),
            (
                "a row holding no value for the column",
                "day",
                "timestamp",
                Cell::Null,
                "date",
                None,
            ),
            (
                "a date no calendar holds, at the widest magnitude a cell carries",
                "day",
                "date",
                Cell::Days(i64::MAX),
                "date",
                None,
            ),
            (
                "the same magnitude under a transform that reads the calendar",
                "year",
                "date",
                Cell::Days(i64::MIN),
                "int",
                None,
            ),
        ];

        for (case, transform, column_type, cell, reported, text) in cases {
            let field = field(transform, column_type);
            let value = field.value(cell);
            let actual = field.displayed(&value);
            assert_eq!(
                actual.as_deref(),
                text,
                "case {case:?}: expected the partition {text:?}, got {actual:?}"
            );
            let answered = field.reported_type();
            assert_eq!(
                answered, reported,
                "case {case:?}: expected the type {reported:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a bucketing transform answers a bucket inside the width it states, and answers the
    /// same bucket for the same value every time.
    #[test]
    fn a_bucketing_transform_answers_a_bucket_inside_its_width() {
        // (case, the width, the cell)
        let cases: Vec<(&str, u32, Cell<'_>)> = vec![
            ("text", 16, Cell::Text("r-1")),
            ("other text", 16, Cell::Text("r-2")),
            ("a whole number", 8, Cell::Number(41)),
            ("a timestamp", 4, Cell::Micros(1_713_398_400_000_000)),
            ("the narrowest width", 1, Cell::Text("r-1")),
        ];
        for (case, width, cell) in cases {
            let field = field(&format!("bucket[{width}]"), "string");
            let Value::Int(bucket) = field.value(cell) else {
                panic!("case {case:?}: a bucketing transform answers a whole number");
            };
            assert!(
                (0..i64::from(width)).contains(&i64::from(bucket)),
                "case {case:?}: expected a bucket under {width}, got {bucket}"
            );
            let again = field.value(cell);
            assert_eq!(
                again,
                Value::Int(bucket),
                "case {case:?}: expected the same bucket on a second reading, got {again:?}"
            );
        }
    }

    /// RULE: the path a partition's data files live under names ONE step per field of the spec,
    /// written as the field's name and its value with every character a path reads as structure
    /// escaped — so no value a row carries can reach outside the table's own data directory.
    ///
    /// The rows differ along what the rule generalises over: the value's own text, a value
    /// carrying a path separator, a parent-directory step, an absent value, and a spec of
    /// several fields.
    #[test]
    fn a_partition_path_names_one_step_per_field() {
        let text = field("identity", "string");
        let day = field("day", "timestamp");
        // (case, the spec, the values one data file holds, the path they live under)
        let cases: Vec<PathCase> = vec![
            ("a table that partitions nothing", Vec::new(), Vec::new(), ""),
            (
                "a day partition",
                vec![day.clone()],
                vec![("ts_part".to_string(), Value::Int(19_831))],
                "ts_part=2024-04-18",
            ),
            (
                "a value carrying a path separator",
                vec![text.clone()],
                vec![("ts_part".to_string(), Value::Text("a/b".to_string()))],
                "ts_part=a%2Fb",
            ),
            (
                "a value that is a parent-directory step",
                vec![text.clone()],
                vec![("ts_part".to_string(), Value::Text("../..".to_string()))],
                "ts_part=..%2F..",
            ),
            (
                "a field whose transform answered no value",
                vec![text.clone()],
                vec![("ts_part".to_string(), Value::Null)],
                "ts_part=__HIVE_DEFAULT_PARTITION__",
            ),
            (
                "two fields, in the order the spec states them",
                vec![text.clone(), day.clone()],
                vec![
                    ("ts_part".to_string(), Value::Text("r 1".to_string())),
                    ("ts_part".to_string(), Value::Text("r 1".to_string())),
                ],
                "ts_part=r%201/ts_part=r%201",
            ),
        ];
        for (case, spec, values, path) in cases {
            let actual = partition_path(&spec, &values);
            assert_eq!(
                actual, path,
                "case {case:?}: expected the path {path:?}, got {actual:?}"
            );
            assert!(
                !actual.split('/').any(|segment| segment == ".."
                    || segment == "."
                    || segment.is_empty() && !actual.is_empty()),
                "case {case:?}: no step of {actual:?} may name a directory of its own"
            );
        }
    }

    /// RULE: a write whose rows fall into more partitions than the caller writes for one write is
    /// answered as such, before any of those files is built.
    #[test]
    fn a_write_is_grouped_into_no_more_partitions_than_the_caller_takes() {
        let spec = vec![field("identity", "string")];
        let rows: Vec<String> = (0..8).map(|at| format!("r-{at}")).collect();
        let value = |row: &String, field: &Field| field.value(Cell::Text(row));
        // (case, how many partitions the caller takes, how many groups it must then get)
        let cases: &[(&str, usize, Option<usize>)] = &[
            ("room for every row's own partition", 8, Some(8)),
            ("room to spare", 64, Some(8)),
            ("one partition short", 7, None),
            ("no room at all", 0, None),
        ];
        for (case, max, expected) in cases {
            let grouped = grouped_by_partition(&spec, rows.clone(), *max, value);
            let actual = grouped.as_ref().map(Vec::len);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?} groups, got {actual:?}"
            );
        }
    }

    /// RULE: a table that partitions nothing states no partition field, and a spec naming a
    /// column the schema does not hold places no row.
    #[test]
    fn a_document_states_the_fields_its_spec_holds() {
        let unpartitioned = ::serde_json::json!({
            "current-schema-id": 0,
            "schemas": [{ "schema-id": 0, "fields": [{ "id": 1, "name": "id", "type": "string" }] }],
            "default-spec-id": 0,
            "partition-specs": [{ "spec-id": 0, "fields": [] }],
        });
        let fields = fields_of(&unpartitioned);
        assert!(
            fields.is_empty(),
            "an unpartitioned table states no partition field, got {fields:?}"
        );
        let dangling = ::serde_json::json!({
            "current-schema-id": 0,
            "schemas": [{ "schema-id": 0, "fields": [{ "id": 1, "name": "id", "type": "string" }] }],
            "default-spec-id": 0,
            "partition-specs": [{
                "spec-id": 0,
                "fields": [{ "name": "x_day", "transform": "day", "source-id": 9, "field-id": 1000 }],
            }],
        });
        let fields = fields_of(&dangling);
        assert!(
            fields.is_empty(),
            "a field naming no column of the schema places no row, got {fields:?}"
        );
    }
}
