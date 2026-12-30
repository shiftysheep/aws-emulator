// SPDX-License-Identifier: CC0-1.0

//! The TOKEN STREAM a Tabular Data Stream server answers with: the tokens themselves, the
//! type each column of a result set is described under, and the bytes each value is sent as.
//!
//! Every answer of the server is a stream of tokens, each introduced by its own type byte: the
//! login acknowledgement and the environment changes that go with it, the column metadata of a
//! result set followed by one token per row, the errors and the informational messages, and
//! the `DONE` token that ends each statement's answer and carries how many rows it affected.
//!
//! The TYPE a column is described under decides how its values are read, so it is chosen from
//! what the column really holds: the declaration the engine reports for it, widened to the
//! protocol's variable-length text type where a value of the column does not fit the type its
//! declaration names ([`column_wire`]). Nothing is described under a type whose bytes this
//! server cannot produce for the values the engine holds.

use super::super::sql_engine::{Cell, ColumnInfo};

/// The token types this server writes, from the protocol's own list.
mod token {
    /// The metadata of a result set's columns.
    pub const COLMETADATA: u8 = 0x81;
    /// One row of a result set.
    pub const ROW: u8 = 0xD1;
    /// An error the server is reporting.
    pub const ERROR: u8 = 0xAA;
    /// Something the server has to say that is not an error.
    pub const INFO: u8 = 0xAB;
    /// The server's answer to a login.
    pub const LOGINACK: u8 = 0xAD;
    /// A change to the environment of the session.
    pub const ENVCHANGE: u8 = 0xE3;
    /// The end of the answer to the whole message, and of each statement's answer inside it.
    pub const DONE: u8 = 0xFD;
}

/// The `DONE` status bits this server sets: that more answers follow in this message, and that
/// the row count the token carries is a real count.
const DONE_FINAL: u16 = 0x0000;
const DONE_MORE: u16 = 0x0001;
const DONE_ERROR: u16 = 0x0002;
const DONE_COUNT: u16 = 0x0010;
/// The status bit that says the `DONE` is the server's answer to an ATTENTION: the client
/// asked it to stop what it was running, and this is the acknowledgement it waits for before
/// it uses the connection again.
const DONE_ATTENTION: u16 = 0x0020;

/// The environment changes this server reports: the database the session is in and the packet
/// size it settled on.
const ENV_DATABASE: u8 = 1;
const ENV_PACKET_SIZE: u8 = 4;

/// The interface the server tells a client it is speaking: `SQL_TSQL`, "the server is SQL
/// Server and the language is T-SQL".
const INTERFACE_TSQL: u8 = 1;

/// The severity class an error that is a client's own to fix carries, which is what a login
/// failure and a statement refusal are sent under; the informational messages are below it.
pub const CLASS_USER_ERROR: u8 = 14;
pub const CLASS_INFORMATIONAL: u8 = 0;

/// The collation every character column of this endpoint is described under:
/// `SQL_Latin1_General_CP1_CI_AS`, the collation an Amazon RDS for SQL Server instance is
/// created with when the create names none ("the default server collation is
/// SQL_Latin1_General_CP1_CI_AS") — its locale id (1033), its comparison flags and its sort
/// id, as the protocol carries them.
const COLLATION: [u8; 5] = [0x09, 0x04, 0xD0, 0x00, 0x34];

/// How many bytes of character data one `NVARCHAR` column carries before it is described as
/// the protocol's large-object form instead: the protocol's own 8000-byte ceiling on that
/// type, which is 4000 UCS-2 characters.
const MAX_NVARCHAR_BYTES: usize = 8000;

/// The sentinel length that describes a column as the protocol's LARGE form (`varchar(max)`,
/// `nvarchar(max)`, `varbinary(max)`), whose values are sent as partially-length-prefixed
/// chunks rather than behind one length.
const PLP_TYPE_LENGTH: u16 = 0xFFFF;

/// The partially-length-prefixed NULL, and the terminator that ends a value's chunks.
const PLP_NULL: u64 = 0xFFFF_FFFF_FFFF_FFFF;
const PLP_TERMINATOR: u32 = 0;

/// The type a column of a result set is described under, chosen from what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnWire {
    /// A nullable integer of this many bytes (`INTN`), which is how the protocol carries
    /// `tinyint`, `smallint`, `int` and `bigint`.
    Integer(u8),
    /// A nullable `bit`.
    Bit,
    /// A nullable binary floating-point number of this many bytes (`FLTN`): `real` and
    /// `float`.
    Float(u8),
    /// Character data, as `nvarchar(4000)` or — past that length — `nvarchar(max)`.
    Text { large: bool },
    /// Byte data, as `varbinary(8000)` or `varbinary(max)`.
    Binary { large: bool },
}

