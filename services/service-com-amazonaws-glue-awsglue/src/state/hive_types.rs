// SPDX-License-Identifier: CC0-1.0

//! Reading a Data Catalog table's HIVE TYPE SYNTAX: the one place this crate decides what a
//! declared column type is called and what instant a date or timestamp value names.
//!
//! `Column$Type` is "the data type of the column", which a Data Catalog table states in Hive
//! type syntax — the names its own table definitions carry (`int`, `bigint`, `string`,
//! `varchar(64)`, `decimal(10,2)`, `timestamp`). Every reader of a table's declared types
//! asks the same questions of that syntax, so they are answered here once: which type a
//! declaration NAMES ([`base_hive_type`]), which FIELD TYPE of Glue's own vocabulary that
//! declaration is reported as ([`glue_field_type`]), and which instant a date or timestamp
//! value names ([`hive_instant_seconds`]). Keeping them in one file is what stops two readers
//! of the same table drifting apart on any of them.

/// The TYPE a declaration names, lowercased and without its parameter list.
///
/// The parameter list of a parameterised name (`char`, `varchar`, `decimal`) and the member
/// list of a complex one (`array`, `map`, `struct`) do not change WHICH type is named, so
/// they are cut off; the match is lowercased because a table's declared type is
/// client-written text.
pub fn base_hive_type(column_type: &str) -> String {
    column_type
        .trim()
        .to_ascii_lowercase()
        .split(['(', '<'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// The GLUE FIELD TYPE a column declared in Hive type syntax is reported as.
///
/// A `FieldType` is Glue's own name for a field's type — the vocabulary the ETL library's
/// `DynamicFrame` schema and its `ApplyMapping` transform are written in, whose data types
/// this crate ships on a job script's import path (`awsglue.gluetypes`: byte, short, int,
/// long, float, double, decimal, string, boolean, binary, date, timestamp, array, map,
/// struct) — and the Data Catalog declares a column in HIVE type syntax, whose names are not
/// all the same ones. So a declaration is PROJECTED onto the field type it is: a `bigint`
/// column is the field type `long`, a `tinyint` is a `byte`, and a declaration whose name is
/// already a field type's (`string`, `long`) is that field type.
///
/// Only the NAME is projected: the parameters of a parameterised declaration and the members
/// of a complex one are not part of the field type's name ([`base_hive_type`] cuts them off),
/// so `decimal(10,2)` is `decimal` and `array<string>` is `array`. A declaration naming no
/// type this projection knows is reported exactly as the catalog holds it, rather than
/// rewritten to a name chosen for it.
pub fn glue_field_type(column_type: &str) -> String {
    let named = match base_hive_type(column_type).as_str() {
        "tinyint" => "byte",
        "smallint" => "short",
        "int" | "integer" => "int",
        "bigint" => "long",
        "float" => "float",
        "double" => "double",
        "decimal" | "numeric" => "decimal",
        "string" | "varchar" | "char" => "string",
        "boolean" => "boolean",
        "binary" => "binary",
        "date" => "date",
        "timestamp" => "timestamp",
        "array" => "array",
        "map" => "map",
        "struct" => "struct",
        // A name this projection does not know is left exactly as the catalog holds it.
        _ => return column_type.trim().to_string(),
    };
    named.to_string()
}

/// The instant a date or timestamp value names, in seconds from the epoch, or `None` for a
/// value that names none.
///
/// Both Hive spellings are read: a date is `YYYY-MM-DD` and a timestamp is that followed by a
/// time of day, separated by a space or by `T` and optionally carrying a fraction of a
/// second. The reading itself is the smithy date-time parser's, over the value rewritten as
/// the instant it names in UTC — a Hive timestamp carries no zone.
pub fn hive_instant_seconds(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let normalised = value.replace(' ', "T");
    let candidate = if normalised.contains('T') {
        format!("{}Z", normalised.trim_end_matches('Z'))
    } else {
        format!("{normalised}T00:00:00Z")
    };
    ::aws_smithy_types::DateTime::from_str(
        &candidate,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .ok()
    .map(|instant| instant.secs())
}
