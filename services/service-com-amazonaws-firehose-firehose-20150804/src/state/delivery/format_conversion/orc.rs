// SPDX-License-Identifier: CC0-1.0

//! Writing one buffer's converted rows as the Apache ORC object an `OrcSerDe` serializer
//! asks for.
//!
//! `Serializer` declares two output formats — `ParquetSerDe` and `OrcSerDe` — and a
//! destination that names the second one has its buffer "serialize[d] … to the Parquet or ORC
//! format" exactly as one naming the first does. The ORC object is written by the maintained
//! implementation of that format ([`::orc_rust`]) through its row writer, which takes the rows
//! as the in-memory columnar form that implementation is built on ([`::arrow`]): the rows of
//! one chunk are turned into one batch of arrays, written, and dropped before the next chunk
//! is read, so what this holds is bounded by the same chunk the Parquet path is bounded by.
//!
//! WHAT THIS HOLDS. The writer this format's implementation hands out cannot be held across an
//! await, so the rows of each chunk are held as the columnar batch they become and the file is
//! written once the conversion closes it — and what those batches hold is charged against a
//! ceiling of its own ([`MAX_HELD_BYTES`]) as each is read, because how many rows a flush
//! carries and how many columns the bound table declares are both outside this module.
//!
//! WHAT A COLUMN MAY BE. The scalars of [`super::ColumnType`], each as the ORC type its Hive
//! type names. A column that NESTS (`array<…>`, `struct<…>`, `map<…,…>`) is not written here:
//! this writer answers `Err` for one, which leaves the buffer undelivered and owed again
//! rather than written without the column the table declares — the same line the module above
//! draws for everything it cannot place ([`super::Converted::Unwritable`]).

use ::std::sync::{Arc, Mutex};

use ::arrow::array::{
    Array, ArrayRef, BinaryBuilder, BooleanBuilder, Date32Builder, Float32Builder,
    Float64Builder, Int8Builder, Int16Builder, Int32Builder, Int64Builder, StringBuilder,
    TimestampMillisecondBuilder,
};
use ::arrow::datatypes::{DataType, Field, Schema, TimeUnit};
use ::arrow::record_batch::RecordBatch;
use ::orc_rust::compression::CompressionType;
use ::orc_rust::ArrowWriterBuilder;

use super::nested::{HiveType, Value};
use super::{Cell, ColumnType, IntegerWidth};
use crate::ops::types::OrcSerDe;

/// `OrcSerDe$Compression` when the serializer names none: "The compression code to use over
/// data blocks. The default is `SNAPPY`."
const DEFAULT_ORC_COMPRESSION: &str = "SNAPPY";

/// How many bytes the batches of ONE conversion may hold at once.
///
/// THE EMULATOR'S OWN CEILING, not a limit the format or the service states: the writer below
/// cannot be held across an await, so the rows of each chunk are held as the columnar batch
/// they become until the file is written. How many rows a flush carries is the producer's, and
/// each row holds one value per declared column however few of them the record named, so what
/// those batches hold is the PRODUCT of the two and neither count bounds it on its own. Far
/// above the bytes a buffer a client would really put becomes — the whole buffer a destination
/// is in force with is at most the 128 MiB `BufferingHints$SizeInMBs` admits — so a flush is
/// never left undelivered by this in practice.
const MAX_HELD_BYTES: usize = 192 * 1024 * 1024;

/// The bytes one ORC object is written into, shared with the writer that fills it.
///
/// The writer takes the sink it writes to BY VALUE and does not hand it back when it closes
/// the file, so the bytes are held here and the writer is given a handle onto them.
#[derive(Debug, Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl ::std::io::Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> ::std::io::Result<usize> {
        let mut held = self
            .0
            .lock()
            .map_err(|_| ::std::io::Error::other("the object's own buffer is poisoned"))?;
        held.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> ::std::io::Result<()> {
        Ok(())
    }
}

/// The ORC object one conversion writes: the batches its chunks became, and the schema they
/// were built against.
///
/// The writer this format's implementation hands out is not one a task may hold across an
/// await, so the rows are turned into the columnar batches of that implementation as each
/// chunk is read — the compact form of the same values — and the file is written in one go
/// when the conversion closes it ([`Self::finish`]).
pub(super) struct OrcRows {
    /// The batches read so far, in chunk order.
    batches: Vec<RecordBatch>,
    /// The schema every batch is built against: one nullable field per Glue column.
    schema: Arc<Schema>,
    /// The compression the serializer asks for over the file's data blocks, and `None` where
    /// it asks for none at all.
    compression: Option<CompressionType>,
    /// How many bytes the batches read so far really hold, charged as each is read.
    held: usize,
}