impl ColumnWire {
    /// The type's own code, as the protocol names it.
    fn code(self) -> u8 {
        match self {
            Self::Integer(_) => 0x26,
            Self::Bit => 0x68,
            Self::Float(_) => 0x6D,
            Self::Text { .. } => 0xE7,
            Self::Binary { .. } => 0xA5,
        }
    }
}

/// The type the column `column` is described under, given every value this result set holds
/// for it.
///
/// The declaration the engine reports decides it, and a value that does not fit that type
/// widens the column to character data: the engine's storage classes are not the declaration's
/// (a column declared `int` whose rows hold text is one the engine answered with text), and a
/// column has ONE type for every row of the set, so the type chosen is one every value of it
/// can really be sent as.
#[must_use]
pub fn column_wire<'a>(
    column: &ColumnInfo,
    cells: impl Iterator<Item = &'a Cell> + Clone,
) -> ColumnWire {
    let declared = column
        .declared_type
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let written = declared.split('(').next().unwrap_or_default().trim();
    // Source: the type names of the "Data types (Transact-SQL)" reference, and the integer
    // widths SQL Server gives each of them.
    let named = match written {
        "bit" | "boolean" | "bool" => Some(ColumnWire::Bit),
        "tinyint" => Some(ColumnWire::Integer(1)),
        "smallint" => Some(ColumnWire::Integer(2)),
        "int" | "integer" => Some(ColumnWire::Integer(4)),
        "bigint" => Some(ColumnWire::Integer(8)),
        "real" => Some(ColumnWire::Float(4)),
        "float" | "double" | "double precision" => Some(ColumnWire::Float(8)),
        "binary" | "varbinary" | "image" | "blob" | "bytea" => {
            Some(ColumnWire::Binary { large: false })
        }
        // Every other DECLARED column — the character types, and the types whose values this
        // engine holds as their own text (an exact decimal's digits, a date, a time) — is
        // character data, which is what the engine answers with for them.
        _ if !written.is_empty() => Some(ColumnWire::Text { large: false }),
        // A column with NO declaration is one the engine computed (an expression, a function
        // call): its type follows the values it really holds.
        _ => None,
    };
    let mut chosen = named.unwrap_or_else(|| {
        cells
            .clone()
            .find(|cell| !matches!(cell, Cell::Null))
            .map_or(ColumnWire::Text { large: false }, |cell| match cell {
                // The width an undeclared whole number takes is the protocol's `int`, and its
                // `bigint` for a value past that type ("int … -2^31 to 2^31-1").
                Cell::Integer(value) => ColumnWire::Integer(computed_integer_width(*value)),
                Cell::Real(_) => ColumnWire::Float(8),
                Cell::Blob(_) => ColumnWire::Binary { large: false },
                Cell::Null | Cell::Text(_) => ColumnWire::Text { large: false },
            })
    });
    for cell in cells {
        chosen = widened(chosen, cell);
    }
    chosen
}

/// The width an undeclared whole number is reported under: `int`, and `bigint` for a value
/// outside that type's range.
fn computed_integer_width(value: i64) -> u8 {
    match i32::try_from(value) {
        Ok(_) => 4,
        Err(_) => 8,
    }
}

/// `chosen` widened to a type `cell` can be sent as.
fn widened(chosen: ColumnWire, cell: &Cell) -> ColumnWire {
    match (chosen, cell) {
        (_, Cell::Null) => chosen,
        (ColumnWire::Integer(width), Cell::Integer(value)) => {
            ColumnWire::Integer(width.max(integer_width(*value)))
        }
        (ColumnWire::Bit, Cell::Integer(value)) if *value == 0 || *value == 1 => ColumnWire::Bit,
        (ColumnWire::Float(_), Cell::Real(_) | Cell::Integer(_)) => chosen,
        (ColumnWire::Binary { large }, Cell::Blob(bytes)) => ColumnWire::Binary {
            large: large || bytes.len() > MAX_NVARCHAR_BYTES,
        },
        (ColumnWire::Text { large }, Cell::Blob(bytes)) => ColumnWire::Text {
            large: large || bytes.len() * 2 > MAX_NVARCHAR_BYTES,
        },
        (ColumnWire::Text { large }, _) => ColumnWire::Text {
            large: large || text_of(cell).encode_utf16().count() * 2 > MAX_NVARCHAR_BYTES,
        },
        // A value the declared type cannot carry — text in a column declared a number, bytes
        // in a column declared character data — makes the column character data, which every
        // value the engine holds can be sent as.
        (_, cell) => ColumnWire::Text {
            large: text_of(cell).encode_utf16().count() * 2 > MAX_NVARCHAR_BYTES,
        },
    }
}