impl OrcRows {
    /// A writer for an object whose columns are `columns`, written with the parameters
    /// `serializer` carries — or why those columns cannot be written as ORC here.
    pub(super) fn of_columns(
        columns: &[(String, HiveType)],
        serializer: &OrcSerDe,
    ) -> Result<Self, String> {
        let mut fields = Vec::with_capacity(columns.len());
        for (name, declared) in columns {
            let HiveType::Primitive(column_type) = declared else {
                return Err(format!(
                    "the column {name:?} nests, which this ORC writer has no writing for"
                ));
            };
            // Every Glue column is nullable: "a key that is missing from the record" leaves
            // no value in the converted row.
            fields.push(Field::new(name, arrow_type(*column_type), true));
        }
        Ok(Self {
            batches: Vec::new(),
            schema: Arc::new(Schema::new(fields)),
            compression: compression_of(serializer)?,
            held: 0,
        })
    }

    /// Read `rows` — one value per column of `columns`, in column order — as one batch.
    pub(super) fn write(
        &mut self,
        columns: &[(String, HiveType)],
        rows: &[Vec<Value>],
    ) -> Result<(), String> {
        let mut arrays: Vec<ArrayRef> = Vec::with_capacity(columns.len());
        for (at, (name, declared)) in columns.iter().enumerate() {
            let HiveType::Primitive(column_type) = declared else {
                return Err(format!(
                    "the column {name:?} nests, which this ORC writer has no writing for"
                ));
            };
            arrays.push(column_array(*column_type, rows, at));
        }
        let batch = RecordBatch::try_new(Arc::clone(&self.schema), arrays)
            .map_err(|error| error.to_string())?;
        // What this object holds so far, charged as the batch is read: the rows of one flush
        // are the producer's and every one of them holds a value per declared column, so what
        // the batches of a whole conversion hold is bounded here rather than left to those two
        // counts. Over the ceiling the conversion is left for a later delivery, exactly as
        // every other bound of this module is answered.
        let batch_bytes = batch
            .columns()
            .iter()
            .map(|column| column.get_array_memory_size())
            .fold(0usize, usize::saturating_add);
        self.held = self.held.saturating_add(batch_bytes);
        if self.held > MAX_HELD_BYTES {
            return Err(format!(
                "the records of this flush hold more than the {MAX_HELD_BYTES} bytes one ORC \
                 object is assembled from here"
            ));
        }
        self.batches.push(batch);
        Ok(())
    }

    /// Write the file — the batches and the footer its schema is read back from — and answer
    /// the object's bytes.
    pub(super) fn finish(self) -> Result<Vec<u8>, String> {
        let sink = Sink::default();
        let bytes = Arc::clone(&sink.0);
        let mut builder = ArrowWriterBuilder::new(sink, Arc::clone(&self.schema));
        if let Some(compression) = self.compression {
            builder = builder.with_compression(compression);
        }
        let mut writer = builder.try_build().map_err(|error| error.to_string())?;
        for batch in &self.batches {
            writer.write(batch).map_err(|error| error.to_string())?;
        }
        writer.close().map_err(|error| error.to_string())?;
        let held = bytes
            .lock()
            .map_err(|_| "the object's own buffer is poisoned".to_string())?;
        Ok(held.clone())
    }
}

/// The compression `serializer` asks for over the file's data blocks, as the format's own
/// implementation names it — `None` where the serializer asks for no compression at all.
///
/// The values are the ones `OrcCompression` declares
/// (`crate::ops::types::shared_types::ORC_COMPRESSION_VALUES`: `NONE`, `SNAPPY` and `ZLIB`),
/// and a value outside them is no object this writer can write.
fn compression_of(serializer: &OrcSerDe) -> Result<Option<CompressionType>, String> {
    match serializer
        .compression
        .as_deref()
        .unwrap_or(DEFAULT_ORC_COMPRESSION)
    {
        "NONE" => Ok(None),
        "SNAPPY" => Ok(Some(CompressionType::Snappy)),
        "ZLIB" => Ok(Some(CompressionType::Zlib)),
        other => Err(format!("the serializer asks for the compression {other}")),
    }
}