/// How many bytes the protocol's integer type needs for `value`.
fn integer_width(value: i64) -> u8 {
    match value {
        value if (0..=255).contains(&value) => 1,
        value if i64::from(i16::MIN) <= value && value <= i64::from(i16::MAX) => 2,
        value if i64::from(i32::MIN) <= value && value <= i64::from(i32::MAX) => 4,
        _ => 8,
    }
}

/// One value as the text this protocol sends character data as.
fn text_of(cell: &Cell) -> String {
    match cell {
        Cell::Null => String::new(),
        Cell::Integer(value) => value.to_string(),
        Cell::Real(value) => value.to_string(),
        Cell::Text(value) => value.clone(),
        Cell::Blob(bytes) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The `LOGINACK` token: the interface the server speaks, the protocol version it agreed with
/// the client, the name it reports for itself and the version of that program.
///
/// `version` is the protocol version the client asked for in its `LOGIN7`, which is the
/// version the session then speaks; `program` is the name SQL Server reports for itself and
/// `build` its four version numbers, read from the engine version the resource runs.
pub fn login_ack(out: &mut Vec<u8>, version: u32, program: &str, build: (u8, u8, u16)) {
    let mut body = Vec::new();
    body.push(INTERFACE_TSQL);
    body.extend_from_slice(&version.to_be_bytes());
    put_b_varchar(&mut body, program);
    let (major, minor, build_number) = build;
    body.push(major);
    body.push(minor);
    body.extend_from_slice(&build_number.to_be_bytes());
    out.push(token::LOGINACK);
    put_u16(out, body.len());
    out.extend_from_slice(&body);
}

/// The `ENVCHANGE` token that says which database the session is now in.
pub fn database_change(out: &mut Vec<u8>, new_value: &str, old_value: &str) {
    let mut body = vec![ENV_DATABASE];
    put_b_varchar(&mut body, new_value);
    put_b_varchar(&mut body, old_value);
    out.push(token::ENVCHANGE);
    put_u16(out, body.len());
    out.extend_from_slice(&body);
}

/// The `ENVCHANGE` token that says what packet size the session settled on, which is the
/// size the client asked for in its `LOGIN7` where the protocol admits that size.
pub fn packet_size_change(out: &mut Vec<u8>, size: usize) {
    let mut body = vec![ENV_PACKET_SIZE];
    put_b_varchar(&mut body, &size.to_string());
    put_b_varchar(&mut body, &size.to_string());
    out.push(token::ENVCHANGE);
    put_u16(out, body.len());
    out.extend_from_slice(&body);
}

/// One message of the server beside a statement's answer: the number a client branches on, the
/// state and severity class of the condition, the sentence, the server reporting it and the
/// line of the batch it was raised at.
pub struct ServerMessage<'a> {
    /// Whether it is an error — a `DONE` marking the message failed follows one — or something
    /// the server has to say that is not one.
    pub error: bool,
    pub number: u32,
    pub state: u8,
    pub class: u8,
    pub text: &'a str,
    /// The server reporting it, which is the resource the endpoint belongs to.
    pub server: &'a str,
    pub line: u32,
}

/// Write an `ERROR` or `INFO` token carrying `message`.
///
/// The sentence is written within [`MAX_MESSAGE_CHARS`]: a token declares its own length in two
/// bytes, and an engine's sentence QUOTES what the client wrote (the literal or the name its
/// statement stopped at), so a sentence longer than the length field can carry would declare a
/// token shorter than the bytes that follow it and leave the client reading the next token at
/// the wrong byte.
pub fn message(out: &mut Vec<u8>, message: &ServerMessage<'_>) {
    let mut body = Vec::new();
    body.extend_from_slice(&message.number.to_le_bytes());
    body.push(message.state);
    body.push(message.class);
    put_us_varchar(&mut body, &within(message.text, MAX_MESSAGE_CHARS));
    put_b_varchar(&mut body, message.server);
    // The procedure the message was raised in: none, for a message raised by a batch.
    put_b_varchar(&mut body, "");
    body.extend_from_slice(&message.line.to_le_bytes());
    out.push(if message.error {
        token::ERROR
    } else {
        token::INFO
    });
    put_u16(out, body.len());
    out.extend_from_slice(&body);
}

/// How many characters of a message this server sends: the protocol carries the sentence
/// behind a two-byte character count inside a token whose own length is two bytes, so this
/// bounds both — well above the longest sentence any condition of this engine words, and far
/// below where either field runs out.
const MAX_MESSAGE_CHARS: usize = 4096;

/// `text` cut to `characters` characters, on a character boundary.
fn within(text: &str, characters: usize) -> String {
    match text.char_indices().nth(characters) {
        Some((at, _)) => text[..at].to_string(),
        None => text.to_string(),
    }
}

/// A `DONE` token: what the statement did, and how many rows it affected.
///
/// `more` marks an answer that is not the last of this message, `failed` one whose statement
/// was refused, and `rows` is `None` for a statement whose row count the token does not carry
/// (every statement that is not a query or a change of rows). `wide_row_count` writes that
/// count in the eight bytes TDS 7.2 and later carry it in, rather than the four of the
/// versions before it.
pub fn done(
    out: &mut Vec<u8>,
    more: bool,
    failed: bool,
    rows: Option<u64>,
    wide_row_count: bool,
) {
    let mut status = if more { DONE_MORE } else { DONE_FINAL };
    if failed {
        status |= DONE_ERROR;
    }
    if rows.is_some() {
        status |= DONE_COUNT;
    }
    out.push(token::DONE);
    out.extend_from_slice(&status.to_le_bytes());
    // The command the answer belongs to, which this server reports as the one it has no
    // further identity for.
    out.extend_from_slice(&0u16.to_le_bytes());
    let count = rows.unwrap_or_default();
    if wide_row_count {
        out.extend_from_slice(&count.to_le_bytes());
    } else {
        out.extend_from_slice(&u32::try_from(count).unwrap_or(u32::MAX).to_le_bytes());
    }
}

/// The `DONE` token that ACKNOWLEDGES an attention: the client asked the server to stop what
/// it was running, and until this arrives it will not use the connection again.
pub fn attention_ack(out: &mut Vec<u8>, wide_row_count: bool) {
    out.push(token::DONE);
    out.extend_from_slice(&(DONE_FINAL | DONE_ATTENTION).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    if wide_row_count {
        out.extend_from_slice(&0u64.to_le_bytes());
    } else {
        out.extend_from_slice(&0u32.to_le_bytes());
    }
}

/// The `COLMETADATA` token describing `columns`, each under the type `wires` chose for it.
pub fn column_metadata(out: &mut Vec<u8>, columns: &[ColumnInfo], wires: &[ColumnWire]) {
    out.push(token::COLMETADATA);
    put_u16(out, columns.len());
    for (column, wire) in columns.iter().zip(wires) {
        // The user-defined type of the column: none of this server's columns has one.
        out.extend_from_slice(&0u32.to_le_bytes());
        // Nullable and updateable, which is what a column of a result set this server
        // answers with is.
        out.extend_from_slice(&0x0009u16.to_le_bytes());
        type_info(out, *wire);
        put_b_varchar(out, &column.name);
    }
}

/// The `TYPE_INFO` of one column: its type code, the longest value it carries, and — for
/// character data — the collation its text is in.
fn type_info(out: &mut Vec<u8>, wire: ColumnWire) {
    out.push(wire.code());
    match wire {
        ColumnWire::Integer(width) => out.push(width),
        ColumnWire::Bit => out.push(1),
        ColumnWire::Float(width) => out.push(width),
        ColumnWire::Text { large } => {
            let length = match large {
                true => PLP_TYPE_LENGTH,
                false => u16::try_from(MAX_NVARCHAR_BYTES).unwrap_or(u16::MAX),
            };
            out.extend_from_slice(&length.to_le_bytes());
            out.extend_from_slice(&COLLATION);
        }
        ColumnWire::Binary { large } => {
            let length = match large {
                true => PLP_TYPE_LENGTH,
                false => u16::try_from(MAX_NVARCHAR_BYTES).unwrap_or(u16::MAX),
            };
            out.extend_from_slice(&length.to_le_bytes());
        }
    }
}

/// One `ROW` token: the token byte and each value in the encoding of its column's type.
pub fn row(out: &mut Vec<u8>, cells: &[Cell], wires: &[ColumnWire]) {
    out.push(token::ROW);
    for (cell, wire) in cells.iter().zip(wires) {
        value(out, cell, *wire);
    }
}

/// One value, as the bytes its column's type carries.
fn value(out: &mut Vec<u8>, cell: &Cell, wire: ColumnWire) {
    match wire {
        ColumnWire::Integer(width) => match integer_of(cell) {
            Some(value) => {
                out.push(width);
                out.extend_from_slice(&value.to_le_bytes()[..usize::from(width)]);
            }
            None => out.push(0),
        },
        ColumnWire::Bit => match integer_of(cell) {
            Some(value) => {
                out.push(1);
                out.push(u8::from(value != 0));
            }
            None => out.push(0),
        },
        ColumnWire::Float(width) => match real_of(cell) {
            Some(value) => {
                out.push(width);
                match width {
                    4 => out.extend_from_slice(&(value as f32).to_le_bytes()),
                    _ => out.extend_from_slice(&value.to_le_bytes()),
                }
            }
            None => out.push(0),
        },
        ColumnWire::Text { large } => {
            let bytes: Option<Vec<u8>> = match cell {
                Cell::Null => None,
                cell => Some(ucs2(&text_of(cell))),
            };
            put_variable(out, bytes.as_deref(), large);
        }
        ColumnWire::Binary { large } => {
            let bytes: Option<Vec<u8>> = match cell {
                Cell::Null => None,
                Cell::Blob(bytes) => Some(bytes.clone()),
                cell => Some(text_of(cell).into_bytes()),
            };
            put_variable(out, bytes.as_deref(), large);
        }
    }
}

/// A variable-length value: behind its own length, or — for a column described as the
/// protocol's LARGE form — as one partially-length-prefixed chunk followed by the terminator.
fn put_variable(out: &mut Vec<u8>, bytes: Option<&[u8]>, large: bool) {
    match (bytes, large) {
        (None, false) => out.extend_from_slice(&PLP_TYPE_LENGTH.to_le_bytes()),
        (None, true) => out.extend_from_slice(&PLP_NULL.to_le_bytes()),
        (Some(bytes), false) => {
            put_u16(out, bytes.len());
            out.extend_from_slice(bytes);
        }
        (Some(bytes), true) => {
            out.extend_from_slice(&u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
            out.extend_from_slice(&u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(bytes);
            out.extend_from_slice(&PLP_TERMINATOR.to_le_bytes());
        }
    }
}

/// The integer a value is sent as, or `None` for one that is no integer at all (which is a
/// NULL on the wire; a column holding such a value was widened to character data by
/// [`column_wire`], so this is reached only for a value that really is NULL).
fn integer_of(cell: &Cell) -> Option<i64> {
    match cell {
        Cell::Integer(value) => Some(*value),
        Cell::Real(value) => Some(*value as i64),
        Cell::Text(value) => value.trim().parse().ok(),
        Cell::Null | Cell::Blob(_) => None,
    }
}

/// The same for a binary floating-point value.
fn real_of(cell: &Cell) -> Option<f64> {
    match cell {
        Cell::Integer(value) => Some(*value as f64),
        Cell::Real(value) => Some(*value),
        Cell::Text(value) => value.trim().parse().ok(),
        Cell::Null | Cell::Blob(_) => None,
    }
}

/// `text` in the UCS-2 encoding every character value of this protocol is written in.
#[must_use]
pub fn ucs2(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect()
}

/// A `B_VARCHAR`: the character count in one byte, then the characters.
pub fn put_b_varchar(out: &mut Vec<u8>, text: &str) {
    let encoded = ucs2(text);
    let characters = (encoded.len() / 2).min(usize::from(u8::MAX));
    out.push(u8::try_from(characters).unwrap_or(u8::MAX));
    out.extend_from_slice(&encoded[..characters * 2]);
}

/// A `US_VARCHAR`: the character count in two bytes, then the characters.
pub fn put_us_varchar(out: &mut Vec<u8>, text: &str) {
    let encoded = ucs2(text);
    let characters = (encoded.len() / 2).min(usize::from(u16::MAX));
    put_u16(out, characters);
    out.extend_from_slice(&encoded[..characters * 2]);
}

/// A two-byte little-endian count.
fn put_u16(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&u16::try_from(value).unwrap_or(u16::MAX).to_le_bytes());
}