/// The ORC type a Glue column of `column_type` is written as, named as the columnar in-memory
/// form the writer takes names it.
fn arrow_type(column_type: ColumnType) -> DataType {
    match column_type {
        ColumnType::Boolean => DataType::Boolean,
        ColumnType::Integer(IntegerWidth::Tiny) => DataType::Int8,
        ColumnType::Integer(IntegerWidth::Small) => DataType::Int16,
        ColumnType::Integer(IntegerWidth::Int) => DataType::Int32,
        ColumnType::BigInt => DataType::Int64,
        ColumnType::Float => DataType::Float32,
        ColumnType::Double => DataType::Float64,
        ColumnType::Text => DataType::Utf8,
        ColumnType::Binary => DataType::Binary,
        // A `date` is whole days from the epoch and a `timestamp` milliseconds from it, which
        // is the form the conversion already read them into (`super::cell_of`).
        ColumnType::Date => DataType::Date32,
        ColumnType::Timestamp => DataType::Timestamp(TimeUnit::Millisecond, None),
    }
}

/// The column at `at` of every row of `rows`, as one array of the type `column_type` names.
///
/// A row that carries no value there — a record that named none, or named a JSON null — holds
/// a null in the array, which is what a nullable column records such a record as.
fn column_array(column_type: ColumnType, rows: &[Vec<Value>], at: usize) -> ArrayRef {
    let cells = rows.iter().map(|row| match row.get(at) {
        Some(Value::Cell(cell)) => Some(cell),
        _ => None,
    });
    match column_type {
        ColumnType::Boolean => {
            let mut built = BooleanBuilder::with_capacity(rows.len());
            for cell in cells {
                built.append_option(match cell {
                    Some(Cell::Boolean(flag)) => Some(*flag),
                    _ => None,
                });
            }
            Arc::new(built.finish())
        }
        ColumnType::Integer(IntegerWidth::Tiny) => {
            let mut built = Int8Builder::with_capacity(rows.len());
            for cell in cells {
                built.append_option(match cell {
                    Some(Cell::Int32(value)) => i8::try_from(*value).ok(),
                    _ => None,
                });
            }
            Arc::new(built.finish())
        }
        ColumnType::Integer(IntegerWidth::Small) => {
            let mut built = Int16Builder::with_capacity(rows.len());
            for cell in cells {
                built.append_option(match cell {
                    Some(Cell::Int32(value)) => i16::try_from(*value).ok(),
                    _ => None,
                });
            }
            Arc::new(built.finish())
        }
        ColumnType::Integer(IntegerWidth::Int) | ColumnType::Date => {
            let mut built = Int32Builder::with_capacity(rows.len());
            let mut dates = Date32Builder::with_capacity(rows.len());
            let date = matches!(column_type, ColumnType::Date);
            for cell in cells {
                let value = match cell {
                    Some(Cell::Int32(value)) => Some(*value),
                    _ => None,
                };
                if date {
                    dates.append_option(value);
                } else {
                    built.append_option(value);
                }
            }
            if date {
                Arc::new(dates.finish())
            } else {
                Arc::new(built.finish())
            }
        }
        ColumnType::BigInt | ColumnType::Timestamp => {
            let mut built = Int64Builder::with_capacity(rows.len());
            let mut instants = TimestampMillisecondBuilder::with_capacity(rows.len());
            let instant = matches!(column_type, ColumnType::Timestamp);
            for cell in cells {
                let value = match cell {
                    Some(Cell::Int64(value)) => Some(*value),
                    _ => None,
                };
                if instant {
                    instants.append_option(value);
                } else {
                    built.append_option(value);
                }
            }
            if instant {
                Arc::new(instants.finish())
            } else {
                Arc::new(built.finish())
            }
        }
        ColumnType::Float => {
            let mut built = Float32Builder::with_capacity(rows.len());
            for cell in cells {
                built.append_option(match cell {
                    Some(Cell::Float(value)) => Some(*value),
                    _ => None,
                });
            }
            Arc::new(built.finish())
        }
        ColumnType::Double => {
            let mut built = Float64Builder::with_capacity(rows.len());
            for cell in cells {
                built.append_option(match cell {
                    Some(Cell::Double(value)) => Some(*value),
                    _ => None,
                });
            }
            Arc::new(built.finish())
        }
        ColumnType::Text => {
            let mut built = StringBuilder::with_capacity(rows.len(), rows.len());
            for cell in cells {
                built.append_option(match cell {
                    Some(Cell::Text(text)) => Some(text.as_str()),
                    _ => None,
                });
            }
            Arc::new(built.finish())
        }
        ColumnType::Binary => {
            let mut built = BinaryBuilder::with_capacity(rows.len(), rows.len());
            for cell in cells {
                match cell {
                    Some(Cell::Bytes(bytes)) => built.append_value(bytes),
                    _ => built.append_null(),
                }
            }
            Arc::new(built.finish())
        }
    }
}
